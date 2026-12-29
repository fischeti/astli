//! Random modules, simulated beside their source as the cases are. The `Fuzz`
//! workflow runs many each night:
//!
//! ```text
//! SEED=1 cargo nextest run -p astli-ir -P verilator --run-ignored only
//! ```

use std::collections::HashMap;
use std::env;
use std::fmt::Write;

use astli_testing::random;

use crate::{Case, simulate};

/// How many are compared at once, as Verilator takes seconds to start.
const MODULES: usize = 100;

#[test]
#[ignore = "needs a recent Verilator, and finds its faults too"]
fn verilator_random_modules_agree_with_their_source() {
    let seed = env::var("SEED").map_or(0, |it| it.parse().expect("`SEED` is a number"));
    let modules = random::modules(seed, MODULES);
    let mut wrong = differences(&modules, |_| true, &[]);
    if !wrong.is_empty() {
        // What only an optimisation of Verilator's makes differ is its fault.
        let without = differences(&modules, |it| wrong.contains_key(it), &["-fno-gate"]);
        wrong.retain(|name, _| without.contains_key(name));
    }
    for module in &modules {
        if let Some(why) = wrong.get(&module.name) {
            println!("{why}\n{}", module.text);
        }
    }
    assert!(wrong.is_empty(), "seed {seed}");
}

/// How each of `modules` that `is_compared` and what is below it differ from
/// their source, by name, where Verilator is given `flags`.
fn differences(
    modules: &[random::Module],
    is_compared: impl Fn(&str) -> bool,
    flags: &[&str],
) -> HashMap<String, String> {
    let mut text: String = modules.iter().map(|it| it.text.as_str()).collect();
    text += "module top;\n";
    for random::Module { name, .. } in modules.iter().filter(|it| is_compared(&it.name)) {
        writeln!(text, "  {name} u_{name} ();").unwrap();
    }
    text += "endmodule\n";
    let mut case = Case::new("random.sv", text);
    case.given.extend(flags.iter().map(|it| it.to_string()));
    let graph = case.modules();
    let modules = graph.each(|module| module);
    let compared = simulate::compare(&case, &graph, &modules);
    let mut found = HashMap::new();
    for (module, (path, compared)) in modules.iter().zip(compared) {
        let why = match compared {
            // It only holds the others.
            _ if path == "top" => continue,
            // It calls a function too often.
            Err(why) if why.starts_with("it is too large") => continue,
            Err(why) => why,
            Ok(outputs) => {
                let differ = outputs.into_iter().filter_map(|it| it.difference);
                differ.collect::<Vec<_>>().join("\n")
            }
        };
        if !why.is_empty() {
            let definition = graph.definition(module.id);
            let name = &case.elaboration.design().symbol(definition).name.text;
            found.insert(name.to_string(), why);
        }
    }
    found
}
