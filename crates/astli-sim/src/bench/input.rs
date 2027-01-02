//! What a testbench reads from outside: its plusargs, and images of memories.

use astli_sema::{Bit, Bits, Literal, Ty, Value, literal, ops};

use super::code::{Expr, Place, Target};
use super::eval::{Cx, int};
use super::run::World;
use super::translate::whole;

impl World {
    /// `$value$plusargs`: gives `target` what follows the text of `format` in
    /// the first plusarg that begins with it, and says if there is one.
    pub fn plusarg(&mut self, cx: Cx, format: &Expr, target: &Target, ty: &Ty) -> Value {
        let Some(format) = self.text_of(cx, format) else {
            return self.lost();
        };
        let (name, how) = format.split_once('%').unwrap_or((&format, ""));
        let radix = how.trim_start_matches('0').to_ascii_lowercase();
        let given = (self.plusargs.iter()).find_map(|it| it.strip_prefix(name));
        let Some(given) = given.map(str::to_string) else {
            return int(0);
        };
        let width = ty.width().unwrap_or(64);
        let value = match &*radix {
            "s" => Some(Value::String(given.into_bytes().into())),
            "e" | "f" | "g" => given.parse().ok().map(Value::Real),
            "d" => number(&given, 'd', width),
            "b" => number(&given, 'b', width),
            "o" => number(&given, 'o', width),
            "h" | "x" => number(&given, 'h', width),
            _ => {
                self.fail(format!("`{format}` names no format of a plusarg"));
                return int(0);
            }
        };
        // What is no such number gives an `x`.
        let value = value.unwrap_or_else(|| Value::Bits(Bits::filled(1, true, Bit::X)));
        self.assign(cx, target, ops::convert(value, ty));
        int(1)
    }

    /// `$readmemh` and `$readmemb`, by `radix`: gives the elements of `memory`
    /// the numbers of a file, from the first of `range` to its second.
    pub fn load(&mut self, cx: Cx, radix: char, file: &Expr, memory: &Place, range: &[Expr]) {
        let Ty::Array(ty) = &memory.ty else {
            return self.fail("an image of what is no memory".to_string());
        };
        let Some(path) = self.text_of(cx, file) else {
            return self.fail("the name of a file astli does not know".to_string());
        };
        let text = match std::fs::read(self.dir.join(&path)) {
            Ok(text) => text,
            Err(err) => return self.fail(format!("cannot read `{path}`: {err}")),
        };
        let ends: Vec<Value> = range.iter().map(|it| self.eval(cx, it)).collect();
        let (low, high) = (ty.left.min(ty.right), ty.left.max(ty.right));
        let first = ends.first().map_or(Some(low), whole);
        let last = ends.get(1).map_or(Some(high), whole);
        let (Some(first), Some(last)) = (first, last) else {
            return self.fail("a range of a memory with an `x`".to_string());
        };
        let at = self.place(cx, memory);
        let Some(Value::Array(elements)) = self.read(&at) else {
            return self.fail("an image of what is no memory".to_string());
        };
        let mut elements = elements.to_vec();
        let mut address = first;
        let width = ty.element.width().unwrap_or(64);
        for (line, word) in words(&String::from_utf8_lossy(&text)) {
            if let Some(to) = word.strip_prefix('@') {
                let Ok(to) = i64::from_str_radix(&to.replace('_', ""), 16) else {
                    return self.fail(format!("{path}:{line}: `{word}` is no address"));
                };
                address = to;
                continue;
            }
            let Some(value) = number(word, radix, width) else {
                return self.fail(format!("{path}:{line}: `{word}` is no number"));
            };
            let is_in = (first.min(last)..=first.max(last)).contains(&address);
            if !is_in || !(low..=high).contains(&address) {
                return self.fail(format!("{path}:{line}: the memory has no word {address}"));
            }
            let place = match ty.left <= ty.right {
                true => address - ty.left,
                false => ty.left - address,
            };
            elements[place as usize] = ops::convert(value, &ty.element);
            address += if first <= last { 1 } else { -1 };
        }
        self.set(cx.codes, &at, Value::Array(elements.into()));
    }

    fn text_of(&mut self, cx: Cx, expr: &Expr) -> Option<String> {
        match ops::convert(self.eval(cx, expr), &Ty::String) {
            Value::String(text) => Some(String::from_utf8_lossy(&text).into_owned()),
            _ => None,
        }
    }
}

/// The number of `width` bits that `digits` spell in the base of a literal, 0
/// if there are none.
fn number(digits: &str, base: char, width: u32) -> Option<Value> {
    let (is_negative, digits) = match digits.strip_prefix('-') {
        Some(digits) if base == 'd' => (true, digits),
        _ => (false, digits),
    };
    let digits = if digits.is_empty() { "0" } else { digits };
    let Literal::Bits(bits) = literal(&format!("{width}'{base}{digits}")) else {
        return None;
    };
    Some(Value::Bits(if is_negative { bits.neg() } else { bits }))
}

/// The words of a memory's image, each with its line, without the comments.
fn words(text: &str) -> Vec<(usize, &str)> {
    let mut words = Vec::new();
    let mut in_comment = false;
    for (at, mut line) in text.lines().enumerate() {
        loop {
            let (code, rest) = match in_comment {
                true => ("", line.split_once("*/").map(|(_, rest)| (rest, false))),
                false => match line.find("//").into_iter().chain(line.find("/*")).min() {
                    Some(from) if line[from..].starts_with("/*") => {
                        (&line[..from], Some((&line[from + 2..], true)))
                    }
                    Some(from) => (&line[..from], None),
                    None => (line, None),
                },
            };
            words.extend(code.split_whitespace().map(|word| (at + 1, word)));
            let Some((rest, begins)) = rest else {
                break;
            };
            (line, in_comment) = (rest, begins);
        }
    }
    words
}
