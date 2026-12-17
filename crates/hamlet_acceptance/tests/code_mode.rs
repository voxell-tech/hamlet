//! Code mode: a script of the model calls the conversation's tools,
//! and only what it returns comes back to the model.

use hamlet_acceptance::*;
use hamlet_testing::openai::{Endpoint, Response};
use serde_json::json;

fn words_of(text: &str) -> Response {
    Response {
        text: text.into(),
        ..Response::default()
    }
}

#[tokio::test]
async fn one_script_makes_several_tool_calls_and_the_model_sees_its_return()
 {
    let mut endpoint = Endpoint::start().await;
    let code = "const [budget, realm] = await \
                Promise.all([tools.read_budget({}), \
                tools.read_realm({})]);return { both: budget.length \
                > 0 && realm.length > 0 };";
    endpoint.enqueue([
        Response {
            finish: "tool_calls".into(),
            calls: vec![json!({
                "index": 0, "id": "call_code", "type": "function",
                "function": {
                    "name": "codemode",
                    "arguments": json!({ "code": code }).to_string(),
                }
            })],
            ..Response::default()
        },
        words_of("Done."),
    ]);
    let mut s = Session::with_endpoint(&endpoint).await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "Look at both.").await;
    s.chief.shows(&now, "Done.").await;

    let requests = endpoint.completions(2).await;
    let body = requests[1].body.as_ref().unwrap();
    let told = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .find(|m| m["role"] == "tool")
        .map(|m| m["content"].to_string())
        .unwrap();
    assert!(told.contains("both"), "{told}");
    assert!(told.contains("true"), "{told}");
    // Neither nested call is a call of the model's.
    let calls = body["messages"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|m| m["role"] == "tool")
        .count();
    assert_eq!(calls, 1);
}

/// The names of the tools a model request offers.
fn offered(body: &serde_json::Value) -> Vec<String> {
    body["tools"]
        .as_array()
        .map(|tools| {
            tools
                .iter()
                .filter_map(|tool| tool["function"]["name"].as_str())
                .map(str::to_owned)
                .collect()
        })
        .unwrap_or_default()
}

#[tokio::test]
async fn a_conversation_made_before_code_mode_is_told_it_after_a_restart()
 {
    let mut endpoint = Endpoint::start().await;
    endpoint.enqueue([words_of("Hello."), words_of("Again.")]);
    let mut s = Session::with_endpoint(&endpoint).await;
    let hand = s.hand();
    let now = chat(hand);
    s.chief.open(&now).await;
    s.chief.tell(hand, "Hi.").await;
    s.chief.shows(&now, "Hello.").await;
    assert!(
        offered(
            endpoint.completions(1).await[0].body.as_ref().unwrap()
        )
        .contains(&"codemode".to_owned())
    );
    s.chief.close().await;
    s.server.stop().await;
    // The realm as a build before code mode was named left it: the
    // list the conversation has and the list its runtime was told are
    // the same, with no `codemode`.
    let old = r#"{"only":["read_budget"]}"#;
    let database = s.home.path().join("realm.sqlite");
    let done = std::process::Command::new("sqlite3")
        .arg(&database)
        .arg(format!(
            "UPDATE conversation SET tools = '{old}', tools_told = \
             '{old}';"
        ))
        .status();
    if !done.is_ok_and(|status| status.success()) {
        eprintln!("no sqlite3 to store the old list: skipped");
        return;
    }
    let env = [
        ("HAMLET_MODEL", "local::org/large"),
        ("HAMLET_BASE_URL", endpoint.url.as_str()),
    ];
    s.server = s.home.serve_providers(&env).await;
    s.chief = Client::join(&s.server).await;
    s.chief.open(&now).await;
    s.chief.tell(hand, "Once more.").await;
    s.chief.shows(&now, "Again.").await;
    // Told again before its next input, the request has it.
    let requests = endpoint.completions(2).await;
    let body = requests[1].body.as_ref().unwrap();
    assert!(offered(body).contains(&"codemode".to_owned()), "{body}");
}
