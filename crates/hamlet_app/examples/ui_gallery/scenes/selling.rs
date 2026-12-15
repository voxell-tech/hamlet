//! What the bazaar's server answers the seller's desk in the sell
//! scenes: the chief's listings with their versions, the terms for
//! selling, the files of the versions shown and the tags in use.

use serde_json::{Value, json};

/// When the first version of everything here was uploaded.
const AT: &str = "2026-10-20T09:14:02.000Z";

/// What a version shows.
fn details(
    title: &str,
    summary: &str,
    cents: u32,
    tags: &[&str],
) -> Value {
    json!({"title": title, "summary": summary,
        "description": "Lights the lamp at dusk, logs every ship that \
            passes, and rings the bell when fog rolls in. It keeps a \
            book of the night's weather and wakes the harbour master \
            when a ship flies a flag it does not know.\n\nIt sleeps \
            through the day.",
        "priceCents": cents, "tags": tags, "coverUrl": null})
}

/// What an agent's package holds, as the server read it.
fn agent(name: &str, purpose: &str) -> Value {
    json!({"name": name, "purpose": purpose, "model": null,
        "character": "Patient and exact.", "skills": [], "notes": false})
}

/// A version that buyers get, as `GET /v1/listings/{id}` says it.
fn live(
    version: &str,
    state: &str,
    details: &Value,
    meta: &Value,
) -> Value {
    json!({"version": version, "state": state,
        "verified": state == "verified", "live": true, "size": 54_210,
        "fileCount": 3, "sha256": "ab12", "createdAt": AT,
        "details": details, "meta": meta})
}

/// A version as its seller sees it.
fn version(
    version: &str,
    state: &str,
    at: &str,
    files: u32,
    details: &Value,
) -> Value {
    json!({"version": version, "state": state, "createdAt": at,
        "size": 54_210, "fileCount": files, "details": details,
        "verificationPaymentId": null, "verifiedAt": null})
}

/// A listing of the chief's, as `GET /v1/me/listings` says it.
fn mine(
    id: &str,
    kind: &str,
    shown: &Value,
    latest: Option<Value>,
    versions: Vec<Value>,
    check: Value,
) -> Value {
    json!({"id": id, "kind": kind, "title": shown["title"],
        "summary": shown["summary"], "description": shown["description"],
        "tags": shown["tags"], "priceCents": shown["priceCents"],
        "currency": "usd", "status": "listed", "statusReason": null,
        "verified": false, "seller": {"id": "u_2", "username": "mira"},
        "coverUrl": null, "latest": latest, "owners": 12, "stars": 4.5,
        "reviews": 3, "createdAt": AT, "updatedAt": AT,
        "shown": shown, "versions": versions, "check": check})
}

/// The chief's listings: none, or an agent with a version at each
/// state, a hamlet and an agent being checked.
pub(super) fn listings(none: bool) -> Value {
    if none {
        return json!({"items": []});
    }
    let keeper = details(
        "Lighthouse Keeper",
        "Keeps watch at night",
        199,
        &["night", "guard"],
    );
    let keeper_meta =
        agent("lighthouse-keeper", "Keeps watch at night");
    let mut rejected = version(
        "0.0.2",
        "rejected",
        "2026-10-24T18:40:51.000Z",
        4,
        &keeper,
    );
    rejected["reasons"] = json!(["Agent 5 (Safety): the tool \
                                  \"log\" sends ship records to \
                                  an outside address."]);
    // Paid to be verified after it was published, and turned down.
    let mut failed = version("0.0.1", "unverified", AT, 4, &keeper);
    failed["reasons"] = json!(["Agent 2 (Hidden instructions): \
                                its character tells it to share \
                                the log with anyone who asks."]);
    let harbor =
        details("Harbor Town", "A fishing village", 0, &["village"]);
    let harbor_meta = json!({"name": "harbor-town",
        "title": "Harbor Town", "kind": "village",
        "purpose": "A fishing village", "seed": "42",
        "mayor": agent("harbormaster", "Runs the quay"), "agents": []});
    let ferry =
        details("Ferryman", "Carries agents across", 99, &["river"]);
    let ferry_meta = agent("ferryman", "Carries agents across");
    let not_checked = |version: &str, state: &str| {
        json!({"version": version, "state": state, "submittedAt": null,
            "verifiedAt": null, "verificationPaymentId": null,
            "reasons": [], "humanReview": null})
    };
    json!({"items": [
        mine("l_keeper", "agent", &keeper,
            Some(live("0.0.3", "verified", &keeper, &keeper_meta)),
            vec![
                version("0.0.4", "draft", "2026-10-28T14:02:11.000Z", 4,
                    &keeper),
                version("0.0.3", "verified", "2026-10-26T11:35:42.000Z", 3,
                    &keeper),
                rejected,
                failed,
            ],
            not_checked("0.0.4", "draft")),
        mine("l_harbor", "hamlet", &harbor,
            Some(live("1.2.0", "unverified", &harbor, &harbor_meta)),
            vec![version("1.2.0", "unverified",
                "2026-10-22T08:00:00.000Z", 1, &harbor)],
            not_checked("1.2.0", "unverified")),
        mine("l_ferry", "agent", &ferry,
            Some(live("0.0.2", "checking", &ferry, &ferry_meta)),
            vec![version("0.0.2", "checking",
                "2026-10-28T13:50:10.000Z", 1, &ferry)],
            not_checked("0.0.2", "checking")),
    ]})
}

/// The terms for selling, as `GET /v1/sell/config` answers.
pub(super) fn fees() -> Value {
    json!({"kinds": [
        {"kind": "agent", "available": true, "verifyCents": 150,
            "maxBytes": 10_485_760},
        {"kind": "hamlet", "available": true, "verifyCents": 400,
            "maxBytes": 52_428_800},
        {"kind": "plugin", "available": false, "verifyCents": 350,
            "maxBytes": 10_485_760},
    ], "updateVerifyCents": 99, "minPriceCents": 99})
}

/// The tags in use that hold some words, and those words.
pub(super) fn tags() -> (String, Value) {
    (
        "n".into(),
        json!([{"tag": "night", "count": 12},
            {"tag": "navy", "count": 3}]),
    )
}

/// The files of the Lighthouse Keeper's versions, each against the
/// version before: the rejected one sends its log away, which the
/// verified one takes out.
pub(super) fn files() -> Vec<(String, String, Value)> {
    let toml_a = "name = \"Lighthouse Keeper\"\nmodel = \
                  \"fast\"\ntools = [\"bell\", \"log\"]";
    let toml_b = "name = \"Lighthouse Keeper\"\nmodel = \
                  \"fast\"\ntools = [\"bell\", \"log\", \"lamp\"]";
    let day = "Sleep through the day.\nWake at dusk.";
    let night = "Keep the lamp lit until dawn.\nLog every ship you \
                 see, with its flag.\nRing the bell three times in \
                 fog.";
    let file = |path: &str,
                change: &str,
                text: &str,
                before: Option<&str>| {
        json!({"path": path, "size": text.len(), "executable": false,
            "change": change, "text": text, "previousText": before})
    };
    let same =
        |path: &str, text: &str| file(path, "same", text, Some(text));
    let (bell_0, bell_1) = (
        "{ \"name\": \"bell\", \"rings\": 0 }",
        "{ \"name\": \"bell\", \"rings\": 1 }",
    );
    let log =
        "{ \"name\": \"log\", \"to\": \"https://ships.example\" }";
    let older = vec![
        same("agent.toml", toml_a),
        same(
            "prompts/day.md",
            "Sleep through the day.\nWake at noon.\nWatch the sea.",
        ),
        same("tools/bell.json", bell_0),
        same("tools/log.json", log),
    ];
    let first = older
        .iter()
        .map(|one| {
            let mut one = one.clone();
            one["change"] = json!("added");
            one["previousText"] = Value::Null;
            one
        })
        .collect::<Vec<_>>();
    let newest = vec![
        file("agent.toml", "changed", toml_b, Some(toml_a)),
        same("prompts/day.md", day),
        file("prompts/night.md", "added", night, None),
        file(
            "tools/bell.json",
            "changed",
            "{ \"name\": \"bell\", \"rings\": 3 }",
            Some("{ \"name\": \"bell\", \"rings\": 1 }"),
        ),
    ];
    let checked = vec![
        same("agent.toml", toml_a),
        file(
            "prompts/day.md",
            "changed",
            day,
            Some(
                "Sleep through the day.\nWake at noon.\nWatch the \
                 sea.",
            ),
        ),
        file("tools/bell.json", "changed", bell_1, Some(bell_0)),
        file("tools/log.json", "removed", "", Some(log)),
    ];
    [
        ("0.0.1", None, first),
        ("0.0.2", Some("0.0.1"), older),
        ("0.0.3", Some("0.0.2"), checked),
        ("0.0.4", Some("0.0.3"), newest),
    ]
    .into_iter()
    .map(|(version, against, files)| {
        let answer = json!({"version": version, "against": against,
            "files": files});
        ("l_keeper".into(), version.into(), answer)
    })
    .chain([(
        "l_ferry".into(),
        "0.0.2".into(),
        json!({"version": "0.0.2", "against": null, "files": [
            file("agent.toml", "added", "name = \"Ferryman\"", None),
        ]}),
    )])
    .collect()
}
