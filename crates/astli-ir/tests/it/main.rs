//! Every case under `tests/data/ir/`, built from the definition called
//! `top`, and each module's graph compared with the `.ir` beside it.
//!
//! A case is a file, and the reason it exists is a comment inside it. Adding
//! one means writing the `.sv` and running
//!
//! ```text
//! UPDATE_EXPECT=1 cargo nextest run -p astli-ir
//! ```

use std::path::Path;
use std::sync::Arc;

use astli_ir::{Modules, Source};
use astli_parse::parse_expanded;
use astli_preproc::Session;
use astli_sema::{Built, Design, Elaboration, lower};
use astli_testing::snapshots;

#[test]
fn snapshots_ir() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/ir");
    snapshots::check(&root, "ir", |name, text| {
        let mut session = Session::new();
        let file = session.add(name, text);
        let expanded = session.expand(file);
        let parsed = parse_expanded(&session, &expanded.tokens);
        assert!(
            expanded.diagnostics.is_empty() && parsed.diagnostics.is_empty(),
            "{name}: {:?}",
            (expanded.diagnostics.iter().chain(&parsed.diagnostics)).collect::<Vec<_>>()
        );
        let elaboration = Elaboration::new(Arc::new(Design::new(vec![Arc::new(lower(&parsed))])));
        let top = elaboration.top("top").expect("a case has a `top`");
        let built = Built::new(&elaboration, &[top]);
        let modules = Modules::new(&elaboration, &built);
        let origins = session.origins();
        let place = |source: &Source| {
            let at = origins.reported_at(source.span);
            origins.line_col(at.src_id, at.start).to_string()
        };
        modules.each(|it| it.dump(&modules, &place)).concat()
    });
}
