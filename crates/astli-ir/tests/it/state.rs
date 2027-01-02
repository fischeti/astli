//! Every case under `tests/data/state/`: the bits each module holds, compared
//! with the `.state` beside it.

use std::path::Path;

use astli_testing::snapshots;

use crate::Case;

#[test]
fn snapshots_state() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/state");
    snapshots::check_with(&cases, "state", &[], |name, text| {
        let case = Case::new(name, text);
        let design = case.elaboration.design();
        let modules = case.modules();
        let lines = modules.each(|module| {
            let name = &design.symbol(module.definition).name.text;
            format!("{name}: {:?}\n", module.state())
        });
        lines.concat()
    });
}
