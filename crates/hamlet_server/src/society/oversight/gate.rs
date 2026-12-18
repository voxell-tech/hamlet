//! The gate every tool call passes before it runs (C7, H11).

use anyhow::Result;
use diesel::prelude::*;
use diesel::upsert::excluded;
use hamlet_protocol::client::{AttachedFile, Permission};
use hamlet_store::Db;
use hamlet_store::ids::{Actor, AgentId, ChiefId, ConversationId};
use hamlet_store::schema::{
    permission_grant, session_grant, session_tool_grant, turn_gate,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use super::Danger;
use super::overview::REASON;
use crate::society::limits::Reserved;
use crate::tools::builtin::shell::Dialect;
use crate::tools::catalogue::{Reserve, Society};

/// A tool call, classified by its reach.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Call {
    Shell {
        dialect: Dialect,
        command: String,
        net: bool,
    },
    Edit {
        write: bool,
        path: String,
        old: String,
        now: String,
        created: bool,
    },
    Read,
    Society {
        tool: Society,
        args: Value,
    },
    /// A `tell` or `ask` that sends files, which were measured.
    Parcel {
        name: String,
        args: Value,
        files: usize,
        bytes: u64,
    },
    /// A tool added by hand (C17) or by an MCP server (C36), with
    /// what it reaches.
    Added {
        name: String,
        args: Value,
        added: Added,
    },
    /// A web tool, with whether it reaches beyond this machine.
    Web {
        name: String,
        args: Value,
        net: bool,
    },
    Other {
        name: String,
        args: Value,
    },
}

/// What a tool added by hand or by an MCP server reaches.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Reach {
    pub net: bool,
    /// It may change something outside the realm, such as an issue
    /// or a mail sent, so each call waits for a chief (C36).
    pub acts: bool,
}

/// A tool added by hand or by an MCP server.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Added {
    pub reach: Reach,
    /// It is offered with [`REASON`] beside its own arguments.
    pub asks_reason: bool,
}

/// The call of `tool` with `args`; `added` when it is a tool added by
/// hand or by an MCP server.
pub(crate) fn call_of(
    tool: &str,
    args: &Value,
    added: Option<Added>,
) -> Call {
    let text = |key: &str| {
        args.get(key)
            .and_then(Value::as_str)
            .unwrap_or_default()
            .to_owned()
    };
    // A call asked again for another reason is the same call.
    let reasonless = || {
        let mut args = args.clone();
        if let Value::Object(args) = &mut args {
            args.remove(REASON);
        }
        args
    };
    if let Some(added) = added {
        return Call::Added {
            name: tool.into(),
            args: if added.asks_reason {
                reasonless()
            } else {
                args.clone()
            },
            added,
        };
    }
    if let Some(web) = crate::web::Tool::named(tool) {
        return Call::Web {
            name: tool.into(),
            args: reasonless(),
            net: crate::web::reaches_network(web, args),
        };
    }
    // A command watch runs the agent's own command again and again,
    // so the gate weighs it as that command (W2).
    if tool == "watch" && text("kind").trim() == "command" {
        return Call::Shell {
            dialect: Dialect::Bash,
            command: text("command").trim().to_owned(),
            net: args.get("network") == Some(&Value::Bool(true)),
        };
    }
    if let Some(dialect) = Dialect::of_tool(tool) {
        return Call::Shell {
            dialect,
            command: text("command"),
            net: args.get("network") == Some(&Value::Bool(true)),
        };
    }
    match tool {
        "write" => Call::Edit {
            write: true,
            path: text("path"),
            old: String::new(),
            now: text("content"),
            created: true,
        },
        "edit" => {
            let edits = args
                .get("edits")
                .and_then(Value::as_array)
                .cloned()
                .unwrap_or_default();
            let part = |key: &str| {
                edits
                    .iter()
                    .map(|edit| {
                        edit.get(key)
                            .and_then(Value::as_str)
                            .unwrap_or_default()
                    })
                    .collect::<Vec<_>>()
                    .join("\n")
            };
            let old = part("oldText");
            Call::Edit {
                write: false,
                path: text("path"),
                created: old.is_empty(),
                old,
                now: part("newText"),
            }
        }
        "read" | "search" | "find" => Call::Read,
        _ => match Society::named(tool) {
            Some(tool) => Call::Society {
                tool,
                args: args.clone(),
            },
            None => Call::Other {
                name: tool.into(),
                args: args.clone(),
            },
        },
    }
}

/// The bounded subject a chief sees when an approval waits.
pub(crate) fn call_text(call: &Call) -> String {
    match call {
        Call::Shell { command, .. } => command.clone(),
        Call::Edit {
            path,
            old,
            now,
            created,
            ..
        } => {
            if *created {
                format!("{}\nA new file:\n{}", cut(path), cut(now))
            } else {
                format!(
                    "{}\nReplace:\n{}\nWith:\n{}",
                    cut(path),
                    cut(old),
                    cut(now)
                )
            }
        }
        Call::Society {
            tool: Society::ProposeFolder,
            args,
        } => {
            let text = |key: &str| {
                args.get(key)
                    .and_then(Value::as_str)
                    .unwrap_or_default()
                    .to_owned()
            };
            format!(
                "{}\n{}",
                cut(&text("folder")),
                cut(&text("reason"))
            )
        }
        Call::Society { tool, args } => {
            format!("{} {args}", tool.name())
        }
        Call::Added { name, args, .. }
        | Call::Web { name, args, .. }
        | Call::Other { name, args } => {
            format!("{name} {args}")
        }
        Call::Parcel {
            name,
            args,
            files,
            bytes,
        } => format!(
            "{} in {files} files: {name} {args}",
            AttachedFile::size_words(*bytes)
        ),
        Call::Read => String::new(),
    }
}

fn cut(text: &str) -> String {
    const SHOWN: usize = 2000;
    let count = text.chars().count();
    if count <= SHOWN {
        return text.into();
    }
    let end = text
        .char_indices()
        .nth(SHOWN)
        .map_or(text.len(), |(i, _)| i);
    format!("{}\n[{} more characters]", &text[..end], count - SHOWN)
}

/// The maker of a call, as the gate weighs it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Caller {
    Hand,
    /// An agent of a hamlet.
    Hamlet,
    Worker,
}

/// The permissions and mode in force at a call.
#[derive(Clone, Debug, Default)]
pub(crate) struct Standing {
    /// The edit stays in the agent's own worktree, which is always
    /// free (C21).
    pub worktree_edit: bool,
    pub net: bool,
    pub holds_edits: bool,
    pub holds_commands: bool,
    /// A chief let the acts of the called tool go for the rest of
    /// the conversation.
    pub acts_granted: bool,
    /// The call ends or merges an agent after a burst of them (H7),
    /// so it waits for a chief as a reserved act does.
    pub burst: bool,
}

/// The outcome of a call: run, with or without the network; wait for
/// a chief; or not run.
#[derive(Clone, Debug, PartialEq)]
pub(crate) enum Verdict {
    Run { net: bool },
    Hold(Danger),
    Block(String),
}

/// Commands that reach the network in every shell, by the words they
/// start with.
const COMMON_NETWORK: &[&str] = &[
    "curl",
    "wget",
    "ssh",
    "scp",
    "ftp",
    "ping",
    "git clone",
    "git fetch",
    "git pull",
    "git push",
    "pip install",
    "pip3 install",
    "npm install",
    "cargo install",
];

/// The H11 decision, ordered by reach, reserved acts and the turn's
/// refusals.
pub(crate) fn rule(
    call: &Call,
    standing: &Standing,
    caller: Caller,
    reserved: &Reserved,
    gate: &TurnGate,
    about: &str,
    refusals: i64,
) -> Verdict {
    let verdict =
        if standing.burst || is_reserved(call, caller, reserved) {
            Verdict::Hold(Danger::Reserved)
        } else {
            reach(call, standing)
        };
    let Verdict::Hold(danger) = verdict else {
        return verdict;
    };
    match refused(gate, danger, about, refusals) {
        Some(words) => Verdict::Block(words),
        None => verdict,
    }
}

/// A society act the chief keeps for itself (H22).
fn is_reserved(
    call: &Call,
    caller: Caller,
    reserved: &Reserved,
) -> bool {
    let Call::Society { tool, .. } = call else {
        return false;
    };
    match (caller, tool.facts().reserve) {
        (Caller::Hand, Reserve::Hand) => true,
        (Caller::Hamlet, Reserve::Limit(limit)) => {
            limit.is_kept(reserved)
        }
        _ => false,
    }
}

fn reach(call: &Call, standing: &Standing) -> Verdict {
    match call {
        // A folder is always the chief's to give.
        Call::Society {
            tool: Society::ProposeFolder,
            ..
        } => Verdict::Hold(Danger::Folder),
        // So are an agent's permissions (C21).
        Call::Society {
            tool: Society::SetPermissions,
            ..
        } => Verdict::Hold(Danger::Reserved),
        Call::Read | Call::Society { .. } | Call::Other { .. } => {
            Verdict::Run { net: false }
        }
        Call::Parcel { files, bytes, .. } => {
            if *bytes > AttachedFile::CAP_BYTES
                || *files > AttachedFile::CAP_FILES
            {
                Verdict::Hold(Danger::Send)
            } else {
                Verdict::Run { net: false }
            }
        }
        Call::Edit { .. } => {
            if standing.holds_edits && !standing.worktree_edit {
                Verdict::Hold(Danger::Edit)
            } else {
                Verdict::Run { net: false }
            }
        }
        Call::Web { net, .. } => {
            if *net && !standing.net {
                Verdict::Hold(Danger::Network)
            } else {
                Verdict::Run { net: standing.net }
            }
        }
        Call::Shell {
            dialect,
            command,
            net,
        } => program(
            standing,
            Reach {
                net: *net || is_networked(*dialect, command),
                acts: false,
            },
        ),
        Call::Added { added, .. } => program(standing, added.reach),
    }
}

/// The rule on a program run for a call, by what it reaches. A call
/// that acts waits for a chief whatever its agent's permissions, and
/// once its tool is granted runs even where they hold commands.
fn program(standing: &Standing, reach: Reach) -> Verdict {
    if !standing.net && reach.net {
        Verdict::Hold(Danger::Network)
    } else if reach.acts && !standing.acts_granted {
        Verdict::Hold(Danger::Act)
    } else if standing.holds_commands && !reach.acts {
        Verdict::Hold(Danger::Command)
    } else {
        Verdict::Run { net: standing.net }
    }
}

/// Whether `command` runs a program known to reach the network. One
/// missed here runs with the network closed.
fn is_networked(dialect: Dialect, command: &str) -> bool {
    let is_script = |text: &str| is_networked(dialect, text);
    let script = command.to_lowercase();
    simple_commands(dialect, &script).iter().any(|words| {
        // What a shell puts in place of `$(...)` in quotes.
        if words.iter().any(|word| {
            word.split_once("$(").is_some_and(|(_, to)| is_script(to))
        }) {
            return true;
        }
        let Some((program, arguments)) = run_by(words) else {
            return false;
        };
        if SHELLS.contains(&program) {
            return arguments.iter().any(|text| is_script(text));
        }
        COMMON_NETWORK.iter().chain(dialect.network_words()).any(
            |known| {
                let mut known = known.split(' ');
                known.next() == Some(program)
                    && known.next().is_none_or(|first| {
                        arguments.first().is_some_and(|a| a == first)
                    })
            },
        )
    })
}

/// Programs that run the script in an argument.
const SHELLS: &[&str] =
    &["bash", "sh", "zsh", "dash", "pwsh", "powershell", "eval"];

/// Words that may stand before the program a command runs.
const LEADING: &[&str] = &[
    "nohup", "command", "then", "do", "else", "if", "while", "until",
    "!",
];

/// Programs that run the program after their options, each with the
/// options that take the word after them.
const WRAPPERS: &[(&str, &[&str])] = &[
    ("sudo", &["-u", "--user", "-g", "--group", "-p", "--prompt"]),
    ("env", &["-u", "--unset", "-c", "--chdir"]),
    ("time", &["-f", "--format", "-o", "--output"]),
    ("exec", &["-a"]),
];

/// The program that `words` run, with no folder, and its arguments.
fn run_by(mut words: &[String]) -> Option<(&str, &[String])> {
    // The options of the wrapper last met that take a word.
    let mut wrapper = None;
    loop {
        let (word, rest) = words.split_first()?;
        let program = word.rsplit(['/', '\\']).next().unwrap_or(word);
        let is_set = word.split_once('=').is_some_and(|(name, _)| {
            name.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_')
        });
        words = rest;
        if let Some((_, taking)) =
            WRAPPERS.iter().find(|(name, _)| *name == program)
        {
            wrapper = Some(*taking);
        } else if let Some(taking) = wrapper
            && word.starts_with('-')
        {
            if taking.contains(&word.as_str()) {
                words = rest.get(1..)?;
            }
        } else if LEADING.contains(&program) {
            wrapper = None;
        } else if !is_set {
            return Some((program, rest));
        }
    }
}

/// The words of each command in `script`, without their quotes,
/// comments or the files of their redirections. Quoted text starts no
/// command.
fn simple_commands(
    dialect: Dialect,
    script: &str,
) -> Vec<Vec<String>> {
    let mut commands = vec![Vec::new()];
    let mut word = None::<String>;
    let mut quote = None;
    let mut is_comment = false;
    // The next word is a redirection's file.
    let mut is_file = false;
    let mut chars = script.chars().chain(['\n']);
    while let Some(c) = chars.next() {
        if quote == Some(c) {
            quote = None;
        } else if c == '\\'
            && dialect == Dialect::Bash
            && quote != Some('\'')
            && !is_comment
        {
            match chars.next() {
                None | Some('\n') => {}
                Some(c) => word.get_or_insert_default().push(c),
            }
        } else if quote.is_some() {
            word.get_or_insert_default().push(c);
        } else if is_comment && c != '\n'
            || c == '&' && is_file && word.is_none()
        {
            // No word of a command.
        } else if matches!(c, '\'' | '"') {
            quote = Some(c);
            word.get_or_insert_default();
        } else if c == '#' && word.is_none() {
            is_comment = true;
        } else if matches!(c, '<' | '>') {
            // A number before it is no word of the command.
            let word = word.take().filter(|word| {
                word.contains(|c: char| !c.is_ascii_digit())
            });
            if let Some(command) = commands.last_mut() {
                command.extend(word.filter(|_| !is_file));
            }
            is_file = true;
        } else if c.is_whitespace() || "|&;(){}`".contains(c) {
            let word = word.take();
            let is_word = word.is_some();
            if let Some(command) = commands.last_mut() {
                command.extend(word.filter(|_| !is_file));
            }
            if c == '\n' || !c.is_whitespace() {
                commands.push(Vec::new());
                is_file = false;
                is_comment = false;
            } else if is_word {
                is_file = false;
            }
        } else {
            word.get_or_insert_default().push(c);
        }
    }
    commands
}

/// The refusals and questions of a conversation's current turn.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct TurnGate {
    pub input: Option<String>,
    pub strikes: i64,
    pub questions: i64,
    pub refused: Vec<Refused>,
}

/// A request the chief refused in a turn.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub(crate) struct Refused {
    pub what: Covers,
    pub reason: String,
}

/// The scope of a refusal: a reach of every call, or one exact
/// request.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub(crate) enum Covers {
    Kind(Danger),
    Exact(String),
}

impl Covers {
    fn of(danger: Danger, about: &str) -> Self {
        if danger == Danger::Network {
            Self::Kind(danger)
        } else {
            Self::Exact(about.into())
        }
    }
}

impl TurnGate {
    /// The [`TurnGate`] of `conversation` in its turn of `input`.
    pub fn of(
        db: &mut Db,
        conversation: ConversationId,
        input: Option<&str>,
    ) -> Result<Self> {
        let kept = turn_gate::table
            .find(conversation)
            .select((
                turn_gate::input,
                turn_gate::strikes,
                turn_gate::questions,
                turn_gate::refused,
            ))
            .first::<(Option<String>, i64, i64, String)>(db)
            .optional()?;
        Ok(match kept {
            Some((kept, strikes, questions, refused))
                if kept.as_deref() == input =>
            {
                Self {
                    input: kept,
                    strikes,
                    questions,
                    refused: serde_json::from_str(&refused)?,
                }
            }
            _ => Self {
                input: input.map(String::from),
                ..Self::default()
            },
        })
    }

    pub fn keep(
        &self,
        db: &mut Db,
        conversation: ConversationId,
    ) -> Result<()> {
        diesel::insert_into(turn_gate::table)
            .values((
                turn_gate::conversation.eq(conversation),
                turn_gate::input.eq(&self.input),
                turn_gate::strikes.eq(self.strikes),
                turn_gate::questions.eq(self.questions),
                turn_gate::refused
                    .eq(serde_json::to_string(&self.refused)?),
            ))
            .on_conflict(turn_gate::conversation)
            .do_update()
            .set((
                turn_gate::input.eq(excluded(turn_gate::input)),
                turn_gate::strikes.eq(excluded(turn_gate::strikes)),
                turn_gate::questions
                    .eq(excluded(turn_gate::questions)),
                turn_gate::refused.eq(excluded(turn_gate::refused)),
            ))
            .execute(db)?;
        Ok(())
    }

    /// Stores the chief's refusal of what was requested.
    pub fn refuse(
        &mut self,
        danger: Danger,
        about: &str,
        reason: &str,
    ) {
        self.strikes += 1;
        self.refused.push(Refused {
            what: Covers::of(danger, about),
            reason: reason.into(),
        });
    }
}

/// The denial of a request repeated in a turn, or of one past the
/// cap.
fn refused(
    gate: &TurnGate,
    danger: Danger,
    about: &str,
    cap: i64,
) -> Option<String> {
    let what = Covers::of(danger, about);
    if let Some(earlier) =
        gate.refused.iter().find(|entry| entry.what == what)
    {
        return Some(format!(
            "the chief already refused this in this turn ({}). Do \
             not request it again: go on without it, or report that \
             you could not.",
            earlier.reason
        ));
    }
    (gate.strikes >= cap).then(|| {
        format!(
            "the chief has refused {} requests this turn and will \
             not be sent another in it. Stop and report what you \
             could not do.",
            gate.strikes
        )
    })
}

/// Whether a chief granted the edits and the commands of
/// `conversation` for the rest of it.
pub(crate) fn session_granted(
    db: &mut Db,
    conversation: ConversationId,
) -> Result<(bool, bool)> {
    let rows = session_grant::table
        .filter(session_grant::conversation.eq(conversation))
        .select((session_grant::edit, session_grant::command))
        .load::<(bool, bool)>(db)?;
    Ok(rows
        .into_iter()
        .fold((false, false), |(edit, command), (e, c)| {
            (edit || e, command || c)
        }))
}

/// Stores that `by` granted the edits or the commands of
/// `conversation` for the rest of it.
pub(crate) fn grant_session(
    db: &mut Db,
    conversation: ConversationId,
    by: Actor,
    danger: Danger,
) -> Result<()> {
    let (edit, command) =
        (danger == Danger::Edit, danger == Danger::Command);
    diesel::insert_into(session_grant::table)
        .values((
            session_grant::conversation.eq(conversation),
            session_grant::by.eq(by),
            session_grant::edit.eq(edit),
            session_grant::command.eq(command),
        ))
        .on_conflict((session_grant::conversation, session_grant::by))
        .do_update()
        .set((
            session_grant::edit
                .eq(session_grant::edit
                    .or(excluded(session_grant::edit))),
            session_grant::command.eq(session_grant::command
                .or(excluded(session_grant::command))),
        ))
        .execute(db)?;
    Ok(())
}

/// Whether `by` let the acts of `tool` go for the rest of
/// `conversation`.
pub(crate) fn tool_granted(
    db: &mut Db,
    conversation: ConversationId,
    tool: &str,
) -> Result<bool> {
    Ok(session_tool_grant::table
        .filter(session_tool_grant::conversation.eq(conversation))
        .filter(session_tool_grant::tool.eq(tool))
        .count()
        .get_result::<i64>(db)?
        > 0)
}

/// Stores that `by` let the acts of `tool` go for the rest of
/// `conversation`.
pub(crate) fn grant_tool(
    db: &mut Db,
    conversation: ConversationId,
    by: Actor,
    tool: &str,
) -> Result<()> {
    diesel::insert_into(session_tool_grant::table)
        .values((
            session_tool_grant::conversation.eq(conversation),
            session_tool_grant::by.eq(by),
            session_tool_grant::tool.eq(tool),
        ))
        .on_conflict_do_nothing()
        .execute(db)?;
    Ok(())
}

/// The word for `permission`, as the chief writes it and a grant
/// keeps it.
pub(crate) fn word(permission: &Permission) -> &'static str {
    match permission {
        Permission::Network => "network",
        Permission::Unconfined => "unconfined",
    }
}

/// The permission named `name`.
pub(crate) fn permission(name: &str) -> Option<Permission> {
    [Permission::Network, Permission::Unconfined]
        .into_iter()
        .find(|permission| word(permission) == name)
}

/// True when `agent` holds `permission` by a grant.
pub(crate) fn has_grant(
    db: &mut Db,
    agent: AgentId,
    permission: &Permission,
) -> Result<bool> {
    Ok(permission_grant::table
        .filter(permission_grant::agent.eq(agent))
        .filter(permission_grant::permission.eq(word(permission)))
        .filter(permission_grant::revoked_at.is_null())
        .count()
        .get_result::<i64>(db)?
        > 0)
}

/// Grants `agent` `permission` from `chief`, unless it holds it.
pub(crate) fn give(
    db: &mut Db,
    agent: AgentId,
    permission: &Permission,
    chief: ChiefId,
    at: i64,
) -> Result<()> {
    if has_grant(db, agent, permission)? {
        return Ok(());
    }
    diesel::insert_into(permission_grant::table)
        .values((
            permission_grant::agent.eq(agent),
            permission_grant::permission.eq(word(permission)),
            permission_grant::at.eq(at),
            permission_grant::chief.eq(chief),
        ))
        .execute(db)?;
    Ok(())
}

/// Revokes `permission` from `agent`, as `by` says.
pub(crate) fn revoke(
    db: &mut Db,
    agent: AgentId,
    permission: &Permission,
    by: &str,
    at: i64,
) -> Result<bool> {
    let taken = diesel::update(
        permission_grant::table
            .filter(permission_grant::agent.eq(agent))
            .filter(permission_grant::permission.eq(word(permission)))
            .filter(permission_grant::revoked_at.is_null()),
    )
    .set((
        permission_grant::revoked_at.eq(at),
        permission_grant::revoked_by.eq(by),
    ))
    .execute(db)?;
    Ok(taken > 0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_command_reaches_the_network_by_the_programs_it_runs() {
        let bash = |command| is_networked(Dialect::Bash, command);
        assert!(bash("cd x && TOKEN=1 /usr/bin/curl -s y | head"));
        assert!(bash("git clone x"));
        assert!(bash("\"curl\" x"));
        assert!(bash("TOKEN='a b' env -i curl x"));
        assert!(bash("sudo -u ada -- /usr/bin/curl x"));
        assert!(bash("bash -lc 'curl x'"));
        assert!(bash("X=\"$(curl x)\""));
        assert!(bash("2>&1 >out curl>out x"));
        assert!(bash("# don't change this\ncurl x"));
        assert!(bash("echo don\\'t; curl x"));
        assert!(!bash("echo x >curl # ; curl"));
        assert!(!bash("command -v curl"));
        assert!(!bash("git commit -m 'Fix it; curl works'"));
        assert!(!bash("grep -rn https://x src | grep ssh"));
        assert!(is_networked(
            Dialect::PowerShell,
            "Invoke-WebRequest x"
        ));
    }

    #[test]
    fn a_call_that_acts_waits_until_its_tool_is_granted() {
        let acts = Reach {
            net: false,
            acts: true,
        };
        let mut standing = Standing {
            net: true,
            ..Standing::default()
        };
        assert_eq!(
            program(&standing, acts),
            Verdict::Hold(Danger::Act)
        );
        assert_eq!(
            program(&standing, Reach::default()),
            Verdict::Run { net: true }
        );
        standing.holds_commands = true;
        standing.acts_granted = true;
        assert_eq!(
            program(&standing, acts),
            Verdict::Run { net: true }
        );
    }

    #[test]
    fn setting_permissions_waits_for_a_chief_whatever_the_standing() {
        let call = Call::Society {
            tool: Society::SetPermissions,
            args: serde_json::json!({
                "agent": "agent#2",
                "permissions": "auto",
            }),
        };
        let standing = Standing {
            net: true,
            ..Standing::default()
        };
        assert_eq!(
            reach(&call, &standing),
            Verdict::Hold(Danger::Reserved)
        );
    }

    #[test]
    fn a_message_to_any_agent_runs_and_only_a_large_send_waits() {
        let standing = Standing::default();
        for tool in [Society::Notify, Society::Request] {
            // To an agent of another hamlet, by its names.
            let call = Call::Society {
                tool,
                args: serde_json::json!({
                    "to": "Mill.dee",
                    "text": "Hello",
                }),
            };
            assert_eq!(
                reach(&call, &standing),
                Verdict::Run { net: false }
            );
        }
        let parcel = |files, bytes| Call::Parcel {
            name: "notify".into(),
            args: serde_json::json!({ "to": "hand" }),
            files,
            bytes,
        };
        assert_eq!(
            reach(&parcel(1, AttachedFile::CAP_BYTES), &standing),
            Verdict::Run { net: false }
        );
        assert_eq!(
            reach(&parcel(1, AttachedFile::CAP_BYTES + 1), &standing),
            Verdict::Hold(Danger::Send)
        );
        assert_eq!(
            reach(&parcel(AttachedFile::CAP_FILES + 1, 1), &standing),
            Verdict::Hold(Danger::Send)
        );
    }

    #[test]
    fn a_refused_request_is_not_held_again_in_its_turn() {
        let mut gate = TurnGate::default();
        gate.refuse(Danger::Network, "echo curl", "no network");
        assert!(
            refused(&gate, Danger::Network, "echo wget", 3)
                .unwrap()
                .contains("(no network)")
        );
        assert_eq!(refused(&gate, Danger::Command, "ls", 3), None);
        assert!(refused(&gate, Danger::Command, "ls", 1).is_some());
    }
}
