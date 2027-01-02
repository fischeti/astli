//! `elab`, and the parameters a top table sets.

use crate::support::*;

/// A package whose bench `tb_cut` refuses to elaborate without a cut, and
/// passes its count to a `cut` whose port is that wide, with tables
/// building it with none and with three.
fn cuts(fixture: &Fixture) {
    fixture.file(
        "astli.toml",
        "[top.tb_cut_0]\ntop = 'tb_cut'\nparams = { NumCuts = 0 }\n\n\
         [top.tb_cut_3]\ntop = 'tb_cut'\nparams = { NumCuts = 3, Name = 'three \"cuts\"' }\n",
    );
    fixture.file(
        "tb/tb_cut.sv",
        "module cut #(parameter int N = 1) (input logic [N:0] a_i);\nendmodule\n\
         module tb_cut #(\n\
         \x20 parameter int unsigned NumCuts = 1,\n\
         \x20 parameter string Name = \"one\",\n\
         \x20 parameter type T = logic,\n\
         \x20 localparam int Width = 4\n\
         );\n\
         \x20 logic [1:0] a;\n\
         \x20 if (NumCuts == 0) begin : gen_none\n\
         \x20   $error(\"no cuts\");\n\
         \x20 end\n\
         \x20 initial $display(\"%s\", Name);\n\
         \x20 cut #(.N(NumCuts)) u_cut (.a_i(a));\n\
         endmodule\n",
    );
}

#[test]
fn a_top_table_sets_its_tops_parameters() {
    let fixture = Fixture::new("top-table-params");
    cuts(&fixture);
    let check = |args: &[&str]| driver(&fixture).args([&["check"], args].concat());

    let none = check(&["--top", "tb_cut_0"]);
    let three = check(&["--top", "tb_cut_3"]);
    let both = check(&["--top", "tb_cut_0", "--top", "tb_cut_3"]);
    // A flag's value wins over the table's.
    let flagged = check(&["--top", "tb_cut_0", "-G", "NumCuts=2"]);
    // A flag one top declares is that top's.
    let one_declares = check(&["--top", "tb_cut_3", "--top", "cut", "-G", "N=2"]);
    let lint = driver(&fixture).args(["lint", "--top", "tb_cut_3"]);
    let tree = driver(&fixture).args([
        "elab",
        "tb/tb_cut.sv",
        "--top",
        "tb_cut",
        "-G",
        "NumCuts=-1",
        "-G",
        "Name=\"x\"",
    ]);

    assert!(!none.status.success());
    assert!(stderr(&none).contains("no cuts"), "{}", stderr(&none));
    assert!(three.status.success(), "{}", stderr(&three));
    // Each table builds the one module its own way.
    assert!(!both.status.success());
    assert_eq!(
        stderr(&both).matches("Error: no cuts").count(),
        1,
        "{}",
        stderr(&both)
    );
    assert!(flagged.status.success(), "{}", stderr(&flagged));
    assert!(one_declares.status.success(), "{}", stderr(&one_declares));
    assert!(
        stderr(&lint).contains("[width-expand]") && stderr(&lint).contains("as built in `tb_cut`"),
        "{}",
        stderr(&lint)
    );
    assert!(tree.status.success(), "{}", stderr(&tree));
    assert_eq!(
        stdout(&tree),
        "tb_cut #(NumCuts = 32'd4294967295, Name = \"x\", T = logic, Width = 32'sd4)\n  \
         u_cut: cut #(N = -32'sd1)\n"
    );
}

#[test]
fn elab_writes_the_design_as_json() {
    let fixture = Fixture::new("elab-json");
    fixture.file(
        "d.sv",
        "interface bus_if #(parameter int W = 8) (input logic clk);\nendinterface\n\
         module leaf #(parameter int W = 1, parameter type T = logic, localparam int Twice = W * 2) (\n\
         \x20 input logic [W-1:0] a,\n\
         \x20 output T y,\n\
         \x20 bus_if bus\n\
         );\n\
         \x20 localparam int Inner = Twice + 1;\n\
         endmodule\n\
         module top (input logic clk);\n\
         \x20 logic [3:0] a;\n\
         \x20 logic y;\n\
         \x20 bus_if #(.W(4)) u_bus (.clk);\n\
         \x20 leaf #(.W(4)) u_arr [1:0] (.*);\n\
         \x20 for (genvar i = 0; i < 1; i++) begin : g_lane\n\
         \x20   leaf u_lane (a[i], y, u_bus);\n\
         \x20 end\n\
         \x20 if (Unknown) begin : g_maybe\n\
         \x20 end\n\
         \x20 and u_and (y, clk, clk);\n\
         \x20 absent u_absent ();\n\
         endmodule\n",
    );

    // The same design as a graph: each body once, its blocks and the
    // interface it holds flattened into it.
    let graph = driver(&fixture).args(["elab", "d.sv", "--top", "top", "--ir"]);
    let graph = stdout(&graph);
    assert_eq!(graph.matches("module leaf at ").count(), 2, "{graph}");
    assert!(
        graph.contains("instance g_lane[0].u_lane: leaf at "),
        "{graph}"
    );
    assert!(graph.contains("opaque: gate at d.sv:"), "{graph}");
    assert!(!graph.contains("module bus_if"), "{graph}");

    // As Verilog it is short of the module that holds what does not lower,
    // which is an error.
    let verilog = driver(&fixture).args(["elab", "d.sv", "--top", "top", "--verilog"]);
    assert!(!verilog.status.success());
    expect_test::expect![[r#"
        module leaf (
          input wire [3:0] a,
          output wire y
        );
        endmodule

        module leaf_1 (
          input wire a,
          output wire y,
          inout wire \bus.clk 
        );
        endmodule
    "#]]
    .assert_eq(&stdout(&verilog));
    let said = stderr(&verilog);
    for expected in [
        "[unsupported-construct] Error: astli does not lower a gate to hardware",
        "[not-printed] Error: what `absent` is, is not known",
        "so `top` is not written",
        "error: 1 of 3 modules has what cannot be written as Verilog",
    ] {
        assert!(said.contains(expected), "{expected}: {said}");
    }

    let output = driver(&fixture).args(["elab", "d.sv", "--top", "top", "--json"]);

    // The design is written whatever the files hold, and that it may
    // change is said beside it.
    assert!(
        stderr(&output).contains("note: `astli elab` is a preview"),
        "{}",
        stderr(&output)
    );
    expect_test::expect![[r#"
        {
          "tops": [{"name": "top", "definition": "top", "body": 0}],
          "bodies": [
            {
              "id": 0,
              "definition": "top",
              "keyword": "module",
              "path": "d.sv",
              "line": 10,
              "extern": false,
              "parameters": [],
              "ports": [
                {"name": "clk", "interface": false, "direction": "input", "type": "logic", "width": 1}
              ],
              "children": [
                {
                  "kind": "instance",
                  "name": "u_bus",
                  "definition": "bus_if",
                  "body": 1,
                  "dims": [],
                  "path": "d.sv",
                  "line": 13,
                  "connections": [{"port": "clk", "text": "clk"}]
                },
                {
                  "kind": "instance",
                  "name": "u_arr",
                  "definition": "leaf",
                  "body": 2,
                  "dims": [[1, 0]],
                  "path": "d.sv",
                  "line": 14,
                  "connections": [
                    {"port": "a", "text": "a"},
                    {"port": "y", "text": "y"},
                    {"port": "bus", "text": null}
                  ]
                },
                {
                  "kind": "block",
                  "name": "g_lane[0]",
                  "children": [
                    {
                      "kind": "instance",
                      "name": "u_lane",
                      "definition": "leaf",
                      "body": 3,
                      "dims": [],
                      "path": "d.sv",
                      "line": 16,
                      "connections": [
                        {"port": "a", "text": "a[i]"},
                        {"port": "y", "text": "y"},
                        {"port": "bus", "text": "u_bus"}
                      ]
                    }
                  ]
                },
                {"kind": "undecided", "name": "g_maybe"},
                {"kind": "gate", "name": "u_and", "gate": "and", "path": "d.sv", "line": 20},
                {"kind": "missing", "name": "u_absent", "definition": "absent", "path": "d.sv", "line": 21}
              ]
            },
            {
              "id": 1,
              "definition": "bus_if",
              "keyword": "interface",
              "path": "d.sv",
              "line": 1,
              "extern": false,
              "parameters": [
                {
                  "name": "W",
                  "local": false,
                  "kind": "value",
                  "type": "bit signed [31:0]",
                  "value": "32'sd4",
                  "integer": 4,
                  "parts": null,
                  "default": false
                }
              ],
              "ports": [
                {"name": "clk", "interface": false, "direction": "input", "type": "logic", "width": 1}
              ],
              "children": []
            },
            {
              "id": 2,
              "definition": "leaf",
              "keyword": "module",
              "path": "d.sv",
              "line": 3,
              "extern": false,
              "parameters": [
                {
                  "name": "W",
                  "local": false,
                  "kind": "value",
                  "type": "bit signed [31:0]",
                  "value": "32'sd4",
                  "integer": 4,
                  "parts": null,
                  "default": false
                },
                {
                  "name": "T",
                  "local": false,
                  "kind": "type",
                  "type": null,
                  "value": "logic",
                  "integer": null,
                  "parts": null,
                  "default": true
                },
                {
                  "name": "Twice",
                  "local": true,
                  "kind": "value",
                  "type": "bit signed [31:0]",
                  "value": "32'sd8",
                  "integer": 8,
                  "parts": null,
                  "default": false
                },
                {
                  "name": "Inner",
                  "local": true,
                  "kind": "value",
                  "type": "bit signed [31:0]",
                  "value": "32'sd9",
                  "integer": 9,
                  "parts": null,
                  "default": false
                }
              ],
              "ports": [
                {"name": "a", "interface": false, "direction": "input", "type": "logic [3:0]", "width": 4},
                {"name": "y", "interface": false, "direction": "output", "type": "logic", "width": 1},
                {"name": "bus", "interface": true, "direction": null, "type": "bus_if", "width": null}
              ],
              "children": []
            },
            {
              "id": 3,
              "definition": "leaf",
              "keyword": "module",
              "path": "d.sv",
              "line": 3,
              "extern": false,
              "parameters": [
                {
                  "name": "W",
                  "local": false,
                  "kind": "value",
                  "type": "bit signed [31:0]",
                  "value": "32'sd1",
                  "integer": 1,
                  "parts": null,
                  "default": true
                },
                {
                  "name": "T",
                  "local": false,
                  "kind": "type",
                  "type": null,
                  "value": "logic",
                  "integer": null,
                  "parts": null,
                  "default": true
                },
                {
                  "name": "Twice",
                  "local": true,
                  "kind": "value",
                  "type": "bit signed [31:0]",
                  "value": "32'sd2",
                  "integer": 2,
                  "parts": null,
                  "default": true
                },
                {
                  "name": "Inner",
                  "local": true,
                  "kind": "value",
                  "type": "bit signed [31:0]",
                  "value": "32'sd3",
                  "integer": 3,
                  "parts": null,
                  "default": true
                }
              ],
              "ports": [
                {"name": "a", "interface": false, "direction": "input", "type": "logic [0:0]", "width": 1},
                {"name": "y", "interface": false, "direction": "output", "type": "logic", "width": 1},
                {"name": "bus", "interface": true, "direction": null, "type": "bus_if", "width": null}
              ],
              "children": []
            }
          ]
        }
    "#]]
    .assert_eq(&stdout(&output));

    // A struct and an array are written taken apart too, each element at
    // its index whichever way the array is declared.
    fixture.file(
        "cfg.sv",
        "package p;\n\
         \x20 typedef enum logic [1:0] { Idle, Busy } mode_e;\n\
         \x20 typedef union packed { logic [7:0] raw; logic [1:0][3:0] halves; } word_t;\n\
         \x20 typedef struct packed {\n\
         \x20   logic [63:0] Base; int Offset; mode_e Mode; logic [2:0][3:0] Lanes; word_t Word;\n\
         \x20 } packed_t;\n\
         \x20 typedef struct { string Name; real Ratio; int Sizes [2]; packed_t Inner [1:0]; } cfg_t;\n\
         endpackage\n\
         module cfg #(\n\
         \x20 parameter p::packed_t P = '{'1, -1, p::Busy, 12'h321, 8'hab},\n\
         \x20 parameter p::cfg_t C = '{\"x\", 0.5, '{4, 8}, '{P, '0}},\n\
         \x20 parameter logic [0:1][3:0] Up = 8'h12,\n\
         \x20 parameter logic [3:0] Undefined [2] = '{4'b1x0z, 4'd3},\n\
         \x20 parameter logic [64:0] Wide [1] = '{'1}\n\
         );\n\
         endmodule\n",
    );
    let output = driver(&fixture).args(["elab", "cfg.sv", "--top", "cfg", "--json"]);
    expect_test::expect![[r#"
        {
          "tops": [{"name": "cfg", "definition": "cfg", "body": 0}],
          "bodies": [
            {
              "id": 0,
              "definition": "cfg",
              "keyword": "module",
              "path": "cfg.sv",
              "line": 9,
              "extern": false,
              "parameters": [
                {
                  "name": "P",
                  "local": false,
                  "kind": "value",
                  "type": "packed_t",
                  "value": "118'd332306998946228968225951765067145643",
                  "integer": null,
                  "parts": {
                    "Base": 18446744073709551615,
                    "Offset": -1,
                    "Mode": 1,
                    "Lanes": [1, 2, 3],
                    "Word": {"raw": 171, "halves": [11, 10]}
                  },
                  "default": true
                },
                {
                  "name": "C",
                  "local": false,
                  "kind": "value",
                  "type": "cfg_t",
                  "value": "'{\"x\", 0.5, '{32'sd4, 32'sd8}, '{118'd332306998946228968225951765067145643, 118'd0}}",
                  "integer": null,
                  "parts": {
                    "Name": "\"x\"",
                    "Ratio": "0.5",
                    "Sizes": [4, 8],
                    "Inner": [
                      {
                        "Base": 0,
                        "Offset": 0,
                        "Mode": 0,
                        "Lanes": [0, 0, 0],
                        "Word": {"raw": 0, "halves": [0, 0]}
                      },
                      {
                        "Base": 18446744073709551615,
                        "Offset": -1,
                        "Mode": 1,
                        "Lanes": [1, 2, 3],
                        "Word": {"raw": 171, "halves": [11, 10]}
                      }
                    ]
                  },
                  "default": true
                },
                {
                  "name": "Up",
                  "local": false,
                  "kind": "value",
                  "type": "logic [0:1] [3:0]",
                  "value": "8'd18",
                  "integer": 18,
                  "parts": [1, 2],
                  "default": true
                },
                {
                  "name": "Undefined",
                  "local": false,
                  "kind": "value",
                  "type": "array [0:1] of logic [3:0]",
                  "value": "'{4'b1x0z, 4'd3}",
                  "integer": null,
                  "parts": ["4'b1x0z", 3],
                  "default": true
                },
                {
                  "name": "Wide",
                  "local": false,
                  "kind": "value",
                  "type": "array [0:0] of logic [64:0]",
                  "value": "'{65'd36893488147419103231}",
                  "integer": null,
                  "parts": ["65'd36893488147419103231"],
                  "default": true
                }
              ],
              "ports": [],
              "children": []
            }
          ]
        }
    "#]].assert_eq(&stdout(&output));
}

#[test]
fn elab_writes_the_hardware_as_json() {
    let fixture = Fixture::new("elab-ir-json");
    fixture.file(
        "d.sv",
        "module leaf (input logic [3:0] a_i, output logic [1:0] y_o, output logic p_o, output logic [3:0] w_o);\n\
         \x20 assign y_o = a_i[3] ? a_i[2:1] : a_i[1:0] + 2'd1;\n\
         \x20 assign p_o = a_i[a_i[1:0]];\n\
         \x20 always_comb begin w_o = a_i; w_o[a_i[1:0]] = 1'b1; end\n\
         endmodule\n\
         module top (input logic clk_i, rst_ni, en_i, input logic [1:0] i_i, d_i, output logic [3:0] q_o);\n\
         \x20 logic held, mixed;\n\
         \x20 logic [1:0] y;\n\
         \x20 always_ff @(posedge clk_i or negedge rst_ni)\n\
         \x20   if (!rst_ni) q_o <= 4'd5;\n\
         \x20   else if (en_i) q_o <= {y, d_i};\n\
         \x20 always_latch if (en_i) held = d_i[0];\n\
         \x20 and u_and (mixed, held, q_o[i_i]);\n\
         \x20 leaf u_leaf [0:0] (.a_i(q_o), .y_o(y));\n\
         \x20 absent u_absent (.a(mixed));\n\
         endmodule\n",
    );
    let output = driver(&fixture).args(["elab", "d.sv", "--top", "top", "--ir", "--json"]);
    expect_test::expect![[r#"
        {
          "tops": [{"name": "top", "definition": "top", "module": 0}],
          "modules": [
            {
              "id": 0,
              "definition": "top",
              "at": "top",
              "path": "d.sv",
              "line": 6,
              "extern": false,
              "signals": [
                {"name": "clk_i", "direction": "input", "net": true, "type": "logic", "width": 1},
                {"name": "rst_ni", "direction": "input", "net": true, "type": "logic", "width": 1},
                {"name": "en_i", "direction": "input", "net": true, "type": "logic", "width": 1},
                {"name": "i_i", "direction": "input", "net": true, "type": "logic [1:0]", "width": 2},
                {"name": "d_i", "direction": "input", "net": true, "type": "logic [1:0]", "width": 2},
                {"name": "q_o", "direction": "output", "net": false, "type": "logic [3:0]", "width": 4},
                {"name": "held", "direction": null, "net": false, "type": "logic", "width": 1},
                {"name": "mixed", "direction": null, "net": false, "type": "logic", "width": 1},
                {"name": "y", "direction": null, "net": false, "type": "logic [1:0]", "width": 2}
              ],
              "values": [
                {"id": 0, "width": 1, "op": "read", "signal": "clk_i", "low": 0},
                {"id": 1, "width": 1, "op": "read", "signal": "rst_ni", "low": 0},
                {"id": 2, "width": 4, "op": "constant", "value": "4'd5", "integer": 5},
                {"id": 3, "width": 1, "op": "read", "signal": "en_i", "low": 0},
                {"id": 4, "width": 2, "op": "read", "signal": "y", "low": 0},
                {"id": 5, "width": 2, "op": "read", "signal": "d_i", "low": 0},
                {"id": 6, "width": 4, "op": "concat", "of": [4, 5]},
                {"id": 7, "width": 1, "op": "read", "signal": "en_i", "low": 0},
                {"id": 8, "width": 1, "op": "read", "signal": "d_i", "low": 0},
                {"id": 9, "width": 4, "op": "read", "signal": "q_o", "low": 0}
              ],
              "nodes": [
                {
                  "kind": "reg",
                  "clock": 0,
                  "edge": "posedge",
                  "enable": 3,
                  "data": 6,
                  "reset": {"signal": 1, "edge": "negedge", "value": 2},
                  "from": "always_ff",
                  "path": "d.sv",
                  "line": 9,
                  "reads": [
                    {"signal": "clk_i", "low": 0, "width": 1, "certain": true},
                    {"signal": "rst_ni", "low": 0, "width": 1, "certain": true},
                    {"signal": "en_i", "low": 0, "width": 1, "certain": true},
                    {"signal": "d_i", "low": 0, "width": 2, "certain": true},
                    {"signal": "y", "low": 0, "width": 2, "certain": true}
                  ],
                  "writes": [{"signal": "q_o", "low": 0, "width": 4, "certain": true}],
                  "beyond": false
                },
                {
                  "kind": "latch",
                  "enable": 7,
                  "data": 8,
                  "from": "always_latch",
                  "path": "d.sv",
                  "line": 12,
                  "reads": [
                    {"signal": "en_i", "low": 0, "width": 1, "certain": true},
                    {"signal": "d_i", "low": 0, "width": 1, "certain": true}
                  ],
                  "writes": [{"signal": "held", "low": 0, "width": 1, "certain": true}],
                  "beyond": false
                },
                {
                  "kind": "opaque",
                  "cause": {"why": "not lowered", "construct": "a gate", "path": "d.sv", "line": 13},
                  "from": "gate",
                  "path": "d.sv",
                  "line": 13,
                  "reads": [
                    {"signal": "i_i", "low": 0, "width": 2, "certain": true},
                    {"signal": "q_o", "low": null, "width": null, "certain": true},
                    {"signal": "held", "low": 0, "width": 1, "certain": true}
                  ],
                  "writes": [{"signal": "mixed", "low": 0, "width": 1, "certain": true}],
                  "beyond": false
                }
              ],
              "instances": [
                {
                  "name": "u_leaf",
                  "definition": "leaf",
                  "module": 1,
                  "dims": [[0, 0]],
                  "path": "d.sv",
                  "line": 14,
                  "connections": [
                    {
                      "port": "a_i",
                      "direction": "input",
                      "value": 9,
                      "to": null,
                      "cause": null,
                      "reads": [{"signal": "q_o", "low": 0, "width": 4, "certain": true}],
                      "writes": [],
                      "beyond": false
                    },
                    {
                      "port": "y_o",
                      "direction": "output",
                      "value": null,
                      "to": [{"signal": "y", "low": 0, "width": 2, "certain": true}],
                      "cause": null,
                      "reads": [],
                      "writes": [{"signal": "y", "low": 0, "width": 2, "certain": true}],
                      "beyond": false
                    }
                  ]
                },
                {
                  "name": "u_absent",
                  "definition": "absent",
                  "module": null,
                  "dims": [],
                  "path": "d.sv",
                  "line": 15,
                  "connections": [
                    {
                      "port": "a",
                      "direction": null,
                      "value": null,
                      "to": null,
                      "cause": {"why": "unknown", "construct": null, "path": "d.sv", "line": 15},
                      "reads": [{"signal": "mixed", "low": 0, "width": 1, "certain": false}],
                      "writes": [{"signal": "mixed", "low": 0, "width": 1, "certain": false}],
                      "beyond": false
                    }
                  ]
                }
              ]
            },
            {
              "id": 1,
              "definition": "leaf",
              "at": "top.u_leaf",
              "path": "d.sv",
              "line": 1,
              "extern": false,
              "signals": [
                {"name": "a_i", "direction": "input", "net": true, "type": "logic [3:0]", "width": 4},
                {"name": "y_o", "direction": "output", "net": false, "type": "logic [1:0]", "width": 2},
                {"name": "p_o", "direction": "output", "net": false, "type": "logic", "width": 1},
                {"name": "w_o", "direction": "output", "net": false, "type": "logic [3:0]", "width": 4}
              ],
              "values": [
                {"id": 0, "width": 1, "op": "read", "signal": "a_i", "low": 3},
                {"id": 1, "width": 2, "op": "read", "signal": "a_i", "low": 1},
                {"id": 2, "width": 2, "op": "read", "signal": "a_i", "low": 0},
                {"id": 3, "width": 2, "op": "constant", "value": "2'd1", "integer": 1},
                {"id": 4, "width": 2, "op": "add", "lhs": 2, "rhs": 3},
                {
                  "id": 5,
                  "width": 2,
                  "op": "mux",
                  "arms": [{"if": 0, "then": 1}],
                  "else": 4,
                  "unique": false
                },
                {"id": 6, "width": 2, "op": "read", "signal": "a_i", "low": 0},
                {"id": 7, "width": 4, "op": "read", "signal": "a_i", "low": 0},
                {"id": 8, "width": 1, "op": "pick", "of": 7, "at": 6, "row": 1},
                {"id": 9, "width": 4, "op": "read", "signal": "a_i", "low": 0},
                {"id": 10, "width": 1, "op": "constant", "value": "1'd1", "integer": 1},
                {"id": 11, "width": 2, "op": "read", "signal": "a_i", "low": 0},
                {"id": 12, "width": 4, "op": "put", "of": 9, "at": 11, "row": 1, "low": 0, "with": 10}
              ],
              "nodes": [
                {
                  "kind": "assign",
                  "value": 5,
                  "from": "assign",
                  "path": "d.sv",
                  "line": 2,
                  "reads": [{"signal": "a_i", "low": 0, "width": 4, "certain": true}],
                  "writes": [{"signal": "y_o", "low": 0, "width": 2, "certain": true}],
                  "beyond": false
                },
                {
                  "kind": "assign",
                  "value": 8,
                  "from": "assign",
                  "path": "d.sv",
                  "line": 3,
                  "reads": [{"signal": "a_i", "low": 0, "width": 4, "certain": true}],
                  "writes": [{"signal": "p_o", "low": 0, "width": 1, "certain": true}],
                  "beyond": false
                },
                {
                  "kind": "assign",
                  "value": 12,
                  "from": "always_comb",
                  "path": "d.sv",
                  "line": 4,
                  "reads": [{"signal": "a_i", "low": 0, "width": 4, "certain": true}],
                  "writes": [{"signal": "w_o", "low": 0, "width": 4, "certain": true}],
                  "beyond": false
                }
              ],
              "instances": []
            }
          ]
        }
    "#]].assert_eq(&stdout(&output));
}

/// The tree of what each instance holds: largest first, without what holds
/// nothing, and with the instances of one body in one line.
#[test]
fn elab_counts_the_state_of_each_instance() {
    let fixture = Fixture::new("elab-stats");
    fixture.file(
        "d.sv",
        "module bits #(parameter int W = 1) (input logic clk, input logic [W-1:0] d, output logic [W-1:0] q);\n\
         \x20 always_ff @(posedge clk) q <= d;\n\
         endmodule\n\
         module lane (input logic clk, we, input logic [7:0] at, d, output logic [7:0] q);\n\
         \x20 logic [7:0] mem [256];\n\
         \x20 always_ff @(posedge clk) if (we) mem[at] <= d;\n\
         \x20 bits #(8) u_out (.clk, .d(mem[at]), .q);\n\
         endmodule\n\
         module gate (input logic en, d, output logic q);\n\
         \x20 always_latch if (en) q = d;\n\
         endmodule\n\
         module wires (input logic d, output logic q);\n\
         \x20 assign q = d;\n\
         endmodule\n\
         module again (input logic clk, d, output logic q);\n\
         \x20 logic unused;\n\
         \x20 always_ff @(posedge clk) q <= d;\n\
         \x20 again u_again (.clk, .d, .q(unused));\n\
         endmodule\n\
         extern module macro (input logic clk);\n\
         module top (input logic clk, d, input logic [7:0] x, output logic [7:0] y [2], output logic [9:0] z);\n\
         \x20 wires u_wires (.d, .q());\n\
         \x20 gate u_gate (.en(clk), .d, .q(z[0]));\n\
         \x20 for (genvar i = 0; i < 2; i++) begin : gen_lane\n\
         \x20   lane u_lane (.clk, .we(d), .at(x), .d(x), .q(y[i]));\n\
         \x20 end\n\
         \x20 bits u_array [3] (.clk, .d, .q(z[3:1]));\n\
         \x20 bits #(2) u_pair (.clk, .d(x[1:0]), .q(z[5:4]));\n\
         \x20 always_ff @(posedge clk) z[6] <= d;\n\
         \x20 again u_again (.clk, .d, .q(z[7]));\n\
         \x20 macro u_macro (.clk);\n\
         \x20 absent u_absent ();\n\
         \x20 and u_and (z[8], d, clk);\n\
         endmodule\n",
    );
    let stats = ["elab", "d.sv", "--top", "top", "--stats"];
    let output = driver(&fixture).args(stats);
    expect_test::expect![[r#"
                                       flip-flops  in arrays  latches
        top                                 4,119      4,096        1
          gen_lane[*].u_lane: lane x2       4,112      4,096        0
            u_out: bits                         8          0        0
            (its own)                       2,048      2,048        0
          u_array: bits x3                      3          0        0
          u_pair: bits                          2          0        0
          u_gate: gate                          0          0        1
          u_again: again                        1          0        0
          (its own)                             1          0        0
    "#]]
    .assert_eq(&stdout(&output));
    expect_test::expect![[r#"
        note: `astli elab` is a preview: what it writes may change in any release
        warning: the counts are incomplete
          = note: 1 instance of `absent`, which has no body
          = note: 1 instance of `again` in itself
          = note: 1 instance of `macro`, which has no body
          = note: 1 construct that astli does not lower to hardware
          = help: `astli elab --ir` shows each as `opaque`
    "#]]
    .assert_eq(&stderr(&output));

    let output = driver(&fixture).args(stats.iter().chain(&["-q", "--depth", "0"]));
    expect_test::expect![[r#"
             flip-flops  in arrays  latches
        top       4,119      4,096        1
    "#]]
    .assert_eq(&stdout(&output));

    let output = driver(&fixture).args(["elab", "d.sv", "--top", "top", "--depth", "1"]);
    assert!(stderr(&output).contains("--stats"), "{}", stderr(&output));
}

#[test]
fn a_parameter_set_as_a_top_cannot_take_it_is_refused() {
    let fixture = Fixture::new("top-params-refused");
    cuts(&fixture);

    for (flag, said) in [
        ("Nope=1", "`tb_cut` has no parameter called `Nope`"),
        ("Width=8", "`Width` of `tb_cut` is a `localparam`"),
        ("T=int", "`T` of `tb_cut` is a type parameter"),
        (
            "Name=fast",
            "`Name` of `tb_cut` is set to `fast`, which is no number or string",
        ),
        ("NumCuts", "`-G NumCuts` sets no value"),
    ] {
        let output = driver(&fixture).args(["check", "--top", "tb_cut_3", "-G", flag]);

        assert!(!output.status.success(), "{flag}");
        assert!(
            stderr(&output).contains(said),
            "{flag}: {}",
            stderr(&output)
        );
    }
    // Of several tops, one none declares is a typo.
    let none_declares =
        driver(&fixture).args(["check", "--top", "tb_cut_3", "--top", "cut", "-G", "Nope=1"]);
    assert!(!none_declares.status.success());
    assert!(
        stderr(&none_declares).contains("`-G Nope=1` sets a parameter no top declares"),
        "{}",
        stderr(&none_declares)
    );
    let no_top = driver(&fixture).args(["lint", "tb/tb_cut.sv", "-G", "NumCuts=1"]);
    assert!(!no_top.status.success());
    assert!(
        stderr(&no_top)
            .contains("`-G NumCuts=1` sets a parameter of a top, and the run builds none"),
        "{}",
        stderr(&no_top)
    );
}
