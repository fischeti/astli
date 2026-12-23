//! What a tool below sema does to read an attribute: from a typed body's
//! members and statements to the attributes the HIR keeps, and their values
//! in the body that stands there.

use std::fmt::Write;
use std::sync::Arc;

use astli_parse::parse_expanded;
use astli_preproc::Session;
use astli_sema::typed::{Member, TypedBody};
use astli_sema::{Attributed, Built, Design, Elaboration, lower};

const SOURCE: &str = r#"
localparam int Budget = 9;

(* budget = Budget *) module top;
  sub #(.W(4)) a ();
  sub #(.W(8)) b ();
endmodule

(* budget = Budget + 1 *) module sub #(parameter int W = 1);
  (* keep, depth = W * 2, keep = 0 *) logic r;
  (* ram_style = "block" *) logic s;
  (* seq *) always_comb (* full_case *) case (r) 0: s = 1; endcase
  for (genvar i = 0; i < 2; i++) begin : g
    (* index = i *) logic x;
  end
endmodule
"#;

/// `"block"` is a string literal, whose value is its characters' bits.
const EXPECTED: &str = "\
top
  top: budget = 32'sd9
top.a
  sub: budget = 32'sd10
  r: keep = 1'd1
  r: depth = 32'sd8
  r: keep = 32'sd0
  s: ram_style = 40'd422726034283
  process: seq = 1'd1
  statement: full_case = 1'd1
top.a.g[0]
  x: index = 32'sd0
top.a.g[1]
  x: index = 32'sd1
top.b
  sub: budget = 32'sd10
  r: keep = 1'd1
  r: depth = 32'sd16
  r: keep = 32'sd0
  s: ram_style = 40'd422726034283
  process: seq = 1'd1
  statement: full_case = 1'd1
top.b.g[0]
  x: index = 32'sd0
top.b.g[1]
  x: index = 32'sd1
";

#[test]
fn attributes_have_values_where_they_stand() {
    let mut session = Session::new();
    let file = session.add("attributes.sv", SOURCE.to_string());
    let expanded = session.expand(file);
    let parsed = parse_expanded(&session, &expanded.tokens);
    let design = Design::new(vec![Arc::new(lower(&parsed))]);
    let elaboration = Elaboration::new(Arc::new(design));
    let top = elaboration.top("top").unwrap();
    let built = Built::new(&elaboration, &[top]);

    let mut out = String::new();
    for (at, frame) in built.frames().iter().enumerate() {
        let typed = TypedBody::new(&elaboration.walk(frame.body), &built, at);
        let hir = &elaboration.design()[typed.file()];
        writeln!(out, "{}", frame.path).unwrap();
        let mut say = |what: &str, on: Attributed| {
            for attribute in hir.attributes(on) {
                let value = elaboration.attribute(typed.body(), attribute);
                writeln!(out, "  {what}: {} = {value}", attribute.name.text).unwrap();
            }
        };
        let (_, scope) = elaboration.scope(typed.body());
        if let Some(owner) = hir[scope].owner {
            say(&hir[owner].name.text, Attributed::Symbol(owner));
        }
        for member in typed.members() {
            match member {
                Member::Data(data) => {
                    say(&hir[data.symbol].name.text, Attributed::Symbol(data.symbol));
                }
                Member::Process(process) => {
                    let body = typed[process.body].hir;
                    say("process", Attributed::Process(body));
                    say("statement", Attributed::Stmt(body));
                }
                _ => {}
            }
        }
    }
    assert_eq!(out, EXPECTED);
}
