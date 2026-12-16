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
