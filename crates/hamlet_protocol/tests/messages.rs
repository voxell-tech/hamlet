//! Wire messages through the public types.

use hamlet_protocol::client::*;
use serde_json::{Value, json};

const ID: &str = "00000000-0000-4000-8000-000000000001";
const IMAGE: &str =
    "0000000000000000000000000000000000000000000000000000000000000001";

fn id() -> RequestId {
    ID.parse().unwrap()
}

fn client(message: ClientMessage, wire: Value) {
    assert_eq!(serde_json::to_value(&message).unwrap(), wire);
    assert_eq!(
        serde_json::from_value::<ClientMessage>(wire).unwrap(),
        message
    );
}

#[test]
fn catalogue_edits_preserve_missing_null_and_assigned_prices() {
    for (price, set) in [
        (None, json!({})),
        (Some(None), json!({"price": null})),
        (
            Some(Some(Price {
                input: 1.0,
                output: 2.0,
            })),
            json!({"price": {"input": 1.0, "output": 2.0}}),
        ),
    ] {
        client(
            ClientMessage::Edit(Edit::Catalogue {
                id: id(),
                model: "faux/test".into(),
                set: EditCatalogueSet {
                    images: None,
                    price,
                    note: None,
                },
            }),
            json!({"type": "edit", "id": ID, "doc": "catalogue", "model": "faux/test", "set": set}),
        );
    }
}

fn agent() -> AgentId {
    AgentId(2)
}

fn chat() -> ChatRef {
    ChatRef { with: agent() }
}

#[test]
fn hello_carries_the_version_and_token() {
    client(
        ClientMessage::Hello(Hello {
            v: VERSION,
            token: "test-token".into(),
        }),
        json!({"type": "hello", "v": VERSION.to_string(), "token": "test-token"}),
    );
}

#[test]
fn chief_requests_carry_addresses_ids_and_choices() {
    client(
        ClientMessage::Say(Say {
            defer_compaction: false,
            files: Vec::new(),
            id: id(),
            images: Vec::new(),
            queue: false,
            to: agent(),
            text: "Hello".into(),
        }),
        json!({"type": "say", "id": ID, "to": 2, "text": "Hello"}),
    );
    client(
        ClientMessage::Say(Say {
            defer_compaction: true,
            files: Vec::new(),
            id: id(),
            images: Vec::new(),
            queue: false,
            to: agent(),
            text: "Go on".into(),
        }),
        json!({"type": "say", "deferCompaction": true, "id": ID, "to": 2, "text": "Go on"}),
    );
    client(
        ClientMessage::Say(Say {
            defer_compaction: false,
            files: Vec::new(),
            id: id(),
            images: Vec::new(),
            queue: true,
            to: agent(),
            text: "Later".into(),
        }),
        json!({"type": "say", "id": ID, "queue": true, "to": 2, "text": "Later"}),
    );
    client(
        ClientMessage::Say(Say {
            defer_compaction: false,
            files: Vec::new(),
            id: id(),
            images: vec![
                AttachedImage::last(IMAGE.parse().unwrap()),
                AttachedImage {
                    at: Some(2),
                    id: IMAGE.parse().unwrap(),
                },
            ],
            queue: false,
            to: agent(),
            text: "Look".into(),
        }),
        json!({"type": "say", "id": ID, "images": [{"id": IMAGE}, {"at": 2, "id": IMAGE}], "to": 2, "text": "Look"}),
    );
    client(
        ClientMessage::Say(Say {
            defer_compaction: false,
            files: vec![AttachedFile {
                at: Some(4),
                id: IMAGE.parse().unwrap(),
                name: "notes/a.md".into(),
                size: 3,
            }],
            id: id(),
            images: Vec::new(),
            queue: false,
            to: agent(),
            text: "Read".into(),
        }),
        json!({"type": "say", "id": ID, "files": [{"at": 4, "id": IMAGE, "name": "notes/a.md", "size": 3}], "to": 2, "text": "Read"}),
    );
    client(
        ClientMessage::PutFile(PutFile { id: id(), size: 3 }),
        json!({"type": "put-file", "id": ID, "size": 3}),
    );
    client(
        ClientMessage::PutFilePart(PutFilePart {
            data: "YWJj".into(),
            id: id(),
            offset: 0,
            upload: "u".into(),
        }),
        json!({"type": "put-file-part", "id": ID, "data": "YWJj", "offset": 0, "upload": "u"}),
    );
    client(
        ClientMessage::Answer(Answer {
            id: id(),
            wait: "wait-1".into(),
            choice: Choice::Allow,
            text: None,
            picks: None,
        }),
        json!({"type": "answer", "id": ID, "wait": "wait-1", "choice": "allow"}),
    );
    client(
        ClientMessage::Answer(Answer {
            id: id(),
            wait: "wait-1".into(),
            choice: Choice::Reply,
            text: Some("Yes".into()),
            picks: None,
        }),
        json!({"type": "answer", "id": ID, "wait": "wait-1", "choice": "reply", "text": "Yes"}),
    );
    client(
        ClientMessage::Stop(Stop {
            id: id(),
            agent: None,
        }),
        json!({"type": "stop", "id": ID}),
    );
    client(
        ClientMessage::Stop(Stop {
            id: id(),
            agent: Some(agent()),
        }),
        json!({"type": "stop", "id": ID, "agent": 2}),
    );
    client(
        ClientMessage::Rewind(Rewind {
            id: id(),
            chat: chat(),
            item: "entry:0".into(),
        }),
        json!({"type": "rewind", "id": ID, "chat": {"with": 2}, "item": "entry:0"}),
    );
    client(
        ClientMessage::Compact(Compact {
            id: id(),
            to: agent(),
        }),
        json!({"type": "compact", "id": ID, "to": 2}),
    );
    client(
        ClientMessage::Withdraw(Withdraw {
            id: id(),
            chat: chat(),
            item: "queued:chief:1".into(),
        }),
        json!({"type": "withdraw", "id": ID, "chat": {"with": 2}, "item": "queued:chief:1"}),
    );
    client(
        ClientMessage::Retry(Retry {
            id: id(),
            to: agent(),
        }),
        json!({"type": "retry", "id": ID, "to": 2}),
    );
}

#[test]
fn edits_choose_the_document_and_keep_limits_set_and_whole_distinct()
{
    client(
        ClientMessage::Edit(Edit::Charter {
            id: id(),
            text: None,
        }),
        json!({"type": "edit", "id": ID, "doc": "charter", "text": null}),
    );
    client(
        ClientMessage::Edit(Edit::Charter {
            id: id(),
            text: Some("Be kind".into()),
        }),
        json!({"type": "edit", "id": ID, "doc": "charter", "text": "Be kind"}),
    );
    client(
        ClientMessage::Edit(Edit::Character {
            id: id(),
            profile: ProfileId(1),
            text: "Careful".into(),
        }),
        json!({"type": "edit", "id": ID, "doc": "character", "profile": 1, "text": "Careful"}),
    );
    for (of, wire) in [
        (Keeper::Profile(ProfileId(1)), json!({"profile": 1})),
        (Keeper::Agent(agent()), json!({"agent": 2})),
    ] {
        client(
            ClientMessage::Edit(Edit::Memory {
                id: id(),
                of,
                path: "notes.md".into(),
                text: "Remember".into(),
            }),
            json!({"type": "edit", "id": ID, "doc": "memory", "of": wire, "path": "notes.md", "text": "Remember"}),
        );
    }
    for value in [json!(2.0), Value::Null] {
        client(
            ClientMessage::Edit(Edit::Limits(EditLimits::Set {
                id: id(),
                hamlet: Some("home".into()),
                reason: None,
                set: LimitsEdit {
                    section: "budget".into(),
                    key: "cost".into(),
                    value: value.clone(),
                },
            })),
            json!({"type": "edit", "id": ID, "doc": "limits", "hamlet": "home", "set": {"section": "budget", "key": "cost", "value": value}}),
        );
    }
    client(
        ClientMessage::Edit(Edit::Limits(EditLimits::Whole {
            id: id(),
            hamlet: Some("home".into()),
            reason: Some("Room to grow".into()),
            whole: std::collections::BTreeMap::from([(
                "toldDays".into(),
                json!(4),
            )]),
        })),
        json!({"type": "edit", "id": ID, "doc": "limits", "hamlet": "home", "reason": "Room to grow", "whole": {"toldDays": 4}}),
    );
    client(
        ClientMessage::Edit(Edit::Limits(EditLimits::Whole {
            id: id(),
            hamlet: None,
            reason: None,
            whole: std::collections::BTreeMap::new(),
        })),
        json!({"type": "edit", "id": ID, "doc": "limits", "whole": {}}),
    );
    client(
        ClientMessage::Edit(Edit::Settings {
            id: id(),
            set: EditSettingsSet {
                model: Some("faux/test".into()),
                agent_model: Some("faux/small".into()),
                context_cap: Some(150_000),
                allow_net: Some(false),
                endpoints: Some(vec![Endpoint {
                    name: "local".into(),
                    base_url: "http://localhost:8080".into(),
                }]),
                ..EditSettingsSet::default()
            },
        }),
        json!({"type": "edit", "id": ID, "doc": "settings", "set": {"model": "faux/test", "agentModel": "faux/small", "contextCap": 150000, "allowNet": false, "endpoints": [{"name": "local", "baseUrl": "http://localhost:8080"}]}}),
    );
    client(
        ClientMessage::Edit(Edit::Settings {
            id: id(),
            set: EditSettingsSet::default(),
        }),
        json!({"type": "edit", "id": ID, "doc": "settings", "set": {}}),
    );
    client(
        ClientMessage::Edit(Edit::Catalogue {
            id: id(),
            model: "faux/test".into(),
            set: EditCatalogueSet {
                images: Some(Some(ImageInput {
                    per_line: Some(4),
                    ..Default::default()
                })),
                price: None,
                note: Some("Local".into()),
            },
        }),
        json!({"type": "edit", "id": ID, "doc": "catalogue", "model": "faux/test", "set": {"images": {"perLine": 4}, "note": "Local"}}),
    );
    client(
        ClientMessage::Edit(Edit::Outfit {
            id: id(),
            wearer: Wearer::Agent { agent: AgentId(2) },
            set: OutfitSet {
                skin: Some(Some("agent-skin-sakura@1.0.0".into())),
                emote: Some(None),
                mesh: None,
            },
        }),
        json!({"type": "edit", "id": ID, "doc": "outfit", "wearer": {"agent": 2}, "set": {"skin": "agent-skin-sakura@1.0.0", "emote": null}}),
    );
    client(
        ClientMessage::Edit(Edit::Outfit {
            id: id(),
            wearer: Wearer::Hamlet {
                hamlet: "home".into(),
            },
            set: OutfitSet::default(),
        }),
        json!({"type": "edit", "id": ID, "doc": "outfit", "wearer": {"hamlet": "home"}, "set": {}}),
    );
}

#[test]
fn watches_open_pages_and_close_without_a_request_id() {
    client(
        ClientMessage::Open(Open {
            id: id(),
            chat: chat(),
            before: Some("entry:0".into()),
        }),
        json!({"type": "open", "id": ID, "chat": {"with": 2}, "before": "entry:0"}),
    );
    client(
        ClientMessage::Close(Close { chat: chat() }),
        json!({"type": "close", "chat": {"with": 2}}),
    );
}

#[test]
fn logins_start_answer_and_cancel_without_repeating_the_type_tag() {
    client(
        ClientMessage::Login(Login::Start {
            id: id(),
            start: LoginStart {
                provider: "openai".into(),
                method: LoginMethod::Key,
            },
        }),
        json!({"type": "login", "id": ID, "start": {"provider": "openai", "method": "key"}}),
    );
    client(
        ClientMessage::Login(Login::Start {
            id: id(),
            start: LoginStart {
                provider: "chatgpt".into(),
                method: LoginMethod::Subscription,
            },
        }),
        json!({"type": "login", "id": ID, "start": {"provider": "chatgpt", "method": "subscription"}}),
    );
    client(
        ClientMessage::Login(Login::Reply {
            id: id(),
            reply: LoginReply {
                login: "login-1".into(),
                value: "fake-key".into(),
            },
        }),
        json!({"type": "login", "id": ID, "reply": {"login": "login-1", "value": "fake-key"}}),
    );
    client(
        ClientMessage::Login(Login::Cancel {
            id: id(),
            cancel: "login-1".into(),
        }),
        json!({"type": "login", "id": ID, "cancel": "login-1"}),
    );
    client(
        ClientMessage::Login(Login::Forget {
            id: id(),
            forget: "openrouter".into(),
        }),
        json!({"type": "login", "id": ID, "forget": "openrouter"}),
    );
    client(
        ClientMessage::Login(Login::Unseal {
            id: id(),
            unseal: Unseal {
                data_key: "a2V5".into(),
                sealed: "v1:c2VhbGVk".into(),
            },
        }),
        json!({"type": "login", "id": ID, "unseal": {"dataKey": "a2V5", "sealed": "v1:c2VhbGVk"}}),
    );
}

#[test]
fn checks_and_reads_select_what_the_chief_requested() {
    client(
        ClientMessage::Check(Check::Model {
            id: id(),
            model: Some("faux/test".into()),
        }),
        json!({"type": "check", "id": ID, "what": "model", "model": "faux/test"}),
    );
    client(
        ClientMessage::Check(Check::Model {
            id: id(),
            model: None,
        }),
        json!({"type": "check", "id": ID, "what": "model"}),
    );
    client(
        ClientMessage::Check(Check::Connection { id: id() }),
        json!({"type": "check", "id": ID, "what": "connection"}),
    );
    client(
        ClientMessage::Read(Read::Prompt {
            id: id(),
            agent: agent(),
        }),
        json!({"type": "read", "id": ID, "what": "prompt", "agent": 2}),
    );
    client(
        ClientMessage::Read(Read::Models {
            id: id(),
            refresh: Some(true),
        }),
        json!({"type": "read", "id": ID, "what": "models", "refresh": true}),
    );
    client(
        ClientMessage::Read(Read::Models {
            id: id(),
            refresh: None,
        }),
        json!({"type": "read", "id": ID, "what": "models"}),
    );
    client(
        ClientMessage::Read(Read::Papers {
            id: id(),
            of: Keeper::Agent(agent()),
            full: Some(true),
        }),
        json!({"type": "read", "id": ID, "what": "papers", "of": {"agent": 2}, "full": true}),
    );
    client(
        ClientMessage::Read(Read::Papers {
            id: id(),
            of: Keeper::Profile(ProfileId(1)),
            full: None,
        }),
        json!({"type": "read", "id": ID, "what": "papers", "of": {"profile": 1}}),
    );
    client(
        ClientMessage::Read(Read::Charter { id: id() }),
        json!({"type": "read", "id": ID, "what": "charter"}),
    );
}

fn server(wire: Value) -> ServerMessage {
    let message =
        serde_json::from_value::<ServerMessage>(wire.clone())
            .unwrap();
    assert_eq!(serde_json::to_value(&message).unwrap(), wire);
    message
}

fn limits_wire() -> Value {
    json!({
        "budget": {"period": "day", "cost": 5.0, "minutes": null},
        "channel": {"price": 0.01, "most": 24, "growsOverDays": 7},
        "reserved": {"add": false, "channels": true, "end": false, "merge": true},
        "model": null, "toldDays": 7, "protectedMinutes": 0,
        "asking": {"review": "remote", "questions": 3, "refusals": 3}
    })
}

fn hamlet_wire() -> Value {
    json!({
        "id": "home", "name": "Home", "folders": ["/tmp/work", "/tmp/docs"], "before": ["/tmp/old"],
        "supervised": true, "limits": limits_wire(),
        "budget": {
            "period": "day", "periodWords": "today", "gone": 0.25,
            "spent": {"tokens": 100, "micros": 1250000, "ms": 200},
            "caps": {"micros": 5000000, "ms": null}, "summary": "$1.25 today", "lines": ["100 tokens"],
            "left": 0.75, "remains": "$3.75 left"
        },
        "channels": [], "at": null, "lead": 2, "tier": 50, "chiefs": ["chief"]
    })
}

fn hand_wire() -> Value {
    json!({
        "id": 1, "kind": "hand", "access": "auto", "address": "hand", "name": null, "hamlet": null, "profile": null,
        "parent": null, "pin": null, "purpose": "", "since": 0, "lead": false, "model": "faux/test",
        "ownModel": null, "effort": null, "fast": false,
        "busy": false, "faulted": false,
        "activity": {"doing": "rest", "doingWords": "At rest", "step": 0, "failures": 0},
        "saying": {"text": "", "thought": false},
        "spent": {"tokens": 0, "micros": 0, "ms": 0, "cost": "$0.00"},
        "consulting": false, "skills": []
    })
}

fn agent_wire() -> Value {
    json!({
        "id": 2, "kind": "hamlet", "access": "accept-edits", "address": "agent#2", "name": "Fen", "hamlet": "home", "profile": 1,
        "parent": 1, "pin": "v1", "purpose": "Help the chief",
        "since": 1700000000000_i64, "lead": true, "model": "faux/test",
        "ownModel": "faux/test", "effort": "xhigh", "fast": true,
        "busy": true, "faulted": false,
        "activity": {"doing": "read-file", "doingWords": "Reading a file", "step": 2, "failures": 0},
        "saying": {"text": "Looking", "thought": true},
        "spent": {"tokens": 100, "micros": 1250000, "ms": 200, "cost": "$1.25"},
        "consulting": false, "skills": ["release"]
    })
}

fn profile_wire() -> Value {
    json!({
        "id": 1, "name": "founder", "chief": "chief", "since": 0,
        "arrival": "waiting", "arrivalBy": "chief",
        "skills": ["release"], "versions": [{"at": 5, "name": "v1", "note": "First"}], "agents": [2]
    })
}

fn change_wire() -> Value {
    json!({
        "path": "NOTES.md", "created": false,
        "lines": [{"mark": " ", "text": "Same"}, {"mark": "+", "text": "New"}, {"mark": "-", "text": "Old"}],
        "total": 3, "added": 1, "removed": 1, "count": "1 added, 1 removed"
    })
}

fn wait_wire() -> Value {
    json!({
        "id": "wait-1", "by": "agent#2", "agent": 2,
        "about": "NOTES.md", "subject": "NOTES.md", "change": change_wire(),
        "answers": ["allow", "always", "deny", "go", "withdraw", "reply", "dismiss"],
        "since": 1700000000000_u64, "asked": 1, "chat": {"with": 2},
        "detail": {"kind": "approval", "danger": "edit", "says": "wants to edit", "always": "conversation"}
    })
}

fn grants_wire() -> Value {
    json!([
        {"agent": 2, "name": "agent#2", "permission": "network", "by": "chief", "source": "grant"},
        {"agent": null, "name": "all", "permission": "unconfined", "by": null, "source": "limits"}
    ])
}

fn settings_wire() -> Value {
    json!({
        "model": "faux/test", "agentModel": "", "workerModel": "faux/small",
        "contextCap": 200000, "allowNet": false, "effort": "low",
        "newcomers": "hand", "character": "Curious.",
        "endpoints": [{"name": "local", "baseUrl": "http://localhost:8080", "key": false}],
        "unset": false, "link": {"state": "connected", "models": 1, "words": "Connected"},
        "mcp": {"servers": [], "faults": [], "found": []},
        "workspace": {"url": null, "running": null}
    })
}

fn providers_wire() -> Value {
    json!([{"id": "chatgpt", "name": "ChatGPT", "configured": false, "methods": ["key", "subscription"], "label": "Continue with ChatGPT"}])
}

fn state_wire() -> Value {
    json!({
        "type": "state", "epoch": 1, "revision": 2, "chief": "chief", "confinement": {"kind": "sandbox", "name": "Seatbelt"},
        "hamlets": [hamlet_wire()], "agents": [hand_wire(), agent_wire()], "waits": [wait_wire()],
        "grants": grants_wire(), "settings": settings_wire(), "providers": providers_wire(),
        "realm": "/home/chief/.hamlet", "hand": 1, "profiles": [profile_wire()], "limits": {"channelsBetween": true, "budget": {"period": "day", "cost": 5.0, "minutes": null}}, "library": [], "closed": [],
        "actions": [{"name": "permissions", "usage": "<address> <supervised|accept-edits|auto|full>", "description": "How far an agent goes without asking"}],
        "terminals": [terminal_wire()]
    })
}

fn terminal_wire() -> Value {
    json!({
        "id": "t-1", "name": "dev", "kind": "shell", "hamlet": "home",
        "agent": 2, "cols": 80, "rows": 24,
        "cwd": "/home/chief/work", "exit": null, "running": true, "title": "",
        "last": "cargo test", "named": true
    })
}

fn usage_wire() -> Value {
    json!({
        "calls": 2, "unreported": 0, "input": 100, "cached": 20, "output": 40, "reasoning": 10,
        "ms": 200, "micros": 500, "lastInput": 100, "summary": "140 tokens"
    })
}

#[test]
fn state_and_every_update_keep_the_servers_ready_made_values() {
    let ServerMessage::State(state) = server(state_wire()) else {
        panic!("Expected state")
    };
    assert_eq!(state.hand, AgentId(1));
    assert_eq!(state.agents[0].kind, AgentKind::Hand);
    assert_eq!(state.agents[1].address, "agent#2");
    assert_eq!(state.agents[1].activity.doing, Doing::ReadFile);
    assert_eq!(state.hamlets[0].lead, AgentId(2));
    assert_eq!(state.profiles[0].agents, [AgentId(2)]);
    assert_eq!(
        state.hamlets[0].budget.remains.as_deref(),
        Some("$3.75 left")
    );
    assert_eq!(
        state.waits[0].change.as_ref().unwrap().lines[0].mark,
        ChangeLinesMark::Space
    );
    let updates = [
        json!({"type": "hamlet", "hamlet": hamlet_wire()}),
        json!({"type": "agent", "agent": agent_wire()}),
        json!({"type": "agent-gone", "id": 2}),
        json!({"type": "profile", "profile": profile_wire()}),
        json!({"type": "profile-gone", "id": 1}),
        json!({"type": "wait", "wait": wait_wire()}),
        json!({"type": "wait-closed", "id": "wait-1", "how": "allowed"}),
        json!({"type": "grants", "grants": grants_wire()}),
        json!({"type": "settings", "settings": settings_wire()}),
        json!({"type": "providers", "providers": providers_wire()}),
        json!({"type": "terminal", "terminal": terminal_wire()}),
        json!({"type": "terminal-gone", "id": "t-1"}),
    ];
    for update in updates {
        let ServerMessage::Change(changes) = server(
            json!({"type": "change", "epoch": 1, "revision": 3, "changes": [update]}),
        ) else {
            panic!("Expected change")
        };
        assert_eq!(changes.changes.len(), 1);
    }
}

#[test]
fn terminal_output_and_requests_keep_their_shape() {
    server(
        json!({"type": "terminal", "terminal": "t-1", "data": "aGk=", "reset": true, "to": ID}),
    );
    server(
        json!({"type": "terminal", "terminal": "t-1", "data": "aGk=", "reset": false}),
    );
    client(
        ClientMessage::Terminal(Terminal::Open {
            cols: 80,
            id: id(),
            rows: 24,
        }),
        json!({"type": "terminal", "op": "open", "cols": 80, "rows": 24, "id": ID}),
    );
    client(
        ClientMessage::Terminal(Terminal::Input {
            data: "ls\r".into(),
            terminal: "t-1".into(),
        }),
        json!({"type": "terminal", "op": "input", "data": "ls\r", "terminal": "t-1"}),
    );
}

#[test]
fn turns_keep_every_operation_and_optional_nullable_tool_changes() {
    let mut operations = vec![
        json!({"op": "add", "item": {"id": "entry:0", "at": 10, "kind": "assistant", "text": "Hi"}}),
        json!({"op": "add", "item": {"id": "entry:1", "at": 10, "kind": "assistant", "text": "Hello"}, "replaces": "entry:0"}),
        json!({"op": "append", "item": "entry:1", "text": " chief"}),
        json!({"op": "close", "item": "tool:0", "exit": 7, "ms": 20, "failure": "Failed"}),
        json!({"op": "status", "working": true, "pending": 2, "held": false, "last": {"what": "Reading", "at": 10}}),
        json!({"op": "status", "working": false, "pending": 0, "held": true, "last": null}),
        json!({"op": "usage", "usage": usage_wire()}),
        json!({"op": "remove", "item": "queued:chief:1"}),
        json!({"op": "close", "item": "tool:0", "exit": 0, "ms": 1, "failure": null, "agent": 3}),
        json!({"op": "reset"}),
    ];
    for change in [Value::Null, change_wire()] {
        operations.push(json!({"op": "close", "item": "tool:0", "exit": 0, "ms": null, "failure": null, "change": change}));
    }
    for operation in operations {
        server(
            json!({"type": "turn", "chat": {"with": 2}, "ops": [operation]}),
        );
    }
    server(json!({"type": "turn", "chat": {"with": 2}, "ops": []}));
}

#[test]
fn transcripts_keep_every_item_kind_and_page_status() {
    let mut items = ["user", "assistant", "reasoning", "notice", "error", "summary", "merged"].into_iter()
        .map(|kind| json!({"id": kind, "at": 10, "kind": kind, "text": "Words"})).collect::<Vec<_>>();
    items[0]["chief"] = json!("chief");
    items[0]["rewindable"] = json!(true);
    items[0]["queued"] = json!(true);
    items[6]["from"] = json!(3);
    for (exit, change) in
        [(Value::Null, Value::Null), (json!(7), change_wire())]
    {
        items.push(json!({"id": "tool:0", "at": 10, "kind": "tool", "text": "", "tool": {
            "name": "bash", "call": {"kind": "command", "command": "echo test"},
            "summary": "echo test", "exit": exit, "ms": null, "failure": null, "change": change
        }}));
    }
    server(json!({
        "type": "transcript", "to": ID, "chat": {"with": 2},
        "items": items, "earlier": "entry:0", "last": {"what": "Reading", "at": 10},
        "working": true, "pending": 1, "held": false, "usage": usage_wire()
    }));
    server(json!({
        "type": "transcript", "chat": {"with": 2},
        "items": [], "earlier": null, "last": null, "working": false, "pending": 0, "held": true, "usage": usage_wire()
    }));
}

#[test]
fn login_steps_keep_their_request_and_payload() {
    for step in [
        json!({"url": "https://example.invalid/login", "instructions": "Open this"}),
        json!({"url": "https://example.invalid/login"}),
        json!({"code": "ABCD"}),
        json!({"prompt": "Key", "secret": true}),
        json!({"progress": "Waiting"}),
        json!({"done": "Connected"}),
        json!({"failed": "Cancelled"}),
    ] {
        server(
            json!({"type": "login", "login": "login-1", "to": ID, "step": step}),
        );
    }
    server(
        json!({"type": "login", "login": "login-1", "step": {"done": "Connected"}}),
    );
}

#[test]
fn faults_can_address_a_request_or_the_whole_connection() {
    server(json!({"type": "fault", "text": "Refused", "to": ID}));
    server(json!({"type": "fault", "text": "Refused"}));
}

#[test]
fn unknown_and_missing_nullable_fields_are_refused_at_every_level() {
    let mut state = state_wire();
    state["later"] = json!(true);
    let mut agent = state_wire();
    agent["agents"][1]["later"] = json!(true);
    let mut detail = state_wire();
    detail["waits"][0]["detail"]["later"] = json!(true);
    let mut at = state_wire();
    at["hamlets"][0].as_object_mut().unwrap().remove("at");
    let mut words = state_wire();
    words["settings"]["link"]
        .as_object_mut()
        .unwrap()
        .remove("words");
    for wire in [
        state,
        agent,
        detail,
        at,
        words,
        json!({"type": "read", "to": ID, "charter": {"text": "Be kind", "own": true}, "later": true}),
        json!({"type": "read", "to": ID, "charter": {"text": "Be kind", "own": true, "later": 1}}),
        json!({"type": "login", "login": "login-1", "step": {"done": "Connected", "later": 1}}),
    ] {
        assert!(
            serde_json::from_value::<ServerMessage>(wire.clone())
                .is_err(),
            "{wire}"
        );
    }
    for wire in [
        json!({"type": "hello", "v": VERSION.to_string(), "token": "t", "later": 1}),
        json!({"type": "edit", "id": ID, "doc": "limits", "hamlet": "home", "whole": {}, "later": 1}),
    ] {
        assert!(
            serde_json::from_value::<ClientMessage>(wire.clone())
                .is_err(),
            "{wire}"
        );
    }
}

#[test]
fn society_and_realm_fields_round_trip_without_losing_departures_or_profiles()
 {
    let mut wire = state_wire();
    let (a, b) = (json!(2), json!(3));
    wire["agents"][1]["left"] = json!({"how": "merged", "into": a, "at": 12, "by": "the lead", "reason": "Shared work", "words": "scout merged into founder"});
    wire["agents"][1]["consulting"] = json!(true);
    wire["hamlets"][0]["channels"] = json!([{"a": a, "b": b, "kind": "agreed", "messages": 10, "level": "rail", "lastFrom": null}]);
    wire["profiles"][0]["left"] =
        json!({"at": 14, "by": "the chief", "reason": "Retired"});
    wire["profiles"][0]["arrival"] = json!("housed");
    wire["hamlets"][0]["at"] = json!({"x": 2.5, "z": -3.5});
    wire["library"] = json!([{"name": "maps", "description": "Draw maps", "by": "scout"}]);
    wire["closed"] = json!([{"id": "mill", "name": "The Mill", "at": 13, "by": "the chief", "reason": "Finished"}]);
    server(wire.clone());
    wire["hamlets"][0]["at"] = Value::Null;
    wire["agents"][1]["left"]["into"] = Value::Null;
    server(wire);
}

#[test]
fn the_bazaar_takes_skills_and_founds_from_templates() {
    client(
        ClientMessage::TakeSkill(TakeSkill {
            files: vec![SkillText {
                path: "SKILL.md".into(),
                text: "---\nname: maps\n---\n".into(),
            }],
            from: "skills.sh/acme/maps".into(),
            id: id(),
            name: "maps".into(),
        }),
        json!({"type": "take-skill", "id": ID, "name": "maps", "from": "skills.sh/acme/maps", "files": [{"path": "SKILL.md", "text": "---\nname: maps\n---\n"}]}),
    );
    let settler = |name: &str| Settler {
        character: "Calm.".into(),
        name: name.into(),
        notes: "# Notes\n".into(),
        purpose: "Works.".into(),
        skills: vec![SettlerSkill {
            body: "Dig.".into(),
            description: "Digs.".into(),
            name: "dig".into(),
        }],
    };
    let settler_wire = |name: &str| json!({"name": name, "purpose": "Works.", "character": "Calm.", "notes": "# Notes\n", "skills": [{"name": "dig", "description": "Digs.", "body": "Dig."}]});
    client(
        ClientMessage::FoundFrom(FoundFrom {
            id: id(),
            template: Template {
                agents: vec![settler("miller")],
                lead: settler("boss"),
                name: "mill".into(),
                purpose: "Mill.".into(),
                title: "The Mill".into(),
            },
        }),
        json!({"type": "found-from", "id": ID, "template": {"name": "mill", "title": "The Mill", "purpose": "Mill.", "lead": settler_wire("boss"), "agents": [settler_wire("miller")]}}),
    );
}

#[test]
fn the_bazaar_settles_and_packs_packages() {
    client(
        ClientMessage::Settle(Settle {
            id: id(),
            into: Some("mill".into()),
            listing: "l_1".into(),
            sha256: "ab".repeat(32),
            size: 10,
            title: "Scribe".into(),
            version: "1.0.0".into(),
        }),
        json!({"type": "settle", "id": ID, "listing": "l_1", "title": "Scribe", "version": "1.0.0", "into": "mill", "size": 10, "sha256": "ab".repeat(32)}),
    );
    client(
        ClientMessage::SettlePart(SettlePart {
            data: "aGk=".into(),
            id: id(),
            offset: 0,
            upload: "u".into(),
        }),
        json!({"type": "settle-part", "id": ID, "upload": "u", "offset": 0, "data": "aGk="}),
    );
    client(
        ClientMessage::Read(Read::Package {
            id: id(),
            of: Packing::Hamlet {
                hamlet: "mill".into(),
                kind: "Workshop".into(),
                notes: false,
            },
        }),
        json!({"type": "read", "what": "package", "id": ID, "of": {"what": "hamlet", "hamlet": "mill", "kind": "Workshop", "notes": false}}),
    );
    client(
        ClientMessage::Read(Read::Package {
            id: id(),
            of: Packing::Agent {
                agent: agent(),
                notes: true,
            },
        }),
        json!({"type": "read", "what": "package", "id": ID, "of": {"what": "agent", "agent": 2, "notes": true}}),
    );
    client(
        ClientMessage::Read(Read::Bought { id: id() }),
        json!({"type": "read", "what": "bought", "id": ID}),
    );
    let bought = server(
        json!({"type": "read", "to": ID, "bought": [{"listing": "l_1", "kind": "tools", "title": "Cal", "version": "1.0.0", "names": ["cal"], "agents": []}]}),
    );
    assert!(matches!(
        bought,
        ServerMessage::Read(ReadResult::Bought { ref bought, .. })
            if bought[0].kind == PackageKind::Tools
    ));
    assert!(matches!(
        server(
            json!({"type": "read", "to": ID, "tools": [{"name": "cal", "description": "Dates."}]})
        ),
        ServerMessage::Read(ReadResult::Tools { .. })
    ));
    assert!(matches!(
        server(
            json!({"type": "read", "to": ID, "package": {"data": "aGk=", "offset": 0, "size": 2}})
        ),
        ServerMessage::Read(ReadResult::Package { .. })
    ));
    client(
        ClientMessage::Read(Read::Sealed {
            data_key: "a2V5".into(),
            id: id(),
        }),
        json!({"type": "read", "what": "sealed", "id": ID, "dataKey": "a2V5"}),
    );
    assert!(matches!(
        server(json!({"type": "read", "to": ID, "sealed": null})),
        ServerMessage::Read(ReadResult::Sealed { sealed: None, .. })
    ));
    assert!(matches!(
        server(
            json!({"type": "read", "to": ID, "sealed": "v1:c2VhbGVk"})
        ),
        ServerMessage::Read(ReadResult::Sealed {
            sealed: Some(_),
            ..
        })
    ));
}

#[test]
fn every_message_type_is_documented() {
    let page = include_str!("../../../docs/protocol.md");
    let mut generator =
        schemars::generate::SchemaSettings::draft2020_12()
            .for_serialize()
            .into_generator();
    let mut missing = Vec::new();
    for union in [
        generator.root_schema_for::<ClientMessage>(),
        generator.root_schema_for::<ServerMessage>(),
    ] {
        let union = union.to_value();
        let forms = union["oneOf"].as_array().unwrap();
        assert!(!forms.is_empty());
        for form in forms {
            let kind =
                form["properties"]["type"]["const"].as_str().unwrap();
            if !page.contains(&format!("`{kind}`")) {
                missing.push(kind.to_owned());
            }
        }
    }
    assert_eq!(
        missing,
        Vec::<String>::new(),
        "missing from docs/protocol.md"
    );
}
