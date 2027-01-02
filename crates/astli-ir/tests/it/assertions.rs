//! Every case under `tests/data/assertions/`, built from the definition
//! called `top`: the assertions of each module compared with the
//! `.assertions` beside it.

use std::path::Path;

use astli_ir::Source;
use astli_testing::snapshots;

use crate::Case;

#[test]
fn snapshots_assertions() {
    let cases = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/data/assertions");
    snapshots::check_with(&cases, "assertions", &[], |name, text| {
        let case = Case::new(name, text);
        let modules = case.modules();
        let place = |source: &Source| case.place(source.span);
        (modules.ids())
            .map(|id| modules.assertions(id).dump(&modules, &place))
            .collect()
    });
}

/// Every module of `common_cells` as a top, its assertions lowered: each
/// is read or says why not.
#[test]
fn common_cells_assertions_are_read_or_say_why() {
    let Some(root) = astli_testing::corpus::root().map(|it| it.join("common_cells")) else {
        return;
    };
    let mut files = astli_testing::corpus::listed(&root.join("src"), &["sv"]);
    files.extend(astli_testing::corpus::listed(&root.join("formal"), &["sv"]));
    files.retain(|it| !it.components().any(|part| part.as_os_str() == "deprecated"));
    let build = astli_preproc::Build::new().include_dir(root.join("include"));
    let hirs: Vec<_> = (files.iter())
        .map(|path| {
            let mut session = astli_preproc::Session::new().building(build.clone());
            let file = session.open(path).expect("a listed file");
            let expanded = session.expand(file);
            std::sync::Arc::new(astli_sema::lower(&astli_parse::parse_expanded(
                &session,
                &expanded.tokens,
            )))
        })
        .collect();
    let elaboration =
        astli_sema::Elaboration::new(std::sync::Arc::new(astli_sema::Design::new(hirs)));
    let names: Vec<String> = (elaboration.design().files())
        .flat_map(|(_, hir)| hir.symbols().collect::<Vec<_>>())
        .filter(|(_, symbol)| matches!(symbol.kind, astli_sema::SymbolKind::Definition { .. }))
        .map(|(_, symbol)| symbol.name.text.to_string())
        .collect();
    let tops: Vec<_> = names
        .iter()
        .filter_map(|name| elaboration.top(name))
        .collect();
    let built = astli_sema::Built::new(&elaboration, &tops);
    let modules = astli_ir::Modules::new(&elaboration, &built);
    let mut counts: std::collections::BTreeMap<String, usize> = Default::default();
    let mut total = 0;
    for id in modules.ids() {
        let assertions = modules.assertions(id);
        for assertion in &assertions.assertions {
            total += 1;
            let mut unread: Vec<String> = assertion
                .first_unread()
                .map(|why| format!("{why:?}"))
                .into_iter()
                .collect();
            if let astli_ir::Clocking::Missing(why) = &assertion.clock
                && unread.is_empty()
            {
                unread.push(format!("clock: {why:?}"));
            }
            for why in unread {
                *counts.entry(why).or_default() += 1;
            }
        }
    }
    println!("{total} assertions in {} modules", modules.len());
    for (why, count) in &counts {
        println!("{count:5} {why}");
    }
    assert!(total > 100, "{total} assertions");
    // What is left is an expression sema does not know, which `check` reports:
    // the bind of `cc_counter_properties` in `cc_cb_filter` names `WIDTH` for
    // the parameter `Width`, a fault of that source.
    let others: Vec<_> = counts
        .keys()
        .filter(|why| !why.contains("Unknown"))
        .collect();
    assert!(others.is_empty(), "not read: {others:?}");
}

/// `count` assertions, each over one sampled value.
fn many(count: usize) -> String {
    let mut text = String::from("module top (input logic clk, input logic [3:0] a, b);\n");
    for at in 0..count {
        text += &format!(
            "  assert property (@(posedge clk) $past(a[{}]) == b[{}]);\n",
            at % 4,
            at % 3
        );
    }
    text + "endmodule\n"
}

/// What a list holds grows with the assertions and nothing else: a fixed
/// number of values and one sample for each, however many there are.
#[test]
fn a_list_grows_with_the_number_of_its_assertions() {
    let sizes: Vec<(usize, usize, usize)> = [10, 100, 1000]
        .into_iter()
        .map(|count| {
            let case = Case::new("many", many(count));
            let modules = case.modules();
            let list = modules.assertions(modules.ids().next().unwrap());
            assert_eq!(list.assertions.len(), count);
            (count, list.values.len(), list.samples.len())
        })
        .collect();
    let [
        (_, few, few_samples),
        (_, some, some_samples),
        (_, many, many_samples),
    ] = sizes[..]
    else {
        unreachable!()
    };
    assert_eq!((few_samples, some_samples, many_samples), (10, 100, 1000));
    // The same number of values for each assertion at every size.
    assert_eq!((some - few) * 10, many - some);
}

/// A net and a variable that an `assign` joins are two signals, and so two
/// samples; what a variable is declared with is its own, and a net has none.
#[test]
fn a_net_and_a_variable_joined_by_assign_are_two_samples() {
    let text = "\
module top (input logic clk, input logic a);
  wire w;
  logic v;
  logic [3:0] count = 4'd9;
  assign w = a;
  assign v = w;
  assert property (@(posedge clk) $past(w) == $past(v));
  assert property (@(posedge clk) $past(count) == count);
endmodule
";
    let case = Case::new("joined", text.to_string());
    let modules = case.modules();
    let list = modules.assertions(modules.ids().next().unwrap());
    let module = modules.lower(modules.ids().next().unwrap());
    let read = |sample: usize| {
        let astli_ir::AssertValue::Plain(value) =
            &list.values[list.samples[sample].operand.index()]
        else {
            panic!("a plain operand");
        };
        let astli_ir::Op::Read { signal, .. } = value.op else {
            panic!("a read");
        };
        module[signal].name.to_string()
    };
    assert_eq!((read(0), read(1)), ("w".to_string(), "v".to_string()));
    assert!(list.samples[0].declared.is_empty() && list.samples[1].declared.is_empty());
    let [declared] = list.samples[2].declared.as_slice() else {
        panic!("one declared value");
    };
    assert_eq!(declared.value.as_ref().unwrap().to_string(), "4'd9");
}

/// An assertion with a clock and no property is a parse error, and the list
/// holds it as not read, not as a property that is not there.
#[test]
fn an_assertion_without_a_property_is_not_read() {
    let text = "module top (input logic clk, a);\n\
                  assert property (@(posedge clk) );\n\
                  assert property (@(posedge clk) disable iff (a) );\n\
                endmodule\n";
    let mut session = astli_preproc::Session::new();
    let file = session.add("empty.sv", text.to_string());
    let expanded = session.expand(file);
    let parsed = astli_parse::parse_expanded(&session, &expanded.tokens);
    let codes: Vec<_> = parsed.diagnostics.iter().map(|it| it.code).collect();
    assert_eq!(codes.len(), 2, "{codes:?}");
    assert!(
        parsed
            .diagnostics
            .iter()
            .all(|it| it.message.contains("takes a property"))
    );
    let design = astli_sema::Design::new(vec![std::sync::Arc::new(astli_sema::lower(&parsed))]);
    let elaboration = astli_sema::Elaboration::new(std::sync::Arc::new(design));
    let top = elaboration.top("top").expect("a top");
    let built = astli_sema::Built::new(&elaboration, &[top]);
    let modules = astli_ir::Modules::new(&elaboration, &built);
    for id in modules.ids() {
        for assertion in &modules.assertions(id).assertions {
            assert!(
                assertion.first_unread().is_some(),
                "{:?}",
                assertion.property
            );
        }
    }
}
