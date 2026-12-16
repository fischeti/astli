//! Finding the package a directory is in, and what its manifest may say.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

use astli_package::{
    At, Base, Declared, Dependencies, Dependency, Error, ListedBy, Package, Patches, Profile, Root,
    Selection, Simulator, Source, Submodules, Walk, Workspace,
};
use astli_testing::Fixture;
use astli_text::Disk;

fn found(dir: &Path) -> Package {
    found_root(dir).package
}

fn found_root(dir: &Path) -> Root {
    Root::find(dir)
        .expect("a readable package")
        .expect("a package")
}

/// The manifest at `path`, read as a root's.
fn root_at(path: &Path) -> Root {
    Root::read(path).expect("a valid manifest")
}

/// The walk of one of `package`'s own runs, which patches nothing.
fn own(package: &Package) -> Walk {
    Walk::own(package, &Patches::default())
}

/// What reading the manifest `text` is refused with.
fn refusal(fixture: &Fixture, text: &str) -> String {
    let manifest = fixture.file("astli.toml", text);
    match Root::read(&manifest) {
        Ok(package) => panic!("read: {package:?}"),
        Err(err) => err.to_string(),
    }
}

#[test]
fn the_nearest_manifest_above_is_the_root() {
    let fixture = Fixture::new("nearest");
    fixture.dir(".git");
    fixture.file("astli.toml", "");
    fixture.file("ip/astli.toml", "[package]\nname = \"ip\"\n");
    let below = fixture.dir("ip/rtl/core");

    let package = found(&below);

    assert_eq!(package.root, fixture.path().join("ip"));
    assert_eq!(package.manifest.name.as_deref(), Some("ip"));
    assert_eq!(
        package.manifest_path,
        Some(fixture.path().join("ip/astli.toml"))
    );
}

#[test]
fn without_a_manifest_the_git_root_is_the_root() {
    let fixture = Fixture::new("git-root");
    fixture.dir(".git");
    let below = fixture.dir("hw/rtl");

    let package = found(&below);

    assert_eq!(package.root, fixture.path());
    assert_eq!(package.manifest_path, None);
    assert_eq!(package.manifest.sources, ["."]);
}

#[test]
fn a_git_file_marks_a_root_too() {
    // As a worktree or a submodule has.
    let fixture = Fixture::new("git-file");
    fixture.file("sub/.git", "gitdir: ../.git/modules/sub\n");

    let package = found(&fixture.dir("sub/rtl"));

    assert_eq!(package.root, fixture.path().join("sub"));
}

#[test]
fn a_manifest_above_the_repository_is_not_its_own() {
    let fixture = Fixture::new("above-git");
    fixture.file("astli.toml", "[package]\nname = \"outer\"\n");
    fixture.dir("repo/.git");

    let package = found(&fixture.dir("repo/rtl"));

    assert_eq!(package.root, fixture.path().join("repo"));
    assert_eq!(package.manifest.name, None);
}

#[test]
fn a_parent_component_is_followed_before_the_walk() {
    let fixture = Fixture::new("parent-component");
    fixture.file("a/astli.toml", "");
    fixture.file("a/b/astli.toml", "[package]\nname = \"b\"\n");

    let package = found(&fixture.path().join("a/b/.."));

    assert_eq!(package.root, fixture.path().join("a"));
}

#[test]
fn the_package_section_is_read_relative_to_the_root() {
    let fixture = Fixture::new("section");
    fixture.dir("hw/include");
    fixture.file("hw/top.sv", "");
    let manifest = fixture.file(
        "astli.toml",
        "[package]\n\
         name = \"soc\"\n\
         sources = [\"hw\", \"./hw/top.sv\"]\n\
         include-dirs = [\"hw/include\"]\n\
         exclude = [\"hw/scripts/**\"]\n\
         dev = [\"hw/tb/**\"]\n\
         \n\
         [fmt]\nwidth = 80\n\
         \n\
         [lint]\nwarn = [\"restriction\"]\n",
    );

    let package = Package::read(&manifest).expect("a valid manifest");

    let root = fixture.path();
    assert_eq!(package.root, root);
    assert_eq!(package.manifest.name.as_deref(), Some("soc"));
    assert_eq!(package.manifest.sources, ["hw", "./hw/top.sv"]);
    assert_eq!(package.include_dirs, [root.join("hw/include")]);
    assert_eq!(package.manifest.exclude, ["hw/scripts/**"]);
    assert_eq!(package.manifest.dev, ["hw/tb/**"]);
    assert_eq!(package.manifest.fmt["width"].as_integer(), Some(80));
    assert!(package.manifest.lint.contains_key("warn"));
}

#[test]
fn an_empty_manifest_takes_the_defaults() {
    let fixture = Fixture::new("empty");
    let manifest = fixture.file("astli.toml", "");

    let package = Package::read(&manifest).expect("a valid manifest");

    assert_eq!(package.manifest.sources, ["."]);
    assert!(package.include_dirs.is_empty() && package.manifest.exclude.is_empty());
    assert!(package.manifest.fmt.is_empty() && package.manifest.lint.is_empty());
    assert!(!root_at(&manifest).is_virtual());
}

#[test]
fn a_workspace_without_a_package_section_is_virtual_and_holds_no_files() {
    let fixture = Fixture::new("virtual");
    fixture.file("top.sv", "module top;\nendmodule\n");
    let manifest = fixture.file("astli.toml", "[workspace]\n");
    let with_section = fixture.file("real/astli.toml", "[package]\n\n[workspace]\n");

    let root = root_at(&manifest);
    let real = root_at(&with_section);

    assert!(root.is_virtual());
    let package = &root.package;
    assert_eq!(
        package.walk(&own(package)).expect("a walk"),
        Vec::<PathBuf>::new()
    );
    assert!(!real.is_virtual());
}

#[test]
fn a_source_outside_the_package_is_refused() {
    let fixture = Fixture::new("outside");
    fixture.dir("hw");

    let parent = refusal(&fixture, "[package]\nsources = [\"hw/../..\"]\n");
    let absolute = refusal(&fixture, "[package]\ninclude-dirs = [\"/usr/include\"]\n");

    assert!(
        parent.contains("`sources`: `hw/../..` is outside the package"),
        "{parent}"
    );
    assert!(
        absolute.contains("`include-dirs`: `/usr/include` is outside"),
        "{absolute}"
    );
}

#[test]
fn a_path_that_does_not_exist_is_refused() {
    let fixture = Fixture::new("missing");

    let said = refusal(&fixture, "[package]\nsources = [\"rtl\"]\n");
    let glob = refusal(&fixture, "[package]\nsources = [\"rtl/**/*.sv\"]\n");

    assert!(
        said.contains("astli.toml: `sources`: `rtl` does not exist"),
        "{said}"
    );
    assert!(
        glob.contains("astli.toml: `sources`: `rtl/**/*.sv` does not exist"),
        "{glob}"
    );
}

#[test]
fn a_path_in_a_submodule_not_checked_out_says_what_checks_it_out() {
    let modules = "[submodule \"fpu\"]\n\tpath = vendor/fpu\n\turl = ../fpu\n";
    let in_fpu = "is in the submodule `vendor/fpu`, which is not checked out:";
    let refused = |fixture: &Fixture| {
        fixture.file(".gitmodules", modules);
        fixture.dir("vendor/fpu");
        [
            refusal(fixture, "[package]\nsources = [\"vendor/fpu/rtl\"]\n"),
            // An empty directory is there, and still holds nothing.
            refusal(fixture, "[package]\ninclude-dirs = [\"vendor/fpu\"]\n"),
        ]
    };
    let working = Fixture::new("submodule-working");
    working.dir(".git");
    let checkout = Fixture::new("submodule-checkout");

    for said in refused(&working) {
        assert!(
            said.contains(&format!(
                "{in_fpu} `git submodule update --init` checks it out"
            )),
            "{said}"
        );
    }
    for said in refused(&checkout) {
        assert!(
            said.contains(&format!(
                "{in_fpu} a requirement of the package with `submodules = [\"vendor/fpu\"]` checks it out"
            )),
            "{said}"
        );
    }
    // Once checked out, the directory is read as any other.
    checkout.file("vendor/fpu/fpu.sv", "");
    let manifest = checkout.file("astli.toml", "[package]\ninclude-dirs = [\"vendor/fpu\"]\n");
    Package::read(&manifest).expect("a manifest");
}

#[test]
fn a_malformed_pattern_is_refused() {
    let fixture = Fixture::new("pattern");

    let exclude = refusal(&fixture, "[package]\nexclude = [\"hw/[ab\"]\n");
    let dev = refusal(&fixture, "[package]\ndev = [\"tb/{a\"]\n");
    let sources = refusal(&fixture, "[package]\nsources = [\"hw/[ab\"]\n");
    let absolute = refusal(&fixture, "[package]\ndev = [\"/tb/**\"]\n");
    let workspace = refusal(&fixture, "[workspace]\nexclude = [\"ip/[ab\"]\n");

    assert!(exclude.contains("`exclude`: `hw/[ab`"), "{exclude}");
    assert!(dev.contains("`dev`: `tb/{a`"), "{dev}");
    assert!(sources.contains("`sources`: `hw/[ab`"), "{sources}");
    assert!(
        absolute.contains("`dev`: `/tb/**`: is absolute, not relative to the root"),
        "{absolute}"
    );
    assert!(
        workspace.contains("`workspace.exclude`: `ip/[ab`"),
        "{workspace}"
    );
    let members = refusal(&fixture, "[workspace]\nmembers = [\"ip/[ab\"]\n");
    let above = refusal(&fixture, "[workspace]\nmembers = [\"../ip\"]\n");
    let git = refusal(&fixture, "[workspace]\nmembers = [\".git/x\"]\n");
    assert!(
        members.contains("`workspace.members`: `ip/[ab`"),
        "{members}"
    );
    assert!(
        above.contains("`workspace.members`: `../ip`: leaves the workspace root"),
        "{above}"
    );
    assert!(git.contains("is inside `.git` or `.astli`"), "{git}");
}

#[test]
fn an_unknown_key_or_table_is_refused() {
    let fixture = Fixture::new("unknown");

    let key = refusal(&fixture, "[package]\nsource = [\"hw\"]\n");
    let table = refusal(&fixture, "[dev_dependencies]\naxi = {}\n");
    let entry = refusal(&fixture, "[dependencies]\naxi = { branch = \"main\" }\n");
    let workspace = refusal(&fixture, "[workspace]\nmember = [\"ip\"]\n");

    assert!(key.contains("unknown field `source`"), "{key}");
    assert!(
        table.contains("unknown field `dev_dependencies`"),
        "{table}"
    );
    assert!(entry.contains("unknown field `branch`"), "{entry}");
    assert!(workspace.contains("unknown field `member`"), "{workspace}");
}

#[test]
fn a_tool_table_is_read_past_by_a_root_and_a_dependent() {
    let fixture = Fixture::new("tool");
    let manifest = fixture.file(
        "astli.toml",
        "[tool]\nversion = 3\n\n[tool.regtool]\nfiles = ['regs.hjson']\n\n\
         [tool.ci.matrix]\nsimulators = [{ name = 'verilator' }]\n",
    );
    let virtual_root = fixture.file(
        "ws/astli.toml",
        "[workspace]\n\n[tool.ci]\nnightly = true\n",
    );

    let root = root_at(&manifest);
    let dependency = Package::read(&manifest);
    let workspace = root_at(&virtual_root);
    let elsewhere = refusal(&fixture, "[tools.regtool]\nfiles = []\n");

    assert!(!root.is_virtual());
    assert!(dependency.is_ok(), "{dependency:?}");
    assert!(workspace.unread.is_empty(), "{:?}", workspace.unread);
    assert!(elsewhere.contains("unknown field `tools`"), "{elsewhere}");
}

#[test]
fn a_build_takes_verilator_and_the_default_profiles() {
    let fixture = Fixture::new("build-defaults");
    let manifest = fixture.file("astli.toml", "");

    let package = root_at(&manifest).tables;

    assert_eq!(package.simulator, Simulator::Verilator);
    let (dev, release) = (package.profiles.dev(), package.profiles.release());
    assert_eq!(dev, Profile::dev());
    assert_eq!(release, Profile::release());
    assert!(!dev.trace && !release.trace);
    assert_eq!(dev.threads.get(), 1);
    assert_eq!(release.threads.get(), 4);
    assert_eq!(package.tests.timeout, None);
    assert_eq!(package.tests.seeds, None);
}

#[test]
fn a_profile_keeps_the_defaults_it_does_not_write() {
    let fixture = Fixture::new("build-profile");
    let manifest = fixture.file(
        "astli.toml",
        "[build]\n\
         simulator = \"verilator\"\n\
         [profile.dev]\n\
         threads = 2\n\
         [profile.release]\n\
         trace = true\n\
         [profile.release.verilator]\n\
         args = [\"--x-initial\", \"fast\"]\n\
         run-args = [\"+verilator+rand+reset+2\"]\n\
         [test]\n\
         timeout = 90\n\
         seeds = 8\n",
    );

    let package = root_at(&manifest).tables;
    assert_eq!(package.tests.timeout, Some(Duration::from_secs(90)));
    assert_eq!(package.tests.seeds.map(|it| it.get()), Some(8));

    let dev = &package.profiles.dev();
    assert_eq!((dev.threads.get(), dev.trace), (2, false));
    let release = &package.profiles.release();
    assert_eq!((release.threads.get(), release.trace), (4, true));
    assert_eq!(
        release.args_for(Simulator::Verilator),
        ["--x-initial", "fast"]
    );
    assert_eq!(
        release.run_args_for(Simulator::Verilator),
        ["+verilator+rand+reset+2"]
    );
    assert!(dev.tools.is_empty());
    // The simulator reads the table's paths from the manifest's directory.
    assert_eq!(
        release.dir_for(Simulator::Verilator),
        Some(root_at(&manifest).package.root.as_path())
    );
}

#[test]
fn an_unknown_profile_simulator_or_knob_is_refused() {
    let fixture = Fixture::new("build-unknown");

    let profile = refusal(&fixture, "[profile.test]\ntrace = true\n");
    let knob = refusal(&fixture, "[profile.release]\nopt = \"high\"\n");
    let simulator = refusal(&fixture, "[build]\nsimulator = \"icarus\"\n");
    let flags = refusal(&fixture, "[profile.dev.questa]\nargs = []\n");

    assert!(profile.contains("unknown field `test`"), "{profile}");
    assert!(
        simulator.contains("unknown variant `icarus`"),
        "{simulator}"
    );
    assert!(flags.contains("unknown field `questa`"), "{flags}");
    assert!(knob.contains("unknown field `opt`"), "{knob}");
    // The message names no key, so the span is what places it.
    for (text, value) in [
        ("[profile.dev]\ntrace = 3\n", "3"),
        ("[profile.release]\nthreads = 0\n", "0"),
        ("[test]\ntimeout = 0\n", "0"),
        ("[test]\nseeds = 0\n", "0"),
    ] {
        let manifest = fixture.file("astli.toml", text);
        match Root::read(&manifest) {
            Err(Error::Unparsed(_, _, Some(span))) => assert_eq!(&text[span], value),
            other => panic!("refused at the value: {other:?}"),
        }
    }
    // A dependent reads none of what only a root reads, so cannot be
    // refused for a mistake it could not fix.
    for text in [
        "[profile.test]\ntrace = true\n",
        "[build]\nsimulator = \"icarus\"\n",
        "[test]\nseeds = 0\n",
        "[top.tb]\nparameters = {}\n",
        "[resolve]\npin = [\"axi\"]\n",
        "[described.cells]\nsource = []\n",
        "[workspace]\nmember = []\n",
    ] {
        let manifest = fixture.file("astli.toml", text);
        assert!(Root::read(&manifest).is_err(), "{text}");
        Package::read(&manifest).expect(text);
    }
}

#[test]
fn a_missing_manifest_names_its_path() {
    let fixture = Fixture::new("no-manifest");
    let path = fixture.path().join("astli.toml");

    let err = Package::read(&path).expect_err("no manifest to read");

    assert!(matches!(&err, Error::Io(at, _) if *at == path), "{err}");
}

/// The files a walk of the package at `root` yields, relative to it.
fn walked(root: &Path) -> Vec<String> {
    let package = found(root);
    let files = package.walk(&own(&package)).expect("a walk");
    let relative = |path: &PathBuf| {
        slashed(
            path.strip_prefix(&package.root)
                .expect("a file inside the root"),
        )
    };
    files.iter().map(relative).collect()
}

/// `path` with `/` between its components, as the cases spell it on every
/// platform.
fn slashed(path: &Path) -> String {
    let parts: Vec<_> = (path.components())
        .map(|part| part.as_os_str().to_string_lossy())
        .collect();
    parts.join("/")
}

#[test]
fn a_walk_yields_the_systemverilog_files_sorted() {
    let fixture = Fixture::new("walk");
    fixture.file("astli.toml", "");
    fixture.file("rtl/b.sv", "");
    fixture.file("rtl/a.v", "");
    fixture.file("include/defs.svh", "");
    fixture.file("include/old.vh", "");
    fixture.file("rtl/notes.md", "");
    fixture.file("rtl/regs.hjson", "");

    assert_eq!(
        walked(fixture.path()),
        ["include/defs.svh", "include/old.vh", "rtl/a.v", "rtl/b.sv"]
    );
}

#[test]
fn a_walk_honours_gitignore_without_a_repository() {
    let fixture = Fixture::new("walk-gitignore");
    fixture.file("astli.toml", "");
    fixture.file(".gitignore", "build/\n*_gen.sv\n");
    fixture.file("rtl/.gitignore", "!keep_gen.sv\n");
    fixture.file("build/out.sv", "");
    fixture.file("rtl/top.sv", "");
    fixture.file("rtl/regs_gen.sv", "");
    fixture.file("rtl/keep_gen.sv", "");

    assert_eq!(walked(fixture.path()), ["rtl/keep_gen.sv", "rtl/top.sv"]);
}

#[test]
fn a_gitignore_above_the_root_does_not_apply() {
    // As for a private package checked out inside the public one, which
    // ignores it.
    let fixture = Fixture::new("walk-above");
    fixture.dir(".git");
    fixture.file(".gitignore", "pd\n");
    fixture.file("pd/astli.toml", "");
    fixture.dir("pd/.git");
    fixture.file("pd/hw/chip.sv", "");

    assert_eq!(walked(&fixture.path().join("pd")), ["hw/chip.sv"]);
}

#[test]
fn a_walk_skips_git_but_not_other_hidden_directories() {
    let fixture = Fixture::new("walk-hidden");
    fixture.file("astli.toml", "");
    fixture.file(".git/hooks/odd.sv", "");
    fixture.file(".generated/hw/pkg.sv", "");

    assert_eq!(walked(fixture.path()), [".generated/hw/pkg.sv"]);
}

#[test]
fn a_walk_stops_at_a_nested_package() {
    let fixture = Fixture::new("walk-nested");
    fixture.file("astli.toml", "");
    fixture.file("hw/top.sv", "");
    fixture.file("vendor/ip/astli.toml", "");
    fixture.file("vendor/ip/rtl/ip.sv", "");
    fixture.file("vendor/loose.sv", "");
    // Marked by a `Bender.yml` alone, as most IP is.
    fixture.file("ip/Bender.yml", "package:\n  name: ip\n");
    fixture.file("ip/rtl/leaf.sv", "");
    // The root's own does not stop the walk.
    fixture.file("Bender.yml", "package:\n  name: top\n");

    assert_eq!(walked(fixture.path()), ["hw/top.sv", "vendor/loose.sv"]);
}

#[test]
fn a_source_reaches_into_a_nested_bender_package() {
    // As a bender package listing a nested one's files as its own.
    let fixture = Fixture::new("walk-nested-source");
    fixture.file(
        "astli.toml",
        "[package]\nsources = [\"core\", \"core/pmp/src\", \"vendored/ip/rtl\", \"vendored/tc/tc.sv\"]\n\
         dev = [\"vendored/ip/tb/*.sv\", \"**/loose.sv\"]\n",
    );
    fixture.file("core/top.sv", "");
    fixture.file("core/loose.sv", "");
    // Reached by the patterns inside it, and by those alone.
    fixture.file("core/pmp/Bender.yml", "package:\n  name: pmp\n");
    fixture.file("core/pmp/src/pmp.sv", "");
    fixture.file("core/pmp/tb/pmp_tb.sv", "");
    fixture.file("core/pmp/loose.sv", "");
    // Reached by none, inside a source.
    fixture.file("core/alt/Bender.yml", "package:\n  name: alt\n");
    fixture.file("core/alt/top.sv", "");
    fixture.file("vendored/ip/Bender.yml", "package:\n  name: ip\n");
    fixture.file("vendored/ip/rtl/ip.sv", "");
    fixture.file("vendored/ip/tb/ip_tb.sv", "");
    fixture.file("vendored/tc/Bender.yml", "package:\n  name: tc\n");
    fixture.file("vendored/tc/tc.sv", "");
    fixture.file("vendored/tc/other.sv", "");
    // Still a hard stop, whatever the sources say.
    fixture.file("vendored/ip/rtl/sub/astli.toml", "");
    fixture.file("vendored/ip/rtl/sub/sub.sv", "");

    assert_eq!(
        walked(fixture.path()),
        [
            "core/loose.sv",
            "core/pmp/src/pmp.sv",
            "core/top.sv",
            "vendored/ip/rtl/ip.sv",
            "vendored/ip/tb/ip_tb.sv",
            "vendored/tc/tc.sv"
        ]
    );
}

#[test]
fn a_walk_skips_what_a_package_depends_on_by_path() {
    let fixture = Fixture::new("walk-path-dependency");
    fixture.file(
        "astli.toml",
        "[dependencies]\nip = { path = 'vendor/./ip' }\n",
    );
    fixture.file("hw/top.sv", "");
    fixture.file("vendor/ip/Bender.yml", "package:\n  name: ip\n");
    fixture.file("vendor/ip/rtl/ip.sv", "");

    assert_eq!(walked(fixture.path()), ["hw/top.sv"]);
}

#[test]
fn sources_narrow_the_walk_and_exclude_removes_from_it() {
    let fixture = Fixture::new("walk-sources");
    fixture.file(
        "astli.toml",
        "[package]\nsources = [\"hw\", \"util/one.sv\", \"./rtl/*.sv\"]\nexclude = [\"hw/scripts/**\", \"**/*_tb.sv\"]\n",
    );
    fixture.file("hw/top.sv", "");
    fixture.file("rtl/core.sv", "");
    fixture.file("rtl/legacy/old.sv", "");
    fixture.file("hw/top_tb.sv", "");
    fixture.file("hw/sub/core_tb.sv", "");
    fixture.file("hw/scripts/gen/tmpl.sv", "");
    fixture.file("util/one.sv", "");
    fixture.file("util/two.sv", "");
    fixture.file("sw/model.sv", "");

    assert_eq!(
        walked(fixture.path()),
        ["hw/top.sv", "rtl/core.sv", "util/one.sv"]
    );
}

#[test]
fn an_excluded_directory_is_not_entered() {
    let fixture = Fixture::new("walk-exclude-dir");
    fixture.file("astli.toml", "[package]\nexclude = [\"third_party\"]\n");
    fixture.file("third_party/x/y.sv", "");
    fixture.file("top.sv", "");

    assert_eq!(walked(fixture.path()), ["top.sv"]);
}

#[test]
fn dev_files_are_walked_but_not_by_a_dependent() {
    let fixture = Fixture::new("walk-dev");
    fixture.file(
        "astli.toml",
        "[package]\ndev = [\"test\", \"**/*_tb.sv\"]\n",
    );
    fixture.file("rtl/fifo.sv", "");
    fixture.file("rtl/fifo_tb.sv", "");
    fixture.file("test/tb_fifo.sv", "");

    let package = found(fixture.path());
    let as_dependency = package.clone().as_dependency();

    assert_eq!(package.walk(&own(&package)).expect("a walk").len(), 3);
    assert_eq!(
        as_dependency.walk(&Walk::default()).expect("a walk"),
        [fixture.path().join("rtl/fifo.sv")]
    );
}

#[test]
fn a_dependents_include_does_not_find_a_dev_file_by_suffix() {
    let fixture = Fixture::new("dev-suffix");
    fixture.file("astli.toml", "[package]\ndev = [\"test/**\"]\n");
    fixture.file("rtl/top.sv", "`include \"tb_macros.svh\"\n");
    fixture.file("test/tb_macros.svh", "");

    let package = found(fixture.path());
    let own = package
        .files(&own(&package), &[], &Disk)
        .expect("the package's files");
    let seen = package
        .as_dependency()
        .files(&Walk::default(), &[], &Disk)
        .expect("the package's files");

    assert_eq!(own.headers, [fixture.path().join("test/tb_macros.svh")]);
    assert!(seen.headers.is_empty(), "{:?}", seen.headers);
}

/// The package's units and headers, relative to its root.
fn told_apart(root: &Path) -> (Vec<String>, Vec<String>) {
    let package = found(root);
    let files = package
        .files(&own(&package), &[], &Disk)
        .expect("the package's files");
    let relative = |paths: &[PathBuf]| -> Vec<String> {
        let relative =
            |path: &PathBuf| slashed(path.strip_prefix(&package.root).expect("inside the root"));
        paths.iter().map(relative).collect()
    };
    (relative(&files.units), relative(&files.headers))
}

#[test]
fn a_header_is_any_file_another_includes() {
    let fixture = Fixture::new("headers");
    fixture.file("astli.toml", "");
    fixture.file(
        "rtl/top.sv",
        "`include \"core_body.sv\"\nmodule top; endmodule\n",
    );
    fixture.file("rtl/core_body.sv", "`include \"defs.svh\"\n");
    fixture.file("rtl/defs.svh", "");
    fixture.file("rtl/unused.svh", "");
    fixture.file("rtl/old.v", "module old; endmodule\n");

    let (units, headers) = told_apart(fixture.path());

    assert_eq!(units, ["rtl/old.v", "rtl/top.sv"]);
    assert_eq!(headers, ["rtl/core_body.sv", "rtl/defs.svh"]);
}

#[test]
fn an_include_in_any_branch_makes_a_header() {
    let fixture = Fixture::new("headers-branch");
    fixture.file("astli.toml", "");
    fixture.file(
        "top.sv",
        "`ifdef VERILATOR\n`include \"sim_only.sv\"\n`else\n`include \"synth_only.sv\"\n`endif\n",
    );
    fixture.file("sim_only.sv", "");
    fixture.file("synth_only.sv", "");

    let (units, headers) = told_apart(fixture.path());

    assert_eq!(units, ["top.sv"]);
    assert_eq!(headers, ["sim_only.sv", "synth_only.sv"]);
}

#[test]
fn an_include_resolves_through_the_include_dirs_and_by_suffix() {
    let fixture = Fixture::new("headers-resolve");
    fixture.file(
        "astli.toml",
        "[package]\nsources = [\"src\"]\ninclude-dirs = [\"include\"]\n",
    );
    fixture.file(
        "src/xbar.sv",
        "`include \"axi/typedef.svh\"\n`include \"regs/defs.svh\"\n",
    );
    // Outside `sources`, so found only through the include directory, and
    // walked for its own includes.
    fixture.file("include/axi/typedef.svh", "`include \"axi/assign.inc\"\n");
    fixture.file("include/axi/assign.inc", "");
    fixture.file("src/gen/regs/defs.svh", "");

    let (units, headers) = told_apart(fixture.path());

    assert_eq!(units, ["src/xbar.sv"]);
    assert_eq!(
        headers,
        [
            "include/axi/assign.inc",
            "include/axi/typedef.svh",
            "src/gen/regs/defs.svh"
        ]
    );
}

#[test]
fn every_file_an_ambiguous_include_could_be_is_a_header() {
    let fixture = Fixture::new("headers-ambiguous");
    fixture.file("astli.toml", "");
    fixture.file("top.sv", "`include \"defs.sv\"\n");
    fixture.file("a/defs.sv", "");
    fixture.file("b/defs.sv", "");

    let (units, headers) = told_apart(fixture.path());

    assert_eq!(units, ["top.sv"]);
    assert_eq!(headers, ["a/defs.sv", "b/defs.sv"]);
}

#[test]
fn the_build_resolves_as_the_classification_does() {
    let fixture = Fixture::new("headers-build");
    fixture.file("astli.toml", "");
    fixture.file("rtl/top.sv", "`include \"pkg/defs.svh\"\n");
    fixture.file("include/pkg/defs.svh", "");
    let package = found(fixture.path());

    let files = package
        .files(&own(&package), &[], &Disk)
        .expect("the package's files");
    let resolved = files
        .build
        .resolve("pkg/defs.svh", false, &astli_text::Disk);

    assert_eq!(
        resolved,
        astli_preproc::Resolved::Found(package.root.join("include/pkg/defs.svh"))
    );
}

#[test]
fn a_walked_file_only_a_header_outside_the_walk_includes_is_a_header() {
    let fixture = Fixture::new("headers-through-unwalked");
    fixture.file(
        "astli.toml",
        "[package]\nsources = [\"src\"]\ninclude-dirs = [\"include\"]\n",
    );
    fixture.file("src/top.sv", "`include \"wrap.svh\"\n");
    fixture.file("include/wrap.svh", "`include \"body.sv\"\n");
    fixture.file("src/body.sv", "");

    let (units, headers) = told_apart(fixture.path());

    assert_eq!(units, ["src/top.sv"]);
    assert_eq!(headers, ["include/wrap.svh", "src/body.sv"]);
}

#[test]
fn a_dependency_header_resolves_but_is_not_the_packages() {
    let fixture = Fixture::new("headers-dependency");
    fixture.file("soc/astli.toml", "");
    fixture.file("soc/top.sv", "`include \"cells/registers.svh\"\n");
    fixture.file("cells/include/cells/registers.svh", "");
    let package = found(&fixture.path().join("soc"));
    let dependencies = [fixture.path().join("cells/include")];

    let files = package
        .files(&own(&package), &dependencies, &Disk)
        .expect("the package's files");
    let resolved = files
        .build
        .resolve("cells/registers.svh", false, &astli_text::Disk);

    assert_eq!(files.units, [package.root.join("top.sv")]);
    assert!(files.headers.is_empty());
    assert_eq!(
        resolved,
        astli_preproc::Resolved::Found(fixture.path().join("cells/include/cells/registers.svh"))
    );
}

#[test]
fn include_is_the_default_include_dir() {
    let fixture = Fixture::new("include-default");
    fixture.file("ip/include/ip/defs.svh", "");
    fixture.file("ip/rtl/ip.sv", "");
    fixture.file("bare/include/bare.svh", "");
    fixture.file("bare/rtl/x.sv", "");
    fixture.file("none/astli.toml", "[package]\ninclude-dirs = []\n");
    fixture.dir("none/include");

    // With a manifest that sets nothing, and with none at all.
    fixture.file("ip/astli.toml", "");
    let ip = Package::at(&fixture.path().join("ip")).unwrap();
    let bare = Package::at(&fixture.path().join("bare")).unwrap();
    let none = Package::at(&fixture.path().join("none")).unwrap();

    assert_eq!(ip.include_dirs, [fixture.path().join("ip/include")]);
    assert_eq!(bare.include_dirs, [fixture.path().join("bare/include")]);
    assert_eq!(bare.manifest_path, None);
    // Written empty, it exports nothing.
    assert!(none.include_dirs.is_empty());
}

#[test]
fn a_package_at_a_directory_is_not_looked_for_above_it() {
    // As a dependency checked out without a repository of its own.
    let fixture = Fixture::new("at");
    fixture.file("astli.toml", "[package]\nname = \"outer\"\n");
    let dir = fixture.dir("deps/cells");

    let package = Package::at(&dir).unwrap();

    assert_eq!(package.root, dir);
    assert_eq!(package.manifest.name, None);
}

#[test]
fn an_include_found_by_suffix_gives_the_directory_a_tool_needs() {
    let fixture = Fixture::new("suffix-dirs");
    fixture.file("astli.toml", "[package]\ninclude-dirs = [\"include\"]\n");
    fixture.file(
        "src/xbar.sv",
        "`include \"axi/typedef.svh\"\n`include \"regs/defs.svh\"\n`include \"local.svh\"\n",
    );
    fixture.file("include/axi/typedef.svh", "");
    fixture.file("src/gen/regs/defs.svh", "");
    fixture.file("src/local.svh", "");
    let package = found(fixture.path());

    let files = package
        .files(&own(&package), &[], &Disk)
        .expect("the package's files");

    // The include directory is already named.
    assert_eq!(
        files.suffix_dirs,
        [package.root.join("src"), package.root.join("src/gen")]
    );
}

const FEATURES: &str = "\
    [package]\n\
    name = \"axi\"\n\
    \n\
    [features]\n\
    default = [\"vip\"]\n\
    vip = { sources = [\"vip\"], include-dirs = [\"vip/include\"], dependencies = [\"cells/sim\"] }\n\
    sim = { sources = [\"vip/rand.sv\", \"sim/**\"] }\n\
    \n\
    [dependencies]\n\
    cells = { features = [\"asic\"] }\n";

#[test]
fn features_are_read_and_all_enabled() {
    let fixture = Fixture::new("features-read");
    fixture.dir("vip/include");
    let manifest = fixture.file("astli.toml", FEATURES);

    let package = Package::read(&manifest).expect("a valid manifest");

    let vip = &package.manifest.features["vip"];
    assert_eq!(vip.sources, ["vip"]);
    assert_eq!(vip.include_dirs, [Path::new("vip/include")]);
    assert_eq!(
        vip.dependencies,
        [("cells".to_string(), Some("sim".to_string()))]
    );
    assert_eq!(package.manifest.default_features, ["vip"]);
    assert_eq!(package.manifest.dependencies["cells"].features, ["asic"]);
    // The package's own runs enable every feature.
    assert!(own(&package).enabled.iter().eq(["sim", "vip"]));
    assert_eq!(
        package.search_dirs(&["vip".to_string()].into()),
        [fixture.path().join("vip/include")]
    );
}

#[test]
fn a_malformed_feature_is_refused() {
    let fixture = Fixture::new("features-refused");

    let default = refusal(&fixture, "[features]\ndefault = [\"vip\"]\n");
    let bare = refusal(
        &fixture,
        "[features]\nvip = { dependencies = [\"cells\"] }\n",
    );
    let slash = refusal(&fixture, "[features.\"a/b\"]\n");
    let key = refusal(&fixture, "[features]\nvip = { source = [\"vip\"] }\n");
    let outside = refusal(&fixture, "[features]\nvip = { include-dirs = [\"..\"] }\n");
    let pattern = refusal(&fixture, "[features]\nvip = { sources = [\"vip/[a\"] }\n");
    let test = refusal(&fixture, "[test]\nfeatures = [\"vip\"]\n");
    let unlisted = refusal(&fixture, "[test]\nfeatures = [\"cells/vip\"]\n");
    let top = refusal(
        &fixture,
        "[features]\nvip = {}\n[top.tb]\nfeatures = [\"asic\"]\n",
    );

    assert!(
        default.contains("`features.default`: `vip` is not a feature"),
        "{default}"
    );
    assert!(
        test.contains("`test.features`: `vip` is not a feature"),
        "{test}"
    );
    assert!(
        unlisted.contains("names `cells`, which neither `dependencies` nor"),
        "{unlisted}"
    );
    assert!(
        top.contains("`top.tb.features`: `asic` is not a feature"),
        "{top}"
    );
    assert!(
        bare.contains("`cells` is not one of `dependencies`"),
        "{bare}"
    );
    assert!(slash.contains("`a/b` is not a feature's name"), "{slash}");
    assert!(
        key.contains("`features.vip`: unknown field `source`"),
        "{key}"
    );
    assert!(
        outside.contains("`features.vip.include-dirs`: `..` is outside"),
        "{outside}"
    );
    assert!(
        pattern.contains("`features.vip.sources`: `vip/[a`"),
        "{pattern}"
    );
}

/// The walk of `package` with the features `enabled`, relative to its root.
fn walked_of(package: &Package, enabled: &[&str]) -> Vec<String> {
    let walk = Walk {
        enabled: enabled.iter().map(|it| it.to_string()).collect(),
        ..Walk::default()
    };
    let files = package.walk(&walk).expect("a walk");
    let relative = |path: &PathBuf| slashed(path.strip_prefix(&package.root).expect("inside"));
    files.iter().map(relative).collect()
}

#[test]
fn a_file_only_disabled_features_name_is_not_walked() {
    let fixture = Fixture::new("features-walk");
    fixture.dir("vip/include");
    fixture.file("astli.toml", FEATURES);
    fixture.file("rtl/xbar.sv", "");
    fixture.file("vip/test.sv", "");
    fixture.file("vip/rand.sv", "");
    fixture.file("sim/tb.sv", "");
    let package = found(fixture.path());

    let all = walked_of(&package, &["sim", "vip"]);
    let sim = walked_of(&package, &["sim"]);
    let none = walked_of(&package, &[]);

    assert_eq!(
        all,
        ["rtl/xbar.sv", "sim/tb.sv", "vip/rand.sv", "vip/test.sv"]
    );
    // `vip/rand.sv` is named by both, so either keeps it.
    assert_eq!(sim, ["rtl/xbar.sv", "sim/tb.sv", "vip/rand.sv"]);
    assert_eq!(none, ["rtl/xbar.sv"]);
    assert!(package.search_dirs(&Default::default()).is_empty());
}

#[test]
fn feature_and_dev_files_add_to_the_sources() {
    let fixture = Fixture::new("features-add");
    fixture.file(
        "astli.toml",
        "[package]\nsources = [\"rtl\"]\ndev = [\"tb/**\"]\n\n\
         [features]\nextra = { sources = [\"extra\"] }\n",
    );
    fixture.file("rtl/top.sv", "");
    fixture.file("extra/helper.sv", "");
    fixture.file("tb/tb_top.sv", "");
    fixture.file("sw/model.sv", "");
    let package = found(fixture.path());

    assert_eq!(
        walked(fixture.path()),
        ["extra/helper.sv", "rtl/top.sv", "tb/tb_top.sv"]
    );
    assert_eq!(walked_of(&package, &[]), ["rtl/top.sv", "tb/tb_top.sv"]);
    let as_dependency = package.as_dependency();
    assert_eq!(
        walked_of(&as_dependency, &["extra"]),
        ["extra/helper.sv", "rtl/top.sv"]
    );
}

#[test]
fn a_pattern_that_names_no_file_is_refused() {
    let fixture = Fixture::new("features-unclaimed");
    fixture.file("rtl/top.sv", "");
    fixture.file("extra/helper.sv", "");
    let refused = |manifest: &str| {
        fixture.file("astli.toml", manifest);
        let package = found(fixture.path());
        // Disabled, the feature's pattern still has to name a file.
        let walk = Walk::default();
        match package.walk(&walk) {
            Ok(files) => panic!("walked {files:?}"),
            Err(err) => err.to_string(),
        }
    };

    let feature = refused("[features]\nextra = { sources = [\"extar/**\"] }\n");
    let dev = refused("[package]\ndev = [\"**/*_tb.sv\"]\n");

    assert!(
        feature.contains("`features.extra.sources`: `extar/**` names no SystemVerilog file"),
        "{feature}"
    );
    assert!(dev.contains("`dev`: `**/*_tb.sv` names no"), "{dev}");
}

/// A root that depends on `axi`, which depends on `cells`, each with the
/// manifest given.
fn design(fixture: &Fixture, root: &str, cells: &str) -> (Package, Dependencies) {
    let axi = "[dependencies]\naxi = { path = '../axi' }\n";
    let root = match root.contains("[dependencies]\n") {
        true => root.replace("[dependencies]\n", axi),
        false => format!("{root}{axi}"),
    };
    fixture.file("root/astli.toml", &root);
    fixture.dir("axi/vip/include");
    fixture.file("axi/astli.toml", FEATURES);
    fixture.file("cells/astli.toml", cells);
    let at = |dir: &str| Package::at(&fixture.path().join(dir)).expect("a package");
    let dependency = |name: &str, needs: &[&str]| Dependency {
        name: name.to_string(),
        package: at(name).as_dependency(),
        needs: needs.iter().map(|it| it.to_string()).collect(),
        walk: Walk::default(),
    };
    let dependencies = Dependencies {
        packages: vec![dependency("cells", &[]), dependency("axi", &["cells"])],
    };
    // Read as a root, so that its `[test]` is too.
    let root = Root::at(&fixture.path().join("root")).expect("a root");
    (root.package, dependencies)
}

const CELLS: &str = "[package]\nname = \"cells\"\n[features]\nasic = {}\nsim = {}\nfpga = {}\n";

fn enabled(walk: &Walk) -> Vec<&str> {
    walk.enabled.iter().map(String::as_str).collect()
}

#[test]
fn each_package_gets_its_defaults_and_a_dependency_what_anything_asks() {
    let fixture = Fixture::new("select");
    let root = "[features]\ndefault = [\"own\"]\nown = {}\nmore = {}\n";
    let (root, mut dependencies) = design(&fixture, root, CELLS);

    let enabled_own = (dependencies.select(&root, &Selection::default())).expect("a selection");

    let [cells, axi] = &dependencies.packages[..] else {
        panic!("two dependencies");
    };
    assert!(enabled_own.iter().eq(["own"]));
    // Its default, `vip`, which asks for `cells/sim`; and `asic`, which axi's
    // `[dependencies]` asks for.
    assert_eq!(enabled(&axi.walk), ["vip"]);
    assert_eq!(enabled(&cells.walk), ["asic", "sim"]);
}

#[test]
fn the_command_line_selects_only_the_roots_own() {
    let fixture = Fixture::new("select-flags");
    let root = "[features]\nown = {}\nmore = {}\nfpga = { dependencies = [\"cells/fpga\"] }\n\
                [dependencies]\ncells = { path = '../cells' }\n";
    let selection = |features: &[&str]| Selection {
        base: Base::None,
        features: features.iter().map(|it| it.to_string()).collect(),
        tests: false,
    };

    let (root, mut dependencies) = design(&fixture, root, CELLS);
    let enabled_own = dependencies
        .select(&root, &selection(&["more", "fpga"]))
        .expect("a selection");
    let refused = dependencies
        .select(&root, &selection(&["cells/fpga"]))
        .expect_err("a dependency's");

    assert!(enabled_own.iter().eq(["fpga", "more"]));
    assert_eq!(
        enabled(&dependencies.packages[0].walk),
        ["asic", "fpga", "sim"]
    );
    assert!(
        refused
            .to_string()
            .contains("`cells/fpga` is a dependency's"),
        "{refused}"
    );
}

#[test]
fn test_features_are_the_roots_tests_alone_and_go_with_the_defaults() {
    let fixture = Fixture::new("select-test");
    let root = "[features]\nown = {}\nmore = {}\n\
                [dependencies]\ncells = { path = '../cells' }\n\
                [test]\nfeatures = [\"own\", \"cells/fpga\"]\n";
    let select = |root: &str, cells: &str, base: Base, tests: bool| {
        let (root, mut dependencies) = design(&fixture, root, cells);
        let selection = Selection {
            base,
            features: Vec::new(),
            tests,
        };
        let own = dependencies.select(&root, &selection).expect("a selection");
        let cells = enabled(&dependencies.packages[0].walk).join(" ");
        (own.into_iter().collect::<Vec<_>>().join(" "), cells)
    };

    let tests = select(root, CELLS, Base::Default, true);
    let no_test = select(root, CELLS, Base::Default, false);
    let none = select(root, CELLS, Base::None, false);
    // A dependency's are its own tests', never a dependent's.
    let cells = format!("{CELLS}[test]\nfeatures = [\"fpga\"]\n");
    let as_dependency = select("", &cells, Base::Default, true);

    assert_eq!(tests, ("own".to_string(), "asic fpga sim".to_string()));
    assert_eq!(no_test, (String::new(), "asic sim".to_string()));
    // Off with the defaults, as a dependent turning them off gets the root.
    assert_eq!(none, (String::new(), "asic sim".to_string()));
    assert_eq!(as_dependency.1, "asic sim");
}

#[test]
fn a_feature_nobody_declares_or_a_package_not_in_the_design_is_refused() {
    let fixture = Fixture::new("select-refused");
    let refused = |root: &str, cells: &str, features: &[&str]| {
        let (root, mut dependencies) = design(&fixture, root, cells);
        let selection = Selection {
            base: Base::Default,
            features: features.iter().map(|it| it.to_string()).collect(),
            tests: true,
        };
        let err = dependencies.select(&root, &selection).expect_err("refused");
        err.to_string()
    };

    let missing = refused(
        "",
        "[package]\nname = \"cells\"\n[features]\nasic = {}\n",
        &[],
    );
    let flag = refused("", CELLS, &["nope"]);
    let absent = refused("[dependencies]\nmem = { features = [\"x\"] }\n", CELLS, &[]);

    assert!(
        missing.contains("`axi` enables `sim` of `cells`, which declares no such feature"),
        "{missing}"
    );
    assert!(
        flag.contains("`--features` enables `nope` of the root package"),
        "{flag}"
    );
    assert!(
        absent.contains("the root package asks for features of `mem`, which is not in the design"),
        "{absent}"
    );
}

/// A root and two dependencies, `cells` and `soc`, with the manifests given.
fn overriding(fixture: &Fixture, root: &str, soc: &str) -> (Package, Dependencies) {
    fixture.file("root/astli.toml", root);
    fixture.file("cells/astli.toml", "[package]\nname = \"cells\"\n");
    fixture.file("soc/astli.toml", soc);
    let at = |dir: &str| Package::at(&fixture.path().join(dir)).expect("a package");
    let dependency = |name: &str| Dependency {
        name: name.to_string(),
        package: at(name).as_dependency(),
        needs: Vec::new(),
        walk: Walk::default(),
    };
    let dependencies = Dependencies {
        packages: vec![dependency("cells"), dependency("soc")],
    };
    (at("root"), dependencies)
}

/// Units of the root (0), `cells` (1) and `soc` (2), each declaring the names
/// given.
fn units<'a>(declared: &'a [(usize, &'a str, &'a [&'a str])]) -> Vec<Declared<'a>> {
    (declared.iter())
        .map(|(package, path, names)| Declared {
            package: *package,
            path: Path::new(path),
            names: names.to_vec(),
        })
        .collect()
}

const CLOCKS: &[(usize, &str, &[&str])] = &[
    (0, "root/tc_clk.sv", &["tc_clk_gating", "tc_clk_mux2"]),
    (1, "cells/tc_clk.sv", &["tc_clk_gating", "tc_clk_mux2"]),
    (1, "cells/tc_sram.sv", &["tc_sram"]),
    (1, "cells/tc_pwr.sv", &["tc_pwr"]),
];

#[test]
fn an_override_drops_the_dependency_files_declaring_what_it_replaces() {
    let fixture = Fixture::new("override");
    let (root, dependencies) = overriding(
        &fixture,
        "[overrides]\ncells = [\"tc_clk_*\", \"tc_sram\"]\n",
        "",
    );

    let dropped = dependencies
        .replaced(&root, &units(CLOCKS))
        .expect("replaced");

    // `tc_sram` may be replaced, but nothing of the root's declares it.
    assert_eq!(dropped, [false, true, false, false]);
}

#[test]
fn without_an_override_nothing_is_dropped() {
    let fixture = Fixture::new("override-none");
    let (root, dependencies) = overriding(&fixture, "", "");

    let dropped = dependencies
        .replaced(&root, &units(CLOCKS))
        .expect("replaced");

    assert!(dropped.iter().all(|dropped| !dropped));
}

#[test]
fn a_file_declaring_a_name_nothing_replaces_is_refused() {
    let fixture = Fixture::new("override-whole");
    let (root, dependencies) = overriding(&fixture, "[overrides]\ncells = [\"tc_clk_*\"]\n", "");
    let declared = [
        (0, "root/tc_clk.sv", &["tc_clk_gating"][..]),
        (1, "cells/tc_clk.sv", &["tc_clk_gating", "tc_clk_or2"][..]),
    ];

    let err = dependencies
        .replaced(&root, &units(&declared))
        .expect_err("refused");

    assert!(
        err.to_string().contains(
            "`cells/tc_clk.sv` declares `tc_clk_gating`, which the root package replaces, and \
             `tc_clk_or2`, which nothing does"
        ),
        "{err}"
    );
}

#[test]
fn two_packages_replacing_one_name_are_refused() {
    let fixture = Fixture::new("override-twice");
    let (root, dependencies) = overriding(
        &fixture,
        "[overrides]\ncells = [\"tc_sram\"]\n",
        "[package]\nname = \"soc\"\n[overrides]\ncells = [\"tc_*\"]\n",
    );
    let declared = [
        (0, "root/sram.sv", &["tc_sram"][..]),
        (2, "soc/sram.sv", &["tc_sram"][..]),
        (1, "cells/tc_sram.sv", &["tc_sram"][..]),
    ];

    let err = dependencies
        .replaced(&root, &units(&declared))
        .expect_err("refused");

    assert!(
        err.to_string().contains(
            "`tc_sram` of `cells` is replaced twice: by the root package in `root/sram.sv` \
             and by `soc` in `soc/sram.sv`"
        ),
        "{err}"
    );
}

#[test]
fn an_override_of_a_package_not_in_the_design_is_refused() {
    let fixture = Fixture::new("override-absent");
    let (root, dependencies) = overriding(&fixture, "[overrides]\nmem = [\"x\"]\n", "");
    let malformed = refusal(&fixture, "[overrides]\ncells = [\"tc_[a\"]\n");

    let err = dependencies.replaced(&root, &[]).expect_err("refused");

    assert!(
        err.to_string().contains("overrides names of `mem`"),
        "{err}"
    );
    assert!(
        malformed.contains("`overrides.cells`: `tc_[a`"),
        "{malformed}"
    );
}

#[test]
fn a_dependency_says_where_it_comes_from() {
    let fixture = Fixture::new("sources");
    fixture.dir("vendor/cells");
    let manifest = fixture.file(
        "astli.toml",
        "[dependencies]\n\
         axi = { git = \"https://github.com/pulp-platform/axi.git\", version = \"0.39\" }\n\
         idma = { git = \"https://github.com/pulp-platform/iDMA.git\", rev = \"main\", submodules = true, lfs = true }\n\
         core = { git = \"https://github.com/example/core.git\", version = \"2.1\", submodules = [\"vendor/fpu/\"] }\n\
         cells = { path = \"vendor/cells\", features = [\"asic\"] }\n\
         tech = {}\n",
    );

    let package = Package::read(&manifest).expect("a valid manifest");

    let source = |name: &str| package.manifest.dependencies[name].source.clone();
    let Some(Source::Git {
        url,
        at: At::Version(required),
    }) = source("axi")
    else {
        panic!("a repository at a version: {:?}", source("axi"));
    };
    assert_eq!(url, "https://github.com/pulp-platform/axi.git");
    assert_eq!(required.to_string(), "^0.39");
    assert!(matches!(source("idma"), Some(Source::Git { at: At::Rev(rev), .. }) if rev == "main"));
    assert_eq!(
        source("cells"),
        Some(Source::Path(PathBuf::from("vendor/cells")))
    );
    // Read, and refused once resolved.
    assert_eq!(source("tech"), None);
    let submodules = |name: &str| package.manifest.dependencies[name].takes.submodules.clone();
    assert_eq!(submodules("idma"), Submodules::All);
    assert_eq!(
        submodules("core"),
        Submodules::Paths(["vendor/fpu".to_string()].into())
    );
    assert!(submodules("axi").is_empty());
    assert!(package.manifest.dependencies["idma"].takes.lfs);
    assert!(!package.manifest.dependencies["axi"].takes.lfs);
}

#[test]
fn a_malformed_dependency_is_refused() {
    let fixture = Fixture::new("sources-refused");

    let both = refusal(
        &fixture,
        "[dependencies]\naxi = { git = \"x\", path = \"y\" }\n",
    );
    let neither = refusal(&fixture, "[dependencies]\naxi = { git = \"x\" }\n");
    let loose = refusal(&fixture, "[dependencies]\naxi = { version = \"1\" }\n");
    let missing = refusal(&fixture, "[dependencies]\naxi = { path = \"axi\" }\n");
    let submodules = refusal(
        &fixture,
        "[dependencies]\naxi = { path = \"axi\", submodules = true }\n",
    );
    let lfs = refusal(
        &fixture,
        "[dependencies]\naxi = { path = \"axi\", lfs = true }\n",
    );

    assert!(
        both.contains("`dependencies.axi`: both `git` and `path`"),
        "{both}"
    );
    assert!(neither.contains("needs `version` or `rev`"), "{neither}");
    assert!(loose.contains("`version` and `rev` need `git`"), "{loose}");
    assert!(
        submodules.contains("`dependencies.axi`: `submodules` needs `git`"),
        "{submodules}"
    );
    assert!(
        lfs.contains("`dependencies.axi`: `lfs` needs `git`"),
        "{lfs}"
    );
    assert!(
        missing.contains("`dependencies.axi.path`: `axi` is not a directory"),
        "{missing}"
    );
}

const BENDER: &str = "\
package:
  name: soc
dependencies:
  axi: { git: \"https://github.com/pulp-platform/axi.git\", version: 0.39.8 }
  local: { path: ./local }
";

#[test]
fn without_an_astli_toml_the_bender_manifest_lists_the_dependencies() {
    let fixture = Fixture::new("bender-listed");
    fixture.dir("ip/local");
    fixture.file("ip/Bender.yml", BENDER);

    let package = Package::at(&fixture.path().join("ip")).expect("a package");

    assert!(package.manifest.dependencies.keys().eq(["axi", "local"]));
    assert_eq!(
        package.manifest.dependencies["local"].source,
        Some(Source::Path(PathBuf::from("./local")))
    );
}

#[test]
fn a_table_of_dependencies_replaces_the_bender_manifest() {
    let fixture = Fixture::new("bender-unread");
    fixture.dir("ip/local");
    fixture.file("ip/Bender.yml", BENDER);
    fixture.file("ip/astli.toml", "[fmt]\n");
    let without = Package::at(&fixture.path().join("ip")).expect("a package");
    fixture.file("ip/astli.toml", "[dependencies]\n");
    let with = Package::at(&fixture.path().join("ip")).expect("a package");
    fixture.file("bad/Bender.yml", "dependencies:\n  axi: { git: \"x\" }\n");
    let bad = Package::at(&fixture.path().join("bad")).expect_err("refused");
    fixture.file("neither/astli.toml", "[fmt]\n");
    let neither = Package::at(&fixture.path().join("neither")).expect("a package");

    // An `astli.toml` for other reasons keeps what the `Bender.yml` lists.
    assert!(without.manifest.dependencies.keys().eq(["axi", "local"]));
    assert_eq!(without.manifest.listed_by, ListedBy::Bender);
    assert!(with.manifest.dependencies.is_empty());
    assert_eq!(with.manifest.listed_by, ListedBy::Astli);
    assert_eq!(neither.manifest.listed_by, ListedBy::None);
    assert!(
        matches!(&bad, Error::Manifest(path, _) if path.ends_with("Bender.yml")),
        "{bad}"
    );
}

#[test]
fn the_packages_the_root_pins_are_read() {
    let fixture = Fixture::new("pinned");
    let manifest = fixture.file("astli.toml", "[resolve]\npinned = [\"axi\", \"cells\"]\n");
    let tables = root_at(&manifest).tables;
    let unknown = refusal(&fixture, "[resolve]\npin = [\"axi\"]\n");

    assert_eq!(tables.pinned, ["axi", "cells"]);
    assert!(unknown.contains("unknown field `pin`"), "{unknown}");
}

fn names(dependencies: &Dependencies) -> Vec<&str> {
    (dependencies.packages.iter())
        .map(|dependency| dependency.name.as_str())
        .collect()
}

/// The root at `dir` under `fixture`, with `found`, each a directory beside
/// it named for its package, as resolution would hand them over, selected.
fn selected(
    fixture: &Fixture,
    dir: &str,
    found: &[&str],
    selection: &Selection,
) -> (Package, Dependencies) {
    let root = Package::at(&fixture.path().join(dir)).expect("a package");
    let mut requires = BTreeMap::new();
    let found = (found.iter())
        .map(|name| {
            let package = Package::at(&fixture.path().join(name)).expect("a package");
            let required: Vec<String> = package.manifest.dependencies.keys().cloned().collect();
            requires.insert(name.to_string(), required);
            Dependency {
                name: name.to_string(),
                needs: Vec::new(),
                package: package.as_dependency(),
                walk: Walk::default(),
            }
        })
        .collect();
    let mut dependencies =
        Dependencies::ordered(&root, found, |name| &requires[name]).expect("ordered");
    dependencies.select(&root, selection).expect("a selection");
    (root, dependencies)
}

#[test]
fn a_dependency_a_feature_names_alone_is_in_the_design_only_with_it() {
    let fixture = Fixture::new("optional");
    fixture.file(
        "root/astli.toml",
        "[features]\nsim = { dependencies = [\"models\"] }\n\
         [dependencies]\nmodels = { path = \"../models\" }\ncells = { path = \"../cells\" }\n\
         [dev-dependencies]\nverif = { path = \"../verif\" }\n",
    );
    for name in ["models", "cells", "verif"] {
        fixture.file(&format!("{name}/astli.toml"), "");
    }
    let every = Selection {
        base: Base::All,
        features: Vec::new(),
        tests: true,
    };
    let without = Selection {
        base: Base::None,
        features: Vec::new(),
        tests: false,
    };
    let found = ["models", "cells", "verif"];

    let (_, all) = selected(&fixture, "root", &found, &every);
    let (_, none) = selected(&fixture, "root", &found, &without);

    assert_eq!(names(&all), ["cells", "models", "verif"]);
    assert_eq!(names(&none), ["cells", "verif"]);
}

#[test]
fn defaults_are_off_only_where_every_requirement_turns_them_off() {
    let fixture = Fixture::new("defaults");
    fixture.file(
        "cells/astli.toml",
        "[features]\ndefault = [\"asic\"]\nasic = {}\nfpga = {}\n",
    );
    let design = |axi: &str| {
        fixture.file(
            "root/astli.toml",
            "[dependencies]\naxi = { path = \"../axi\" }\n\
             cells = { path = \"../cells\", default-features = false, features = [\"fpga\"] }\n",
        );
        fixture.file(
            "axi/astli.toml",
            &format!("[dependencies]\ncells = {axi}\n"),
        );
        let (_, dependencies) =
            selected(&fixture, "root", &["axi", "cells"], &Selection::default());
        let cells = &dependencies.packages[0].walk;
        cells.enabled.iter().cloned().collect::<Vec<_>>()
    };

    let off = design("{ path = \"../cells\", default-features = false }");
    let on = design("{ path = \"../cells\" }");

    assert_eq!(off, ["fpga"]);
    assert_eq!(on, ["asic", "fpga"]);
}

#[test]
fn a_dependency_in_both_tables_is_refused() {
    let fixture = Fixture::new("both-tables");
    fixture.dir("axi");

    let err = refusal(
        &fixture,
        "[dependencies]\naxi = { path = \"axi\" }\n[dev-dependencies]\naxi = { path = \"axi\" }\n",
    );

    assert!(
        err.contains("`axi` is in both `dependencies` and `dev-dependencies`"),
        "{err}"
    );
}

#[test]
fn patches_are_read_and_a_walk_stops_at_them() {
    let fixture = Fixture::new("patches");
    fixture.file("astli.toml", "");
    fixture.file("top.sv", "module top;\nendmodule\n");
    fixture.file("work/cells/cells.sv", "module cells;\nendmodule\n");
    let mut patches = Patches::default();
    (patches.0).insert("cells".to_string(), fixture.path().join("work/cells"));

    patches.write(fixture.path()).expect("written");
    let package = found(fixture.path());
    fixture.file(
        ".astli/patch.toml",
        "[patch]\ncells = { path = 'work/cells' }\n",
    );
    let relative = Patches::read(fixture.path()).expect("read");
    fixture.file(
        ".astli/patch.toml",
        "[patch]\ncells = { path = 'nowhere' }\n",
    );
    let missing = Patches::read(fixture.path()).expect_err("refused");

    assert_eq!(relative, patches);
    let walked = (package.walk(&Walk::own(&package, &patches))).expect("walked");
    assert_eq!(walked, [fixture.path().join("top.sv")]);
    assert!(
        missing.to_string().contains("`nowhere` is not a directory"),
        "{missing}"
    );
    assert_eq!(
        std::fs::read_to_string(fixture.path().join(".astli/.gitignore")).expect("written"),
        "*\n"
    );
}

#[test]
fn a_description_selects_the_files_a_manifest_would() {
    let fixture = Fixture::new("described");
    let manifest = fixture.file(
        "root/astli.toml",
        "[described.cells]\nsources = [\"src\", \"src/pmp\"]\n\
         include-dirs = [\"src/include\"]\nexclude = [\"src/fpga/**\"]\n",
    );
    fixture.file("cells/src/rtl/cell.sv", "");
    fixture.file("cells/src/fpga/cell.sv", "");
    fixture.file("cells/src/include/cells/macros.svh", "");
    fixture.file("cells/doc/example.sv", "");
    // Another package, which only a source named inside it reaches.
    fixture.file("cells/src/pmp/Bender.yml", "package:\n  name: pmp\n");
    fixture.file("cells/src/pmp/pmp.sv", "");

    let root = root_at(&manifest);
    let cells = Package::at(&fixture.path().join("cells")).expect("a bare package");
    let described = (cells.clone())
        .described("cells", &root.tables.described["cells"], &manifest)
        .expect("a description");

    assert_eq!(
        described.walk(&own(&described)).expect("a walk"),
        [
            fixture.path().join("cells/src/include/cells/macros.svh"),
            fixture.path().join("cells/src/pmp/pmp.sv"),
            fixture.path().join("cells/src/rtl/cell.sv")
        ]
    );
    assert_eq!(
        described.include_dirs,
        [fixture.path().join("cells/src/include")]
    );
    assert_eq!(cells.walk(&own(&cells)).expect("a walk").len(), 4);
}

#[test]
fn a_description_naming_what_the_dependency_lacks_is_refused() {
    let fixture = Fixture::new("described-missing");
    let manifest = fixture.file(
        "root/astli.toml",
        "[described.cells]\ninclude-dirs = [\"inc\"]\n",
    );
    fixture.file("cells/cell.sv", "");

    let root = root_at(&manifest);
    let cells = Package::at(&fixture.path().join("cells")).expect("a bare package");
    let err = (cells
        .clone()
        .described("cells", &root.tables.described["cells"], &manifest))
    .expect_err("a missing include directory");

    assert!(
        err.to_string()
            .contains("`described.cells.include-dirs`: `inc` is not in `cells`"),
        "{err}"
    );

    fixture.file(
        "cells/.gitmodules",
        "[submodule \"inc\"]\n\tpath = inc\n\turl = ../inc\n",
    );
    let err = (cells.described("cells", &root.tables.described["cells"], &manifest))
        .expect_err("a submodule not checked out");
    assert!(
        err.to_string().contains(
            "`described.cells.include-dirs`: `inc` is in the submodule `inc`, which is not \
             checked out: a requirement of the package with `submodules = [\"inc\"]`"
        ),
        "{err}"
    );
}

#[test]
fn a_descriptions_bad_pattern_is_refused_with_the_manifest() {
    let fixture = Fixture::new("described-pattern");

    let refused = refusal(&fixture, "[described.cells]\nexclude = [\"src/[\"]\n");

    assert!(refused.contains("`described.cells.exclude`"), "{refused}");
}

#[test]
fn an_exclude_matching_none_of_a_checkouts_files_is_found() {
    let fixture = Fixture::new("described-unmatched");
    let manifest = fixture.file(
        "astli.toml",
        "[described.cells]\nexclude = [\"src/fpga/**\", \"src/gone/**\"]\n",
    );
    let root = root_at(&manifest);
    let held = [fixture.path().join("cells/src/fpga/cell.sv")].into();

    let unmatched = root.tables.described["cells"].unmatched(&fixture.path().join("cells"), &held);

    assert_eq!(unmatched, ["src/gone/**"]);
}

#[test]
fn an_exclude_naming_a_directory_matches_the_files_under_it() {
    let fixture = Fixture::new("described-directory");
    let manifest = fixture.file(
        "astli.toml",
        "[described.cells]\nexclude = [\"src/fpga\", \"src/gone\"]\n",
    );
    let root = root_at(&manifest);
    let held = [fixture.path().join("cells/src/fpga/cell.sv")].into();

    let unmatched = root.tables.described["cells"].unmatched(&fixture.path().join("cells"), &held);

    assert_eq!(unmatched, ["src/gone"]);
}

/// The workspace the package `dir` is in.
fn workspace(dir: &Path) -> Result<Option<Workspace>, Error> {
    Workspace::find(&found_root(dir))
}

/// The roots of a workspace's members, relative to its root.
fn member_roots(workspace: &Workspace) -> Vec<String> {
    (workspace.members.iter())
        .map(|it| {
            slashed(
                (it.package.root)
                    .strip_prefix(&workspace.root.package.root)
                    .expect("below the root"),
            )
        })
        .collect()
}

#[test]
fn the_nearest_manifest_holding_a_workspace_is_its_root() {
    let fixture = Fixture::new("workspace");
    fixture.dir(".git");
    fixture.file("astli.toml", "[package]\nname = \"soc\"\n\n[workspace]\n");
    fixture.file("ip/dma/astli.toml", "[package]\nname = \"dma\"\n");
    fixture.file("ip/dma/configs/small/astli.toml", "");
    fixture.file("ip/axi/astli.toml", "[package]\nname = \"axi\"\n");
    fixture.file("ip/cells/cells.sv", "");
    fixture.file(".astli/patch.toml", "");

    let from_root = workspace(fixture.path())
        .expect("found")
        .expect("a workspace");
    let from_member = workspace(&fixture.dir("ip/dma/rtl"))
        .expect("found")
        .expect("a workspace");

    assert_eq!(from_root.root.package.root, fixture.path());
    assert_eq!(from_root.root.package.manifest.name.as_deref(), Some("soc"));
    assert_eq!(
        member_roots(&from_root),
        ["ip/axi", "ip/dma", "ip/dma/configs/small"]
    );
    assert_eq!(from_member.root.package.root, fixture.path());
    assert_eq!(member_roots(&from_member), member_roots(&from_root));
}

#[test]
fn without_the_table_there_is_no_workspace() {
    let fixture = Fixture::new("no-workspace");
    fixture.dir(".git");
    // Never read, so a package below it is found as it would be alone.
    fixture.file("astli.toml", "[package]\nsources = [\"nowhere\"]\n");
    fixture.file("ip/astli.toml", "[package]\nname = \"ip\"\n");

    let ip = workspace(&fixture.dir("ip")).expect("found");

    assert!(ip.is_none(), "{ip:?}");
}

#[test]
fn a_workspace_above_the_repository_is_not_its_own() {
    let fixture = Fixture::new("workspace-above-git");
    fixture.file("astli.toml", "[workspace]\n");
    fixture.dir("repo/.git");
    fixture.file("repo/astli.toml", "");

    let repo = workspace(&fixture.path().join("repo")).expect("found");

    assert!(repo.is_none(), "{repo:?}");
}

#[test]
fn what_the_workspace_excludes_or_ignores_or_another_repository_holds_is_no_member() {
    let fixture = Fixture::new("workspace-excluded");
    fixture.dir(".git");
    fixture.file("astli.toml", "[workspace]\nexclude = [\"vendor/**\"]\n");
    fixture.file("ip/astli.toml", "");
    fixture.file("vendor/ip/astli.toml", "");
    // Excluded, so free to be a workspace of its own.
    fixture.file("vendor/other/astli.toml", "[workspace]\n");
    fixture.file("vendor/other/core/astli.toml", "");
    fixture.file(".gitignore", "build/\n");
    fixture.file("build/out/astli.toml", "");
    fixture.file(".astli/.gitignore", "*\n");
    fixture.file(".astli/patch/axi/astli.toml", "");
    fixture.file("sub/.git", "gitdir: ../.git/modules/sub\n");
    fixture.file("sub/astli.toml", "");

    let root = workspace(fixture.path())
        .expect("found")
        .expect("a workspace");
    let vendored = workspace(&fixture.path().join("vendor/ip")).expect("found");
    let ignored = workspace(&fixture.path().join("build/out")).expect("found");
    let other = workspace(&fixture.path().join("vendor/other/core"))
        .expect("found")
        .expect("a workspace");

    assert_eq!(member_roots(&root), ["ip"]);
    assert!(vendored.is_none(), "{vendored:?}");
    assert!(ignored.is_none(), "{ignored:?}");
    assert_eq!(other.root.package.root, fixture.path().join("vendor/other"));
    assert_eq!(member_roots(&other), ["core"]);
}

#[test]
fn a_workspace_inside_another_is_refused() {
    let fixture = Fixture::new("workspace-nested");
    fixture.dir(".git");
    fixture.file("astli.toml", "[workspace]\n");
    fixture.file("ip/astli.toml", "[workspace]\n");
    fixture.file("ip/core/astli.toml", "");

    // Compared with `/`, which Windows prints as `\`.
    let outer = workspace(fixture.path()).expect_err("refused").to_string();
    let inner = workspace(&fixture.path().join("ip/core"))
        .expect_err("refused")
        .to_string();
    let (outer, inner) = (outer.replace('\\', "/"), inner.replace('\\', "/"));

    for said in [outer, inner] {
        assert!(said.contains("ip/astli.toml"), "{said}");
        assert!(
            said.contains("`[workspace]` inside the workspace at"),
            "{said}"
        );
    }
}

#[test]
fn two_members_of_one_name_are_refused() {
    let fixture = Fixture::new("workspace-names");
    fixture.dir(".git");
    fixture.file("astli.toml", "[package]\nname = \"soc\"\n\n[workspace]\n");
    fixture.file("a/astli.toml", "[package]\nname = \"cells\"\n");
    fixture.file("b/astli.toml", "[package]\nname = \"cells\"\n");
    fixture.file("c/astli.toml", "[package]\nname = \"soc\"\n");

    let said = workspace(fixture.path()).expect_err("refused").to_string();
    // Compared with `/`, which Windows prints as `\`.
    let said = said.replace('\\', "/");

    assert!(said.contains("b/astli.toml"), "{said}");
    assert!(
        said.contains("`cells` is also the name of the package at"),
        "{said}"
    );
}

#[cfg(unix)]
#[test]
fn of_several_directories_the_member_walk_cannot_read_the_first_is_told() {
    use std::os::unix::fs::PermissionsExt;

    let fixture = Fixture::new("workspace-unreadable");
    fixture.dir(".git");
    fixture.file("astli.toml", "[workspace]\n");
    let dirs = ["a", "b", "c"].map(|name| fixture.dir(&format!("ip/{name}")));
    let mode = |dir: &Path, mode: u32| {
        std::fs::set_permissions(dir, std::fs::Permissions::from_mode(mode))
            .expect("permissions to change");
    };
    for dir in &dirs {
        mode(dir, 0o000);
    }
    // A user who reads every directory regardless, as root does, meets none.
    let readable = std::fs::read_dir(&dirs[0]).is_ok();

    let told: Vec<String> = (0..4)
        .map(|_| match workspace(fixture.path()) {
            Ok(_) => String::new(),
            Err(err) => err.to_string().replace('\\', "/"),
        })
        .collect();
    for dir in &dirs {
        mode(dir, 0o755);
    }

    if readable {
        return;
    }
    assert!(told[0].contains("ip/a"), "{told:?}");
    assert!(told.iter().all(|it| *it == told[0]), "{told:?}");
}

#[test]
fn members_names_the_members_by_path_and_pattern_and_reads_no_more() {
    let fixture = Fixture::new("workspace-members");
    fixture.dir(".git");
    fixture.file(
        "astli.toml",
        "[workspace]\nmembers = [\"ip/*\", \"./chip/top/\", \"ip/{mem,io}/*\", \"lib/**/core\", \"later/*\", \".\"]\n\
         exclude = [\"ip/mem\", \"ip/io\", \"ip/vendor\"]\n",
    );
    fixture.file("ip/a/astli.toml", "[package]\nname = \"a\"\n");
    fixture.file("ip/README.md", "");
    // Excluded, but not what is named below it.
    fixture.file("ip/mem/pkg/astli.toml", "");
    fixture.file("ip/vendor/astli.toml", "");
    // The list says what it means: neither ignored nor another repository
    // leaves a listed directory out.
    fixture.file(".gitignore", "ip/b/\n");
    fixture.file("ip/b/astli.toml", "");
    fixture.file("ip/c/.git", "gitdir: ../../.git/modules/c\n");
    fixture.file("ip/c/astli.toml", "");
    fixture.file("chip/top/astli.toml", "");
    fixture.file("lib/x/y/core/astli.toml", "");
    fixture.file("lib/core/astli.toml", "");
    // Not listed, so a package of its own, a workspace of its own too.
    fixture.file("ip/a/sub/astli.toml", "");
    fixture.file("tools/astli.toml", "[workspace]\n");
    fixture.file(".astli/patch/a/astli.toml", "");

    let root = workspace(fixture.path())
        .expect("found")
        .expect("a workspace");
    let member = workspace(&fixture.path().join("lib/x/y/core"))
        .expect("found")
        .expect("a workspace");
    let unlisted = workspace(&fixture.path().join("ip/a/sub")).expect("found");
    let excluded = workspace(&fixture.path().join("ip/vendor")).expect("found");
    let tools = workspace(&fixture.path().join("tools"))
        .expect("found")
        .expect("a workspace of its own");

    assert_eq!(
        member_roots(&root),
        [
            "chip/top",
            "ip/a",
            "ip/b",
            "ip/c",
            "ip/mem/pkg",
            "lib/core",
            "lib/x/y/core"
        ]
    );
    assert_eq!(member_roots(&member), member_roots(&root));
    assert!(unlisted.is_none(), "{unlisted:?}");
    assert!(excluded.is_none(), "{excluded:?}");
    assert_eq!(tools.root.package.root, fixture.path().join("tools"));
}

#[test]
fn a_member_named_without_a_manifest_or_a_path_to_nothing_is_refused() {
    let fixture = Fixture::new("workspace-members-missing");
    fixture.dir(".git");
    fixture.file("ip/a/astli.toml", "");
    fixture.file("ip/b/b.sv", "");
    let refused = |members: &str| {
        fixture.file(
            "astli.toml",
            &format!("[workspace]\nmembers = [{members}]\n"),
        );
        let said = workspace(&fixture.path().join("ip/a")).expect_err("refused");
        // Compared with `/`, which Windows prints as `\`.
        said.to_string().replace('\\', "/")
    };

    let unwritten = refused("\"ip/*\"");
    let nowhere = refused("\"ip/a\", \"ip/c\"");
    let file = refused("\"ip/a\", \"ip/b/b.sv\"");
    let inner = refused("\"ip/a\", \"ip/a/..\"");

    assert!(
        unwritten.contains("`workspace.members`: `ip/*`: names `ip/b`, which holds no astli.toml"),
        "{unwritten}"
    );
    assert!(
        nowhere.contains("`workspace.members`: `ip/c`: names no directory"),
        "{nowhere}"
    );
    assert!(
        file.contains("`workspace.members`: `ip/b/b.sv`: names no directory"),
        "{file}"
    );
    assert!(inner.contains("leaves the workspace root"), "{inner}");
}

#[test]
fn a_workspace_or_a_name_among_listed_members_is_refused() {
    let fixture = Fixture::new("workspace-members-nested");
    fixture.dir(".git");
    fixture.file("astli.toml", "[workspace]\nmembers = [\"ip/*\"]\n");
    fixture.file("ip/a/astli.toml", "[package]\nname = \"a\"\n");
    fixture.file("ip/b/astli.toml", "[package]\nname = \"a\"\n");
    let twice = workspace(fixture.path()).expect_err("refused").to_string();
    fixture.file("ip/b/astli.toml", "[workspace]\n");
    fixture.file("ip/b/core/astli.toml", "");
    let nested = workspace(&fixture.path().join("ip/b/core"))
        .expect_err("refused")
        .to_string();

    assert!(
        twice.contains("`a` is also the name of the package at"),
        "{twice}"
    );
    assert!(
        nested.contains("`[workspace]` inside the workspace at"),
        "{nested}"
    );
}
