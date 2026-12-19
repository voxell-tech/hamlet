//! The tools agents use the web with. `web_search` and `web_fetch`
//! are made by the server itself, so every agent has them, workers
//! too. The others act on the agent's own page in a Web tab of the
//! chief's window: the server asks the window the chief used last
//! that draws Web panels, and waits for its answer (ADR 0017).

mod fetch;

use std::collections::BTreeMap;
use std::time::Duration;

use bevy_app::App;
use bevy_ecs::message::Messages;
use bevy_ecs::system::ResMut;
use hamlet_protocol::client::{
    self as protocol, RequestId, ServerMessage, WebAct, WebAnswer,
    WebAsk, is_on_this_machine, web_address,
};
use hamlet_protocol::runtime::{ToolSpec, ToolSpecReplay};
use hamlet_sandbox::scrub::scrub_text;
use hamlet_store::ids::AgentId;
use serde_json::{Value, json};
use tokio::sync::oneshot;

use crate::app::input::AddHandler;
use crate::calls::specs::spec;
use crate::clients::handlers::FromClient;
use crate::core::Core;
use crate::society::oversight::overview::{REASON, reason_schema};
use crate::tools::builtin::Outcome;
use crate::tools::builtin::truncate::{
    MAX_BYTES, character_end, format_size,
};

pub(crate) fn plugin(app: &mut App) {
    app.add_handler::<FromClient<protocol::WebWindow>, _>(window)
        .add_handler::<FromClient<WebAnswer>, _>(answer);
}

/// A window that draws Web panels came to the front.
fn window(
    mut received: ResMut<Messages<FromClient<protocol::WebWindow>>>,
    mut core: Core,
) {
    for FromClient { client, .. } in received.drain() {
        core.clients.web.fronted(client);
    }
}

/// A window answered a web ask.
fn answer(
    mut received: ResMut<Messages<FromClient<WebAnswer>>>,
    mut core: Core,
) {
    for FromClient { client, request } in received.drain() {
        core.clients.web.answered(client, request);
    }
}

/// How long a window may take to answer, past the act's own wait.
const ANSWER_WITHIN: Duration = Duration::from_secs(30);

/// What an agent is told when no window can draw its page.
const NO_WINDOW: &str = "No window with Web panels is open, so \
                         there is nowhere to load a page. Ask the \
                         chief to open one.";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tool {
    Search,
    Fetch,
    Open,
    Read,
    Console,
    Wait,
    Click,
    Type,
}

impl Tool {
    const ALL: [Self; 8] = [
        Self::Search,
        Self::Fetch,
        Self::Open,
        Self::Read,
        Self::Console,
        Self::Wait,
        Self::Click,
        Self::Type,
    ];

    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Search => "web_search",
            Self::Fetch => "web_fetch",
            Self::Open => "web_open",
            Self::Read => "web_read",
            Self::Console => "web_console",
            Self::Wait => "web_wait",
            Self::Click => "web_click",
            Self::Type => "web_type",
        }
    }

    pub(crate) fn named(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.name() == name)
    }
}

pub(crate) fn specs() -> Vec<ToolSpec> {
    vec![
        spec(
            Tool::Search.name(),
            "Search the web and get the top results: title, address \
             and snippet of each. It needs no window. Read a result \
             with web_fetch.",
            json!({
                "type": "object",
                "required": ["query"],
                "properties": {
                    "query": {
                        "type": "string",
                        "description": "The words to search for.",
                    },
                },
            }),
            ToolSpecReplay::Safe,
        ),
        spec(
            Tool::Fetch.name(),
            "Fetch a page of another machine and get its text, \
             without scripts, styles or markup. It needs no window, \
             and runs no scripts: use web_open for a page that needs \
             them, or one on this machine.",
            json!({
                "type": "object",
                "required": ["address"],
                "properties": {
                    "address": {
                        "type": "string",
                        "description":
                            "The page's address, as http or https.",
                    },
                },
            }),
            ToolSpecReplay::Safe,
        ),
        spec(
        Tool::Open.name(),
        "Load a page in your own Web tab, which the chief can watch, \
         and wait for it to load. Use it to see a site you serve, \
         such as http://localhost:5173, or a file you made. A site \
         on another machine needs the network. Your tab keeps its \
         own session, apart from the chief's, and closes when you \
         end.",
        json!({
            "type": "object",
            "required": ["address"],
            "properties": {
                "address": {
                    "type": "string",
                    "description":
                        "The page's address. localhost:5173 and \
                         example.com are read as http and https.",
                },
                (REASON): reason_schema(),
            },
        }),
        ToolSpecReplay::Safe,
        ),
        spec(
            Tool::Read.name(),
            "Read the page in your Web tab as the browser built it, \
             after its scripts ran: its title, address and text, then \
             its links, buttons and fields, each with a number that \
             web_click and web_type take. The numbers last until the \
             next read. With html, its HTML instead.",
            json!({
                "type": "object",
                "properties": {
                    "html": {
                        "type": "boolean",
                        "description":
                            "Give the page's HTML rather than its text \
                             and elements. Defaults to false.",
                    },
                },
            }),
            ToolSpecReplay::Safe,
        ),
        spec(
            Tool::Console.name(),
            "Show what the page in your Web tab wrote to its console, \
             the errors that went uncaught in it and the loads that \
             failed, since you last looked: the first place to see \
             whether a site you built works.",
            json!({"type": "object", "properties": {}}),
            ToolSpecReplay::Safe,
        ),
        spec(
            Tool::Wait.name(),
            "Wait for the page in your Web tab: for some text to show \
             on it, for an element a CSS selector matches to be on \
             it, or, given neither, for it to finish loading.",
            json!({
                "type": "object",
                "properties": {
                    "text": {"type": "string"},
                    "selector": {"type": "string"},
                    "seconds": {
                        "type": "number",
                        "description": format!(
                            "The most seconds to wait, at most {}. \
                             Defaults to 10.",
                            protocol::WEB_WAIT_MOST
                        ),
                    },
                },
            }),
            ToolSpecReplay::Safe,
        ),
        spec(
            Tool::Click.name(),
            "Click an element of the page in your Web tab: a link, \
             button or field, by the number web_read gave it or by a \
             CSS selector. It does not wait for a page it opens; use \
             web_wait for that.",
            json!({
                "type": "object",
                "required": ["target"],
                "properties": {"target": target_schema()},
            }),
            ToolSpecReplay::Unsafe,
        ),
        spec(
            Tool::Type.name(),
            "Type into a field of the page in your Web tab, by the \
             number web_read gave it or by a CSS selector. The text \
             takes the place of what the field held. With submit, \
             Enter is pressed after it, as for a search or a login.",
            json!({
                "type": "object",
                "required": ["target", "text"],
                "properties": {
                    "target": target_schema(),
                    "text": {"type": "string"},
                    "submit": {
                        "type": "boolean",
                        "description":
                            "Press Enter after the text. Defaults to \
                             false.",
                    },
                },
            }),
            ToolSpecReplay::Unsafe,
        ),
    ]
}

/// The schema of the element a tool acts on.
fn target_schema() -> Value {
    json!({
        "type": ["integer", "string"],
        "description":
            "The element's number from your last web_read, or a CSS \
             selector.",
    })
}

/// Whether a call of `tool` with `arguments` reaches beyond this
/// machine.
pub(crate) fn reaches_network(tool: Tool, arguments: &Value) -> bool {
    match tool {
        Tool::Search | Tool::Fetch => true,
        Tool::Open => arguments
            .get("address")
            .and_then(Value::as_str)
            .and_then(web_address)
            .is_some_and(|address| !is_on_this_machine(&address)),
        Tool::Read
        | Tool::Console
        | Tool::Wait
        | Tool::Click
        | Tool::Type => false,
    }
}

/// The windows that draw Web panels, and the asks they owe answers
/// to.
#[derive(Default)]
pub(crate) struct Windows {
    /// Each window's turn in the front, the last the highest.
    fronts: BTreeMap<u64, u64>,
    turn: u64,
    asked: BTreeMap<RequestId, Asked>,
}

struct Asked {
    client: u64,
    answer: oneshot::Sender<WebAnswer>,
}

impl Windows {
    /// `client` draws Web panels and came to the front.
    pub(crate) fn fronted(&mut self, client: u64) {
        self.turn += 1;
        self.fronts.insert(client, self.turn);
    }

    /// The window the chief used last of those that draw Web panels.
    fn front(&self) -> Option<u64> {
        self.fronts
            .iter()
            .max_by_key(|(_, turn)| **turn)
            .map(|(client, _)| *client)
    }

    /// Passes `answer` to the call waiting for it, if `client` was
    /// asked.
    pub(crate) fn answered(
        &mut self,
        client: u64,
        answer: WebAnswer,
    ) {
        if self
            .asked
            .get(&answer.to)
            .is_some_and(|asked| asked.client == client)
            && let Some(asked) = self.asked.remove(&answer.to)
        {
            let _ = asked.answer.send(answer);
        }
    }

    /// `client` left: its asks fail.
    pub(crate) fn gone(&mut self, client: u64) {
        self.fronts.remove(&client);
        self.asked.retain(|_, asked| asked.client != client);
    }
}

/// `text` cut to the most a tool shows, at a character.
fn cut(text: &str) -> String {
    if text.len() <= MAX_BYTES {
        return text.to_owned();
    }
    let end = character_end(text.as_bytes(), MAX_BYTES);
    format!(
        "{}\n\n[cut at {} of {}]",
        &text[..end],
        format_size(end),
        format_size(text.len())
    )
}

/// The element a call names in its `target`.
fn target(
    arguments: &BTreeMap<String, Value>,
) -> Result<String, String> {
    match arguments.get("target") {
        Some(Value::Number(number)) => Ok(number.to_string()),
        Some(Value::String(words)) if !words.trim().is_empty() => {
            Ok(words.trim().to_owned())
        }
        _ => Err("Name the element by its number from web_read, or \
                  by a CSS selector."
            .into()),
    }
}

/// The act a call of `tool` with `arguments` requests, or the words
/// of one that cannot be asked.
fn act_of(
    tool: Tool,
    arguments: &BTreeMap<String, Value>,
) -> Result<WebAct, String> {
    match tool {
        Tool::Search | Tool::Fetch => {
            Err("It is made by the server, not asked of a window."
                .into())
        }
        Tool::Open => {
            let typed = arguments
                .get("address")
                .and_then(Value::as_str)
                .unwrap_or_default();
            let address = web_address(typed)
                .filter(|address| {
                    address.len() <= protocol::WEB_ADDRESS_MOST
                })
                .ok_or_else(|| {
                    format!("`{typed}` is not an address to load.")
                })?;
            Ok(WebAct::Open { address })
        }
        Tool::Console => Ok(WebAct::Console {}),
        Tool::Click => Ok(WebAct::Click {
            target: target(arguments)?,
        }),
        Tool::Type => Ok(WebAct::Type {
            target: target(arguments)?,
            text: arguments
                .get("text")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned(),
            submit: arguments
                .get("submit")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
        Tool::Wait => {
            let words = |key: &str| {
                arguments
                    .get(key)
                    .and_then(Value::as_str)
                    .map(str::trim)
                    .filter(|words| !words.is_empty())
                    .map(String::from)
            };
            let seconds = arguments
                .get("seconds")
                .and_then(Value::as_f64)
                .filter(|seconds| seconds.is_finite())
                .map_or(10.0, f64::ceil)
                .clamp(1.0, f64::from(protocol::WEB_WAIT_MOST))
                as u32;
            Ok(WebAct::Wait {
                text: words("text"),
                selector: words("selector"),
                seconds,
            })
        }
        Tool::Read => Ok(WebAct::Read {
            html: arguments
                .get("html")
                .and_then(Value::as_bool)
                .unwrap_or(false),
        }),
    }
}

/// Asks the window in front to carry out `tool` with `arguments` on
/// `agent`'s page, its page let onto other machines with `net`; what
/// is left waits for the answer.
pub(crate) fn call(
    core: &mut Core<'_, '_>,
    agent: AgentId,
    tool: Tool,
    arguments: &BTreeMap<String, Value>,
    net: bool,
) -> anyhow::Result<impl Future<Output = Outcome> + Send + 'static> {
    use futures::future::Either;
    let secrets = core.credentials.secrets();
    if matches!(tool, Tool::Search | Tool::Fetch) {
        let text = |key: &str| {
            arguments
                .get(key)
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_owned()
        };
        let (query, address) = (text("query"), text("address"));
        return Ok(Either::Left(async move {
            let found = match tool {
                Tool::Search => fetch::search(&query).await,
                _ => fetch::fetch(&address).await,
            };
            let mut outcome = match found {
                Ok(words) => Outcome::text(cut(&words)),
                Err(words) => Outcome::failed(words),
            };
            outcome.text = scrub_text(&secrets, &outcome.text);
            outcome
        }));
    }
    let asked = match act_of(tool, arguments) {
        Err(words) => Err(words),
        Ok(act) => match core.clients.web.front() {
            None => Err(NO_WINDOW.to_owned()),
            Some(client) => {
                let id = RequestId::new();
                let (answer, waiting) = oneshot::channel();
                core.clients
                    .web
                    .asked
                    .insert(id.clone(), Asked { client, answer });
                let ask = WebAsk {
                    id,
                    agent: protocol::AgentId(u64::try_from(agent.0)?),
                    net,
                    act,
                };
                let within = ANSWER_WITHIN
                    + Duration::from_secs(u64::from(ask.act.waits()));
                core.connections
                    .send(client, ServerMessage::Web(ask));
                Ok((waiting, within))
            }
        },
    };
    Ok(Either::Right(async move {
        let outcome = match asked {
            Err(words) => Outcome::failed(words),
            Ok((waiting, within)) => {
                match tokio::time::timeout(within, waiting).await {
                    Ok(Ok(answer)) if answer.failed => {
                        Outcome::failed(answer.text)
                    }
                    Ok(Ok(answer)) => {
                        Outcome::text(cut(&answer.text))
                    }
                    Ok(Err(_)) => Outcome::failed(
                        "The window closed before it answered.",
                    ),
                    Err(_) => Outcome::failed(format!(
                        "The window did not answer within {} s.",
                        within.as_secs()
                    )),
                }
            }
        };
        let mut outcome = outcome;
        outcome.text = scrub_text(&secrets, &outcome.text);
        outcome
    }))
}
