//! The code of a design as C, for a compiler that takes its time.

use std::fmt::Write;
use std::io::{Error, Result};
use std::path::Path;
use std::process::Command;
use std::sync::atomic::{AtomicUsize, Ordering};

use astli_ir::Binary;
use rayon::prelude::*;

use crate::code::{self, Target, Task};
use crate::machine::{Compiled, Function};
use crate::plan::Plan;
use crate::wide::HELPERS;

/// How the compiler is called, but for the files.
const FLAGS: [&str; 5] = ["-O3", "-march=native", "-fPIC", "-w", "-c"];

/// Compiles `tasks` in `dir`, with the compiler that `CC` names, or `cc`.
pub fn compile(tasks: &[(&Plan, Task)], dir: &Path) -> Result<Compiled> {
    std::fs::create_dir_all(dir)?;
    let compiler = std::env::var_os("CC").unwrap_or_else(|| "cc".into());
    let run = |command: &mut Command| {
        let output = command.current_dir(dir).output()?;
        match output.status.success() {
            true => Ok(()),
            false => Err(Error::other(String::from_utf8_lossy(&output.stderr))),
        }
    };
    let objects = (tasks.par_iter().enumerate())
        .map(|(at, (plan, task))| {
            let mut body = Body::default();
            let changed = code::write(plan, task, &mut body);
            let text = format!(
                "typedef unsigned long long u;\ntypedef long long s;\n\
                 extern __attribute__((visibility(\"hidden\"))) void *f[];\n\
                 u f{at}(u *restrict m) {{\n{}return {changed};\n}}\n",
                body.text
            );
            let (source, object) = (format!("f{at}.c"), format!("f{at}.o"));
            std::fs::write(dir.join(&source), text)?;
            run(Command::new(&compiler)
                .args(FLAGS)
                .args([&source, "-o", &object]))?;
            Ok(object)
        })
        .collect::<Result<Vec<String>>>()?;
    let table = format!(
        "__attribute__((visibility(\"hidden\"))) void *f[{0}];\nvoid **helpers(void) {{ return f; }}\n",
        HELPERS.len()
    );
    std::fs::write(dir.join("table.c"), table)?;
    // The loader takes a name it has loaded for the same library.
    static LIBRARIES: AtomicUsize = AtomicUsize::new(0);
    let library = format!("design{}.so", LIBRARIES.fetch_add(1, Ordering::Relaxed));
    run(Command::new(&compiler)
        .args(["-shared", "-fPIC", "table.c", "-o", &library])
        .args(objects))?;

    // SAFETY: the library is the one just made, and has nothing that runs
    // when it is loaded.
    let library = unsafe { libloading::Library::new(dir.canonicalize()?.join(library)) };
    let library = library.map_err(Error::other)?;
    // SAFETY: each is a function that was written above with this type, and
    // the table has room for every helper.
    let made = unsafe {
        let table: libloading::Symbol<unsafe extern "C" fn() -> *mut *const u8> =
            library.get(b"helpers").map_err(Error::other)?;
        for (at, &(_, address, ..)) in HELPERS.iter().enumerate() {
            table().add(at).write(address);
        }
        (0..tasks.len())
            .map(|at| library.get(format!("f{at}").as_bytes()).map(|it| *it))
            .collect::<std::result::Result<Vec<Function>, _>>()
    };
    Ok((made.map_err(Error::other)?, Box::new(library)))
}

#[derive(Default)]
struct Body {
    text: String,
    names: u32,
}

#[derive(Clone, Copy)]
enum Word {
    Known(u64),
    /// The address of a place in the memory, in words.
    Address(i32),
    Named(u32),
}

impl std::fmt::Display for Word {
    fn fmt(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
        match self {
            Word::Known(value) => write!(f, "{value:#x}ull"),
            Word::Address(at) => write!(f, "(u)(m+{at})"),
            Word::Named(name) => write!(f, "t{name}"),
        }
    }
}

/// The word `at` bytes from `from`, or in the memory.
fn place(from: Option<Word>, at: i32) -> String {
    match from.unwrap_or(Word::Address(0)) {
        Word::Address(start) => format!("m[{}]", start + at / 8),
        from => format!("((u*){from})[{}]", at / 8),
    }
}

impl Body {
    fn named(&mut self, value: std::fmt::Arguments) -> Word {
        self.names += 1;
        writeln!(self.text, "u t{}={value};", self.names).expect("a string takes it");
        Word::Named(self.names)
    }
}

impl Target for Body {
    type Word = Word;
    type Cell = Word;

    fn word(&mut self, value: u64) -> Word {
        Word::Known(value)
    }

    fn address(&mut self, at: i32) -> Word {
        Word::Address(at / 8)
    }

    fn load(&mut self, from: Option<Word>, at: i32) -> Word {
        let place = place(from, at);
        self.named(format_args!("{place}"))
    }

    fn store(&mut self, to: Option<Word>, at: i32, value: Word) {
        writeln!(self.text, "{}={value};", place(to, at)).expect("a string takes it");
    }

    fn op(&mut self, op: Binary, a: Word, b: Word) -> Word {
        let shift = matches!(op, Binary::Shl | Binary::ShrU | Binary::ShrS);
        if let Word::Known(by) = b
            && shift
        {
            let by = by & 63;
            return match op {
                _ if by == 0 => a,
                Binary::Shl => self.named(format_args!("{a}<<{by}")),
                Binary::ShrU => self.named(format_args!("{a}>>{by}")),
                _ => self.named(format_args!("(s){a}>>{by}")),
            };
        }
        let (sign, signed) = match op {
            Binary::And => ("&", false),
            Binary::Or => ("|", false),
            Binary::Xor => ("^", false),
            Binary::Add => ("+", false),
            Binary::Sub => ("-", false),
            Binary::Mul => ("*", false),
            Binary::DivU => ("/", false),
            Binary::DivS => ("/", true),
            Binary::RemU => ("%", false),
            Binary::RemS => ("%", true),
            Binary::Shl => return self.named(format_args!("{a}<<({b}&63)")),
            Binary::ShrU => return self.named(format_args!("{a}>>({b}&63)")),
            Binary::ShrS => return self.named(format_args!("(s){a}>>({b}&63)")),
            Binary::Eq => ("==", false),
            Binary::Ne => ("!=", false),
            Binary::LtU => ("<", false),
            Binary::LtS => ("<", true),
            Binary::LeU => ("<=", false),
            Binary::LeS => ("<=", true),
        };
        match signed {
            true => self.named(format_args!("(s){a}{sign}(s){b}")),
            false => self.named(format_args!("{a}{sign}{b}")),
        }
    }

    fn ones(&mut self, of: Word) -> Word {
        self.named(format_args!("__builtin_popcountll({of})"))
    }

    fn select(&mut self, when: Word, then: Word, other: Word) -> Word {
        self.named(format_args!("{when}?{then}:{other}"))
    }

    fn call(&mut self, name: &'static str, operands: &[Word]) -> Option<Word> {
        let at = HELPERS.iter().position(|it| it.0 == name);
        let at = at.expect("a helper");
        let types = vec!["u"; operands.len()].join(",");
        let operands: Vec<String> = operands.iter().map(|it| it.to_string()).collect();
        let operands = operands.join(",");
        if HELPERS[at].3 {
            return Some(self.named(format_args!("((u(*)({types}))f[{at}])({operands})")));
        }
        writeln!(self.text, "((void(*)({types}))f[{at}])({operands});").expect("a string takes it");
        None
    }

    fn begin_if(&mut self, when: Word) {
        writeln!(self.text, "if({when}){{").expect("a string takes it");
    }

    fn otherwise(&mut self) {
        self.text.push_str("}else{\n");
    }

    fn end_if(&mut self) {
        self.text.push_str("}\n");
    }

    fn cell(&mut self) -> Word {
        self.names += 1;
        writeln!(self.text, "u t{};", self.names).expect("a string takes it");
        Word::Named(self.names)
    }

    fn put(&mut self, cell: Word, value: Word) {
        writeln!(self.text, "{cell}={value};").expect("a string takes it");
    }

    fn held(&mut self, cell: Word) -> Word {
        cell
    }
}
