//! What each stage returns, as the page reads it, for a small input.

use astli_wasm::{Stage, call};
use expect_test::{Expect, expect};

/// The files `files` names, each a path and its text, as the page sends
/// them.
fn files(files: &[(&str, &str)]) -> String {
    let list: Vec<serde_json::Value> = (files.iter())
        .map(|(path, text)| serde_json::json!({ "path": path, "text": text }))
        .collect();
    serde_json::to_string(&list).unwrap()
}

/// Checks what `stage` returns for the first of `given`, indented.
fn check(stage: Stage, given: &[(&str, &str)], expected: Expect) {
    let json = call(stage, &files(given), given[0].0, "").unwrap();
    let value: serde_json::Value = serde_json::from_str(&json).unwrap();
    expected.assert_eq(&serde_json::to_string_pretty(&value).unwrap());
}

#[test]
fn tokens_count_utf16() {
    // `é` is two bytes and one UTF-16 unit, so `wire` starts at 5, not 6.
    check(
        Stage::Tokens,
        &[("top.sv", "// é\nwire")],
        expect![[r#"
            {
              "diagnostics": [],
              "tokens": [
                {
                  "end": 4,
                  "kind": "LINE_COMMENT",
                  "start": 0,
                  "trivia": true
                },
                {
                  "end": 5,
                  "kind": "WHITESPACE",
                  "start": 4,
                  "trivia": true
                },
                {
                  "end": 9,
                  "kind": "WIRE_KW",
                  "start": 5,
                  "trivia": false
                },
                {
                  "end": 9,
                  "kind": "EOF",
                  "start": 9,
                  "trivia": false
                }
              ]
            }"#]],
    );
}

#[test]
fn preprocess_follows_include_by_suffix() {
    check(
        Stage::Preprocess,
        &[
            ("top.sv", "`include \"defs.svh\"\n`W"),
            ("inc/defs.svh", "`define W 8\n"),
        ],
        expect![[r#"
            {
              "diagnostics": [],
              "skipped": [],
              "text": "\n\n8",
              "tokens": [
                {
                  "end": 1,
                  "from": {
                    "end": 12,
                    "path": "inc/defs.svh",
                    "start": 11
                  },
                  "kind": "WHITESPACE",
                  "spelled": null,
                  "start": 0
                },
                {
                  "end": 2,
                  "from": {
                    "end": 20,
                    "path": "top.sv",
                    "start": 19
                  },
                  "kind": "WHITESPACE",
                  "spelled": null,
                  "start": 1
                },
                {
                  "end": 3,
                  "from": {
                    "end": 22,
                    "path": "top.sv",
                    "start": 20
                  },
                  "kind": "INT_LITERAL",
                  "spelled": {
                    "end": 11,
                    "path": "inc/defs.svh",
                    "start": 10
                  },
                  "start": 2
                }
              ]
            }"#]],
    );
}

#[test]
fn preprocess_reports_with_the_call() {
    check(
        Stage::Preprocess,
        &[("top.sv", "`define BAD `NOPE\nwire `BAD;\n")],
        expect![[r#"
            {
              "diagnostics": [
                {
                  "code": "undefined-macro",
                  "end": 27,
                  "expansion": [
                    {
                      "end": 27,
                      "macro": "`BAD",
                      "path": "top.sv",
                      "start": 23
                    }
                  ],
                  "fix": [],
                  "help": [],
                  "included_from": [],
                  "label": "not defined here",
                  "labels": [],
                  "message": "`NOPE is not defined",
                  "notes": [
                    "the reference stands as written"
                  ],
                  "path": "top.sv",
                  "severity": "error",
                  "spelled": {
                    "end": 17,
                    "path": "top.sv",
                    "start": 12
                  },
                  "start": 23
                }
              ],
              "skipped": [],
              "text": "\nwire `NOPE;\n",
              "tokens": [
                {
                  "end": 1,
                  "from": {
                    "end": 18,
                    "path": "top.sv",
                    "start": 17
                  },
                  "kind": "WHITESPACE",
                  "spelled": null,
                  "start": 0
                },
                {
                  "end": 5,
                  "from": {
                    "end": 22,
                    "path": "top.sv",
                    "start": 18
                  },
                  "kind": "WIRE_KW",
                  "spelled": null,
                  "start": 1
                },
                {
                  "end": 6,
                  "from": {
                    "end": 23,
                    "path": "top.sv",
                    "start": 22
                  },
                  "kind": "WHITESPACE",
                  "spelled": null,
                  "start": 5
                },
                {
                  "end": 11,
                  "from": {
                    "end": 27,
                    "path": "top.sv",
                    "start": 23
                  },
                  "kind": "TICK_IDENT",
                  "spelled": {
                    "end": 17,
                    "path": "top.sv",
                    "start": 12
                  },
                  "start": 6
                },
                {
                  "end": 12,
                  "from": {
                    "end": 28,
                    "path": "top.sv",
                    "start": 27
                  },
                  "kind": "SEMICOLON",
                  "spelled": null,
                  "start": 11
                },
                {
                  "end": 13,
                  "from": {
                    "end": 29,
                    "path": "top.sv",
                    "start": 28
                  },
                  "kind": "WHITESPACE",
                  "spelled": null,
                  "start": 12
                }
              ]
            }"#]],
    );
}

#[test]
fn tree_nests_tokens_in_nodes() {
    check(
        Stage::Tree,
        &[("top.sv", "module m;\nendmodule\n")],
        expect![[r#"
        {
          "diagnostics": [],
          "root": {
            "children": [
              {
                "children": [
                  {
                    "end": 6,
                    "kind": "MODULE_KW",
                    "start": 0
                  },
                  {
                    "end": 7,
                    "kind": "WHITESPACE",
                    "start": 6
                  },
                  {
                    "end": 8,
                    "kind": "IDENT",
                    "start": 7
                  },
                  {
                    "end": 9,
                    "kind": "SEMICOLON",
                    "start": 8
                  },
                  {
                    "end": 10,
                    "kind": "WHITESPACE",
                    "start": 9
                  },
                  {
                    "end": 19,
                    "kind": "ENDMODULE_KW",
                    "start": 10
                  }
                ],
                "end": 19,
                "kind": "MODULE_DECL",
                "start": 0
              },
              {
                "end": 20,
                "kind": "WHITESPACE",
                "start": 19
              }
            ],
            "end": 20,
            "kind": "SOURCE_FILE",
            "start": 0
          }
        }"#]],
    );
}

#[test]
fn format_writes_the_file() {
    check(
        Stage::Format,
        &[("top.sv", "module m;wire w;endmodule\n")],
        expect![[r#"
            {
              "diagnostics": [],
              "refusal": null,
              "text": "module m;\n  wire w;\nendmodule\n"
            }"#]],
    );
}

#[test]
fn lint_names_each_rule() {
    check(
        Stage::Lint,
        &[(
            "top.sv",
            "module m;\n  always_comb begin\n    case (s)\n      0: y = 1;\n    endcase\n  end\nendmodule\n",
        )],
        expect![[r#"
            {
              "diagnostics": [
                {
                  "code": "module-filename",
                  "end": 8,
                  "expansion": [],
                  "fix": [],
                  "help": [],
                  "included_from": [],
                  "label": "rename the file or the module",
                  "labels": [],
                  "message": "no module is named `top`, as the file is",
                  "notes": [],
                  "path": "top.sv",
                  "severity": "warning",
                  "spelled": null,
                  "start": 7
                },
                {
                  "code": "case-missing-default",
                  "end": 38,
                  "expansion": [],
                  "fix": [],
                  "help": [],
                  "included_from": [],
                  "label": "add `default:`, or make it `unique case` if no other value occurs",
                  "labels": [],
                  "message": "`case` without a `default` item",
                  "notes": [
                    "a value no item matches leaves what the `case` assigns unchanged, which in combinational logic is a latch"
                  ],
                  "path": "top.sv",
                  "severity": "warning",
                  "spelled": null,
                  "start": 34
                }
              ],
              "refused": null,
              "top": null,
              "tops": [
                "m"
              ]
            }"#]],
    );
}

#[test]
fn input_that_is_not_files_fails() {
    let refused = |files: &str, file: &str| call(Stage::Tree, files, file, "").unwrap_err();
    expect!["the files: invalid type: map, expected a sequence at line 1 column 0"]
        .assert_eq(&refused("{}", "top.sv"));
    expect!["other.sv: no such file among the files"]
        .assert_eq(&refused(&files(&[("top.sv", "")]), "other.sv"));
}

/// A design of two units, a header, and a unit that only declares a name
/// another declares too.
const DESIGN: &[(&str, &str)] = &[
    (
        "top.sv",
        "`include \"defs.svh\"
module top;
  logic [`W-1:0] q;
  leaf #(.N(4)) u_leaf (.o(q));
  assign q = '0;
  missing u_missing ();
  for (genvar i = 0; i < 2; i++) begin : g
    leaf #(.N(i + 1)) u (.o());
  end
endmodule
",
    ),
    (
        "leaf.sv",
        "module leaf #(parameter int N = 1) (output logic [3:0] o);
  assign o = N;
  assign o = undeclared_x;
endmodule
module twice; endmodule
",
    ),
    ("other.sv", "module twice; endmodule\n"),
    ("defs.svh", "`define W 4\n"),
];

/// What a stage returns of `file` in the design from `top`, with each
/// diagnostic on a line, as `--diag short` writes it but at an offset: the
/// rest of the shape is the file stages' to check.
fn check_design(stage: Stage, file: &str, top: &str, expected: Expect) {
    check_in(DESIGN, stage, file, top, expected);
}

/// [`check_design`] of the design `given` makes.
fn check_in(given: &[(&str, &str)], stage: Stage, file: &str, top: &str, expected: Expect) {
    let json = call(stage, &files(given), file, top).unwrap();
    let mut value: serde_json::Value = serde_json::from_str(&json).unwrap();
    let found = value
        .as_object_mut()
        .unwrap()
        .remove("diagnostics")
        .unwrap();
    let lines: Vec<String> = (found.as_array().unwrap().iter())
        .map(|it| {
            format!(
                "{}@{}: {}[{}]: {}",
                it["path"].as_str().unwrap(),
                it["start"],
                it["severity"].as_str().unwrap(),
                it["code"].as_str().unwrap(),
                it["message"].as_str().unwrap(),
            )
        })
        .collect();
    let rest = serde_json::to_string_pretty(&value).unwrap();
    expected.assert_eq(&format!("{rest}\n{}", lines.join("\n")));
}

#[test]
fn check_reads_every_unit_without_a_top() {
    check_design(
        Stage::Check,
        "",
        "",
        expect![[r#"
        {
          "refused": null,
          "top": null,
          "tops": [
            "top",
            "twice"
          ]
        }
        leaf.sv@119: warning[declared-twice]: `twice` is declared 2 times and used nowhere
        top.sv@93: warning[multiple-drivers]: `q` is driven by instance `u_leaf` and by a continuous assignment
        top.sv@103: error[unknown-definition]: no module, interface or program is called `missing`
        leaf.sv@84: warning[multiple-drivers]: `o` is driven by a continuous assignment and by a continuous assignment
        leaf.sv@88: error[undeclared-name]: `undeclared_x` is not declared"#]],
    );
}

#[test]
fn check_from_a_top_reports_what_it_reaches() {
    check_design(
        Stage::Check,
        "",
        "top",
        expect![[r#"
        {
          "refused": null,
          "top": "top",
          "tops": [
            "top",
            "twice"
          ]
        }
        leaf.sv@119: warning[declared-twice]: `twice` is declared 2 times and used nowhere
        top.sv@93: error[multiple-drivers]: `q` is driven by instance `u_leaf` and by a continuous assignment
        top.sv@103: error[unknown-definition]: no module, interface or program is called `missing`
        leaf.sv@84: error[multiple-drivers]: `o` is driven by a continuous assignment and by a continuous assignment
        leaf.sv@88: error[undeclared-name]: `undeclared_x` is not declared"#]],
    );
}

#[test]
fn check_refuses_a_top_nothing_declares() {
    check_design(
        Stage::Check,
        "",
        "nope",
        expect![[r#"
        {
          "refused": "no file declares the top `nope`",
          "top": "nope",
          "tops": [
            "top",
            "twice"
          ]
        }
    "#]],
    );
}

#[test]
fn elab_builds_from_the_first_candidate() {
    check_design(
        Stage::Elab,
        "",
        "",
        expect![[r#"
            {
              "design": {
                "bodies": [
                  {
                    "children": [
                      {
                        "at": {
                          "end": 74,
                          "path": "top.sv",
                          "start": 68
                        },
                        "body": 1,
                        "connections": [
                          {
                            "port": "o",
                            "text": "q"
                          }
                        ],
                        "definition": "leaf",
                        "dims": [],
                        "kind": "instance",
                        "name": "u_leaf"
                      },
                      {
                        "at": {
                          "end": 120,
                          "path": "top.sv",
                          "start": 111
                        },
                        "definition": "missing",
                        "kind": "missing",
                        "name": "u_missing"
                      },
                      {
                        "children": [
                          {
                            "at": {
                              "end": 191,
                              "path": "top.sv",
                              "start": 190
                            },
                            "body": 2,
                            "connections": [],
                            "definition": "leaf",
                            "dims": [],
                            "kind": "instance",
                            "name": "u"
                          }
                        ],
                        "kind": "block",
                        "name": "g[0]"
                      },
                      {
                        "children": [
                          {
                            "at": {
                              "end": 191,
                              "path": "top.sv",
                              "start": 190
                            },
                            "body": 3,
                            "connections": [],
                            "definition": "leaf",
                            "dims": [],
                            "kind": "instance",
                            "name": "u"
                          }
                        ],
                        "kind": "block",
                        "name": "g[1]"
                      }
                    ],
                    "definition": {
                      "at": {
                        "end": 30,
                        "path": "top.sv",
                        "start": 27
                      },
                      "extern": false,
                      "keyword": "module",
                      "name": "top",
                      "parameters": [],
                      "ports": []
                    }
                  },
                  {
                    "children": [],
                    "definition": {
                      "at": {
                        "end": 11,
                        "path": "leaf.sv",
                        "start": 7
                      },
                      "extern": false,
                      "keyword": "module",
                      "name": "leaf",
                      "parameters": [
                        {
                          "default": false,
                          "kind": "value",
                          "local": false,
                          "name": "N",
                          "type": "bit signed [31:0]",
                          "value": "32'sd4"
                        }
                      ],
                      "ports": [
                        {
                          "direction": "output",
                          "interface": false,
                          "name": "o",
                          "type": "logic [3:0]",
                          "width": 4
                        }
                      ]
                    }
                  },
                  {
                    "children": [],
                    "definition": {
                      "at": {
                        "end": 11,
                        "path": "leaf.sv",
                        "start": 7
                      },
                      "extern": false,
                      "keyword": "module",
                      "name": "leaf",
                      "parameters": [
                        {
                          "default": true,
                          "kind": "value",
                          "local": false,
                          "name": "N",
                          "type": "bit signed [31:0]",
                          "value": "32'sd1"
                        }
                      ],
                      "ports": [
                        {
                          "direction": "output",
                          "interface": false,
                          "name": "o",
                          "type": "logic [3:0]",
                          "width": 4
                        }
                      ]
                    }
                  },
                  {
                    "children": [],
                    "definition": {
                      "at": {
                        "end": 11,
                        "path": "leaf.sv",
                        "start": 7
                      },
                      "extern": false,
                      "keyword": "module",
                      "name": "leaf",
                      "parameters": [
                        {
                          "default": false,
                          "kind": "value",
                          "local": false,
                          "name": "N",
                          "type": "bit signed [31:0]",
                          "value": "32'sd2"
                        }
                      ],
                      "ports": [
                        {
                          "direction": "output",
                          "interface": false,
                          "name": "o",
                          "type": "logic [3:0]",
                          "width": 4
                        }
                      ]
                    }
                  }
                ],
                "tops": [
                  0
                ]
              },
              "refused": null,
              "top": "top",
              "tops": [
                "top",
                "twice"
              ],
              "tree": "top\n  u_leaf: leaf #(N = 32'sd4)\n  u_missing: missing, declared nowhere\n  g[0]\n    u: leaf #(N = 32'sd1)\n  g[1]\n    u: leaf #(N = 32'sd2)\n"
            }
        "#]],
    );
}

#[test]
fn lint_reads_the_design_a_unit_is_in() {
    check_design(
        Stage::Lint,
        "top.sv",
        "",
        expect![[r#"
            {
              "refused": null,
              "top": null,
              "tops": [
                "top",
                "twice"
              ]
            }
            top.sv@49: warning[unused-signal]: signal `q` is never read
            top.sv@166: warning[generate-label-prefix]: generate block `g` does not start with `gen_` or `g_`"#]],
    );
}

/// A top that builds a module at a width its default does not, and a
/// module no top builds.
const BUILT: &[(&str, &str)] = &[
    (
        "top.sv",
        "module top (input logic [15:0] a_i, output logic [3:0] y_o);
  narrow #(.W(16)) u_narrow (.a_i, .y_o);
endmodule
",
    ),
    (
        "narrow.sv",
        "module narrow #(parameter int W = 4) (input logic [W-1:0] a_i, output logic [3:0] y_o);
  assign y_o = a_i;
endmodule
",
    ),
    ("spare.sv", "module spare;\n  logic s;\nendmodule\n"),
];

#[test]
fn lint_from_a_top_reads_what_it_builds() {
    check_in(
        BUILT,
        Stage::Lint,
        "narrow.sv",
        "top",
        expect![[r#"
        {
          "refused": null,
          "top": "top",
          "tops": [
            "top",
            "spare"
          ]
        }
        narrow.sv@103: warning[width-trunc]: `a_i` is 16 bits wide, and is truncated to the 4 of `y_o`"#]],
    );
    check_in(
        BUILT,
        Stage::Lint,
        "narrow.sv",
        "",
        expect![[r#"
        {
          "refused": null,
          "top": null,
          "tops": [
            "top",
            "spare"
          ]
        }
    "#]],
    );
}

#[test]
fn lint_from_a_top_judges_only_what_it_reaches() {
    check_in(
        BUILT,
        Stage::Lint,
        "spare.sv",
        "top",
        expect![[r#"
        {
          "refused": null,
          "top": "top",
          "tops": [
            "top",
            "spare"
          ]
        }
    "#]],
    );
    check_in(
        BUILT,
        Stage::Lint,
        "spare.sv",
        "",
        expect![[r#"
        {
          "refused": null,
          "top": null,
          "tops": [
            "top",
            "spare"
          ]
        }
        spare.sv@22: warning[unused-signal]: signal `s` is never read"#]],
    );
}

#[test]
fn lint_from_an_unknown_top_refuses_the_design() {
    check_in(
        BUILT,
        Stage::Lint,
        "spare.sv",
        "nope",
        expect![[r#"
        {
          "refused": "no file declares the top `nope`",
          "top": "nope",
          "tops": [
            "top",
            "spare"
          ]
        }
    "#]],
    );
}
