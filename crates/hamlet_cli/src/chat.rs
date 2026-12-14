//! Streaming terminal conversations and the chief's typed lines.

use std::collections::{HashMap, HashSet, VecDeque};
use std::io::{IsTerminal, Write};
use std::path::{Path, PathBuf};

use anyhow::{Context, Result, bail};
use hamlet_protocol::address::Address;
use hamlet_protocol::client::{transcript, *};
use tokio::io::{AsyncBufReadExt, BufReader};

use crate::client::{self, Client, ServerAddress};
use crate::mentions;

/// The command that takes back the chief's last queued line.
const UNSEND: &str = "/unsend";

/// The start of the id of a line that waits its turn.
const QUEUED: &str = "queued:";

fn chat_ref(with: AgentId) -> ChatRef {
    ChatRef { with }
}

/// A change to the agent between its turns, in words.
fn event_words(event: &ItemEvent) -> String {
    let run = |run: &ItemModel| match run.effort {
        Some(effort) => format!("{} at {effort:?}", run.model),
        None => run.model.clone(),
    };
    match event {
        ItemEvent::Model { by, from, to } => {
            format!("{} -> {}, by {by}", run(from), run(to))
        }
        ItemEvent::Stopped { by, waiting } => {
            format!("stopped by {by}, {waiting} waiting")
        }
        ItemEvent::Resumed { by } => format!("resumed by {by}"),
        ItemEvent::Dreamed { summary } if summary.is_empty() => {
            "dreamed".into()
        }
        ItemEvent::Dreamed { summary } => {
            format!("dreamed: {summary}")
        }
        ItemEvent::Profile { profile } => {
            format!("became {profile}, a profile of the Hall")
        }
        ItemEvent::Renamed { name } => format!("renamed to {name}"),
        ItemEvent::Fast { on: true } => "fast tier on".into(),
        ItemEvent::Fast { on: false } => "fast tier off".into(),
    }
}

/// A tool call as a line.
fn tool_line(tool: &ItemTool) -> String {
    match &tool.call {
        ToolCall::Notification { to, text }
        | ToolCall::Request { to, text } => {
            format!("[{} {to}]\n{text}", tool.name)
        }
        _ => format!("[{}] {}", tool.name, tool.summary),
    }
}

/// The living agent `to` addresses: `hand`, `lead@<hamlet>`,
/// `agent#<id>` or `worker#<id>`.
pub(crate) fn resolve(state: &State, to: &str) -> Result<AgentId> {
    let nobody = || {
        anyhow::anyhow!(
            "no agent is at `{to}`; use hand, lead@<hamlet>, \
             agent#<id> or worker#<id>"
        )
    };
    let (id, kind) =
        match to.parse::<Address>().map_err(|_| nobody())? {
            Address::Hand => return Ok(state.hand),
            Address::Lead { hamlet: None } => {
                bail!("lead needs a hamlet: lead@<hamlet>")
            }
            Address::Lead {
                hamlet: Some(hamlet),
            } => {
                let found = state
                    .hamlets
                    .iter()
                    .find(|h| h.id == hamlet)
                    .with_context(|| {
                        format!("no hamlet has the id `{hamlet}`")
                    })?;
                return Ok(found.lead);
            }
            Address::Agent(id) => (id, AgentKind::Hamlet),
            Address::Worker(id) => (id, AgentKind::Worker),
            Address::Profile(_) => return Err(nobody()),
        };
    state
        .agents
        .iter()
        .find(|a| a.left.is_none() && a.kind == kind && a.id == id)
        .map(|agent| agent.id)
        .ok_or_else(nobody)
}

/// Chats until EOF has received every submitted line's reply;
/// disconnecting stops no agent. The first line carries what the
/// paths `attach` name: images, files and folders (C33).
pub async fn run(
    address: &ServerAddress,
    to: &str,
    attach: &[PathBuf],
) -> Result<()> {
    let (client, state) = client::connect(address).await?;
    let target = resolve(&state, to)?;
    let mut screen = Screen::default();
    screen.show(&ServerMessage::State(state.clone()))?;
    eprintln!(
        "hamlet: Ctrl-D quits after your lines are answered; Ctrl-C \
         quits at once and stops no agent"
    );
    for action in &state.actions {
        eprintln!(
            "  /{}: {}",
            format!("{} {}", action.name, action.usage).trim_end(),
            action.description
        );
    }
    eprintln!(
        "  {UNSEND}: Take back your last line that waits its turn"
    );
    if state.settings.unset {
        eprintln!(
            "Set up a provider with `hamlet login <provider> \
             [--key]`, then try a hello with `hamlet models try`."
        );
    }
    let mut terminal_chat = TerminalChat {
        address: address.clone(),
        attached: Vec::new(),
        files: Vec::new(),
        held: VecDeque::new(),
        unsent: None,
        client,
        state,
        target,
        screen,
        interactive: std::io::stdin().is_terminal(),
        opens: HashSet::new(),
        prompted: false,
        last: None,
        ending: false,
        final_id: None,
        pending: HashSet::new(),
    };
    let chat = chat_ref(terminal_chat.target);
    terminal_chat.open(RequestId::new(), chat).await?;
    for path in attach {
        terminal_chat.attach(path, None).await?;
    }
    let mut input = BufReader::new(tokio::io::stdin()).lines();
    loop {
        tokio::select! {
            line = input.next_line(), if terminal_chat.last.is_none() => {
                terminal_chat.on_line(line?).await?;
            }
            message = terminal_chat.client.next() => {
                if terminal_chat.on_message(message?).await? {
                    break;
                }
            }
        }
    }
    terminal_chat.screen.end()?;
    terminal_chat.client.close().await
}

/// A terminal chat with one agent at a time.
struct TerminalChat {
    address: ServerAddress,
    /// The images the next line carries.
    attached: Vec<AttachedImage>,
    /// The files the next line carries.
    files: Vec<AttachedFile>,
    /// The sends over what one message takes, which wait for a yes,
    /// first one first, with each place in the line.
    held: VecDeque<(String, client::Plan, Option<u64>)>,
    /// The words of a line that is said once what is held is
    /// answered.
    unsent: Option<String>,
    client: Client,
    state: State,
    target: AgentId,
    screen: Screen,
    interactive: bool,
    /// The opens whose failure ends the chat.
    opens: HashSet<RequestId>,
    prompted: bool,
    /// The open sent at the end of input, once it is sent.
    last: Option<RequestId>,
    /// Whether the open sent at the end of input was answered.
    ending: bool,
    /// The open that ends the chat once its transcript arrives.
    final_id: Option<RequestId>,
    /// The lines said and not yet answered.
    pending: HashSet<RequestId>,
}

impl TerminalChat {
    /// Opens `chat`, ending the chat if the server rejects.
    async fn open(
        &mut self,
        id: RequestId,
        chat: ChatRef,
    ) -> Result<()> {
        self.opens.insert(id.clone());
        self.client
            .send(ClientMessage::Open(Open {
                id,
                chat,
                before: None,
            }))
            .await
    }

    /// Takes a line the chief typed, or the end of input.
    async fn on_line(&mut self, line: Option<String>) -> Result<()> {
        let Some(line) = line else {
            // The end of input answers what is held with no.
            self.held.clear();
            let unsent = self.unsent.take();
            if unsent.is_some()
                || !self.attached.is_empty()
                || !self.files.is_empty()
            {
                self.say(unsent.unwrap_or_default()).await?;
            }
            let barrier = RequestId::new();
            self.open(barrier.clone(), chat_ref(self.target)).await?;
            self.last = Some(barrier);
            return Ok(());
        };
        if let Some((shown, plan, at)) = self.held.pop_front() {
            if matches!(
                line.trim().to_lowercase().as_str(),
                "y" | "yes"
            ) {
                if let Err(error) =
                    self.send_plan(&shown, &plan, at).await
                {
                    eprintln!("error: {error:#}");
                }
            } else {
                eprintln!("  (left out {shown})");
            }
            self.ask_held();
            if self.held.is_empty()
                && let Some(text) = self.unsent.take()
            {
                return self.say(text).await;
            }
            return prompt(&mut self.screen, self.interactive);
        }
        let trimmed = line.trim();
        if trimmed.is_empty() {
            return prompt(&mut self.screen, self.interactive);
        }
        let (command, name) = trimmed
            .split_once(char::is_whitespace)
            .unwrap_or((trimmed, ""));
        if command == "/attach" {
            if let Err(error) =
                self.attach(Path::new(name.trim()), None).await
            {
                eprintln!("error: {error:#}");
            }
            return prompt(&mut self.screen, self.interactive);
        }
        if command == UNSEND {
            return self.unsend().await;
        }
        if !matches!(command, "/agent" | "/hamlet" | "/hand") {
            return self.say_line(line).await;
        }
        let name = name.trim();
        match switch(&self.state, command, name) {
            Ok(next) => {
                if next != self.target {
                    self.target = next;
                    self.open(
                        RequestId::new(),
                        chat_ref(self.target),
                    )
                    .await?;
                }
                let whom = match command {
                    "/agent" => "agent ",
                    "/hamlet" => "lead of ",
                    _ => "",
                };
                let name =
                    if command == "/hand" { "Hand" } else { name };
                eprintln!("  (talking to the {whom}{name})");
            }
            Err(error) => eprintln!("error: {error}"),
        }
        prompt(&mut self.screen, self.interactive)
    }

    /// Says `line`, with what its `#path` tokens name attached where
    /// the tokens stood. The line is not said if one cannot be
    /// attached.
    async fn say_line(&mut self, line: String) -> Result<()> {
        if line.trim_start().starts_with('/') {
            return self.say(line).await;
        }
        let taken = mentions::take(&line, Path::exists);
        if taken.paths.is_empty() {
            return self.say(line).await;
        }
        let (images, files) = (self.attached.len(), self.files.len());
        for (at, path) in &taken.paths {
            if let Err(error) = self.attach(path, Some(*at)).await {
                eprintln!(
                    "error: {error:#}\n  (the line was not sent)"
                );
                self.attached.truncate(images);
                self.files.truncate(files);
                self.held.clear();
                return prompt(&mut self.screen, self.interactive);
            }
        }
        if self.held.is_empty() {
            return self.say(taken.text).await;
        }
        self.unsent = Some(taken.text);
        Ok(())
    }

    /// Attaches `path` to the next line, at `at` bytes into its words
    /// if given: an image, or any other file or a folder. What is
    /// over what one message takes waits for a yes, which only a
    /// terminal can give.
    async fn attach(
        &mut self,
        path: &Path,
        at: Option<u64>,
    ) -> Result<()> {
        let shown = path.display().to_string();
        if ImageInput::is_image_file(path) && !path.is_dir() {
            let id =
                client::upload_image(&self.address, path).await?;
            self.attached.push(AttachedImage { at, id });
            self.attached_note(&shown);
            return Ok(());
        }
        let plan = client::plan(path)?;
        let (files, bytes) = self.files.iter().fold(
            (plan.files.len(), plan.bytes),
            |(files, bytes), file| (files + 1, bytes + file.size),
        );
        if files > AttachedFile::CAP_FILES
            || bytes > AttachedFile::CAP_BYTES
        {
            if !self.interactive {
                bail!(
                    "{shown} is more than one message takes ({} MiB \
                     or {} files); attach it in a terminal to say \
                     it may be sent.",
                    AttachedFile::CAP_BYTES >> 20,
                    AttachedFile::CAP_FILES
                );
            }
            self.held.push_back((shown, plan, at));
            if self.held.len() == 1 {
                self.ask_held();
            }
            return Ok(());
        }
        self.send_plan(&shown, &plan, at).await
    }

    /// Sends the files of `plan`, which `shown` names, with the next
    /// line, at `at` bytes into its words if given.
    async fn send_plan(
        &mut self,
        shown: &str,
        plan: &client::Plan,
        at: Option<u64>,
    ) -> Result<()> {
        let mut files =
            client::upload_files(&self.address, plan).await?;
        for file in &mut files {
            file.at = at;
        }
        self.files.extend(files);
        self.attached_note(shown);
        Ok(())
    }

    fn attached_note(&self, shown: &str) {
        eprintln!(
            "  (attached {shown}; {} with the next line)",
            self.attached.len() + self.files.len()
        );
    }

    /// Asks whether what is held first may be sent.
    fn ask_held(&self) {
        if let Some((shown, plan, _)) = self.held.front() {
            eprintln!(
                "  ({shown} is {} files, {}: over what one message \
                 takes, {} MiB or {} files. Send it anyway? y/N)",
                plan.files.len(),
                AttachedFile::size_words(plan.bytes),
                AttachedFile::CAP_BYTES >> 20,
                AttachedFile::CAP_FILES
            );
        }
    }

    /// Says `text` with the images and files attached so far.
    async fn say(&mut self, text: String) -> Result<()> {
        let id = RequestId::new();
        self.pending.insert(id.clone());
        let to = self.target;
        let images = std::mem::take(&mut self.attached);
        let files = std::mem::take(&mut self.files);
        self.client
            .send(ClientMessage::Say(Say {
                defer_compaction: false,
                files,
                id,
                images,
                queue: false,
                to,
                text,
            }))
            .await
    }

    /// Takes back the chief's last queued line to the agent.
    async fn unsend(&mut self) -> Result<()> {
        let chat = chat_ref(self.target);
        let Some(item) = self.screen.last_queued(&chat)? else {
            eprintln!("  (no line of yours waits its turn)");
            return prompt(&mut self.screen, self.interactive);
        };
        let id = RequestId::new();
        self.pending.insert(id.clone());
        self.client
            .send(ClientMessage::Withdraw(Withdraw {
                chat,
                id,
                item,
            }))
            .await
    }

    /// Takes a server message. True once the chat is over.
    async fn on_message(
        &mut self,
        message: ServerMessage,
    ) -> Result<bool> {
        if let ServerMessage::Fault(fault) = &message
            && fault
                .to
                .as_ref()
                .is_some_and(|id| self.opens.contains(id))
        {
            bail!("{}", fault.text);
        }
        self.track(&message);
        self.screen.show(&message)?;
        let waiting = self.interactive && self.last.is_none();
        if let ServerMessage::Transcript(transcript) = &message {
            if !self.prompted {
                self.prompted = true;
                prompt(&mut self.screen, waiting)?;
            }
            if self.last.is_some() && transcript.to == self.last {
                self.ending = true;
            }
        }
        if matches!(
            message,
            ServerMessage::Reply(_) | ServerMessage::Fault(_)
        ) && message.to().is_some_and(|id| self.pending.remove(id))
        {
            prompt(&mut self.screen, waiting)?;
        }
        if self.ending
            && self.pending.is_empty()
            && self.final_id.is_none()
        {
            let barrier = RequestId::new();
            self.open(barrier.clone(), chat_ref(self.target)).await?;
            self.final_id = Some(barrier);
        }
        Ok(matches!(
            message,
            ServerMessage::Transcript(transcript)
                if self.final_id.is_some() && transcript.to == self.final_id
        ))
    }

    /// Keeps the state current, and the opens still to be answered.
    fn track(&mut self, message: &ServerMessage) {
        match message {
            ServerMessage::State(next) => self.state = next.clone(),
            ServerMessage::Change(changes) => {
                for change in &changes.changes {
                    self.state.apply(change);
                }
            }
            ServerMessage::Transcript(transcript) => {
                if let Some(to) = &transcript.to {
                    self.opens.remove(to);
                }
            }
            _ => {}
        }
    }
}

fn switch(
    state: &State,
    command: &str,
    name: &str,
) -> Result<AgentId> {
    if command == "/hand" {
        return Ok(state.hand);
    }
    anyhow::ensure!(!name.is_empty(), "usage: {command} <name>");
    if command == "/agent" {
        return resolve(state, name);
    }
    let hamlet = state
        .hamlets
        .iter()
        .find(|h| h.id == name || h.name == name)
        .with_context(|| format!("no hamlet named `{name}`"))?;
    Ok(hamlet.lead)
}

fn prompt(screen: &mut Screen, interactive: bool) -> Result<()> {
    if interactive {
        screen.end()?;
        eprint!("\n> ");
        std::io::stderr().flush()?;
    }
    Ok(())
}

#[derive(Default)]
struct Screen {
    streamed: HashMap<String, (usize, bool)>,
    open: Option<(String, bool)>,
    waits: HashSet<String>,
    seen: HashSet<String>,
    opened: bool,
    views: HashMap<String, Vec<Item>>,
}

impl Screen {
    fn end(&mut self) -> Result<()> {
        if let Some((_, reasoning)) = self.open.take() {
            Self::write(reasoning, "\n")?;
        }
        Ok(())
    }

    fn write(reasoning: bool, text: &str) -> Result<()> {
        if reasoning {
            let mut out = std::io::stderr().lock();
            out.write_all(text.as_bytes())?;
            out.flush()?;
        } else {
            let mut out = std::io::stdout().lock();
            out.write_all(text.as_bytes())?;
            out.flush()?;
        }
        Ok(())
    }

    fn line(&mut self, text: &str) -> Result<()> {
        self.end()?;
        eprintln!("{text}");
        Ok(())
    }

    fn stream(&mut self, id: &str, text: &str) -> Result<()> {
        let Some((printed, reasoning)) = self.streamed.get_mut(id)
        else {
            return Ok(());
        };
        if text.is_empty() {
            return Ok(());
        }
        *printed += text.len();
        let reasoning = *reasoning;
        if self.open.as_ref().is_none_or(|(open, _)| open != id) {
            self.end()?;
        }
        Self::write(
            reasoning,
            &if reasoning {
                format!("\x1b[2m{text}\x1b[0m")
            } else {
                text.into()
            },
        )?;
        self.open = Some((id.into(), reasoning));
        Ok(())
    }

    fn add(
        &mut self,
        item: &Item,
        replaces: Option<&str>,
    ) -> Result<()> {
        if !self.seen.insert(item.id.clone()) {
            if let Some((printed, _)) = self.streamed.get(&item.id) {
                self.stream(
                    &item.id,
                    item.text.get(*printed..).unwrap_or_default(),
                )?;
            }
            return Ok(());
        }
        if let Some(replaces) = replaces {
            self.seen.remove(replaces);
        }
        match item.kind {
            ItemKind::Assistant | ItemKind::Reasoning => {
                let printed = replaces
                    .and_then(|id| self.streamed.remove(id))
                    .map(|(n, _)| n)
                    .unwrap_or(0);
                self.streamed.insert(
                    item.id.clone(),
                    (printed, item.kind == ItemKind::Reasoning),
                );
                if let Some((open, _)) = &mut self.open
                    && Some(open.as_str()) == replaces
                {
                    *open = item.id.clone();
                }
                self.stream(
                    &item.id,
                    item.text.get(printed..).unwrap_or_default(),
                )?;
            }
            ItemKind::Tool => {
                if let Some(tool) = &item.tool {
                    self.line(&format!("\n  {}", tool_line(tool)))?;
                }
            }
            ItemKind::Summary => {
                self.line("\n  (earlier messages summarized)")?;
            }
            ItemKind::Merged => {
                self.line(&format!(
                    "\n  (merged from {})",
                    item.text
                ))?;
            }
            ItemKind::Event => {
                if let Some(event) = &item.event {
                    self.line(&format!(
                        "\n  ({})",
                        event_words(event)
                    ))?;
                }
            }
            // A line taken up was shown while it waited.
            ItemKind::User
                if replaces
                    .is_some_and(|id| id.starts_with(QUEUED)) => {}
            ItemKind::User => match (&item.author, item.queued) {
                (Some(author), queued) => {
                    let waits = if queued { "queued, " } else { "" };
                    self.line(&format!(
                        "\n  [{waits}from {author}]\n{}",
                        item.text
                    ))?;
                }
                (None, true) => self.line(&format!(
                    "  (queued; {UNSEND} takes it back)"
                ))?,
                (None, false) => {}
            },
            ItemKind::Notice => {
                self.line(&format!("\n  ({})", item.text))?;
            }
            ItemKind::Error => {
                self.line(&format!("\nerror: {}", item.text))?;
            }
            ItemKind::Answered => {
                self.line(&format!("\n  chief:\n{}", item.text))?;
            }
        }
        Ok(())
    }

    /// The id of the chief's last queued line in `chat`.
    fn last_queued(&self, chat: &ChatRef) -> Result<Option<String>> {
        let key = serde_json::to_string(chat)?;
        Ok(self.views.get(&key).and_then(|items| {
            items
                .iter()
                .rev()
                .find(|item| item.queued && item.chief.is_some())
                .map(|item| item.id.clone())
        }))
    }

    fn wait(&mut self, wait: &Wait) -> Result<()> {
        if !self.waits.insert(wait.id.clone()) {
            return Ok(());
        }
        let clip = |text: &str| {
            if text.chars().count() <= 60 {
                text.into()
            } else {
                format!(
                    "{}…",
                    text.chars().take(59).collect::<String>()
                )
            }
        };
        let (by, subject) = (&wait.by, clip(&wait.subject));
        let (kind, line) = match &wait.detail {
            WaitDetail::Approval { says, reason, .. } => (
                "approval",
                match reason {
                    Some(reason) => format!("{by} {says}: {reason}"),
                    None => format!("{by} {says} `{subject}`"),
                },
            ),
            WaitDetail::Objection {} => ("objection", subject),
            WaitDetail::Question { .. } => {
                ("question", format!("{by} asks: {subject}"))
            }
            WaitDetail::Fault { .. } => {
                ("fault", format!("{by} failed: {subject}"))
            }
            WaitDetail::Newcomer { .. } => (
                "newcomer",
                format!(
                    "{subject}, whom {by} made, waits at the harbor"
                ),
            ),
            WaitDetail::McpServer { entry, .. } => (
                "mcp-server",
                format!(
                    "{by} asks for the MCP server `{subject}`, run \
                     as `{}`{}",
                    entry.command.join(" "),
                    if entry.net { " with the network" } else { "" }
                ),
            ),
        };
        let answers = wait
            .answers
            .iter()
            .map(|answer| {
                serde_json::to_value(answer).map(|v| {
                    format!("/{}", v.as_str().unwrap_or_default())
                })
            })
            .collect::<std::result::Result<Vec<_>, _>>()?
            .join(" ");
        self.line(&format!(
            "\n  NEEDS YOU: [{kind}] {line}\n    {}\n    answer \
             with: {answers}",
            wait.about.replace('\n', "\n    ")
        ))
    }

    fn item_id(chat: &ChatRef, id: &str) -> String {
        if id.starts_with("live:") {
            format!("{}:{id}", chat.with.0)
        } else {
            id.into()
        }
    }

    fn show(&mut self, message: &ServerMessage) -> Result<()> {
        match message {
            ServerMessage::State(state) => {
                for wait in &state.waits {
                    self.wait(wait)?;
                }
            }
            ServerMessage::Change(changes) => {
                for change in &changes.changes {
                    if let Update::Wait { wait } = change {
                        self.wait(wait)?;
                    }
                }
            }
            ServerMessage::Fault(fault) => {
                self.line(&format!("\nerror: {}", fault.text))?;
            }
            ServerMessage::Reply(reply) if !reply.text.is_empty() => {
                self.line(&if reply.kind == ReplyKind::Error {
                    format!("\nerror: {}", reply.text)
                } else {
                    format!("\n  ({})", reply.text)
                })?;
            }
            ServerMessage::Transcript(t) => {
                let mut items = t.items.clone();
                for item in &mut items {
                    item.id = Self::item_id(&t.chat, &item.id);
                }
                if !self.opened {
                    let last = items.iter().rposition(|item| {
                        item.kind == ItemKind::Assistant
                    });
                    for (i, item) in items.iter().enumerate() {
                        if Some(i) != last
                            && !(item.kind == ItemKind::Tool
                                && item.tool.as_ref().is_some_and(
                                    |t| t.exit.is_none(),
                                ))
                        {
                            self.seen.insert(item.id.clone());
                        }
                    }
                    self.opened = true;
                }
                for item in &items {
                    self.add(item, None)?;
                }
                self.views.insert(
                    serde_json::to_string(&t.chat)?,
                    t.items.clone(),
                );
                if !t.working {
                    self.end()?;
                }
            }
            ServerMessage::Turn(t) => {
                let key = serde_json::to_string(&t.chat)?;
                let mut items =
                    self.views.remove(&key).unwrap_or_default();
                let id = |raw: &str| Self::item_id(&t.chat, raw);
                for operation in &t.operations {
                    let applied = transcript::apply(
                        &mut items,
                        operation,
                        Item::clone,
                    )
                    .is_ok();
                    match operation {
                        TranscriptOperation::Add {
                            item,
                            replaces,
                        } => {
                            let mut item = item.clone();
                            item.id = id(&item.id);
                            let replaces =
                                replaces.as_deref().map(id);
                            self.add(&item, replaces.as_deref())?;
                        }
                        TranscriptOperation::Append {
                            item, ..
                        } => {
                            let Some(kept) = items
                                .iter()
                                .find(|kept| &kept.id == item)
                            else {
                                continue;
                            };
                            let id = id(item);
                            let printed = self
                                .streamed
                                .get(&id)
                                .map(|(n, _)| *n)
                                .unwrap_or(0);
                            self.stream(
                                &id,
                                kept.text
                                    .get(printed..)
                                    .unwrap_or_default(),
                            )?;
                        }
                        TranscriptOperation::Close {
                            exit, ..
                        } if applied && *exit != 0 => {
                            self.line(&format!("  [exit {exit}]"))?;
                        }
                        TranscriptOperation::Status {
                            working: false,
                            ..
                        } => {
                            self.end()?;
                        }
                        _ => {}
                    }
                }
                self.views.insert(key, items);
            }
            _ => {}
        }
        Ok(())
    }
}
