use serde_json::json;

use super::*;

fn kept(value: Value) -> runtime::Item {
    serde_json::from_value(value).unwrap()
}

#[test]
fn an_earlier_page_ends_its_calls_with_results_already_read() {
    let call = kept(json!({
        "at": 1,
        "entry": "a",
        "kind": "assistant",
        "text": "",
        "stop": "toolUse",
        "blocks": [{
            "type": "call",
            "id": "c",
            "name": "bash",
            "arguments": {"command": "ls"},
        }],
    }));
    let result = kept(json!({
        "at": 2,
        "entry": "b",
        "kind": "tool_result",
        "text": "",
        "call": "c",
        "tool": "bash",
        "details": {"exitCode": 3},
    }));
    let reply = kept(json!({
        "at": 3,
        "entry": "d",
        "kind": "assistant",
        "text": "",
        "blocks": [{"type": "text", "text": "Done"}],
    }));
    let mut fold = Fold::of(&[result, reply]).unwrap();
    assert_eq!(fold.earlier(&[call]).unwrap(), 1);
    let ids =
        fold.items.iter().map(|i| i.id.as_str()).collect::<Vec<_>>();
    assert_eq!(ids, ["a:0", "d:0"]);
    let tool = fold.items[0].tool.as_ref().unwrap();
    assert_eq!(tool.exit, Some(3));
    assert!(fold.unmatched.is_empty());
}
