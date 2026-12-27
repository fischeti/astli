//! The benchmark designs of `rtl-bench/`, which is gitignored and fetched by
//! `scripts/fetch-corpus.sh`. As with [`corpus`](crate::corpus), a test that
//! finds them missing says so and passes.

use std::path::{Path, PathBuf};

/// A variant of a design, in SystemVerilog or Verilog.
pub struct Variant {
    /// `<design>.<variant>`.
    pub id: String,
    pub design: String,
    pub top: String,
    /// Its `filelist.f`, from the root of the package: the files, include
    /// directories and defines, each path relative to it.
    pub filelist: PathBuf,
    /// What it sets of the top's parameters.
    pub parameters: Vec<(String, String)>,
    /// Whether its files are one compilation unit.
    pub single_unit: bool,
}

/// What a filelist names, each path joined to its directory.
#[derive(Default)]
pub struct Listed {
    pub files: Vec<PathBuf>,
    pub include_dirs: Vec<PathBuf>,
    /// Each macro and its body.
    pub defines: Vec<(String, String)>,
}

/// Where `rtl-bench/` is, and its variants, in the order of its manifest;
/// `None` if it was never fetched.
pub fn variants() -> Option<(PathBuf, Vec<Variant>)> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../rtl-bench");
    let Ok(manifest) = std::fs::read_to_string(root.join("MANIFEST.toml")) else {
        eprintln!("skipping: run scripts/fetch-corpus.sh to populate rtl-bench/");
        return None;
    };
    let manifest: toml::Table = manifest.parse().expect("MANIFEST.toml parses");
    let text = |value: &toml::Value| value.as_str().expect("a string").to_owned();
    let variants: Vec<Variant> = (manifest["variant"].as_array().expect("[[variant]]").iter())
        .filter(|it| {
            let language = text(&it["language"]);
            language.starts_with("sv-") || language.starts_with("verilog-")
        })
        .map(|it| Variant {
            id: text(&it["id"]),
            design: text(&it["design"]),
            top: text(&it["top"]),
            filelist: Path::new(&text(&it["synthesis_files"])).with_file_name("filelist.f"),
            parameters: (it["parameters"].as_table().expect("a table").iter())
                .map(|(name, value)| (name.clone(), text(value)))
                .collect(),
            single_unit: it["single_unit"].as_bool().expect("a boolean"),
        })
        .collect();
    assert!(
        !variants.is_empty(),
        "no SystemVerilog variant in MANIFEST.toml"
    );
    let root = root.canonicalize().expect("it was just read from");
    Some((root, variants))
}

impl Variant {
    /// What its filelist names, `root` being the package's.
    pub fn listed(&self, root: &Path) -> Listed {
        let filelist = root.join(&self.filelist);
        let text = std::fs::read_to_string(&filelist)
            .expect("scripts/fetch-corpus.sh writes each variant a filelist.f");
        // Its design's directory, which its paths go up to: named without
        // the `..`, so that two variants name a file they share alike.
        let design = (filelist.ancestors().nth(3)).expect("<design>/variants/<variant>/");
        let path =
            |it: &str| design.join(it.strip_prefix("../../").expect("a path from the design"));
        let mut listed = Listed::default();
        for line in text.lines() {
            if let Some(dir) = line.strip_prefix("+incdir+") {
                listed.include_dirs.push(path(dir));
            } else if let Some(define) = line.strip_prefix("+define+") {
                let (name, body) = define.split_once('=').expect("<name>=<body>");
                listed.defines.push((name.to_owned(), body.to_owned()));
            } else {
                listed.files.push(path(line));
            }
        }
        listed
    }
}
