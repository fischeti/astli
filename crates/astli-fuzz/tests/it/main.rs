//! The inputs that are the same in every run, and the failures not fixed yet.

use astli_fuzz::generate::{Kind, deep_nestings, from_files, random, shortest};
use astli_fuzz::{Failure, check, check_parser, known};
use astli_testing::corpus;

/// Fails, naming the input, unless nothing is wrong with how it is taken.
fn hold(input: impl std::fmt::Display, text: &str) {
    if let Err(Failure { what, detail }) = check(text) {
        panic!("{input}: {what}\n{detail}\nfrom:\n{text}");
    }
}

/// Holds the inputs that the first `many` seeds name, or in debug a twentieth
/// of them: a plain `cargo nextest run` is what every edit waits for.
fn hold_random(kind: Kind, many: u64) {
    let many = if cfg!(debug_assertions) {
        many / 20
    } else {
        many
    };
    for seed in 0..many {
        hold(format!("{kind:?} {seed}"), &random(kind, seed));
    }
}

#[test]
fn token_sequences() {
    hold_random(Kind::Tokens, 20_000);
}

#[test]
fn long_token_sequences() {
    hold_random(Kind::LongTokens, 600);
}

#[test]
fn random_bytes() {
    hold_random(Kind::Bytes, 15_000);
}

#[test]
fn the_empty_file_and_the_shortest_ones() {
    for text in shortest() {
        hold("a short file", &text);
    }
}

/// Past both of the parser's limits, 256 open nodes and a tree 2048 deep.
#[test]
fn deep_nestings_parse() {
    for text in deep_nestings(2_100) {
        assert!(check_parser(&text).is_ok(), "{}", &text[..100]);
    }
}

/// Past the first of them alone: a chain past the second of anything but one
/// operator is more than the formatter's stack holds (docs/limitations.md).
#[test]
fn deep_nestings_hold() {
    let hold_all = || {
        for text in deep_nestings(300) {
            hold("a deep file", &text);
        }
    };
    // In debug, `check` needs more of a stack for that than a test has.
    std::thread::scope(|scope| {
        let thread = std::thread::Builder::new().stack_size(64 << 20);
        let done = thread.spawn_scoped(scope, hold_all).expect("a thread");
        done.join().expect("nothing is wrong with any");
    });
}

/// Were the time to double with each, 50 in a row would never finish.
#[test]
fn unclosed_bodies_do_not_take_exponential_time() {
    for (before, body, after) in [
        ("initial begin ", "case (a) 1: b = 1; end case; ", "end"),
        (
            "initial begin ",
            "randsequence (a) a : { b = 1; end sequence; ",
            "end",
        ),
        ("", "case (a) 1: assign b = 1; end case; ", ""),
        ("", "generate end generate; ", ""),
        ("", "specify end specify; ", ""),
    ] {
        let text = format!("module m; {before}{}{after} endmodule", body.repeat(50));
        hold(body, &text);
    }
}

/// The files `random` makes most of its inputs from, here with the corpus
/// alone, whose commits are pinned: with the cases of the crates, adding one
/// would change every input.
#[test]
fn corpus_files_changed_a_little() {
    let Some(paths) = corpus::files() else {
        return;
    };
    let read = |path| std::fs::read_to_string(path).ok();
    let files: Vec<String> = (paths.iter().step_by(37))
        .filter_map(read)
        .filter(|text| !text.is_empty())
        .collect();
    let known: Vec<_> = known().into_iter().filter_map(|(_, what)| what).collect();
    for seed in 0..3_000 {
        let text = from_files(&files, seed);
        if !check(&text).is_err_and(|failure| known.contains(&failure.what)) {
            hold(format!("seed {seed}"), &text);
        }
    }
}

/// Each file in `known/` still fails. One that does not is fixed, so it moves
/// to the cases of the crate that was at fault.
#[test]
#[cfg_attr(not(debug_assertions), ignore = "one fails a debug assertion")]
fn known_failures_still_fail() {
    let fixed: Vec<String> = (known().into_iter())
        .filter(|(_, what)| what.is_none())
        .map(|(name, _)| name)
        .collect();
    assert!(fixed.is_empty(), "fixed, so remove from known/: {fixed:?}");
}
