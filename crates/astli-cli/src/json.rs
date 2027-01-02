//! A [`Json`] document, such as the design `elab --json` writes, and the
//! escaping every JSON string the driver writes goes through.
//!
//! Written by hand rather than through a serializer: what the driver writes
//! is a handful of strings and numbers, and escaping a string is all JSON
//! asks of it.

use std::borrow::Cow;
use std::fmt::Write as _;

/// How wide a line may be that holds a whole list or object.
const WIDTH: usize = 100;

/// A JSON value, built up and then written whole, indented for a person
/// to read as well as a program.
pub enum Json {
    Null,
    Bool(bool),
    Int(i128),
    String(String),
    Array(Vec<Json>),
    /// Its keys in the order written.
    Object(Vec<(Cow<'static, str>, Json)>),
    /// One written before, by [`Json::written`].
    Written(String),
}

impl Json {
    /// `text` as a string.
    pub fn str(text: impl Into<String>) -> Json {
        Json::String(text.into())
    }

    /// An object of `fields`, in their order.
    pub fn object<K: Into<Cow<'static, str>>>(fields: impl IntoIterator<Item = (K, Json)>) -> Json {
        let fields = fields.into_iter().map(|(key, value)| (key.into(), value));
        Json::Object(fields.collect())
    }

    /// `value` as a number.
    pub fn int(value: impl Into<i128>) -> Json {
        Json::Int(value.into())
    }

    /// The value, or null for none.
    pub fn or_null<T>(value: Option<T>, json: impl FnOnce(T) -> Json) -> Json {
        value.map_or(Json::Null, json)
    }

    /// It written already, to stand at `depth` levels of indentation: the
    /// text of a large part takes less room than its values.
    pub fn written(self, depth: usize) -> Json {
        let mut text = "  ".repeat(depth);
        let start = text.len();
        self.write(&mut text, depth);
        text.drain(..start);
        Json::Written(text)
    }

    /// Writes it at `depth` levels of indentation, two spaces each: a list
    /// or an object on one line if it fits there, or if it is a list of
    /// numbers, else with each item on a line of its own.
    fn write(&self, out: &mut String, depth: usize) {
        if let Json::Written(text) = self {
            out.push_str(text);
            return;
        }
        let start = out.len();
        let line = out.rfind('\n').map_or(0, |at| at + 1);
        if self.write_line(out, line + WIDTH) {
            return;
        }
        out.truncate(start);
        let (open, close, count) = match self {
            Json::Array(items) => ('[', ']', items.len()),
            Json::Object(fields) => ('{', '}', fields.len()),
            _ => unreachable!("anything else is one line"),
        };
        let indent = |out: &mut String, depth: usize| {
            out.push('\n');
            out.extend(std::iter::repeat_n("  ", depth));
        };
        out.push(open);
        for at in 0..count {
            if at > 0 {
                out.push(',');
            }
            indent(out, depth + 1);
            match self {
                Json::Array(items) => items[at].write(out, depth + 1),
                Json::Object(fields) => {
                    let (key, value) = &fields[at];
                    out.push_str(&string(key));
                    out.push_str(": ");
                    value.write(out, depth + 1);
                }
                _ => {}
            }
        }
        indent(out, depth);
        out.push(close);
    }

    /// Writes it on the line `out` ends in, and whether that is well: a list
    /// or an object stops once `out` is longer than `limit`.
    fn write_line(&self, out: &mut String, limit: usize) -> bool {
        match self {
            Json::Null => out.push_str("null"),
            Json::Bool(value) => out.push_str(if *value { "true" } else { "false" }),
            Json::Int(value) => {
                let _ = write!(out, "{value}");
            }
            Json::String(text) => out.push_str(&string(text)),
            Json::Array(items) => {
                let numbers = items.iter().all(|item| matches!(item, Json::Int(_)));
                let limit = if numbers { usize::MAX } else { limit };
                out.push('[');
                for (at, item) in items.iter().enumerate() {
                    if at > 0 {
                        out.push_str(", ");
                    }
                    if !item.write_line(out, limit) || out.len() > limit {
                        return false;
                    }
                }
                out.push(']');
                return out.len() <= limit;
            }
            Json::Object(fields) => {
                out.push('{');
                for (at, (key, value)) in fields.iter().enumerate() {
                    if at > 0 {
                        out.push_str(", ");
                    }
                    out.push_str(&string(key));
                    out.push_str(": ");
                    if !value.write_line(out, limit) || out.len() > limit {
                        return false;
                    }
                }
                out.push('}');
                return out.len() <= limit;
            }
            // Whether it is one line is not known, and it is rarely one.
            Json::Written(_) => return false,
        }
        true
    }
}

/// The document, ending in a newline.
impl std::fmt::Display for Json {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let mut out = String::new();
        self.write(&mut out, 0);
        writeln!(f, "{out}")
    }
}

/// `text` as a JSON string.
pub fn string(text: &str) -> String {
    let mut out = String::with_capacity(text.len() + 2);
    out.push('"');
    for c in text.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// A 64-bit FNV-1a hash of `parts`, in hex. It must not change between
/// runs, or between builds of astli, as `std`'s hasher may.
pub(crate) fn hash<'a>(parts: impl IntoIterator<Item = &'a [u8]>) -> String {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for part in parts {
        // A zero between parts keeps `ab`, `c` apart from `a`, `bc`.
        for &byte in part.iter().chain(&[0]) {
            hash ^= u64::from(byte);
            hash = hash.wrapping_mul(0x0100_0000_01b3);
        }
    }
    format!("{hash:016x}")
}
