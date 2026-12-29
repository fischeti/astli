//! The inputs: random ones, each named by a number, and a few written out.
//!
//! Random bytes find the lexer's edges and nothing else: almost none of it
//! reaches a grammar rule. So most of what is generated is either a **random
//! sequence of real tokens** -- keywords that open and close bodies,
//! punctuation, macro references -- which puts a rule somewhere it was never
//! written to be, or **real files changed a little**. Those are nearly valid,
//! where a rule that reads one token too far shows up, or still valid, where
//! nothing may be refused.

use astli::syntax::tokenize;

/// xorshift64*, so that a seed names an input and a failure repeats.
struct Rng(u64);

impl Rng {
    fn new(seed: u64) -> Rng {
        // Seeds next to each other start far apart, and not at zero, the one
        // state this generator cannot leave.
        Rng(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) ^ 0xa076_1d64_78bd_642f | 1)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545_f491_4f6c_dd1d)
    }

    fn below(&mut self, bound: usize) -> usize {
        (self.next() % bound as u64) as usize
    }

    fn pick<T: Clone>(&mut self, from: &[T]) -> T {
        from[self.below(from.len())].clone()
    }
}

/// Tokens chosen for what they make a rule do, not for how often they are
/// written.
///
/// Every keyword that opens a body is here with the one that closes it, and
/// several that close a body nothing opened -- which is the case the fallback's
/// delimiter stack exists for.
const SPELLINGS: &[&str] = &[
    // The shells, and their closers.
    "module",
    "endmodule",
    "interface",
    "endinterface",
    "package",
    "endpackage",
    "program",
    "endprogram",
    "class",
    "endclass",
    "function",
    "endfunction",
    "task",
    "endtask",
    "generate",
    "endgenerate",
    "case",
    "endcase",
    "begin",
    "end",
    "fork",
    "join",
    "join_any",
    "constraint",
    "covergroup",
    "endgroup",
    "clocking",
    "endclocking",
    "specify",
    "endspecify",
    // What goes in one.
    "assign",
    "always_ff",
    "always_comb",
    "initial",
    "final",
    "if",
    "else",
    "for",
    "foreach",
    "while",
    "do",
    "repeat",
    "forever",
    "return",
    "break",
    "continue",
    "disable",
    "wait",
    "unique",
    "priority",
    "default",
    "modport",
    "import",
    "export",
    "extends",
    "implements",
    // Declarations, and the words that qualify one.
    "typedef",
    "parameter",
    "localparam",
    "enum",
    "struct",
    "union",
    "packed",
    "logic",
    "wire",
    "int",
    "bit",
    "string",
    "void",
    "type",
    "var",
    "const",
    "genvar",
    "input",
    "output",
    "inout",
    "ref",
    "virtual",
    "extern",
    "pure",
    "static",
    "automatic",
    "local",
    "protected",
    "rand",
    "signed",
    "unsigned",
    "posedge",
    "negedge",
    "or",
    "iff",
    "inside",
    "new",
    "this",
    "super",
    "null",
    // Punctuation.
    "(",
    ")",
    "[",
    "]",
    "{",
    "}",
    "'{",
    ";",
    ",",
    ".",
    "::",
    ":",
    "#",
    "##",
    "@",
    "=",
    "<=",
    "==",
    "+",
    "-",
    "*",
    "/",
    "?",
    "'",
    "->",
    "->>",
    "++",
    "+:",
    "&",
    "|",
    "^",
    "!",
    "~",
    "<",
    ">",
    "*)",
    "(*",
    // Names, numbers, and the preprocessor.
    "a",
    "b",
    "x_i",
    "foo_t",
    "pkg",
    "u_foo",
    "\\esc ",
    "$display",
    "1",
    "42",
    "8'hFF",
    "'h",
    "1.5",
    "10ns",
    "\"s\"",
    "`define",
    "`ifdef",
    "`elsif",
    "`else",
    "`endif",
    "`include",
    "`FOO",
    "`BAR(a, b)",
];

/// What may stand between two tokens, including nothing at all.
const GAPS: &[&str] = &[
    " ",
    "\n",
    "  ",
    "\t",
    "",
    " // c\n",
    "\n// c\n",
    " /* c */ ",
    "\n/* c\n   c */\n",
    "\r\n",
    "\n\n\n",
    " \\\n",
];

/// A random sequence of real tokens, written out as text.
fn tokens(rng: &mut Rng, len: usize) -> String {
    let mut out = String::new();
    for _ in 0..len {
        out.push_str(rng.pick(SPELLINGS));
        out.push_str(rng.pick(GAPS));
    }
    out
}

/// Random bytes, for the lexer's edges rather than the grammar's.
fn bytes(rng: &mut Rng, len: usize) -> String {
    const ALPHABET: &[char] = &[
        'a', 'z', '_', '0', '9', '$', '\\', '`', '\'', '"', '/', '*', '(', ')', '{', '}', '[', ']',
        ';', ':', '.', '#', '@', '=', '<', '>', '+', '-', '?', '|', '&', '^', '~', '!', '%', ' ',
        '\n', '\t', '\r', 'é', '→', '\u{0}',
    ];
    (0..len).map(|_| rng.pick(ALPHABET)).collect()
}

/// Chunks of real files, cut between tokens and put together.
fn splice(rng: &mut Rng, files: &[String]) -> String {
    let mut out = String::new();
    for _ in 0..1 + rng.below(4) {
        let file = rng.pick(files);
        let tokens = spellings(&file);
        let from = rng.below(tokens.len());
        let to = (from + rng.below(400)).min(tokens.len());
        out.push_str(&tokens[from..to].concat());
        out.push('\n');
    }
    out
}

/// A real file with a few of its tokens dropped, moved, repeated or replaced.
fn mutate(rng: &mut Rng, files: &[String]) -> String {
    let file = rng.pick(files);
    let mut tokens = spellings(&file);
    for _ in 0..1 + rng.below(3) {
        let at = rng.below(tokens.len());
        let to = (at + 1 + rng.below(30)).min(tokens.len());
        let other = rng.below(tokens.len());
        match rng.below(6) {
            0 => drop(tokens.drain(at..to)),
            1 => tokens.swap(at, other),
            2 => tokens[at] = tokens[other],
            3 => tokens[at] = rng.pick(SPELLINGS),
            4 => drop(tokens.splice(at..at, [" ", rng.pick(SPELLINGS), " "])),
            _ => {
                let copy = tokens[at..to].to_vec();
                tokens.splice(other..other, copy);
            }
        }
        if tokens.is_empty() {
            break;
        }
    }
    tokens.concat()
}

/// A real file with only its space and comments changed, so still as valid.
fn respace(rng: &mut Rng, files: &[String]) -> String {
    let file = rng.pick(files);
    let mut tokens = spellings(&file);
    for _ in 0..1 + rng.below(4) {
        let at = rng.below(tokens.len());
        match tokens[at].trim().is_empty() {
            true => tokens[at] = rng.pick(GAPS),
            false => tokens.insert(at, rng.pick(GAPS)),
        }
    }
    tokens.concat()
}

/// The text of each token of `text`, its space and comments among them.
pub(crate) fn spellings(text: &str) -> Vec<&str> {
    (tokenize(text).iter())
        .map(|token| token.text(text))
        .filter(|token| !token.is_empty())
        .collect()
}

/// How an input is made.
#[derive(Clone, Copy, Debug)]
pub enum Kind {
    Tokens,
    /// Enough of them that a shell opens, fills and closes by accident, which
    /// is what a short sequence almost never does.
    LongTokens,
    Bytes,
}

/// The input of `kind` that `seed` names.
pub fn random(kind: Kind, seed: u64) -> String {
    let rng = &mut Rng::new(seed);
    match kind {
        Kind::Tokens => {
            let len = 1 + rng.below(80);
            tokens(rng, len)
        }
        Kind::LongTokens => {
            let len = 2000 + rng.below(2000);
            tokens(rng, len)
        }
        Kind::Bytes => {
            let len = 1 + rng.below(200);
            bytes(rng, len)
        }
    }
}

/// The input that `seed` names among those made from `files`, none of them
/// empty, and a few made from none.
pub fn from_files(files: &[String], seed: u64) -> String {
    let rng = &mut Rng::new(seed);
    match rng.below(20) {
        0 => random(Kind::Tokens, seed),
        1 => random(Kind::LongTokens, seed),
        2 => random(Kind::Bytes, seed),
        3..8 => splice(rng, files),
        8..14 => mutate(rng, files),
        _ => respace(rng, files),
    }
}

/// Every construct that nests, nested far deeper than anyone writes: the
/// input the random generators never produce, and the one that finds a rule
/// recursing once per level.
///
/// Each is the text around it, then what opens a level, what sits in the
/// innermost one, and what closes a level.
const NESTINGS: &[(&str, &str, &str, &str, &str)] = &[
    ("module m; assign a = ", "(", "b", ")", "; endmodule"),
    ("module m; assign a = ", "{", "b", "}", "; endmodule"),
    ("module m; assign a = ", "'{", "b", "}", "; endmodule"),
    ("module m; assign a = ", "f(", "b", ")", "; endmodule"),
    ("module m; assign a = ", "a[", "b", "]", "; endmodule"),
    ("module m; assign a = ", "-", "b", "", "; endmodule"),
    ("module m; assign a = ", "c ? b : ", "b", "", "; endmodule"),
    ("module m; assign a = ", "b + ", "b", "", "; endmodule"),
    ("module m; assign a = ", "", "b", ".c", "; endmodule"),
    ("module m; assign a = ", "", "b", "[0]", "; endmodule"),
    ("module m; assign a = ", "", "f", "()", "; endmodule"),
    (
        "module m; initial ",
        "begin ",
        "b = 1;",
        " end",
        " endmodule",
    ),
    (
        "module m; initial ",
        "fork ",
        "b = 1;",
        " join",
        " endmodule",
    ),
    ("module m; initial ", "if (a) ", "b = 1;", "", " endmodule"),
    (
        "module m; initial ",
        "if (a) b = 1; else ",
        "b = 1;",
        "",
        " endmodule",
    ),
    (
        "module m; initial ",
        "for (;;) ",
        "b = 1;",
        "",
        " endmodule",
    ),
    (
        "module m; initial ",
        "case (a) 1: ",
        "b = 1;",
        " endcase",
        " endmodule",
    ),
    ("module m; initial ", "@(a) ", "b = 1;", "", " endmodule"),
    ("", "module m; ", "", " endmodule", ""),
    ("module m; ", "if (a) ", "assign a = b;", "", " endmodule"),
    ("module m; ", "generate ", "", " endgenerate", " endmodule"),
    ("", "class c; ", "", " endclass", ""),
    (
        "module m; typedef ",
        "struct { ",
        "logic",
        " a; }",
        " t; endmodule",
    ),
    (
        "module m; assert property (",
        "not ",
        "a",
        "",
        "); endmodule",
    ),
    ("module m; assert property (", "(", "a", ")", "); endmodule"),
    (
        "module m; assert property (",
        "a |-> ",
        "a",
        "",
        "); endmodule",
    ),
    (
        "module m; assert property (",
        "a ##1 ",
        "a",
        "",
        "); endmodule",
    ),
    (
        "class c; constraint k { ",
        "if (a) ",
        "b;",
        "",
        " } endclass",
    ),
    ("class c; constraint k { ", "{ ", "b;", " }", " } endclass"),
    ("", "`ifdef A\n", "", "`endif\n", ""),
];

/// The empty file, and each token alone and twice over.
pub fn shortest() -> impl Iterator<Item = String> {
    let once = SPELLINGS.iter().map(|it| it.to_string());
    let twice = SPELLINGS.iter().map(|it| it.repeat(2));
    std::iter::once(String::new()).chain(once).chain(twice)
}

/// Every construct that nests, `deep` levels deep.
pub fn deep_nestings(deep: usize) -> impl Iterator<Item = String> {
    (NESTINGS.iter()).map(move |&(before, open, inner, close, after)| {
        let (open, close) = (open.repeat(deep), close.repeat(deep));
        [before, &open, inner, &close, after].concat()
    })
}
