//! The tools every agent works with (C16).

mod diff;
mod environment;
mod files;
mod find;
pub(crate) mod parcel;
mod search;
pub(crate) mod shell;
pub(crate) mod truncate;
mod walk;

#[cfg(test)]
mod tests;

use std::collections::BTreeMap;
use std::path::PathBuf;

use hamlet_os::fs::path::{self, text};
use hamlet_protocol::client::{AttachedFile, ImageId};
use hamlet_protocol::runtime::{
    Diagnostic, DiagnosticSeverity, ToolSpec, ToolSpecReplay,
};
use hamlet_sandbox::scrub::{scrub_text, scrub_value};
use hamlet_sandbox::{
    Env, FileError, Leftovers, Policy, Sandbox, SetupError, host_env,
};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value, json};

use self::parcel::{Sent, To};
use self::shell::{Dialect, Shells};
use crate::attachments::images::Limits;
use crate::realm::change::Done;
use crate::society::rejection::Rejection;

const FILE_TOOLS: [&str; 5] =
    ["read", "write", "edit", "search", "find"];

/// The preview of a file the agent may not read as text.
pub(crate) const UNREADABLE: &str =
    "[a file that could not be read as text]";

/// The places an agent's tools work in: its worktree, or a worker's
/// scratch folder, and the folder its hamlet works on (C20).
#[derive(Clone, Debug)]
pub struct Place {
    /// The agent's worktree, or a worker's scratch folder.
    pub worktree: PathBuf,
    /// The first folder its hamlet works on, where commands run and
    /// relative paths go.
    pub folder: Option<PathBuf>,
    /// The other folders its hamlet works on.
    pub also: Vec<PathBuf>,
    /// Its commands run with no sandbox (full access).
    pub unconfined: bool,
    /// The realm's folder, which the tools never read.
    pub realm: PathBuf,
    /// The folders they read and never write: the library, the tools
    /// added by hand, and a worker's starter's worktree.
    pub shared: Vec<PathBuf>,
}

/// A tool call's result: the text pi's own tool would return, and its
/// remarks apart.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Outcome {
    /// The output pi's own tool would return.
    pub text: String,
    pub error: bool,
    /// pi's details of the result.
    pub details: Option<Map<String, Value>>,
    /// Remarks on the result, in the order pi returns them.
    pub diagnostics: Vec<Diagnostic>,
    /// The images the result holds, kept in the realm's folder of
    /// them (C34).
    #[serde(default)]
    pub images: Vec<ImageId>,
}

/// The images the model of an agent takes, and where the realm
/// keeps them.
#[derive(Clone, Debug)]
pub(crate) struct Sight {
    pub folder: PathBuf,
    /// None when the model takes no images.
    pub limits: Option<Limits>,
}

impl Sight {
    /// A sight of no images.
    pub fn blind() -> Self {
        Self {
            folder: PathBuf::new(),
            limits: None,
        }
    }
}

impl Outcome {
    pub(crate) fn text(text: impl Into<String>) -> Self {
        Self {
            text: text.into(),
            error: false,
            details: None,
            diagnostics: Vec::new(),
            images: Vec::new(),
        }
    }

    pub(crate) fn failed(text: impl Into<String>) -> Self {
        Self {
            error: true,
            ..Self::text(text)
        }
    }

    /// A call that threw, as pi reports it: no text and one error.
    pub(crate) fn thrown(
        code: &str,
        message: impl Into<String>,
    ) -> Self {
        Self {
            diagnostics: vec![diagnostic(
                DiagnosticSeverity::Error,
                code,
                message,
            )],
            ..Self::failed("")
        }
    }
}

pub(crate) fn diagnostic(
    severity: DiagnosticSeverity,
    code: &str,
    message: impl Into<String>,
) -> Diagnostic {
    Diagnostic {
        severity,
        code: code.into(),
        message: message.into(),
    }
}

/// The names a hand tool may not take.
pub(crate) fn reserved_names() -> impl Iterator<Item = String> {
    specs(&Shells::local())
        .into_iter()
        .chain(crate::web::specs())
        .map(|tool| tool.name)
        .chain(Dialect::ALL.map(|dialect| dialect.tool().to_owned()))
}

/// The tools a model is offered, with `shells` among them.
pub fn specs(shells: &Shells) -> Vec<ToolSpec> {
    let spec =
        |name: &str, description: String, parameters, replay| {
            ToolSpec {
                name: name.into(),
                description,
                parameters: object(parameters),
                replay,
                retain: None,
            }
        };
    let string = |description: &str| json!({"type": "string", "description": description});
    let number = |description: &str| json!({"type": "number", "description": description});
    let mut specs = vec![
        spec(
            "read",
            "Read the contents of a file. Supports text files and \
             images (jpg, png, gif, webp). Images are sent as \
             attachments. For text files, output is truncated to \
             2000 lines or 50KB (whichever is hit first). Use \
             offset/limit for large files. When you need the full \
             file, continue with offset until complete."
                .into(),
            json!({
                "type": "object",
                "required": ["path"],
                "properties": {
                    "path": string(
                        "Path to the file to read (relative or absolute)"
                    ),
                    "offset": number(
                        "Line number to start reading from (1-indexed)"
                    ),
                    "limit": number("Maximum number of lines to read"),
                },
            }),
            ToolSpecReplay::Safe,
        ),
        spec(
            "write",
            "Write content to a file. Creates the file if it \
             doesn't exist, overwrites if it does. Automatically \
             creates parent directories."
                .into(),
            json!({
                "type": "object",
                "required": ["path", "content"],
                "properties": {
                    "path": string(
                        "Path to the file to write (relative or absolute)"
                    ),
                    "content": string("Content to write to the file"),
                },
            }),
            ToolSpecReplay::Unsafe,
        ),
        spec(
            "edit",
            "Edit a single file using exact text replacement. Every \
             edits[].oldText must match a unique, non-overlapping \
             region of the original file. If two changes affect the \
             same block or nearby lines, merge them into one edit \
             instead of emitting overlapping edits. Do not include \
             large unchanged regions just to connect distant \
             changes."
                .into(),
            json!({
                "type": "object",
                "required": ["path", "edits"],
                "properties": {
                    "path": string(
                        "Path to the file to edit (relative or absolute)"
                    ),
                    "edits": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["oldText", "newText"],
                            "properties": {
                                "oldText": string(
                                    "Exact text for one targeted \
                                     replacement. It must be unique in \
                                     the original file and must not \
                                     overlap with any other \
                                     edits[].oldText in the same call."
                                ),
                                "newText": string(
                                    "Replacement text for this targeted \
                                     edit."
                                ),
                            },
                        },
                        "description": "One or more targeted \
                                        replacements. Each edit is \
                                        matched against the original \
                                        file, not incrementally. Do not \
                                        include overlapping or nested \
                                        edits. If two changes touch the \
                                        same block or nearby lines, \
                                        merge them into one edit \
                                        instead.",
                    },
                },
            }),
            ToolSpecReplay::Unsafe,
        ),
    ];
    specs.extend(shells.specs());
    specs.extend([
        spec(
            "search",
            search::DESCRIPTION.into(),
            json!({
                "type": "object",
                "required": ["pattern"],
                "properties": {
                    "pattern": string(
                        "A regular expression, such as `fn main` or \
                         `TODO|FIXME`."
                    ),
                    "path": string(
                        "The folder or file to search. Leave out for the \
                         folder commands run in."
                    ),
                    "name": string(
                        "Only files whose name matches, such as `*.rs`."
                    ),
                    "ignore_case": {"type": "boolean"},
                },
            }),
            ToolSpecReplay::Safe,
        ),
        spec(
            "find",
            find::DESCRIPTION.into(),
            json!({
                "type": "object",
                "properties": {
                    "path": string(
                        "The folder. Leave out for the folder commands \
                         run in."
                    ),
                    "name": string(
                        "A file name with `*` and `?`, such as `*.toml` \
                         or `mod.rs`. With a `/` in it, it is matched \
                         against the path under the folder."
                    ),
                },
            }),
            ToolSpecReplay::Safe,
        ),
    ]);
    specs
}

fn object(value: Value) -> BTreeMap<String, Value> {
    match value {
        Value::Object(map) => map.into_iter().collect(),
        _ => BTreeMap::new(),
    }
}

/// An agent's tools: on this machine under the sandbox, or in a
/// remote workspace.
pub(crate) enum ToolSession {
    Local {
        place: Place,
        network: Network,
        sandbox: Sandbox,
        shells: Shells,
        leftovers: Leftovers,
        sight: Sight,
    },
    Remote {
        place: Place,
        session: crate::realm::workspace::Session,
        shells: Shells,
        sight: Sight,
    },
}

/// A tool session's reach of the network.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Network {
    Open,
    Closed,
}

impl Network {
    pub fn of(open: bool) -> Self {
        if open { Self::Open } else { Self::Closed }
    }

    pub fn is_open(self) -> bool {
        self == Self::Open
    }
}

impl ToolSession {
    pub fn local(
        place: Place,
        network: Network,
        sandbox: Sandbox,
        shells: Shells,
        leftovers: Leftovers,
    ) -> Self {
        Self::Local {
            place,
            network,
            sandbox,
            shells,
            leftovers,
            sight: Sight::blind(),
        }
    }

    /// The tools of `session`, whose library is read from `place`.
    pub fn remote(
        place: Place,
        session: crate::realm::workspace::Session,
    ) -> Self {
        Self::Remote {
            place,
            session,
            shells: Shells::remote(),
            sight: Sight::blind(),
        }
    }

    /// The same tools, reading images as `seen` says.
    pub fn seeing(mut self, seen: Sight) -> Self {
        let (Self::Local { sight, .. } | Self::Remote { sight, .. }) =
            &mut self;
        *sight = seen;
        self
    }

    /// The text of the file a `write` to `path` would replace, as its
    /// preview shows it, or `None` where there is none. It is read as
    /// the agent may, so the chief sees nothing the agent could not
    /// read.
    pub async fn preview(
        &self,
        path: &str,
    ) -> Result<Option<String>, FileError> {
        match self {
            Self::Local {
                place,
                sandbox,
                leftovers,
                ..
            } => {
                let Ok(mut env) = environment::Local::open(
                    *sandbox,
                    place,
                    Network::Closed,
                    leftovers.clone(),
                )
                .await
                else {
                    return Ok(Some(UNREADABLE.into()));
                };
                files::preview(&mut env, path).await
            }
            Self::Remote { session, .. } => {
                let mut env =
                    environment::Remote::new(session.clone());
                files::preview(&mut env, path).await
            }
        }
    }

    /// The files under `paths` as the agent may read them, without
    /// following links, saved into `to` when it is given.
    pub(crate) async fn parcel(
        &self,
        paths: &[String],
        to: Option<To<'_>>,
    ) -> Done<Sent> {
        match self {
            Self::Local {
                place,
                sandbox,
                leftovers,
                ..
            } => {
                let mut env = match environment::Local::open(
                    *sandbox,
                    place,
                    Network::Closed,
                    leftovers.clone(),
                )
                .await
                {
                    Ok(env) => env,
                    Err(unopened) => {
                        return Ok(Err(
                            Rejection::WorkspaceNotOpened {
                                error: unopened.to_string(),
                            },
                        ));
                    }
                };
                parcel::run(
                    &mut env,
                    paths,
                    AttachedFile::MOST_FILE,
                    to,
                )
                .await
            }
            Self::Remote { session, .. } => {
                let mut env =
                    environment::Remote::new(session.clone());
                // A remote workspace returns at most `MAX_FILE` bytes
                // of a file at once.
                parcel::run(
                    &mut env,
                    paths,
                    hamlet_workspace_wire::MAX_FILE as u64,
                    to,
                )
                .await
            }
        }
    }

    /// True when an edit of `path` stays in the agent's own worktree,
    /// where the sandbox keeps it.
    pub fn is_worktree_edit(&self, path: &str) -> bool {
        let Self::Local { place, .. } = self else {
            // A remote worktree is never taken as one.
            return false;
        };
        let worktree = text(&place.worktree);
        let folder = place.folder.as_deref().map(text);
        let there =
            |path: &String| std::path::Path::new(path).exists();
        let own = firsts(path, &worktree, folder.as_deref())
            .is_some_and(|[folder, worktree]| {
                !there(&folder) && there(&worktree)
            });
        let full = footing(path, &worktree, folder.as_deref(), own);
        hamlet_sandbox::is_within(
            std::path::Path::new(&full),
            &place.worktree,
        )
    }

    /// Runs `tool` with `arguments` and removes `secrets` from all it
    /// returns, printing a shell's output to `shown` as it comes.
    /// Dropping the future kills a command it runs.
    pub async fn run(
        &self,
        secrets: &[String],
        tool: &str,
        arguments: &Map<String, Value>,
        shown: Option<&crate::terminals::Feed>,
    ) -> Outcome {
        let mut outcome = match self {
            Self::Local {
                place,
                network,
                sandbox,
                shells,
                leftovers,
                sight,
            } if is_built_in(shells, tool) => {
                // Only a shell's commands reach the network.
                let network = match shells.named(tool) {
                    Some(_) => *network,
                    None => Network::Closed,
                };
                match environment::Local::open(
                    *sandbox,
                    place,
                    network,
                    leftovers.clone(),
                )
                .await
                {
                    Ok(mut env) => {
                        reach_run(
                            &mut env, shells, place, sight, secrets,
                            tool, arguments, shown,
                        )
                        .await
                    }
                    Err(unopened) => Outcome::thrown(
                        "tool_error",
                        unopened.to_string(),
                    ),
                }
            }
            Self::Local {
                place,
                network,
                sandbox,
                leftovers,
                ..
            } => {
                crate::tools::custom::run(
                    sandbox,
                    &place.realm,
                    *network,
                    leftovers,
                    secrets,
                    tool,
                    arguments,
                )
                .await
            }
            Self::Remote {
                place,
                session,
                shells,
                sight,
            } => {
                // The library is read once for all the call's
                // requests.
                let library = place.realm.join("library");
                match session.clone().with_library(library).await {
                    Err(failure) => {
                        Outcome::thrown("tool_error", failure.message)
                    }
                    Ok(session) if is_built_in(shells, tool) => {
                        let mut env =
                            environment::Remote::new(session);
                        reach_run(
                            &mut env, shells, place, sight, secrets,
                            tool, arguments, shown,
                        )
                        .await
                    }
                    // A tool added by hand runs on this machine,
                    // which a remote workspace never falls back to.
                    Ok(_) => Outcome::failed(format!(
                        "The tool {tool} was added by hand and does \
                         not run in a remote workspace."
                    )),
                }
            }
        };
        scrub(secrets, &mut outcome);
        outcome
    }
}

fn is_built_in(shells: &Shells, tool: &str) -> bool {
    shells.named(tool).is_some() || FILE_TOOLS.contains(&tool)
}

/// The built-in tool `tool` on `env`.
async fn reach_run(
    env: &mut impl environment::Reach,
    shells: &Shells,
    place: &Place,
    sight: &Sight,
    secrets: &[String],
    tool: &str,
    arguments: &Map<String, Value>,
    shown: Option<&crate::terminals::Feed>,
) -> Outcome {
    if let Some(shell) = shells.named(tool) {
        return shell::run(
            shell, env, place, secrets, arguments, shown,
        )
        .await;
    }
    match tool {
        "read" => {
            files::read(env, arguments, shells.dialect(), sight).await
        }
        "write" => files::write(env, arguments).await,
        "edit" => files::edit(env, arguments).await,
        "search" => search::run(env, arguments).await,
        _ => find::run(env, arguments).await,
    }
}

/// `outcome` without `secrets`, as a hook removes them from every
/// tool's result (C32).
fn scrub(secrets: &[String], outcome: &mut Outcome) {
    outcome.text = scrub_text(secrets, &outcome.text);
    if let Some(details) = outcome.details.take() {
        let mut details = Value::Object(details);
        scrub_value(secrets, &mut details);
        outcome.details = match details {
            Value::Object(details) => Some(details),
            _ => None,
        };
    }
    for each in &mut outcome.diagnostics {
        each.code = scrub_text(secrets, &each.code);
        each.message = scrub_text(secrets, &each.message);
    }
}

/// The environment of an agent's tools, under the sandbox (S12, C18).
pub(crate) fn environment(
    sandbox: &Sandbox,
    place: &Place,
    network: Network,
) -> Result<Env, SetupError> {
    // Full access runs commands with no sandbox, whose reach is the
    // server account's own.
    let sandbox = if place.unconfined {
        Sandbox::unconfined()
    } else {
        *sandbox
    };
    let sandbox = &sandbox;
    // As Codex and Claude Code run commands: the machine to read but
    // the realm, and the chief's own environment, so the chief's
    // tools and toolchains are found; writes in the folders and the
    // worktree.
    let rw = place
        .folder
        .iter()
        .chain(&place.also)
        .cloned()
        .chain([place.worktree.clone()])
        .collect();
    let mut policy = Policy {
        ro: place.shared.clone(),
        rw,
        open: true,
        hidden: vec![place.realm.clone()],
        env: host_env(),
        ..Policy::default()
    };
    policy.net = network.is_open();
    // A command is bounded by its time alone: a build can use many
    // cores for its whole hour.
    policy.limits.cpu_secs = u64::MAX;
    policy.limits.wall_secs = shell::WALL_SECS;
    std::fs::create_dir_all(&place.worktree)?;
    let cwd = place.folder.as_ref().unwrap_or(&place.worktree);
    Env::new(&text(cwd), policy, *sandbox)
}

/// The full path a tool's `path` names (C20): a relative one is the
/// folder's, else the worktree's when only the worktree has its first
/// part.
fn footing(
    path: &str,
    worktree: &str,
    folder: Option<&str>,
    own: bool,
) -> String {
    match folder {
        _ if path::is_absolute(path) => path::normalize(path),
        Some(folder) if !own => path::join(&[folder, path]),
        _ => path::join(&[worktree, path]),
    }
}

/// The folder's and the worktree's path of the first part of a
/// relative `path`, which decide where it is footed, while there is a
/// folder.
fn firsts(
    path: &str,
    worktree: &str,
    folder: Option<&str>,
) -> Option<[String; 2]> {
    let folder = folder.filter(|_| !path::is_absolute(path))?;
    let first = path.split(['\\', '/']).next().unwrap_or("");
    Some([
        path::join(&[folder, first]),
        path::join(&[worktree, first]),
    ])
}

/// The arguments of a call, rejected as pi rejects ones that break
/// the tool's parameters.
struct Arguments<'a> {
    tool: &'a str,
    map: &'a Map<String, Value>,
}

impl<'a> Arguments<'a> {
    fn new(tool: &'a str, map: &'a Map<String, Value>) -> Self {
        Self { tool, map }
    }

    fn invalid(&self, name: &str, wanted: &str) -> Outcome {
        Outcome::thrown(
            "invalid_arguments",
            format!(
                "Validation failed for tool \"{}\":\n  - {name}: \
                 must be {wanted}\n\nReceived arguments:\n{}",
                self.tool,
                serde_json::to_string_pretty(self.map)
                    .unwrap_or_default()
            ),
        )
    }

    fn get(&self, name: &str) -> Option<&'a Value> {
        self.map.get(name).filter(|value| !value.is_null())
    }

    fn string(&self, name: &str) -> Result<&'a str, Outcome> {
        self.get(name)
            .and_then(Value::as_str)
            .ok_or_else(|| self.invalid(name, "string"))
    }

    fn optional_string(
        &self,
        name: &str,
    ) -> Result<Option<&'a str>, Outcome> {
        self.get(name)
            .map(|value| {
                value
                    .as_str()
                    .ok_or_else(|| self.invalid(name, "string"))
            })
            .transpose()
    }

    fn number(&self, name: &str) -> Result<Option<f64>, Outcome> {
        self.get(name)
            .map(|value| {
                value
                    .as_f64()
                    .ok_or_else(|| self.invalid(name, "number"))
            })
            .transpose()
    }

    fn boolean(&self, name: &str) -> Result<Option<bool>, Outcome> {
        self.get(name)
            .map(|value| {
                value
                    .as_bool()
                    .ok_or_else(|| self.invalid(name, "boolean"))
            })
            .transpose()
    }
}

/// True for the characters pi's tools take as white space.
pub(crate) fn is_pi_space(c: char) -> bool {
    (c.is_whitespace() && c != '\u{85}') || c == '\u{feff}'
}

/// A number as pi's tools write it.
pub(crate) fn number_words(value: f64) -> String {
    if value.fract() == 0.0 && value.abs() < 1e21 {
        // Plus zero, as pi's tools write no minus zero.
        format!("{:.0}", value + 0.0)
    } else {
        value.to_string()
    }
}
