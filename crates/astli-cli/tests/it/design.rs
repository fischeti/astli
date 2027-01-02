//! A package read as a design: what is named when nothing is, its tops and
//! their tables, and its features.

use std::path::Path;
use std::process::Output;

use crate::support::*;

#[test]
fn check_reports_an_elaboration_error_only_where_a_top_builds_it() {
    let fixture = Fixture::new("check-elaboration-error");
    let file = fixture.file(
        "m.sv",
        "module m #(parameter int W = 3) ();\n\
         \x20 if (W != 4) begin : gen_err\n\
         \x20   $error(\"W must be 4, is %0d\", W);\n\
         \x20 end\n\
         endmodule\n",
    );
    let check = |top: &[&str]| {
        let mut args: Vec<&std::ffi::OsStr> =
            vec!["check".as_ref(), "--diag".as_ref(), "short".as_ref()];
        args.extend(top.iter().map(std::ffi::OsStr::new));
        args.push(file.as_os_str());
        driver(&fixture).args(args)
    };

    let output = check(&["--top", "m"]);
    assert!(!output.status.success());
    let said = stderr(&output);
    assert!(
        said.contains("m.sv:3:5: error[elaboration-error]: W must be 4, is 3"),
        "{said}"
    );

    // Without a top, nothing says the defaults are what is built.
    let output = check(&[]);
    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn check_reports_what_astli_does_not_support_and_lint_does_not() {
    let fixture = Fixture::new("check-unsupported");
    let file = fixture.file(
        "m.sv",
        "module m (input logic clk_i);\n\
         \x20 logic q;\n\
         \x20 always_ff @(posedge clk_i) begin\n\
         \x20   randsequence (main) main : { q <= 1'b1; }; endsequence\n\
         \x20 end\n\
         endmodule\n",
    );
    let run = |args: &[&str]| {
        let mut all: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
        all.push(file.as_os_str());
        driver(&fixture).args(all)
    };
    let at = "m.sv:4:5:";
    let message = "[unsupported-construct]: astli does not read a randsequence statement";

    // Where a top builds it, an error, with how to make it a warning.
    let output = run(&["check", "--top", "m"]);
    assert!(!output.status.success());
    let said = stderr(&output);
    assert!(said.contains("`--warn-unsupported`"), "{said}");
    let output = run(&["check", "--diag", "short", "--top", "m"]);
    let said = stderr(&output);
    assert!(said.contains(&format!("{at} error{message}")), "{said}");

    // Which the flag makes a warning.
    let flagged = [
        "check",
        "--diag",
        "short",
        "--warn-unsupported",
        "--top",
        "m",
    ];
    let output = run(&flagged);
    assert!(output.status.success(), "{}", stderr(&output));
    let said = stderr(&output);
    assert!(said.contains(&format!("{at} warning{message}")), "{said}");

    // As it is without a top, which says nothing is built.
    let output = run(&["check", "--diag", "short"]);
    assert!(output.status.success(), "{}", stderr(&output));
    let said = stderr(&output);
    assert!(said.contains(&format!("{at} warning{message}")), "{said}");

    // `lint` judges style, not what astli reads.
    let output = run(&["lint", "--diag", "short"]);
    assert!(
        !stderr(&output).contains("unsupported"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn files_with_nothing_named_reads_the_package() {
    let fixture = Fixture::new("discover-files");
    package(&fixture);

    let output = driver(&fixture).args(["files", "--top", "tb_core"]);

    assert!(output.status.success(), "{}", stderr(&output));
    // Each path is as the current directory names it, which differs from the
    // fixture's own name by links on macOS and by short names on Windows.
    let listed = stdout(&output);
    let lines: Vec<&str> = listed.lines().collect();
    let is = |line: &str, prefix: &str, path: &str| {
        (line.strip_prefix(prefix)).is_some_and(|rest| Path::new(rest).ends_with(path))
    };
    // The header is not a unit, and a tool finds it through its directory.
    assert!(
        lines.len() == 3
            && is(lines[0], "+incdir+", "rtl/gen")
            && is(lines[1], "", "rtl/core.sv")
            && is(lines[2], "", "tb/tb_core.sv"),
        "{listed}"
    );
}

#[test]
fn files_names_the_directory_of_a_header_beside_its_file() {
    let fixture = Fixture::new("files-include-beside");
    include_beside(&fixture);

    let output = driver(&fixture).args(["files", "--top", "tb", "--emit", "incdirs"]);

    assert!(output.status.success(), "{}", stderr(&output));
    // Found by suffix within the package, since no include directory holds
    // it, and named, since a compiler searches only those.
    let listed = stdout(&output);
    let dir = listed
        .strip_prefix("+incdir+")
        .and_then(|rest| rest.strip_suffix('\n'));
    assert!(
        dir.is_some_and(|dir| Path::new(dir).ends_with("tb")),
        "{listed}"
    );
}

#[test]
fn files_with_nothing_named_orders_the_package() {
    let fixture = Fixture::new("discover-files-order");
    fixture.file("astli.toml", "");
    fixture.file(
        "rtl/a_core.sv",
        "module a_core;\n  import z_pkg::*;\nendmodule\n",
    );
    fixture.file("rtl/z_pkg.sv", "package z_pkg;\nendpackage\n");

    let output = driver(&fixture).args(["files", "--emit", "files"]);

    assert!(output.status.success(), "{}", stderr(&output));
    let listed = stdout(&output);
    let lines: Vec<&str> = listed.lines().collect();
    // A package found has no order of its own, so its files follow what they
    // depend on rather than their paths.
    assert!(
        lines.len() == 2
            && Path::new(lines[0]).ends_with("rtl/z_pkg.sv")
            && Path::new(lines[1]).ends_with("rtl/a_core.sv"),
        "{listed}"
    );
}

#[test]
fn check_with_nothing_named_checks_the_package() {
    let fixture = Fixture::new("discover-check");
    package(&fixture);
    fixture.file(
        "tb/tb_broken.sv",
        "module tb_broken;\n  gone u ();\nendmodule\n",
    );

    let output = driver(&fixture).args(["check", "--diag", "short"]);
    let full = driver(&fixture).args(["check"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("tb_broken.sv:2:3: error[unknown-definition]"),
        "{}",
        stderr(&output)
    );
    // A cell a library supplies has a stub to declare it by.
    assert!(
        stderr(&full).contains("declare its ports in a file with `extern module gone (...);`"),
        "{}",
        stderr(&full)
    );
}

#[test]
fn check_with_a_top_reports_only_the_files_it_reaches() {
    let fixture = Fixture::new("check-top-reached");
    package(&fixture);
    fixture.file(
        "tb/tb_broken.sv",
        "module tb_broken;\n  gone u ();\n  )\nendmodule\n",
    );

    let core = driver(&fixture).args(["check", "--top", "tb_core"]);
    let broken = driver(&fixture).args(["check", "--top", "tb_broken", "--diag", "short"]);
    let all = driver(&fixture).args(["check", "--diag", "short"]);

    // Neither what `tb_broken` instantiates nor what it fails to parse is
    // `tb_core`'s.
    assert!(core.status.success(), "{}", stderr(&core));
    assert!(!broken.status.success());
    let said = stderr(&broken);
    assert!(
        said.contains("tb_broken.sv:2:3: error[unknown-definition]")
            && said.contains("tb_broken.sv:3:3: error[not-parsed]"),
        "{said}"
    );
    // A file is counted once, whatever found its errors.
    assert!(
        stderr(&all).ends_with("error: 1 of 3 files has errors\n"),
        "{}",
        stderr(&all)
    );
}

#[test]
fn a_package_can_be_a_top() {
    let fixture = Fixture::new("top-package");
    fixture.file("astli.toml", "[package]\nname = \"top_package\"\n");
    fixture.file(
        "rtl/base_pkg.sv",
        "package base_pkg;\n  localparam int W = 4;\nendpackage\n",
    );
    fixture.file(
        "rtl/p_pkg.sv",
        "package p_pkg;\n\
         \x20 import base_pkg::*;\n\
         \x20 typedef enum logic [1:0] {A, B} e_t;\n\
         \x20 localparam e_t E = 2'd3;\n\
         endpackage\n",
    );
    fixture.file("rtl/m.sv", "module m;\n  gone u ();\nendmodule\n");

    let files = driver(&fixture).args(["files", "--top", "p_pkg"]);
    let check = driver(&fixture).args(["check", "--top", "p_pkg", "--diag", "short"]);

    // It needs what it imports, and nothing that imports it.
    assert!(files.status.success(), "{}", stderr(&files));
    let listed = stdout(&files);
    let lines: Vec<&str> = listed.lines().collect();
    assert!(
        lines.len() == 2
            && Path::new(lines[0]).ends_with("rtl/base_pkg.sv")
            && Path::new(lines[1]).ends_with("rtl/p_pkg.sv"),
        "{listed}"
    );
    assert!(!check.status.success());
    let said = stderr(&check);
    assert!(
        said.contains("p_pkg.sv:4:22: error[incompatible-type]") && !said.contains("m.sv"),
        "{said}"
    );
}

#[test]
fn check_with_a_top_refuses_what_files_refuses_in_a_dependency() {
    let fixture = Fixture::new("check-top-redeclared");
    fixture.file("root/top.sv", "module top;\n  ip u_ip ();\nendmodule\n");
    fixture.file("ip/ip.sv", "module ip;\n  ff u_ff ();\nendmodule\n");
    fixture.file("ip/ff.sv", "module ff;\nendmodule\n");
    fixture.file("ip/ff_latch.sv", "module ff;\nendmodule\n");
    let url = repository(&fixture, "ip");
    fixture.file(
        "root/astli.toml",
        &format!("[dependencies]\nip = {{ git = '{url}', version = '1' }}\n"),
    );
    let root = fixture.path().join("root");

    let files = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["files", "--top", "top"]);
    let check = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["check", "--top", "top"]);
    let without = driver(&fixture).dir(&root).cache().args(["check"]);

    for output in [&files, &check] {
        assert!(!output.status.success());
        assert!(
            stderr(output).contains("`ff` is declared 2 times and used"),
            "{}",
            stderr(output)
        );
    }
    // Without a top, a fetched dependency's problems are its authors' to
    // fix.
    assert!(without.status.success(), "{}", stderr(&without));
}

#[test]
fn check_with_a_top_refuses_an_include_a_dependency_cannot_resolve() {
    let fixture = Fixture::new("check-top-dependency-include");
    fixture.file("root/top.sv", "module top;\n  leaf u_leaf ();\nendmodule\n");
    fixture.file(
        "ip/src/leaf.sv",
        "`include \"defs.svh\"\nmodule leaf;\nendmodule\n",
    );
    // No include directory holds either, and both end in the name.
    fixture.file("ip/inc/defs.svh", "");
    fixture.file("ip/other/defs.svh", "");
    let url = repository(&fixture, "ip");
    fixture.file(
        "root/astli.toml",
        &format!("[dependencies]\nip = {{ git = '{url}', version = '1' }}\n"),
    );
    let root = fixture.path().join("root");

    let files = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["files", "--top", "top"]);
    let check = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["check", "--top", "top"]);
    let without = driver(&fixture).dir(&root).cache().args(["check"]);

    // The list would lack the header, so neither passes.
    for output in [&files, &check] {
        assert!(!output.status.success());
        let said = stderr(output);
        assert!(
            said.contains("`defs.svh` could be any of 2 files"),
            "{said}"
        );
        assert!(said.contains("[described.ip] include-dirs"), "{said}");
    }
    assert!(stdout(&files).is_empty(), "{}", stdout(&files));
    // Without a top, a fetched dependency's problems are its authors' to
    // fix.
    assert!(without.status.success(), "{}", stderr(&without));
}

#[test]
fn check_reports_a_dependency_on_disk_as_the_roots_own() {
    let fixture = Fixture::new("check-path-dependency");
    fixture.file(
        "root/astli.toml",
        "[dependencies]\nuart = { path = '../uart' }\n",
    );
    fixture.file(
        "root/top.sv",
        "module top;\n  uart #(.AddrWidth(48)) u_uart ();\nendmodule\n",
    );
    fixture.file(
        "uart/uart.sv",
        "module uart #(parameter int AddrWidth = 32) ();\n\
         \x20 if (AddrWidth > 32) begin : gen_err\n\
         \x20   $error(\"AddrWidth over 32\");\n\
         \x20 end\n\
         endmodule\n",
    );
    fixture.file(
        "uart/uart_unused.sv",
        "module uart_unused;\n  gone u ();\nendmodule\n",
    );
    let root = fixture.path().join("root");
    let check = |args: &[&str]| {
        let args: Vec<&str> = ["check", "--diag", "short"]
            .iter()
            .chain(args)
            .copied()
            .collect();
        driver(&fixture).dir(&root).cache().args(&args)
    };

    let top = check(&["--top", "top"]);
    let without = check(&[]);
    let lint = driver(&fixture).dir(&root).cache().args(["lint"]);

    // Only a dependent builds `uart` with the value it fails under, so its
    // run is the one to tell, and a file no top reaches is not told.
    assert!(!top.status.success());
    let said = stderr(&top);
    assert!(
        said.contains("uart.sv:3:5: error[elaboration-error]: AddrWidth over 32"),
        "{said}"
    );
    assert!(!said.contains("uart_unused.sv"), "{said}");
    assert!(!without.status.success());
    let said = stderr(&without);
    assert!(
        said.contains("uart_unused.sv:2:3: error[unknown-definition]"),
        "{said}"
    );
    assert!(lint.status.success(), "{}", stderr(&lint));
}

#[test]
fn files_notes_a_bind_from_a_dependency_without_a_manifest() {
    let fixture = Fixture::new("files-dependency-bind");
    fixture.file(
        "root/astli.toml",
        "[dependencies]\nip = { path = '../ip' }\n",
    );
    fixture.file("root/top.sv", "module top;\n  leaf u_leaf ();\nendmodule\n");
    fixture.file("ip/src/leaf.sv", "module leaf;\nendmodule\n");
    fixture.file(
        "ip/formal/props.sv",
        "module props;\nendmodule\nbind leaf props u_props ();\n",
    );
    let root = fixture.path().join("root");

    let files = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["files", "--top", "top"]);
    let check = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["check", "--top", "top"]);

    for output in [&files, &check] {
        assert!(output.status.success(), "{}", stderr(output));
        let said = stderr(output).replace('\\', "/");
        assert!(
            said.contains("formal/props.sv` binds into `leaf`, and `ip` has no astli.toml")
                && said.contains("[described.ip] exclude"),
            "{said}"
        );
    }
    // Still listed: the note says why, and the root decides.
    assert!(stdout(&files).contains("props.sv"), "{}", stdout(&files));

    // Described, the root has decided, and nothing more is said.
    fixture.file(
        "root/astli.toml",
        "[dependencies]\nip = { path = '../ip' }\n\n[described.ip]\nexclude = ['formal/**']\n",
    );
    let described = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["files", "--top", "top"]);
    assert!(described.status.success(), "{}", stderr(&described));
    assert!(
        !stderr(&described).contains("binds into"),
        "{}",
        stderr(&described)
    );
    assert!(
        !stdout(&described).contains("props.sv"),
        "{}",
        stdout(&described)
    );
}

#[test]
fn files_warns_where_the_list_finds_another_header_than_check() {
    let fixture = Fixture::new("files-include-differs");
    fixture.file(
        "root/astli.toml",
        "[package]\ninclude-dirs = ['include']\n\n[dependencies]\nip = { path = '../ip' }\n",
    );
    fixture.file(
        "root/top.sv",
        "`include \"defs.svh\"\nmodule top;\n  leaf u_leaf ();\n  macro u_macro ();\nendmodule\n",
    );
    fixture.file("root/include/defs.svh", "`define W 8\n");
    // Listed after what it instantiates, though walked before it.
    fixture.file(
        "ip/src/leaf.sv",
        "`include \"defs.svh\"\nmodule leaf;\n  sub u_sub ();\nendmodule\n",
    );
    fixture.file(
        "ip/src/sub.sv",
        "`include \"defs.svh\"\nmodule sub;\nendmodule\n",
    );
    // A stub the list leaves out, whose header a tool is never asked for.
    fixture.file(
        "ip/src/macro.sv",
        "`include \"defs.svh\"\nextern module macro;\n",
    );
    fixture.file("ip/include/defs.svh", "`define W 4\n");
    let root = fixture.path().join("root");

    let files = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["files", "--top", "top", "--diag", "short"]);
    let check = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["check", "--top", "top", "--diag", "short"]);
    let whole = driver(&fixture)
        .dir(&root)
        .cache()
        .args(["check", "--diag", "short"]);

    // Each package found its own, but the list searches the root's first
    // for both, and the check of the tops warns of the list `files` writes,
    // in its order.
    let differs = |output: &Output| -> Vec<String> {
        assert!(output.status.success(), "{}", stderr(output));
        (stderr(output).replace('\\', "/").lines())
            .filter(|line| line.contains("[include-differs]"))
            .map(str::to_string)
            .collect()
    };
    let listed = differs(&files);
    assert_eq!(listed.len(), 2, "{listed:?}");
    assert!(
        listed[0].contains("sub.sv:1:1: warning[include-differs]: a tool given the list reads")
            && listed[0].contains("root/include/defs.svh` for `defs.svh`")
            && listed[1].contains("leaf.sv:1:1: warning[include-differs]"),
        "{listed:?}"
    );
    assert_eq!(differs(&check), listed);
    assert_eq!(differs(&whole), listed);
}

/// A package whose bench builds only with `MY_FEATURE` defined, and the
/// manifest `toml`.
fn needs_a_define(fixture: &Fixture, toml: &str) {
    fixture.file("astli.toml", toml);
    fixture.file(
        "tb/tb_chip.sv",
        "module tb_chip;\n`ifndef MY_FEATURE\n  gone u ();\n`endif\nendmodule\n",
    );
}

#[test]
fn a_top_table_says_what_its_top_needs_defined() {
    let fixture = Fixture::new("top-table");
    needs_a_define(&fixture, "[top.tb_chip]\ndefines = { MY_FEATURE = true }\n");

    let check = driver(&fixture).args(["check", "--top", "tb_chip"]);
    let files = driver(&fixture).args(["files", "--top", "tb_chip"]);

    assert!(check.status.success(), "{}", stderr(&check));
    // A tool given the list builds what `check` checked.
    assert!(
        stdout(&files).starts_with("+define+MY_FEATURE\n"),
        "{}",
        stdout(&files)
    );
}

#[test]
fn a_top_table_can_name_the_module_it_builds() {
    let fixture = Fixture::new("top-table-alias");
    needs_a_define(
        &fixture,
        "[top.chip]\ntop = 'tb_chip'\ndefines = { MY_FEATURE = true }\n",
    );

    let output = driver(&fixture).args(["check", "--top", "chip"]);

    assert!(output.status.success(), "{}", stderr(&output));
}

#[test]
fn a_top_table_named_as_another_module_is_refused() {
    let fixture = Fixture::new("top-table-ambiguous");
    needs_a_define(
        &fixture,
        "[top.chip]\ntop = 'tb_chip'\ndefines = { MY_FEATURE = true }\n",
    );
    fixture.file("rtl/chip.sv", "module chip;\nendmodule\n");

    let output = driver(&fixture).args(["check", "--top", "chip"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("`chip` is a module, and the name of `top.chip`"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn without_a_top_the_only_table_is_the_default() {
    let fixture = Fixture::new("top-table-only");
    needs_a_define(&fixture, "[top.tb_chip]\ndefines = { MY_FEATURE = true }\n");

    let check = driver(&fixture).args(["check"]);
    let files = driver(&fixture).args(["files"]);

    assert!(check.status.success(), "{}", stderr(&check));
    assert!(
        stdout(&files).starts_with("+define+MY_FEATURE\n"),
        "{}",
        stdout(&files)
    );
}

#[test]
fn without_a_top_check_and_lint_cover_every_table_and_the_rest_need_one() {
    let fixture = Fixture::new("top-table-several");
    // Two sets of defines, which define `W` two ways, and a file both reach.
    let tables = "[top.tb_chip]\ndefines = { MY_FEATURE = true, W = 8 }\n\n\
                  [top.tb_other]\ndefines = { OTHER = true, W = 16 }\n";
    fixture.file("astli.toml", tables);
    fixture.file(
        "tb/tb_chip.sv",
        "module tb_chip;\n`ifdef MY_FEATURE\n  chip_only u_chip ();\n`endif\n  shared u_shared ();\nendmodule\n",
    );
    fixture.file(
        "tb/tb_other.sv",
        "module tb_other;\n`ifdef OTHER\n  other_only u_other ();\n`endif\n  shared u_shared ();\nendmodule\n",
    );
    fixture.file(
        "rtl/shared.sv",
        "`ifndef W\n`define W 4\n`endif\nmodule shared;\n  logic [`W-1:0] unread;\n  missing u_missing ();\nendmodule\n",
    );

    let check = driver(&fixture).args(["check", "--diag", "short"]);
    let lint = driver(&fixture).args(["lint", "--diag", "short"]);
    let files = driver(&fixture).args(["files"]);
    let build = driver(&fixture).args(["build"]);
    let candidates = driver(&fixture).args(["files", "--emit", "tops"]);
    fixture.file(
        "astli.toml",
        &format!("[package]\ndefault-top = 'tb_chip'\n\n{tables}"),
    );
    let defaulted = driver(&fixture).args(["files"]);
    let defaulted_check = driver(&fixture).args(["check", "--diag", "short"]);

    // Each table under its own defines, and what both find told once.
    assert!(!check.status.success());
    let said = stderr(&check);
    assert!(said.contains("`chip_only`"), "{said}");
    assert!(said.contains("`other_only`"), "{said}");
    assert_eq!(said.matches("`missing`").count(), 1, "{said}");
    assert!(said.contains("3 of 3 files have errors"), "{said}");
    let said = stderr(&lint);
    assert_eq!(
        said.matches("shared.sv:5:18: warning[unused-signal]")
            .count(),
        1,
        "{said}"
    );
    // What describes one design still asks which.
    for output in [&files, &build] {
        assert!(!output.status.success());
        assert!(
            stderr(output).contains("no top named, and the manifest has 2: `tb_chip`, `tb_other`"),
            "{}",
            stderr(output)
        );
    }
    // Listing the candidates builds from none of them.
    assert!(candidates.status.success(), "{}", stderr(&candidates));
    assert!(defaulted.status.success(), "{}", stderr(&defaulted));
    assert!(
        stdout(&defaulted).starts_with("+define+MY_FEATURE\n+define+W=8\n"),
        "{}",
        stdout(&defaulted)
    );
    // `default-top` is for one design, and `check` still covers both.
    assert!(
        stderr(&defaulted_check).contains("`other_only`"),
        "{}",
        stderr(&defaulted_check)
    );
}

#[test]
fn tops_defining_a_macro_two_ways_are_refused() {
    let fixture = Fixture::new("top-table-clash");
    needs_a_define(
        &fixture,
        "[top.tb_chip]\ndefines = { MY_FEATURE = true, W = 8 }\n\n[top.tb_other]\ndefines = { W = 16 }\n",
    );
    fixture.file("tb/tb_other.sv", "module tb_other;\nendmodule\n");

    let output = driver(&fixture).args(["check", "--top", "tb_chip", "--top", "tb_other"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output)
            .contains("`W` is defined as `8` by `top.tb_chip` and as `16` by `top.tb_other`"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_synthesized_top_builds_only_hardware() {
    let fixture = Fixture::new("top-synthesis");
    let table = |toml: &str| fixture.file("astli.toml", toml);
    let fifo = "module fifo (input logic clk_i, input logic d_i, output logic q_o);\n\
                `ifndef SYNTHESIS\n\
                \x20 initial $display(\"fifo\");\n\
                \x20 string name;\n\
                \x20 always_ff @(posedge clk_i) name = \"fifo\";\n\
                `endif\n\
                \x20 logic held[$];\n\
                \x20 always_ff @(posedge clk_i) held.push_back(d_i);\n\
                \x20 and u_and (q_o, d_i, clk_i);\n\
                endmodule\n";
    let file = fixture.file("rtl/fifo.sv", fifo);
    fixture.file(
        "tb/tb.sv",
        "module tb;\n  logic c, q;\n  always #5 c = ~c;\n\
         \x20 fifo u_fifo (.clk_i(c), .d_i(c), .q_o(q));\nendmodule\n",
    );
    let run = |args: &[&str]| driver(&fixture).args(args);
    let check = ["check", "--diag", "short"];
    let queue = "fifo.sv:8:30: error[not-synthesizable]: a queue is not synthesizable";
    let gate = "fifo.sv:9:3: error[unsupported-construct]: \
                astli does not lower a gate to hardware";

    // What a simulation runs is for a synthesized top alone to refuse.
    table("[top.fifo]\nsynthesis = true\n\n[top.tb]\n");
    let output = run(&check);
    let said = stderr(&output);
    assert!(!output.status.success());
    assert_eq!(said.matches("error[").count(), 2, "{said}");
    assert!(said.contains(queue) && said.contains(gate), "{said}");
    let tb = run(&["check", "--top", "tb"]);
    assert!(tb.status.success(), "{}", stderr(&tb));

    // A tool given the list builds what `check` checked.
    let files = stdout(&run(&["files", "--top", "fifo"]));
    assert!(files.starts_with("+define+SYNTHESIS\n"), "{files}");
    table("[top.fifo]\nsynthesis = true\ndefines = { SYNTHESIS = 1 }\n");
    let files = stdout(&run(&["files", "--top", "fifo"]));
    assert!(files.starts_with("+define+SYNTHESIS=1\n"), "{files}");
    assert_eq!(files.matches("SYNTHESIS").count(), 1, "{files}");

    // A flag says it of a run that reads no table.
    let file = file.to_str().expect("a UTF-8 path");
    let output = run(&[&check[..], &["--top", "fifo", "--synthesis", file]].concat());
    let said = stderr(&output);
    assert_eq!(said.matches("error[").count(), 2, "{said}");
    assert!(said.contains(queue) && said.contains(gate), "{said}");
    let output = run(&["check", "--synthesis", file]);
    assert!(!output.status.success());
    assert!(stderr(&output).contains("--top"), "{}", stderr(&output));
}

#[test]
fn a_dependency_keeps_its_tops_to_itself() {
    let fixture = Fixture::new("top-table-dependency");
    fixture.file(
        "root/astli.toml",
        "[dependencies]\nip = { path = '../ip' }\n",
    );
    fixture.file("root/top.sv", "module top;\n  ip u_ip ();\nendmodule\n");
    fixture.file(
        "ip/astli.toml",
        "[package]\nname = 'ip'\ndefault-top = 'tb_ip'\n\n[top.tb_ip]\ndefines = { IP_BENCH = true }\n",
    );
    fixture.file("ip/ip.sv", "module ip;\nendmodule\n");
    let root = fixture.path().join("root");

    let output = driver(&fixture).dir(&root).cache().args(["files"]);

    // The root has no table, so it builds every file, and defines nothing.
    assert!(output.status.success(), "{}", stderr(&output));
    assert!(!stdout(&output).contains("+define+"), "{}", stdout(&output));
}

#[test]
fn files_lists_each_package_together_after_its_dependencies() {
    let fixture = Fixture::new("files-package-groups");
    fixture.file(
        "root/astli.toml",
        "[dependencies]\nip = { path = '../ip' }\n",
    );
    fixture.file(
        "root/a_top.sv",
        "module a_top;\n  b_core u_core ();\n  ip u_ip ();\nendmodule\n",
    );
    fixture.file("root/b_core.sv", "module b_core;\nendmodule\n");
    fixture.file(
        "ip/astli.toml",
        "[dependencies]\ncells = { path = '../cells' }\n",
    );
    fixture.file("ip/ip.sv", "module ip;\n  cells u_cells ();\nendmodule\n");
    fixture.file("ip/ip_spare.sv", "module ip_spare;\nendmodule\n");
    fixture.file("cells/cells.sv", "module cells;\nendmodule\n");
    let root = fixture.path().join("root");
    let files = |args: &[&str]| -> Vec<String> {
        let output = driver(&fixture)
            .dir(&root)
            .cache()
            .args([&["files", "--emit", "files"], args].concat());
        assert!(output.status.success(), "{}", stderr(&output));
        let listed = stdout(&output);
        let name = |line: &str| Path::new(line).file_name().unwrap_or_default().to_owned();
        (listed.lines().map(name))
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    };

    // A file the root does not use still comes before the root's, and the
    // root's own `b_core` does not split the dependencies.
    assert_eq!(
        files(&[]),
        ["cells.sv", "ip.sv", "ip_spare.sv", "b_core.sv", "a_top.sv"]
    );
    assert_eq!(
        files(&["--top", "a_top"]),
        ["cells.sv", "ip.sv", "b_core.sv", "a_top.sv"]
    );
}

#[test]
fn features_select_the_packages_files() {
    let fixture = Fixture::new("discover-features");
    package(&fixture);
    fixture.file(
        "astli.toml",
        "[features]\ndefault = [\"vip\"]\nvip = { sources = [\"vip\"] }\n\
         fpga = { sources = [\"fpga\"] }\n",
    );
    fixture.file("vip/core_vip.sv", "module core_vip;\nendmodule\n");
    fixture.file("fpga/core_fpga.sv", "module core_fpga;\nendmodule\n");
    let files = |args: &[&str]| -> Vec<String> {
        let output = driver(&fixture).args([&["files", "--emit", "files"], args].concat());
        assert!(output.status.success(), "{}", stderr(&output));
        let listed = stdout(&output);
        let name = |line: &str| Path::new(line).file_name().unwrap_or_default().to_owned();
        (listed.lines().map(name))
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    };

    // The package's own runs enable its defaults, as a dependent's do.
    assert_eq!(files(&[]), ["core.sv", "tb_core.sv", "core_vip.sv"]);
    assert_eq!(files(&["--no-features"]), ["core.sv", "tb_core.sv"]);
    assert_eq!(files(&["--no-features", "--features", "fpga"]).len(), 3);
    assert_eq!(files(&["--all-features"]).len(), 4);

    let unknown = driver(&fixture).args(["files", "--features", "nope"]);
    let named = driver(&fixture).args(["files", "--no-features", "rtl/core.sv"]);
    assert!(
        stderr(&unknown).contains("enables `nope`"),
        "{}",
        stderr(&unknown)
    );
    assert!(
        stderr(&named).contains("not from files named"),
        "{}",
        stderr(&named)
    );
}

#[test]
fn a_top_table_chooses_between_features_declaring_one_name() {
    let fixture = Fixture::new("discover-alternatives");
    fixture.file(
        "astli.toml",
        "[features]\ndefault = [\"behav\"]\n\
         behav = { sources = [\"behav\"] }\nasic = { sources = [\"asic\"] }\n\
         [top.tb_chip]\n\
         [top.chip_asic]\ntop = \"chip\"\nfeatures = [\"asic\"]\n",
    );
    fixture.file(
        "rtl/chip.sv",
        "module chip;\n  sram u_sram ();\nendmodule\n",
    );
    fixture.file(
        "tb/tb_chip.sv",
        "module tb_chip;\n  chip u_chip ();\nendmodule\n",
    );
    fixture.file("behav/sram.sv", "module sram;\nendmodule\n");
    fixture.file(
        "asic/sram.sv",
        "module sram;\n  macro u_macro ();\nendmodule\n",
    );
    fixture.file("asic/macro.sv", "module macro;\nendmodule\n");
    let files = |top: &str| -> Vec<String> {
        let output = driver(&fixture).args(["files", "--emit", "files", "--top", top]);
        assert!(output.status.success(), "{}", stderr(&output));
        let listed = stdout(&output);
        // Each file by its directory and name, which tell the features apart.
        let short = |line: &str| {
            let parts: Vec<_> = Path::new(line).iter().collect();
            let [.., dir, name] = parts[..] else {
                panic!("{line} is a path");
            };
            format!("{}/{}", dir.to_string_lossy(), name.to_string_lossy())
        };
        listed.lines().map(short).collect()
    };

    let check = driver(&fixture).args(["check"]);
    let both = driver(&fixture).args(["check", "--all-features"]);
    let lint = driver(&fixture).args(["lint"]);

    // Each table is a design of its own, the one with the defaults and the
    // other with what its table names in their place.
    assert_eq!(
        files("tb_chip"),
        ["behav/sram.sv", "rtl/chip.sv", "tb/tb_chip.sv"]
    );
    assert_eq!(
        files("chip_asic"),
        ["asic/macro.sv", "asic/sram.sv", "rtl/chip.sv"]
    );
    assert!(check.status.success(), "{}", stderr(&check));
    assert!(lint.status.success(), "{}", stderr(&lint));
    assert!(!both.status.success());
    assert!(
        stderr(&both).contains("`sram` is declared 2 times"),
        "{}",
        stderr(&both)
    );
}

#[test]
fn test_features_are_on_for_a_design_holding_a_test() {
    let fixture = Fixture::new("discover-test-features");
    fixture.file(
        "astli.toml",
        "[package]\ndev = [\"tb\", \"syn\"]\n\
         [features]\nchecks = { sources = [\"checks\"] }\n\
         [test]\nfeatures = [\"checks\"]\n\
         [top.syn_fifo]\n\
         [top.tb_bare]\ntop = \"tb_fifo\"\nfeatures = []\n",
    );
    fixture.file("rtl/fifo.sv", "module fifo;\nendmodule\n");
    fixture.file("checks/fifo_checks.sv", "module fifo_checks;\nendmodule\n");
    fixture.file(
        "tb/tb_fifo.sv",
        "(* astli_test *)\nmodule tb_fifo;\n  fifo u_fifo ();\n  fifo_checks u_checks ();\nendmodule\n",
    );
    fixture.file(
        "syn/syn_fifo.sv",
        "module syn_fifo;\n  fifo u_fifo ();\nendmodule\n",
    );
    fixture.file(
        "syn/syn_bare.sv",
        "module syn_bare;\n  fifo u_fifo ();\nendmodule\n",
    );
    let files = |args: &[&str]| -> Vec<String> {
        let output = driver(&fixture).args([&["files", "--emit", "files"], args].concat());
        assert!(output.status.success(), "{}", stderr(&output));
        let name = |line: &str| Path::new(line).file_name().unwrap_or_default().to_owned();
        (stdout(&output).lines().map(name))
            .map(|name| name.to_string_lossy().into_owned())
            .collect()
    };

    let check = driver(&fixture).args(["check", "--tests"]);

    // A test gets them, whatever its table names; another top does not,
    // with a table or without.
    assert_eq!(
        files(&["--top", "tb_fifo"]),
        ["fifo_checks.sv", "fifo.sv", "tb_fifo.sv"]
    );
    assert_eq!(
        files(&["--top", "tb_bare"]),
        ["fifo_checks.sv", "fifo.sv", "tb_fifo.sv"]
    );
    assert_eq!(files(&["--top", "syn_fifo"]), ["fifo.sv", "syn_fifo.sv"]);
    assert_eq!(files(&["--top", "syn_bare"]), ["fifo.sv", "syn_bare.sv"]);
    // Built together, the synthesis top is a test's design.
    assert_eq!(
        files(&["--top", "syn_fifo", "--top", "tb_fifo"]),
        ["fifo_checks.sv", "fifo.sv", "syn_fifo.sv", "tb_fifo.sv"]
    );
    assert_eq!(
        files(&["--top", "tb_fifo", "--no-features"]),
        ["fifo.sv", "tb_fifo.sv"]
    );
    assert!(check.status.success(), "{}", stderr(&check));
}

#[test]
fn nothing_named_and_no_package_is_refused() {
    let fixture = Fixture::new("discover-none");
    fixture.file("lonely.sv", "module lonely;\nendmodule\n");

    let output = driver(&fixture).args(["check"]);

    assert!(!output.status.success());
    assert!(
        stderr(&output).contains("no package here"),
        "{}",
        stderr(&output)
    );
}

#[test]
fn a_filelist_can_be_one_compilation_unit() {
    let fixture = Fixture::new("check-single-unit");
    fixture.file(
        "pkg.sv",
        "package p_pkg;\n  localparam int Lanes = 3;\nendpackage\n",
    );
    // What each file after it uses: a macro, an include guard's, a time
    // scale, a net type, and what `$unit` declares and imports.
    fixture.file(
        "defs.sv",
        "`timescale 10ns/1ns\n\
         `default_nettype none\n\
         `define WIDTH 8\n\
         `include \"guarded.svh\"\n\
         import p_pkg::*;\n\
         typedef class item;\n",
    );
    fixture.file(
        "guarded.svh",
        "`ifndef GUARDED\n\
         `define GUARDED\n\
         typedef logic [`WIDTH-1:0] byte_t;\n\
         function automatic byte_t next(byte_t x);\n\
         \x20 return x + 1;\n\
         endfunction\n\
         `endif\n",
    );
    fixture.file(
        "leaf.sv",
        "`include \"guarded.svh\"\n\
         module leaf (input wire byte_t d_i, output byte_t q_o);\n\
         \x20 localparam realtime Delay = 15ns;\n\
         \x20 assign q_o = next(d_i);\n\
         \x20 if (Delay != 1.5) $error(\"the time scale is lost\");\n\
         \x20 if (Lanes != 3 || $bits($unit::byte_t) != 8) $error(\"wrong\");\n\
         endmodule\n",
    );
    fixture.file("item.sv", "class item;\n  int v;\nendclass\n");
    fixture.file(
        "top.sv",
        "module top (input wire byte_t d_i, output byte_t q_o);\n\
         \x20 leaf u_leaf (.d_i(d_i), .q_o(q_o));\n\
         endmodule\n",
    );
    let good = "pkg.sv\ndefs.sv\nleaf.sv\nitem.sv\ntop.sv\n";
    fixture.file("good.f", good);
    fixture.file("bad.f", &format!("{good}bad.sv\nlast.sv\n"));
    fixture.file(
        "bad.sv",
        "typedef int byte_t;\n\
         `undef WIDTH\n\
         module bad (input wire item it);\n\
         \x20 localparam int A = `WIDTH;\n\
         \x20 localparam int B = last;\n\
         \x20 leaf u_leaf (.d_i(it.nope), .q_o(undeclared));\n\
         endmodule\n",
    );
    fixture.file("last.sv", "localparam int last = 1;\n");
    let run = |args: &[&str]| {
        let args = args.iter().chain(&["--diag", "short", "-I", "."]);
        driver(&fixture).args(args)
    };

    let args = ["-f", "good.f", "--top", "top", "--single-unit"];
    for command in ["check", "elab", "lint"] {
        let output = run(&[&[command], &args[..]].concat());
        let said = stderr(&output);
        assert!(output.status.success(), "{said}");
        assert!(!said.contains("error"), "{said}");
    }
    // Each file on its own sees none of it.
    let output = run(&["check", "-f", "good.f", "--top", "top"]);
    let said = stderr(&output);
    assert!(said.contains("undeclared-name]: `byte_t`"), "{said}");

    // What a file declares again is told, and what the unit does not hold,
    // or only below, stays an error.
    let output = run(&["check", "-f", "bad.f", "--top", "bad", "--single-unit"]);
    assert_eq!(
        stderr(&output),
        "bad.sv:1:13: error[declared-twice]: `byte_t` is declared twice in one scope\n\
         bad.sv:4:22: error[undefined-macro]: `WIDTH is not defined\n\
         bad.sv:5:22: error[undeclared-name]: `last` is not declared\n\
         bad.sv:6:24: error[not-in-class]: class `item` has no member `nope`, declared or inherited\n\
         bad.sv:6:36: error[undeclared-name]: `undeclared` is not declared\n\
         error: 1 of 6 files has errors\n"
    );

    // Only a filelist states an order.
    fixture.file("astli.toml", "");
    for args in [
        &["check", "--single-unit"][..],
        &["check", "top.sv", "--single-unit"],
    ] {
        let output = run(args);
        assert!(!output.status.success());
        let said = stderr(&output);
        assert!(said.contains("so it needs `-f` or `-F`"), "{said}");
    }
}

#[test]
fn diff_tells_what_differs_in_the_hardware_of_two_versions() {
    let fixture = Fixture::new("diff");
    fixture.file("gitconfig", "");
    let fifo = |text: &str| {
        fixture.file(
            "ip/rtl/fifo.sv",
            &format!(
                "module fifo #(parameter int W = 1) (input logic clk, rst_n, input logic [W-1:0] d, output logic [W-1:0] q);\n{text}endmodule\n"
            ),
        )
    };
    let commit = |message: &str| {
        git(fixture.path(), &["add", "ip"]);
        git(fixture.path(), &["commit", "--quiet", "--message", message]);
    };
    git(
        fixture.path(),
        &["init", "--quiet", "--initial-branch=main"],
    );
    fixture.file("ip/astli.toml", "[package]\nname = \"ip\"\n");
    fixture.file(
        "ip/rtl/top.sv",
        "module top (input logic clk, rst_n, input logic [5:0] d, output logic [5:0] q);\n\
         \x20 for (genvar i = 0; i < 2; i++) begin : gen_lane\n\
         \x20   fifo u_fifo (.clk, .rst_n, .d(d[i]), .q(q[i]));\n\
         \x20 end\n\
         \x20 fifo #(4) u_wide (.clk, .rst_n, .d(d[5:2]), .q(q[5:2]));\n\
         endmodule\n",
    );
    fifo("  always_ff @(posedge clk) q <= d;\n");
    commit("one");
    fifo(
        "  logic [W-1:0] data_q;\n  assign q = data_q;\n  always_ff @(posedge clk) data_q <= d;\n",
    );
    commit("two");

    let ip = fixture.path().join("ip");
    let run = |args: &[&str]| {
        driver(&fixture)
            .dir(&ip)
            .args(["diff", "--top", "top"].iter().chain(args))
    };
    let output = run(&["HEAD~1"]);
    assert!(output.status.success(), "{}", stderr(&output));
    assert_eq!(stdout(&output), "the same hardware in 3 modules\n");
    assert_eq!(
        stderr(&output),
        "note: `astli diff` is a preview: what it writes may change in any release\n"
    );

    // What is not committed is in the current directory alone.
    fifo(
        "  always_ff @(posedge clk or negedge rst_n)\n    if (!rst_n) q <= '0;\n    else q <= d;\n",
    );
    let output = run(&["-q", "HEAD~1"]);
    assert_eq!(output.status.code(), Some(1));
    expect_test::expect![[r#"
        fifo at top.u_wide
          ~ output q: now has an asynchronous reset: negedge `rst_n` to 4'd0  [rtl/fifo.sv:2]

        fifo at top.gen_lane[0].u_fifo
          ~ output q: now has an asynchronous reset: negedge `rst_n` to 1'd0  [rtl/fifo.sv:2]

        2 of 3 modules changed
    "#]]
    .assert_eq(&stdout(&output).replace('\\', "/"));
    let output = run(&["-q", "HEAD~1", "HEAD"]);
    assert!(output.status.success(), "{}", stdout(&output));

    let output = run(&["-q", "gone"]);
    expect_test::expect![[r#"
        error: `gone` is no directory, and no revision of a git repository here
    "#]]
    .assert_eq(&stderr(&output));
    fifo("  assign q = ;\n");
    let output = run(&["-q", "HEAD"]);
    assert_eq!(stdout(&output).lines().last(), None, "no comparison");
}
