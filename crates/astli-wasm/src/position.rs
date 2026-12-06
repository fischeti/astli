//! Where things are, as the page addresses them, and diagnostics as data.
//!
//! The page indexes text as JavaScript does, by UTF-16 code unit, where
//! every span astli makes counts bytes; each offset handed back is
//! converted here.

use std::collections::HashMap;

use astli_diag::resolve_all;
use astli_text::{Diagnostic, Origins, SourceId, Span};
use serde::Serialize;

/// Byte offsets into one text, as UTF-16 code units.
pub(crate) struct Utf16(Option<Vec<u32>>);

impl Utf16 {
    /// The conversion for `text`, which is no conversion at all for ASCII,
    /// the common case.
    pub(crate) fn new(text: &str) -> Utf16 {
        if text.is_ascii() {
            return Utf16(None);
        }
        let mut units = vec![0; text.len() + 1];
        let mut counted = 0;
        for (at, c) in text.char_indices() {
            units[at..at + c.len_utf8()].fill(counted);
            counted += c.len_utf16() as u32;
        }
        units[text.len()] = counted;
        Utf16(Some(units))
    }

    /// The code unit `byte` starts at.
    pub(crate) fn of(&self, byte: u32) -> u32 {
        match &self.0 {
            None => byte,
            Some(units) => units[byte as usize],
        }
    }
}

/// A span in one of the page's files, its offsets in UTF-16 code units.
/// `path` is null for text no file holds, such as a `` `define `` given to
/// the build.
#[derive(Serialize)]
pub(crate) struct Place {
    path: Option<String>,
    start: u32,
    end: u32,
}

/// Places spans of the files `origins` holds, converting each file's
/// offsets once.
pub(crate) struct Places<'a> {
    origins: &'a Origins,
    files: HashMap<SourceId, Utf16>,
}

impl<'a> Places<'a> {
    pub(crate) fn new(origins: &'a Origins) -> Places<'a> {
        Places {
            origins,
            files: HashMap::new(),
        }
    }

    /// Where `span` is, as it is placed: inside a macro's expansion, that
    /// is text no file holds.
    pub(crate) fn of(&mut self, span: Span) -> Place {
        let origins = self.origins;
        let units = (self.files.entry(span.src_id))
            .or_insert_with(|| Utf16::new(origins.text(span.src_id)));
        Place {
            path: (origins.path(span.src_id)).map(|path| path.display().to_string()),
            start: units.of(span.start),
            end: units.of(span.end),
        }
    }
}

/// A diagnostic as data, in the shape of a line of `--diag json`.
///
/// The place is where the user wrote the text, the outermost macro call for
/// a token one placed; `spelled` is the text that call stands for, and
/// `expansion` the calls it went through, innermost first. `fix` holds the
/// edits that do away with it, each the `text` to put where it is placed.
#[derive(Serialize)]
pub(crate) struct Found {
    severity: String,
    code: &'static str,
    message: String,
    #[serde(flatten)]
    at: Place,
    /// What the caret at the place says, when it says more than the message.
    label: Option<String>,
    labels: Vec<Labelled>,
    notes: Vec<String>,
    help: Vec<String>,
    spelled: Option<Place>,
    expansion: Vec<Call>,
    included_from: Vec<Place>,
    fix: Vec<Replace>,
}

#[derive(Serialize)]
struct Labelled {
    message: String,
    #[serde(flatten)]
    at: Place,
}

#[derive(Serialize)]
struct Call {
    #[serde(rename = "macro")]
    name: String,
    #[serde(flatten)]
    at: Place,
}

#[derive(Serialize)]
struct Replace {
    text: String,
    #[serde(flatten)]
    at: Place,
}

/// `found`, whose spans `origins` resolves, in the order of the files and
/// with what two passes both reported told once.
pub(crate) fn diagnostics(origins: &Origins, found: &[Diagnostic]) -> Vec<Found> {
    let mut places = Places::new(origins);
    (resolve_all(origins, found).into_iter())
        .map(|one| {
            let diagnostic = one.diagnostic;
            Found {
                severity: diagnostic.severity.to_string(),
                code: diagnostic.code.as_str(),
                message: diagnostic.message.clone(),
                at: places.of(one.at),
                label: diagnostic.label.clone(),
                labels: (one.labels.iter())
                    .map(|&(at, message)| Labelled {
                        message: message.to_string(),
                        at: places.of(at),
                    })
                    .collect(),
                notes: diagnostic.notes.clone(),
                help: diagnostic.help.clone(),
                spelled: one.spelled.map(|at| places.of(at)),
                expansion: (one.through.iter())
                    .map(|through| Call {
                        name: through.name.clone(),
                        at: places.of(through.call),
                    })
                    .collect(),
                included_from: (one.included_from.iter())
                    .map(|&at| places.of(at))
                    .collect(),
                fix: (diagnostic.fix.iter())
                    .map(|edit| Replace {
                        text: edit.text.clone(),
                        at: places.of(edit.at),
                    })
                    .collect(),
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::Utf16;

    #[test]
    fn utf16_counts_code_units() {
        // `é` is two bytes and one unit, `𝄞` four bytes and two units.
        let text = "aé𝄞b";
        let units = Utf16::new(text);
        let at: Vec<u32> = (text.char_indices())
            .map(|(byte, _)| units.of(byte as u32))
            .collect();
        assert_eq!(at, [0, 1, 2, 4]);
        assert_eq!(units.of(text.len() as u32), 5);
    }
}
