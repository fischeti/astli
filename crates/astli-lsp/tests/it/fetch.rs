//! The dependencies a design lacks, fetched in the background.

use serde_json::{Value, json};

use crate::support::{Client, loaded, path, uri};

/// A client that shows progress and watches files for the server.
fn capable() -> Value {
    json!({
        "window": { "workDoneProgress": true },
        "workspace": { "didChangeWatchedFiles": { "dynamicRegistration": true } },
    })
}

#[test]
fn a_design_that_lacks_its_dependencies_fetches_them_once_and_loads_again() {
    let mut client = Client::fetching(&["a.sv"], capable());
    let root = path("a.sv").parent().unwrap().to_path_buf();
    client.open(&uri("a.sv"), "// unfetched\nmodule a;\nendmodule\n");
    assert!(client.load().discover);
    assert_eq!(client.fetch(), root);
    // Fetched, the design is found again. The buffer still lacks them
    // here, and no fetch follows: it would only fail as this one did.
    assert!(client.load().discover);
    client.logged(|it| it.starts_with("fetched the dependencies of "));
    client.logged(loaded);
    client.logged(loaded);
    assert!(client.idle());
    assert!(client.fetched_nothing());

    // Reported as progress, under a token the server asked the client for.
    let created: Vec<&Value> = (client.asked.iter())
        .filter(|(method, _)| method == "window/workDoneProgress/create")
        .map(|(_, params)| &params["token"])
        .collect();
    let [token] = &created[..] else {
        panic!("{:#?}", client.asked);
    };
    let reported: Vec<(&str, &Value, &Value)> = (client.progress.iter())
        .map(|(it, value)| {
            assert_eq!(*token, it);
            (
                value["kind"].as_str().unwrap(),
                &value["title"],
                &value["message"],
            )
        })
        .collect();
    let message = json!(root.display().to_string());
    assert_eq!(
        reported,
        [
            ("begin", &json!("Fetching dependencies"), &message),
            ("end", &Value::Null, &json!("Fetched")),
        ]
    );

    // A manifest changed on disk may say something else of them, and they
    // are fetched again.
    client.notify(
        "workspace/didChangeWatchedFiles",
        json!({ "changes": [{ "uri": uri("astli.toml"), "type": 2 }] }),
    );
    assert!(client.load().discover);
    assert_eq!(client.fetch(), root);
    client.finish();
}

#[test]
fn a_fetch_that_fails_is_told_and_the_design_found_again() {
    // A client that shows no progress is shown none.
    let mut client = Client::fetching(&["a.sv"], json!({}));
    client.open(
        &uri("unreachable/a.sv"),
        "// unfetched\nmodule a;\nendmodule\n",
    );
    assert!(client.load().discover);
    assert!(client.fetch().ends_with("unreachable"));
    let said = client.logged(|it| it.starts_with("fetching the dependencies of "));
    assert!(said.ends_with(" failed: the network is down"), "{said}");
    // Found again, so that the host can say why at the manifest.
    assert!(client.load().discover);
    assert!(client.idle());
    assert!(client.fetched_nothing());
    assert!(client.progress.is_empty(), "{:#?}", client.progress);
    client.finish();
}

#[test]
fn a_host_that_does_not_fetch_leaves_the_dependencies_missing() {
    let mut client = Client::designing(&["a.sv"], json!({}));
    client.open(&uri("a.sv"), "// unfetched\nmodule a;\nendmodule\n");
    assert!(client.load().discover);
    client.logged(loaded);
    assert!(client.idle());
    assert!(client.fetched_nothing());
    client.finish();
}
