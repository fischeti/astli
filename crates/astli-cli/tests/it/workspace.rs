//! Workspaces: members, `-p` and `--workspace`.

use std::path::Path;
use std::process::Output;

use crate::support::*;

/// The files `astli files` lists in `dir`, by name.
fn listed_in(fixture: &Fixture, dir: &Path, args: &[&str]) -> Vec<String> {
    let output = driver(fixture)
        .dir(dir)
        .cache()
        .args(["files"].iter().chain(args));
    assert!(output.status.success(), "{}", stderr(&output));
    let mut names: Vec<String> = (stdout(&output).lines())
        .filter_map(|line| Path::new(line).file_name())
        .map(|name| name.to_string_lossy().into_owned())
        .collect();
    names.sort();
    names
}

#[test]
fn a_workspace_locks_every_member_at_its_root_and_each_builds_its_own_design() {
    let fixture = Fixture::new("workspace");
    let ws = workspace(&fixture);

    let other = listed_in(&fixture, &ws.join("ip/other"), &[]);
    let lock = std::fs::read_to_string(ws.join("astli.lock")).expect("a lock at the root");
    let dma = listed_in(&fixture, &ws.join("ip/dma"), &["--locked"]);
    let soc = listed_in(&fixture, &ws, &["--locked"]);

    assert_eq!(other, ["other.sv"]);
    assert!(lock.contains("name = \"cells\""), "{lock}");
    assert!(!ws.join("ip/other/astli.lock").exists());
    assert!(!ws.join("ip/dma/astli.lock").exists());
    assert_eq!(dma, ["cells.sv", "dma.sv"]);
    assert_eq!(soc, ["cells.sv", "dma.sv", "soc.sv"]);
}

#[test]
fn a_member_shares_the_roots_patches_and_build_and_is_told_what_it_holds_unread() {
    let fixture = Fixture::new("workspace-shared");
    let ws = workspace(&fixture);
    fixture.file(
        "ws/ip/other/astli.toml",
        "[package]\nname = 'other'\n\n[resolve]\npinned = ['nothing']\n\n[build]\n\n\
         [profile.dev]\nthreads = 2\n\n[tool.regtool]\nfiles = []\n",
    );
    fixture.file("ws/ip/other/.astli/patch.toml", "[patch]\n");
    fixture.file("ws/.astli/build/verilator/dev/soc/tb/Vtb", "");
    fixture.file("work/cells/cells.sv", "module cells;\nendmodule\n");
    let in_member = |args: &[&str]| driver(&fixture).dir(ws.join("ip/dma")).cache().args(args);

    let tree = in_member(&["tree"]);
    let patched = in_member(&["patch", "cells", "../../../work/cells"]);
    let cleaned = in_member(&["clean"]);

    assert!(tree.status.success(), "{}", stderr(&tree));
    assert_eq!(stdout(&tree), "dma\n└── cells 1.0.0\n");
    let said = said_in(&fixture, &tree);
    assert!(
        said.contains(
            "ws/ip/other/astli.toml`: astli reads `[resolve]`, `[build]` only from the \
             workspace root's astli.toml"
        ),
        "{said}"
    );
    // A member's profiles are read for its own builds.
    assert!(!said.contains("[profile]"), "{said}");
    assert!(!said.contains("[tool]"), "{said}");
    assert!(
        said.contains("ws/ip/other/.astli/patch.toml` is not read"),
        "{said}"
    );
    assert!(patched.status.success(), "{}", stderr(&patched));
    let patches = std::fs::read_to_string(ws.join(".astli/patch.toml")).expect("the root's");
    // Compared with `/`, which Windows writes as `\`.
    assert!(
        patches.replace('\\', "/").contains("work/cells"),
        "{patches}"
    );
    assert!(!ws.join("ip/dma/.astli").exists());
    assert!(cleaned.status.success(), "{}", stderr(&cleaned));
    assert!(!ws.join(".astli/build").exists());
}

#[test]
fn verilator_a_member_builds_into_the_workspace_root_under_its_name() {
    let fixture = Fixture::new("verilator-member");
    fixture.file("astli.toml", "[workspace]\n");
    adder_in(&fixture, "ip/adder/");

    let output = driver(&fixture)
        .dir(fixture.path().join("ip/adder"))
        .args(["build"]);
    let built = driver(&fixture).args(["build", "-p", "adder"]);
    let ran = driver(&fixture).args(["run", "-p", "adder"]);

    assert!(output.status.success(), "{}", stderr(&output));
    let dir = fixture.path().join(".astli/build/verilator/dev/adder/tb");
    assert!(dir.join("Vtb").is_file(), "{}", stderr(&output));
    assert!(!fixture.path().join("ip/adder/.astli").exists());
    // From the virtual root, as if run in the member: the same build.
    assert!(built.status.success(), "{}", stderr(&built));
    assert!(!stderr(&built).contains("Building"), "{}", stderr(&built));
    assert!(ran.status.success(), "{}", stderr(&ran));
    assert!(
        stderr(&ran).contains("Running `.astli/build/verilator/dev/adder/tb/Vtb`"),
        "{}",
        stderr(&ran)
    );
}

/// What `output` printed, every path with `/`.
fn slashed(output: &Output) -> String {
    stdout(output).replace('\\', "/")
}

#[test]
fn verilator_a_member_builds_its_own_tests_with_its_own_profile_tables() {
    let fixture = Fixture::new("verilator-member-profile");
    let model = |value: u32| format!("extern \"C\" int f() {{ return {value}; }}\n");
    // A test that fails unless `f` is the model it expects: `release`'s
    // where the run says it is one, and `dev`'s otherwise.
    let test = |name: &str, dev: u32, release: u32| {
        format!(
            "(* astli_test *)\nmodule {name};\n\
             \x20 import \"DPI-C\" function int f();\n\
             \x20 initial begin\n\
             \x20   automatic int want = $test$plusargs(\"release\") ? {release} : {dev};\n\
             \x20   if (f() != want) $fatal(1, \"f is %0d, not %0d\", f(), want);\n\
             \x20   $finish;\n\
             \x20 end\n\
             endmodule\n"
        )
    };
    fixture.file(
        "astli.toml",
        "[workspace]\n\n\
         [profile.dev.verilator]\nargs = [\"model/model.cc\"]\n\n\
         [profile.release.verilator]\nargs = [\"model/model.cc\"]\nrun-args = [\"+release\"]\n",
    );
    fixture.file("model/model.cc", &model(1));
    // Its own `dev` table, whose path is its own model; `release` is the
    // root's.
    fixture.file(
        "ip/a/astli.toml",
        "[package]\nname = \"a\"\ndev = [\"tb/**\"]\n\n\
         [profile.dev.verilator]\nargs = [\"model/model.cc\"]\n",
    );
    fixture.file("ip/a/model/model.cc", &model(2));
    fixture.file("ip/a/rtl/leaf.sv", "module leaf;\nendmodule\n");
    fixture.file("ip/a/tb/tb_a.sv", &test("tb_a", 2, 1));
    // No table of its own: the root's.
    fixture.file("ip/b/astli.toml", "[package]\nname = \"b\"\n");
    fixture.file("ip/b/tb_b.sv", &test("tb_b", 1, 1));
    // `a` only as a dependency, whose profile is not this build's.
    fixture.file(
        "ip/c/astli.toml",
        "[package]\nname = \"c\"\n\n[dependencies]\na = { path = \"../a\" }\n",
    );
    fixture.file("ip/c/tb_c.sv", &test("tb_c", 1, 1));
    let in_member = |member: &str, args: &[&str]| {
        driver(&fixture)
            .dir(fixture.path().join("ip").join(member))
            .args(args)
    };

    let all = driver(&fixture).args(["test", "--workspace"]);
    let a = in_member("a", &["test"]);
    let a_release = in_member("a", &["test", "--release"]);
    let b = in_member("b", &["test"]);
    let c = in_member("c", &["test"]);

    let said = said_in(&fixture, &all);
    assert!(all.status.success(), "{said}");
    assert!(said.contains("Passed `a tb_a`"), "{said}");
    assert!(said.contains("Passed `b tb_b`"), "{said}");
    assert!(said.contains("Passed `c tb_c`"), "{said}");
    // The workspace's runs built what each member's own would.
    for (output, test) in [(&a, "tb_a"), (&b, "tb_b"), (&c, "tb_c")] {
        let said = said_in(&fixture, output);
        assert!(output.status.success(), "{said}");
        assert!(said.contains(&format!("Passed `{test}`")), "{said}");
        assert!(!said.contains("Building"), "{said}");
    }
    let said = said_in(&fixture, &a_release);
    assert!(a_release.status.success(), "{said}");
    assert!(said.contains("Building `tb_a`"), "{said}");
}

#[test]
fn p_acts_on_the_workspace_package_it_names_from_anywhere_in_it() {
    let fixture = Fixture::new("workspace-p");
    let ws = workspace(&fixture);
    fixture.file(
        "ws/ip/other/astli.toml",
        "[package]\nname = 'other'\n\n[fmt]\nexclude = ['bad.sv']\n",
    );
    fixture.file("ws/ip/other/bad.sv", "module   bad;\nendmodule\n");
    fixture.file("ws/ip/dma/bad.sv", "module   bad;\nendmodule\n");
    let in_other = |args: &[&str]| driver(&fixture).dir(ws.join("ip/other")).cache().args(args);

    let dma = listed_in(&fixture, &ws.join("ip/other"), &["-p", "dma"]);
    let tree = in_other(&["tree", "-p", "soc"]);
    let other = driver(&fixture)
        .dir(&ws)
        .cache()
        .args(["fmt", "--check", "-p", "other"]);
    let unformatted = in_other(&["fmt", "--check", "--package", "dma"]);
    let unknown = in_other(&["tree", "-p", "nothing"]);
    let outside = driver(&fixture)
        .dir(fixture.path().join("cells"))
        .args(["tree", "-p", "cells"]);
    let alone = driver(&fixture)
        .dir(fixture.path().join("cells"))
        .args(["tree", "--workspace"]);

    assert_eq!(dma, ["bad.sv", "cells.sv", "dma.sv"]);
    assert!(tree.status.success(), "{}", stderr(&tree));
    assert_eq!(
        slashed(&tree),
        "soc\n└── dma (ip/dma)\n    └── cells 1.0.0\n"
    );
    assert!(other.status.success(), "{}", stderr(&other));
    assert!(!unformatted.status.success());
    assert!(
        slashed(&unformatted).ends_with("ip/dma/bad.sv\n"),
        "{}",
        stdout(&unformatted)
    );
    assert!(!unknown.status.success());
    let said = said_in(&fixture, &unknown);
    assert!(said.contains("<dir>/ws` is called `nothing`"), "{said}");
    assert!(
        said.contains("its packages are `soc`, `dma`, `other`"),
        "{said}"
    );
    assert!(!outside.status.success());
    assert!(
        stderr(&outside).contains("`--package` chooses among the packages of a workspace"),
        "{}",
        stderr(&outside)
    );
    // A package in no workspace is the only one `--workspace` runs on.
    assert!(alone.status.success(), "{}", stderr(&alone));
    assert_eq!(stdout(&alone), "cells\n");
}

#[test]
fn workspace_runs_once_per_package_and_fails_if_any_fails() {
    let fixture = Fixture::new("workspace-all");
    let ws = workspace(&fixture);
    fixture.file("ws/ip/other/bad.sv", "module   bad;\nendmodule\n");
    let at_root = |args: &[&str]| driver(&fixture).dir(&ws).cache().args(args);

    let tree = at_root(&["tree", "--workspace"]);
    let fmt =
        driver(&fixture)
            .dir(ws.join("ip/dma"))
            .cache()
            .args(["fmt", "--check", "--workspace"]);
    let lint = at_root(&["lint", "--workspace"]);
    let both = at_root(&["check", "--workspace", "-p", "dma"]);
    let named = at_root(&["fmt", "--workspace", "soc.sv"]);
    let files = at_root(&["files", "--workspace"]);

    assert!(tree.status.success(), "{}", stderr(&tree));
    assert_eq!(
        slashed(&tree),
        "soc\n└── dma (ip/dma)\n    └── cells 1.0.0\n\ndma\n└── cells 1.0.0\n\nother\n"
    );
    assert!(!fmt.status.success());
    assert!(
        slashed(&fmt).ends_with("ip/other/bad.sv\n"),
        "{}",
        stdout(&fmt)
    );
    let said = stderr(&fmt);
    assert!(
        said.contains("`other`: 1 of 2 files is not formatted"),
        "{said}"
    );
    assert!(said.contains("1 of 3 packages failed"), "{said}");
    assert!(lint.status.success(), "{}", stderr(&lint));
    assert!(!both.status.success());
    assert!(!named.status.success());
    assert!(
        stderr(&named).contains("`--workspace` acts on the packages' own files"),
        "{}",
        stderr(&named)
    );
    assert!(!files.status.success());
}

#[test]
fn a_member_is_told_only_of_what_its_design_holds() {
    let fixture = Fixture::new("workspace-told");
    let ws = workspace(&fixture);
    let cells = fixture.path().join("cells");
    git(
        &cells,
        &["commit", "--quiet", "--allow-empty", "--message", "two"],
    );
    let two = git(&cells, &["rev-parse", "HEAD"]);
    let url = cells.display().to_string();
    let axi = axi_requiring_cells(&fixture, &url);
    fixture.file(
        "ws/astli.toml",
        &format!(
            "[package]\nname = 'soc'\n\n[workspace]\n\n[dependencies]\n\
             dma = {{ path = 'ip/dma' }}\ncells = {{ git = '{url}', rev = '{two}' }}\n\n\
             [resolve]\npinned = ['cells']\n\n[described.cells]\nsources = ['cells.sv']\n"
        ),
    );
    fixture.file(
        "ws/ip/dma/astli.toml",
        &format!(
            "[package]\nname = 'dma'\n\n[dependencies]\naxi = {{ git = '{}', version = '1' }}\n",
            axi.display()
        ),
    );

    let dma = driver(&fixture)
        .dir(ws.join("ip/dma"))
        .cache()
        .args(["tree"]);
    let other = driver(&fixture)
        .dir(ws.join("ip/other"))
        .cache()
        .args(["tree"]);

    assert!(dma.status.success(), "{}", stderr(&dma));
    let said = stderr(&dma);
    assert!(
        said.contains("`axi` depends on `cells`") && said.contains("the workspace root pins it"),
        "{said}"
    );
    assert!(
        said.contains("uses `[described.cells]` from the workspace root's astli.toml instead"),
        "{said}"
    );
    // Its design holds neither `axi` nor `cells`.
    assert!(other.status.success(), "{}", stderr(&other));
    assert_eq!(stderr(&other), "", "{}", stderr(&other));
}

#[test]
fn check_workspace_tells_a_finding_in_a_sibling_once() {
    let fixture = Fixture::new("workspace-check");
    let ws = workspace(&fixture);
    fixture.file(
        "ws/ip/dma/dma.sv",
        "module dma;\n  cells u_cells (.missing(1'b0));\nendmodule\n",
    );

    let output = driver(&fixture)
        .dir(&ws)
        .cache()
        .args(["check", "--workspace"]);

    assert!(!output.status.success());
    let said = stderr(&output);
    // Told by the run that finds it first, the root's.
    assert_eq!(said.matches("[unknown-port]").count(), 1, "{said}");
    assert!(said.contains("`soc`: 1 of 2 files has errors"), "{said}");
    // But fails the member's run too, whose own file it is in.
    assert!(said.contains("2 of 3 packages failed"), "{said}");
}

#[test]
fn check_workspace_checks_every_table_of_a_member_and_goes_on_past_it() {
    let fixture = Fixture::new("workspace-tops");
    let ws = workspace(&fixture);
    // Several tables and no default, the second of a module no file holds.
    fixture.file(
        "ws/ip/other/astli.toml",
        "[package]\nname = 'other'\n\n[top.one]\ntop = 'other'\ndefines = { W = 1 }\n\n\
         [top.two]\ntop = 'gone'\ndefines = { W = 2 }\n",
    );
    fixture.file(
        "ws/soc.sv",
        "module soc;\n  dma u_dma (.missing(1'b0));\nendmodule\n",
    );

    let output = driver(&fixture)
        .dir(&ws)
        .cache()
        .args(["check", "--workspace"]);
    let json = driver(&fixture)
        .dir(&ws)
        .cache()
        .args(["check", "--workspace", "--diag=json"]);
    let gitlab = driver(&fixture)
        .dir(&ws)
        .cache()
        .args(["check", "--workspace", "--diag=gitlab"]);

    assert!(!output.status.success());
    let said = stderr(&output);
    assert!(
        said.contains("`other`: no module, interface, program or package is called `gone`"),
        "{said}"
    );
    assert!(said.contains("missing"), "{said}");
    assert!(said.contains("2 of 3 packages failed"), "{said}");
    // Every package's records in one stream, a package's failure among
    // them, and no tally of the packages.
    assert!(!json.status.success());
    let said = stderr(&json);
    assert!(
        said.lines()
            .all(|line| line.starts_with(r#"{"severity":""#) && line.ends_with('}')),
        "{said}"
    );
    assert!(
        said.contains(r#""message":"`other`: no module, interface, program or package is called"#),
        "{said}"
    );
    assert!(said.contains(r#""code":"unknown-port""#), "{said}");
    assert!(!said.contains("packages failed"), "{said}");
    // One report for the workspace, written once every package has run.
    let said = stderr(&gitlab);
    assert!(
        said.starts_with('[') && said.trim_end().ends_with(']') && !said.contains("]["),
        "{said}"
    );
    assert_eq!(
        said.matches(r#""check_name":"unknown-port""#).count(),
        1,
        "{said}"
    );
}

#[test]
fn a_virtual_root_holds_no_files_and_stands_for_its_members() {
    let fixture = Fixture::new("workspace-virtual");
    let ws = workspace(&fixture);
    // The dependency is not read, or it would not resolve; the indent is
    // the members' and the files named here's, and fails `dma.sv`.
    fixture.file(
        "ws/astli.toml",
        "[workspace]\n\n[dependencies]\ngone = { path = 'gone' }\n\n[fmt]\nindent = 4\n\n\
         [tool.ci]\nnightly = true\n",
    );
    fixture.file("ws/soc.sv", "module   soc;\nendmodule\n");
    fixture.file("ws/ip/other/bad.sv", "module   bad;\nendmodule\n");
    let at_root = |args: &[&str]| driver(&fixture).dir(&ws).cache().args(args);

    std::fs::create_dir_all(ws.join("docs")).expect("a directory");
    let tree = driver(&fixture).dir(ws.join("docs")).cache().args(["tree"]);
    let fmt = at_root(&["fmt", "--check"]);
    let files = at_root(&["files"]);
    let dma = listed_in(&fixture, &ws, &["-p", "dma"]);
    let named = at_root(&["fmt", "--check", "ip/dma/dma.sv"]);
    fixture.file(
        "ws/ip/dma/tb_dma.sv",
        "(* astli_test *)\nmodule tb_dma;\nendmodule\n",
    );
    let tests = at_root(&["test", "--list"]);

    assert!(tree.status.success(), "{}", stderr(&tree));
    assert_eq!(stdout(&tree), "dma\n└── cells 1.0.0\n\nother\n");
    assert!(
        stderr(&tree).contains(
            "a virtual workspace root is no design, so astli does not read its \
             `[dependencies]`\n"
        ),
        "{}",
        stderr(&tree)
    );
    assert!(!stderr(&tree).contains("[tool]"), "{}", stderr(&tree));
    assert!(!fmt.status.success());
    assert!(
        slashed(&fmt).contains("ip/dma/dma.sv\n"),
        "{}",
        stdout(&fmt)
    );
    assert!(
        slashed(&fmt).ends_with("ip/other/bad.sv\n"),
        "{}",
        stdout(&fmt)
    );
    assert!(!slashed(&fmt).contains("soc.sv"), "{}", stdout(&fmt));
    assert!(
        stderr(&fmt).contains("2 of 2 packages failed"),
        "{}",
        stderr(&fmt)
    );
    assert!(!files.status.success());
    let said = stderr(&files);
    assert!(
        said.contains("the workspace root here is virtual"),
        "{said}"
    );
    assert!(said.contains("`-p NAME`"), "{said}");
    assert_eq!(dma, ["cells.sv", "dma.sv"]);
    assert!(!named.status.success());
    assert!(
        slashed(&named).contains("ip/dma/dma.sv"),
        "{}",
        stdout(&named)
    );
    // Every member's tests, as under `--workspace`.
    assert!(tests.status.success(), "{}", stderr(&tests));
    assert_eq!(stdout(&tests), "dma tb_dma\n");
}

/// A module `name` assigning blocking in `always_ff`, its body indented by
/// `indent`.
fn blocking_flop(name: &str, indent: &str) -> String {
    format!(
        "module {name} (\n{indent}input  logic clk_i,\n{indent}input  logic d_i,\n\
         {indent}output logic q_o\n);\n{indent}always_ff @(posedge clk_i) q_o = d_i;\nendmodule\n"
    )
}

#[test]
fn a_member_formats_and_lints_over_the_workspace_roots_style() {
    let fixture = Fixture::new("workspace-style");
    let ws = workspace(&fixture);
    fixture.file(
        "ws/astli.toml",
        "[package]\nname = 'soc'\n\n[workspace]\n\n[dependencies]\ndma = { path = 'ip/dma' }\n\n\
         [fmt]\nwidth = 30\nindent = 4\nexclude = ['ip/dma/vendor']\n\n\
         [lint]\ndeny = ['forbid-reg']\nwarn = ['always-ff-non-blocking']\n\n\
         [lint.paths]\n'ip/*/legacy/**' = { allow = ['always-ff-non-blocking'] }\n",
    );
    fixture.file("ws/soc.sv", "module soc;\n    dma u_dma ();\nendmodule\n");
    let manifest = std::fs::read_to_string(ws.join("ip/dma/astli.toml")).expect("the fixture's");
    fixture.file(
        "ws/ip/dma/astli.toml",
        &format!(
            "{manifest}\n[fmt]\nindent = 3\n\n[lint]\ndeny = ['always-ff-non-blocking']\n\n\
             [lint.paths]\n'legacy/kept/**' = {{ deny = ['always-ff-non-blocking'] }}\n"
        ),
    );
    // Indented by the member's 3, and wrapped at the root's width.
    fixture.file(
        "ws/ip/dma/dma.sv",
        "module dma;\n   cells u_cells ();\nendmodule\n",
    );
    fixture.file(
        "ws/ip/dma/w.sv",
        "module w;\n   assign out = first &\n                second &\n                third;\n\
         endmodule\n",
    );
    fixture.file("ws/ip/dma/old.sv", "module old;\n   reg r;\nendmodule\n");
    fixture.file("ws/ip/dma/flop.sv", &blocking_flop("flop", "   "));
    fixture.file(
        "ws/ip/dma/legacy/old_flop.sv",
        &blocking_flop("old_flop", "   "),
    );
    let kept = blocking_flop("kept_flop", "   ");
    fixture.file("ws/ip/dma/legacy/kept/kept_flop.sv", &kept);
    fixture.file("ws/ip/dma/vendor/v.sv", "module   v;\nendmodule\n");
    let in_dma = |args: &[&str]| driver(&fixture).dir(ws.join("ip/dma")).cache().args(args);
    let at_root = |args: &[&str]| driver(&fixture).dir(&ws).cache().args(args);

    let fmt = [
        in_dma(&["fmt", "--check"]),
        at_root(&["fmt", "--check", "-p", "dma"]),
        at_root(&["fmt", "--check", "--workspace"]),
    ];
    let fmt_alone = in_dma(&["fmt", "--check", "--config", "astli.toml"]);
    let lint = [
        in_dma(&["lint"]),
        at_root(&["lint", "-p", "dma"]),
        at_root(&["lint", "--workspace"]),
    ];
    let lint_alone = in_dma(&["lint", "--config", "astli.toml"]);

    // The root's width and exclude, the member's indent.
    for fmt in &fmt {
        assert!(fmt.status.success(), "{}", stderr(fmt));
    }
    // Its own alone: the default width, and nothing excluded.
    assert!(!fmt_alone.status.success());
    let unformatted: Vec<String> = (slashed(&fmt_alone).lines())
        .map(|line| line.rsplit("ip/dma/").next().unwrap_or(line).to_string())
        .collect();
    assert_eq!(unformatted, ["vendor/v.sv", "w.sv"]);
    for lint in &lint {
        let said = stderr(lint).replace('\\', "/");
        assert!(!lint.status.success());
        // The root's deny, and the member's over the root's warn.
        assert!(said.contains("[forbid-reg] Error"), "{said}");
        assert!(said.contains("ip/dma/flop.sv:"), "{said}");
        // The root's waiver over the member's deny, and the member's
        // pattern over the root's waiver.
        assert!(!said.contains("old_flop.sv"), "{said}");
        assert!(said.contains("legacy/kept/kept_flop.sv:"), "{said}");
        assert!(said.contains("3 of 7 files have errors"), "{said}");
    }
    let said = stderr(&lint_alone).replace('\\', "/");
    assert!(said.contains("[forbid-reg] Warning"), "{said}");
    assert!(said.contains("legacy/old_flop.sv:"), "{said}");

    // A pattern's `{package}` is the name of the package linted, the
    // member's in its run, where the root's tables are its too, and one
    // without a `*` names that name alone: each block's top.
    let root = std::fs::read_to_string(ws.join("astli.toml")).expect("the root's");
    fixture.file(
        "ws/astli.toml",
        &format!(
            "{root}\n[lint.rules.instance-name-style]\npatterns = ['{{package}}_*']\n\n\
             [lint.rules.module-name-style]\npatterns = ['{{package}}', '{{package}}_*']\n"
        ),
    );
    let prefixed = at_root(&["lint", "--workspace"]);
    let said = stderr(&prefixed);
    assert!(
        said.contains("instance `u_dma` is not lower_snake_case starting with `soc_`"),
        "{said}"
    );
    assert!(
        said.contains("instance `u_cells` is not lower_snake_case starting with `dma_`"),
        "{said}"
    );
    assert!(!said.contains("module `soc`"), "{said}");
    assert!(!said.contains("module `dma`"), "{said}");
    assert!(
        said.contains("module `w` is not `dma`, nor lower_snake_case starting with `dma_`"),
        "{said}"
    );

    // A mistake in the root's tables is the root's, in every member's run.
    fixture.file(
        "ws/astli.toml",
        &format!("{root}\n[lint.rules.forbid-reg]\nignore = []\n"),
    );
    let broken = in_dma(&["lint"]);
    assert!(!broken.status.success());
    let said = said_in(&fixture, &broken);
    assert!(said.contains("<dir>/ws/astli.toml: "), "{said}");
}

#[test]
fn bender_export_workspace_writes_each_package_bender_does_not_manage() {
    let fixture = Fixture::new("workspace-bender");
    let ws = workspace(&fixture);
    // Still bender's: its dependencies come from its `Bender.yml`.
    fixture.file("ws/ip/other/astli.toml", "[package]\nname = 'other'\n");
    fixture.file("ws/ip/other/Bender.yml", "package:\n  name: other\n");
    let at_root = |args: &[&str]| driver(&fixture).dir(&ws).cache().args(args);

    let exported = at_root(&["bender", "export", "--workspace"]);
    let checked = at_root(&["bender", "export", "--workspace", "--check"]);
    fixture.file("ws/ip/dma/Bender.yml", "package:\n  name: dma\n");
    let stale = at_root(&["bender", "export", "--workspace", "--check"]);

    assert!(exported.status.success(), "{}", stderr(&exported));
    assert!(ws.join("Bender.yml").is_file());
    assert!(ws.join("ip/dma/Bender.yml").is_file());
    assert_eq!(
        std::fs::read_to_string(ws.join("ip/other/Bender.yml")).expect("its own"),
        "package:\n  name: other\n"
    );
    assert!(checked.status.success(), "{}", stderr(&checked));
    assert!(!stale.status.success());
    let said = stderr(&stale);
    assert!(
        said.contains("`dma`: Bender.yml is not what astli.toml exports"),
        "{said}"
    );
    assert!(said.contains("1 of 3 packages failed"), "{said}");
}

#[test]
fn p_chooses_the_manifest_add_remove_and_bender_export_write() {
    let fixture = Fixture::new("workspace-p-manifest");
    let ws = workspace(&fixture);
    let at_root = |args: &[&str]| driver(&fixture).dir(&ws).cache().args(args);

    let added = at_root(&["add", "-p", "other", "--path", "ip/dma"]);
    let removed = at_root(&["remove", "-p", "dma", "cells"]);
    let exported = at_root(&["bender", "export", "-p", "other"]);

    assert!(added.status.success(), "{}", stderr(&added));
    let other = std::fs::read_to_string(ws.join("ip/other/astli.toml")).expect("a manifest");
    assert!(other.contains("dma = { path = \"../dma\" }"), "{other}");
    assert!(removed.status.success(), "{}", stderr(&removed));
    let dma = std::fs::read_to_string(ws.join("ip/dma/astli.toml")).expect("a manifest");
    assert!(!dma.contains("cells"), "{dma}");
    assert!(exported.status.success(), "{}", stderr(&exported));
    assert!(ws.join("ip/other/Bender.yml").is_file());
    assert!(!ws.join("Bender.yml").exists());
}

/// A repository whose virtual root lists its members: `ip/*` but
/// `ip/vendor` and `ip/common`, the blocks in `ip/common`, `chip/top` by
/// path, and a core anywhere below `lib`. Among
/// them `ip/ignored`, which a `.gitignore` names, and `ip/sub`, which holds
/// a `.git`; `ip/dma/configs/small` is listed by nothing.
fn listed_workspace(fixture: &Fixture) {
    std::fs::create_dir_all(fixture.path().join(".git")).expect("a repository");
    fixture.file(
        "astli.toml",
        "[workspace]\nmembers = ['ip/*', 'ip/common/*', 'chip/top', 'lib/**/core']\n\
         exclude = ['ip/vendor', 'ip/common']\n",
    );
    fixture.file(".gitignore", "ip/ignored/\n");
    fixture.file("ip/sub/.git", "gitdir: ../../.git/modules/sub\n");
    fixture.file("ip/vendor/vendor.sv", "");
    for (dir, name) in [
        ("ip/dma", "dma"),
        ("ip/common/cells", "cells"),
        ("ip/ignored", "ignored"),
        ("ip/sub", "sub"),
        ("chip/top", "top"),
        ("lib/a/b/core", "core"),
        ("ip/dma/configs/small", "small"),
    ] {
        fixture.file(
            &format!("{dir}/astli.toml"),
            &format!("[package]\nname = '{name}'\n"),
        );
        fixture.file(
            &format!("{dir}/{name}.sv"),
            &format!("module {name};\nendmodule\n"),
        );
    }
}

#[test]
fn members_names_the_members_and_p_and_workspace_choose_among_them() {
    let fixture = Fixture::new("workspace-members");
    listed_workspace(&fixture);
    let in_dir =
        |dir: &str, args: &[&str]| driver(&fixture).dir(fixture.path().join(dir)).args(args);

    let every = in_dir(".", &["tree", "--workspace"]);
    let chosen = in_dir("ip/dma", &["tree", "-p", "core"]);
    let ignored = in_dir("ip/ignored", &["tree", "-p", "sub"]);
    let unlisted = in_dir("ip/dma/configs/small", &["tree", "-p", "dma"]);
    let alone = in_dir("ip/dma/configs/small", &["tree", "--workspace"]);

    assert!(every.status.success(), "{}", stderr(&every));
    assert_eq!(
        stdout(&every),
        "top\n\ncells\n\ndma\n\nignored\n\nsub\n\ncore\n"
    );
    assert!(chosen.status.success(), "{}", stderr(&chosen));
    assert_eq!(stdout(&chosen), "core\n");
    assert!(ignored.status.success(), "{}", stderr(&ignored));
    assert_eq!(stdout(&ignored), "sub\n");
    // A package below the root the list does not name is a package of
    // its own.
    assert!(!unlisted.status.success());
    assert!(
        stderr(&unlisted).contains("`--package` chooses among the packages of a workspace"),
        "{}",
        stderr(&unlisted)
    );
    assert!(alone.status.success(), "{}", stderr(&alone));
    assert_eq!(stdout(&alone), "small\n");
}

#[test]
fn a_member_named_without_a_manifest_or_a_path_to_nothing_is_refused() {
    let fixture = Fixture::new("workspace-members-refused");
    listed_workspace(&fixture);
    let tree = || {
        driver(&fixture)
            .dir(fixture.path().join("ip/dma"))
            .args(["tree"])
    };

    fixture.file("ip/docs/README.md", "");
    let unwritten = tree();
    fixture.file(
        "astli.toml",
        "[workspace]\nmembers = ['ip/dma', 'ip/gone']\n",
    );
    let nowhere = tree();

    assert!(!unwritten.status.success());
    let said = said_in(&fixture, &unwritten);
    assert!(
        said.contains(
            "<dir>/astli.toml: `workspace.members`: `ip/*`: names `ip/docs`, which holds no \
             astli.toml: write one, or name the directory in `workspace.exclude`"
        ),
        "{said}"
    );
    assert!(!nowhere.status.success());
    let said = said_in(&fixture, &nowhere);
    assert!(
        said.contains("`workspace.members`: `ip/gone`: names no directory"),
        "{said}"
    );
}
