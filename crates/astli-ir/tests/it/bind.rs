//! What a `bind` adds is written in a file of its own, the target's names
//! in it. Its connections are lowered from there, and stand at its file.

use std::sync::Arc;

use astli_ir::{Link, Module, Modules, Op};
use astli_parse::parse_expanded;
use astli_preproc::Session;
use astli_sema::{Built, Design, Elaboration, lower};

/// Whether the port `port` of the instance `name` of `module` is a plain
/// read of a signal, and the names of the signals it reads.
fn reads<'m>(module: &'m Module, name: &str, port: &str) -> (bool, Vec<&'m str>) {
    let check = (module.instances.iter())
        .find(|it| &*it.name == name)
        .unwrap();
    // It stands in the file of the `bind`, the second.
    assert_eq!(check.source.file.index(), 1);
    let connection = check.connections.iter().find(|it| &*it.port == port);
    let connection = connection.unwrap_or_else(|| panic!("no connection of {port}"));
    let Link::In(value) = connection.link else {
        panic!("{port} is {:?}", connection.link);
    };
    let names = (connection.uses.reads.iter())
        .map(|part| &*module[part.signal].name)
        .collect();
    (matches!(module[value].op, Op::Read { .. }), names)
}

/// The modules of `top` for a design in one file and `bind`s in a second.
fn lowered(design: &str, binds: &str) -> Vec<Module> {
    let hirs = [("design.sv", design), ("binds.sv", binds)].map(|(name, text)| {
        let mut session = Session::new();
        let file = session.add(name, text.to_string());
        let expanded = session.expand(file);
        Arc::new(lower(&parse_expanded(&session, &expanded.tokens)))
    });
    let elaboration = Elaboration::new(Arc::new(Design::new(hirs.to_vec())));
    let built = Built::new(&elaboration, &[elaboration.top("top").unwrap()]);
    let modules = Modules::new(&elaboration, &built);
    modules.each(|module| module)
}

#[test]
fn the_connections_of_a_bind_in_another_file_are_lowered_in_it() {
    let design = "\
module check (input logic [3:0] data, input logic valid);
endmodule
module target (input logic [3:0] d, input logic v);
  logic [3:0] data;
  logic valid;
  assign data = d;
  assign valid = v;
endmodule
module top (input logic [3:0] d, input logic v);
  target u (.d, .v);
  target u_chosen (.d, .v);
endmodule
";
    // Expressions first, so that an id of this file means another where the
    // file of the `bind` is not the one asked.
    let binds = "\
module unrelated (input logic a, b, c, output logic [3:0] y);
  assign y = {a & b, b | c, c ^ a, a + b * c};
endmodule
bind target check u_check (.data, .valid(valid & ~valid));
bind top.u_chosen check u_only (.data(~data), .valid);
";
    let all = lowered(design, binds);
    let holding = |name: &str| {
        let module = all
            .iter()
            .find(|module| (module.instances.iter()).any(|it| &*it.name == name));
        module.unwrap_or_else(|| panic!("no module holds {name}"))
    };
    // What is bound into every instance is in the body they share, and what
    // is bound into one in the body of its own.
    let (target, chosen) = (holding("u_check"), holding("u_only"));
    assert!(!std::ptr::eq(target, chosen));
    assert!(chosen.instances.iter().any(|it| &*it.name == "u_check"));
    assert!(!target.instances.iter().any(|it| &*it.name == "u_only"));
    // `.data` is the target's `data`, not a name beside the `bind`.
    assert_eq!(reads(target, "u_check", "data"), (true, vec!["data"]));
    assert_eq!(reads(target, "u_check", "valid"), (false, vec!["valid"]));
    assert_eq!(reads(chosen, "u_only", "data"), (false, vec!["data"]));
    assert_eq!(reads(chosen, "u_only", "valid"), (true, vec!["valid"]));
}

#[test]
fn an_index_in_a_bind_in_another_file_picks_the_target_scope() {
    let design = "\
module leaf (input logic a, output logic y);
  assign y = a;
endmodule
interface bus_if;
  logic v;
  modport user (input v);
endinterface
module probe (bus_if.user b);
endmodule
module target (input logic a, output logic q);
  for (genvar i = 0; i < 3; i++) begin : gg
    logic x;
    assign x = a ^ i;
  end
  bus_if ifs[3] ();
  assign q = gg[1].x;
endmodule
module top (input logic a, output logic q);
  target u (.a, .q);
endmodule
";
    // Expressions first, so that an id of this file means another where the
    // file of the `bind` is not the one asked.
    let binds = "\
module unrelated (input logic a, b, c, output logic [3:0] y);
  assign y = {a & b, b | c, c ^ a, a + b * c};
endmodule
bind target leaf u_leaf (.a(gg[2].x), .y());
bind target probe u_probe (.b(ifs[1]));
";
    let all = lowered(design, binds);
    let target = all
        .iter()
        .find(|module| (module.instances.iter()).any(|it| &*it.name == "u_leaf"))
        .unwrap();
    assert_eq!(reads(target, "u_leaf", "a"), (true, vec!["gg[2].x"]));
    assert_eq!(reads(target, "u_probe", "b.v"), (true, vec!["ifs[1].v"]));
}
