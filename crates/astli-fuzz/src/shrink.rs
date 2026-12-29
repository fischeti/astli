use std::time::Instant;

use crate::generate::spellings;

/// `text` with every token left out that `fails` does not need, or as many
/// as it finds until `deadline`: first half of them at once, then ever fewer.
pub fn shrink(text: &str, deadline: Instant, fails: impl Fn(&str) -> bool) -> String {
    let mut kept = spellings(text);
    let mut size = kept.len().div_ceil(2);
    while size > 0 {
        let before = kept.len();
        let mut at = 0;
        while at < kept.len() {
            if Instant::now() > deadline {
                return kept.concat();
            }
            let mut fewer = kept.clone();
            fewer.drain(at..(at + size).min(kept.len()));
            match fails(&fewer.concat()) {
                true => kept = fewer,
                false => at += size,
            }
        }
        // Leaving one out may make another needless, so single tokens are
        // tried until none goes.
        size = match size {
            1 if kept.len() < before => 1,
            _ => size / 2,
        };
    }
    kept.concat()
}
