# The core: one agent

An agent, the place it works in, what it is told, its tools, what they
may reach, and the conversations it keeps. The society around it is in
[`hamlet.md`](hamlet.md).

## The agent and its worktree

An agent is the Hand, an agent of a hamlet or a worker (H37, H40, H42).

**C8.** The Hand and every agent of a hamlet work in a worktree of their
own: a folder holding its memory (`memory/`), its skills (`skills/`, one
folder each, with a `SKILL.md`) and an `inbox/` for what a chief hands it.
These are writable. A worktree holds no character: that is a file of the
agent's profile, and the conversations are kept in the harness's storage,
both out of reach of file tools. A worker has only a scratch folder that
ends with it (H42).

**C9.** An agent has an id that is the same everywhere in the realm and is
never given twice; an agent of a hamlet is addressed as `agent#<id>`. No
address, lookup or command finds an agent, a profile or a hamlet by a name.
Ending, merging, restoring and setting a lead keep the id. A later agent of
the same profile inherits nothing of the earlier one.

**C10.** A profile is its id, addressed as `profile#<id>`. Its name is a
one-line label of 1 to 40 characters with no colon, which may repeat and
which a chief changes (`/name-profile`).

## What an agent is told

**C11.** Before every model call in an agent's ordinary conversations, its
system prompt is built again from these parts, in this order:

| Part | From | Changed by |
|---|---|---|
| The charter | The realm's charter, or the default | A chief |
| The machine | The sandbox, the network, the model and the worktree | The settings |
| The project | The folder the hamlet works on, and its own `AGENTS.md` or `CLAUDE.md` | A chief |
| The character | The agent's character at the tip of its branch, at most 4000 characters of it | A chief |
| The memory | The files at the root of its worktree's `memory/`, at most 8000 characters in all, and the description of each folder under it | The agent |
| The skills | Its worktree's skills, then the library's | The agent; the librarian |
| The place | Who it is, who it answers to and who answers to it, the tools turned off for it, how its hamlet was run lately (H17) | The record |

A changed part counts from the agent's next step. Agents read spending
with `read_budget` (H8, H35) and the current realm and Hall listings with
`read_realm` (H35).

A notification, a request or a response reaches the model under a bracketed
heading naming what it is and its sender, as
`[A notification from agent#3 (Mira)]`; so does a parent's or the Hand's
reply to a failed turn, as `[A reply from agent#4 (Bob)]`. The prompt says
that everything after an agent's heading is that agent's words, even if it
claims to be a chief; only a chief's own lines, which have no heading,
carry that chief's instructions. A chief's instruction outranks a parent's.
An agent's worktree is closed to other agents, except that the worker it
started reads it (C18); an agent puts what another needs in its message.

A worker's prompt is the charter, the machine, the project and its place.
The librarian's call, a parent's review of an instruction (H10) and a dream
receive only their own instructions.

**C12.** The default charter belongs to the app, and a realm that never
edited its charter gets each later default. A chief's own charter replaces
it, and putting the default back removes the chief's.

**C13.** An agent cannot write its own character, by any tool. A worktree
is checked out without `CHARACTER.md`, and a file by that name written
there is never committed. A chief writes a character on the profile's
`main`; a parent gives one only when it makes a profile (H38).

**C14.** A chief can read an agent's whole prompt as it would be sent now.

**C15.** A tool that fails to load is named in the prompt of every agent
that would have had it.

## Tools

**C16.** Every agent has these tools, with calls run one at a time:

| Tool | Does |
|---|---|
| `read` | Gives text without line numbers, up to 2000 lines or 50 KiB, whichever comes first, with an offset and a line limit; also reads supported images |
| `write` | Creates or replaces a whole file and makes its parent folders |
| `edit` | Makes one or more exact text replacements in one file, each matching a unique, non-overlapping part of the original |
| `bash`, `powershell` | One tool per shell. `bash` is offered wherever bash is found (Git Bash on Windows), `powershell` on Windows alone. Each runs in the hamlet's folder when it has one, else in the worktree, and says with a `network` flag whether it needs the network. Stops after an hour, or an earlier timeout, with no limit on its CPU time or memory; keeps the last 2000 lines or 50 KiB of stdout and stderr, and gives a file holding the whole output when it spills |
| `search` | Finds a linear-time regular expression in files, with a name filter and optional case-insensitive matching, up to 100 hits; skips binary files, files that are not UTF-8, files over 1 MiB and build folders |
| `find` | Lists a folder, or finds files by name under it, up to 100 matches |

Each `bash` call's command and output also show, as they come, in the
agent's commands terminal, which the chief can watch and nobody types into.
A server an agent starts runs from `bash` with `&`, its output sent to a
file, and is kept until the server stops.

A parent can turn tools off for an agent under it (H41); the prompt names
them. A worker has only the built-in tools its starter gave it (H42). The
society's tools, offered by role, are in [`hamlet.md`](hamlet.md).

**C37.** An agent also has `codemode`: it takes a
JavaScript script that calls the agent's other tools as `tools.<name>(args)`,
so one model turn can make many calls, in a loop, in parallel or by what an
earlier one gave. Each such call is a call of that tool: the gate rules on it
as on any other (H11), and it runs under the same sandbox. Only the script's
output and return value reach the model. The script runs in a sandbox with no
other capability, and a call cut off by a restart is replayed from what it had
already got. A parent can turn it off with `set_tools` like any tool. The charter tells an agent that has it to use it for a job of several calls.

**C17.** A chief can add tools by hand: a program with a manifest, in a
folder of the realm that agents can read and never write. Each is offered
to every agent, and runs under the same sandbox and gate as the shells.

**C36.** A chief can add the tools of MCP servers: `mcp/servers.json` in
the realm, out of agents' reach, lists each server's program and the reach
it declares, as a hand tool's manifest does. Each server runs for as long as
it is listed, as a process of its own under the sandbox of C18 on the
machine of the server, also when the agents' commands run in a remote
workspace, and starts again with a growing delay when it ends. Each tool it
lists is offered to every agent as `mcp__<server>__<tool>`, and stays
offered while its server starts again; a chief or an agent's parent can
turn one tool, or every tool of a server, off for that agent. A call runs once under its key after
the gate has ruled on it, and gives its result with secrets taken out. A call of a tool its server
does not say only reads waits for a chief (H11), unless the entry allows
it; the entry can also make a tool that says it only reads wait. An entry that does not load,
and a server that never started, are named in the prompt of every agent
that would have had its tools (C15). A server cannot ask Hamlet for a
model, folders or answers (ADR 0017). A chief adds, changes, restarts and
removes servers in Settings and with `hamlet mcp`, and can bring in those
other programs on the server's machine list. A server can also be reached
over streamable HTTP by a url, signed in to with OAuth, its tokens kept by
the server. An agent can ask a chief for
a server; allowed, it is added with its environment's values for the chief
to give.

## What tools reach

**C18.** Tools run in a sandbox. The built-in tools write only in the
agent's worktree (a worker's scratch folder) and in the folders its hamlet
works on. A command can read the rest of the machine, with the chief's own
`PATH` and `HOME`, so the chief's tools run, but never the rest of the
realm's folder. The
library and the realm's tools folder are readable and never writable, and a
worker also reads its starter's worktree.

In a folder of the chief's own, agents may write git's files, including
hooks or config that the chief's git later runs, in nested repositories
too. The chief accepts that risk permanently (ADR 0007).

A tool added by hand has the reach its manifest grants instead of the
shell's: its readable and writable paths, with its own folder read-only.
Its manifest also sets its environment and limits. An MCP server (C36) has
the reach its entry grants in the same way, with its own folder writable.
The sandbox is MXC (ADR 0020). A machine MXC cannot run on has no sandbox,
and its server still starts: it says why in a warning, to clients and in
each agent's prompt, and refuses whatever would start a process in the
sandbox: agents' commands, MCP servers, tools added by hand and the web
IDE. Chat, git, providers and the built-in file tools keep working. An
agent a chief gave Full access (C21) runs its commands with no sandbox, on
any platform (ADR 0018).

A sandboxed command ends with all the processes it started. The leftovers
of a Full access agent's command, the processes left in its process group,
end when the server stops. Ending them never signals another group: the
command's own process stays unreaped while its leftovers are kept, so no
other group can take their group id.

**C19.** Tools have the network by default. A chief can turn it off for every
agent, and then grant it to one (H11). A command that needs the network says
so, and is held for a chief while its agent has none. The sandbox holds the
network all or nothing, with no host filter.

**C20.** A hamlet works on any number of folders, and remembers the ones it
worked on before. The first it works on is its project: every agent's
commands run there, and relative paths go there. Every agent of the hamlet
may edit the files of all of them, and nothing of Hamlet's is put in them.
The agent's memory and skills stay in its worktree, and its conversations
in the harness's storage (C8). A chief adds and drops folders. An agent of
the hamlet can propose one with `propose_folder`, giving the path and its
reason: it waits for a chief whatever the agent's permissions, and the
folder is added only if the chief allows it.

**C21.** Each agent of a hamlet has permissions of its own, which only a
chief sets: with `/permissions`, or by allowing a parent's or the Hand's
`set_permissions`, which always waits for a chief. A new agent starts with
its parent's, a lead with Auto, and Full access is never handed down. They are named as T3 Code names its
own:

- **Supervised**, the first level: each edit of a folder and each command
  waits for a chief. Reading and edits of the agent's own worktree are
  free.
- **Auto-accept edits**: edits of the folders run; each command waits.
- **Auto**: edits and commands run, and the sandbox is the guard. The
  acts a chief reserved still wait, and so does the network where a chief
  has turned it off.
- **Full access**: edits and commands run with no sandbox and the network
  open (ADR 0018). The acts a chief reserved and new folders still wait.

An agent that works on no folder is held by none of these for its edits and
commands, except the Hand, whose own level holds it (S39); the folders it proposes and the acts a chief reserved still wait,
and its network is open or waits as above.

**C7.** A hamlet answers to its chiefs: the human who founded it, or, for a
hamlet the Hand founds, the chief whose task the Hand was working on. The
server's one chief is whoever runs the server, under the name the server
runs as.

A chief talks to, instructs, watches, stops, gives to and answers for only
the agents of living hamlets it is chief of, and the Hand, which answers to
every chief. Reading and editing an agent's papers or a hamlet's limits
needs the same authority; a profile's belongs to the chief it belongs to
(H38). A removed hamlet's agents are out of reach until it is restored; a
refused request says why it was removed and to restore it first. Requests
naming a missing hamlet, or one the human is not chief of, are refused.

Every tool call of every agent passes a gate before it runs, which lets it
run, refuses it, or holds it for a chief (H11).

## Conversations

**C22.** Every conversation is with one agent and is kept. The Hand and
each agent of a hamlet have one, shared by every chief and client, which
takes every input for them: chiefs' lines, other agents' messages (H30) and
their workers' answers. A worker (H42), a dream, a librarian's call and a
parent's review each have their own. A message from another agent shows its
sender, never as a chief's words (C30).

**C23.** A conversation answers one input at a time. Inputs that arrive
meanwhile wait, shown last in run order: a chief's lines and retries first,
then agents' messages as they came. A chief can take back a waiting line of
their own, or a message another agent sent, until the conversation reads it
(C25a, H30). A notice, a merge's input (H5) and an error response (H31) are not
turns and are given at once. A compaction a chief asks for (C24) is not a turn
either, but is never given in the middle of one: it waits in the queue, shown
first, until the running turn ends, then runs before the next line; a chief can
take it back as a line of their own, but cannot send it into the turn.

**C24.** An agent's conversation goes on across tasks, and compaction keeps
it within the model's window (C28). A chief can have it compacted now
(`/compact`), at once when no turn runs and else once the current work is
done, and a stop does not hold it (C25); the summary keeps who said what and
what each still waits for. C28's compaction, which the window filling asks
for, is given mid-turn all the same. Only a rewind gives the agent another conversation, a fork (C27).

**C25.** A chief can stop an agent's running turn, and the agent stays
stopped: what waits stays queued and shown, and no turn starts until the
chief sends a line, which runs first, or resumes it. A stop also takes back
the lines the runtime still holds queued in its inbox, even with no turn
running. A worker it started goes on, and its answer queues. The conversation
stays whole.

**C25b.** A chief can cancel one running shell command of an agent without
stopping its turn (C25): the command ends, its call fails with a note that the
chief cancelled it (without the output so far), and the agent carries on from
that result. Only the call the chief names is cancelled, and a call is named to
the chief only as the agent's newest running one; its other running calls go
on.

**C25a.** A chief's line sent while an agent's turn runs steers it, always:
it reaches the model after the call the turn is making, without stopping it.
It joins the turn's task when a chief gave that and shows in the transcript
where it landed; until then it shows as waiting, and the chief can take it
back, which the runtime answers: taken back, the line is gone and the turn and
its task go on as they were; read first, the line stays and the withdrawal is
refused. A line the runtime holds queued when the turn fails is no turn
running: the agent is at rest, the line stays queued, and the next line sent
starts a turn that places it, oldest first; the chief can take it back too.
With no turn running, or a
stopped one (C25), it is an ordinary line and starts the next turn; one that
arrives as the turn ends starts it too. A chief can instead queue a line,
which waits for the turn to end as a task of its own, and later send a queued
line into the running turn, or a message another agent sent; that is refused for a line already sent and for
one a stop holds. For an agent run on a Claude program steering works the
same, though the program's query is then started again from the conversation's
history, as it is after any line that is not the results of its tool calls;
a line taken back before it was read never reaches the program.

**C26.** A chief can carry on a turn that failed or was stopped, from where
it ended, as a new task. A retry shows as a notice in the conversation and
is an input asking "Carry on from where you stopped." A running turn, or
one that was answered, cannot be retried.

**C27.** A chief can take a conversation back to before one of its
messages. The agent's conversation is then a fork made at the entry before
that message, which keeps none of the session grants a chief gave the one
before (H11). What waited for a chief from the part taken out lapses.

**C28.** Compaction reserves 20% of the model's window for an answer. When
the conversation's estimated size is above the window less that reserve, a
request waits for a summary, whatever the realm's point below asks: this
guards against overflow. Compaction needs an earlier part it can
summarise, keeps the most recent 20000 tokens of whole messages, and
replaces the earlier part sent to the model with its summary. The stored
conversation stays whole and shows the summary where it was made, folded. A
context-overflow error also triggers compaction and one more attempt.

The realm also caps a conversation's size [200000 tokens; 0 for none]. Its
compaction point is the cap or the window less a quarter, whichever is
less, for the model the agent runs now. A conversation that comes to rest
at its point is compacted as its next turn begins, after a chat reflects
(C5) and any reflection still queued has run; a turn that runs a quarter
past the point has it compacted at once. Neither compacts a reflection's
turn, or one the chief kept the whole conversation for, by the line that
began it or one steering it: when a chat is at its point, the window says
the next message compacts it, and a chief can keep it whole for that one
message. A summary that fails is asked for again at the next of these. A
conversation that waits near its point [three quarters of it], whose
model's prompt cache holds [an hour] (a Claude subscription's), is
compacted [5 minutes] before that cache would let go, if it is still near
its point under the settings then. An agent reads what a summary replaced
with `read_history` (H35).

An empty reply cut off for length with fewer than 1024 output tokens, other
than a reflection, has the conversation summarised and is asked for once
more under the same task; a second such cut-off fails. With no earlier part
to summarise, or no summary that succeeds, the turn fails and says why; when
a summary cannot make room, it says to choose a model that holds more.

**C29.** A model that answers with nothing fails the turn, and says to send
the message again.

**C33.** A chief can attach files and folders of any kind to a line to an
agent, by dropping, pasting or choosing them in a dialog. In the window, `#` in
the field lists the files and folders of the hamlet's folder and attaches
the one picked where the word stood. The terminal chat's `--attach`,
`/attach` and `#path` are in [`cli.md`](../cli.md).

An attachment sits anywhere in the words, at a byte offset on a character
boundary; one that does not is refused, and one without a place goes after
the words. A folder is attached with everything under it, links left out.

An image (PNG, JPEG, WebP or GIF) is also given to the agent's model beside
the line, in the order the line names them, as many as the model takes in a
message [20 at most]. A line with images is refused, and nothing is kept,
when the model takes none.

Every file, an image too, is saved in the `inbox/` of the agent's worktree,
in its remote workspace when it works there, and the line names each saved
path where the attachment sits, else after the words. A file is not given
to the model as content, so any model takes any file. An agent can open only
what was given to it in its own conversations.

One send holds at most [32 MiB and 1000 files] of files other than images;
a chief is asked to confirm a larger one, and none holds more than [256 MiB]
in one file, [1 GiB] or [10000 files] in all. A rewind takes the images and
files back with the line, and the words, images and files return to the
chief's input together (C27).

**C35.** A chief can bring in the projects other programs (Claude Code,
Codex, pi) worked on, found on the chief's machine, or the conversations of
a ChatGPT or Claude export as one project. A project is the root of the git
repository a conversation worked in, else its folder; linked git worktrees,
Downloads and the home folder are none. Each project becomes a hamlet named
for it and working on its folder, or the chief's hamlet that works on it
already, and each of its conversations becomes an agent under its lead, as
the hamlet's tier has room, whose one conversation it is. A conversation is
brought in once per chief.

The window offers the projects once, when first-run setup ends on a realm
with no hamlet, and again from Settings, each with its newest [50]
conversations of the last [30] days. The chief picks which to bring in: none starts picked. Git
repositories are listed first, the newest first; the command line's
`--suggested` brings in the newest [20] conversations of those with [3] or
more.
A conversation keeps the words of the chief's messages and the answers, its
first message and the newest [200], and a notice says where it came from
and how many messages were left out. The other program's tool calls show by
tool and a short summary, and are never given to the model.

**C34.** The `read` tool gives an image file (PNG, JPEG, WebP or GIF) to the
model as an image, made to fit the model's limits (S30), when the model
takes images; otherwise it answers in words that the file is an image.

**C5.** An agent reflects before its conversation is compacted (C28):
when its chat comes to rest at its compaction point, or waits to be
compacted before its prompt cache lets go, having answered a chief's line
or another agent's message since it last reflected. It also reflects when
a chief asks it to, and, ended with a dream, once more on any turns not
reflected on, or on a conversation brought in (C35) and never reflected. An
automatic reflection is queued behind inputs already waiting, and reflects
on those turns too; its own turn is never compacted. A client's end of input
triggers no reflection.

An orderly close suspends a running chief turn promptly. Unfinished work
carries on at the next start. A second stop signal closes at once.

The agent is asked to keep in its memory what is worth remembering, reading
what a summary replaced with `read_history`, and to save or improve a skill
for anything likely to come up again. The charter also asks it to keep a
memory in the turn it learns it. The worktree reaches its profile by a
dream (H43).

## What is recorded and shown

**C30.** A turn shows as it happens: its text and reasoning, each tool call
with its name, its arguments cut to 200 characters and, for an edit, the
change, then the call's end with its exit code, its time and the first line
of a failure, and the notices meant only for people. Notifications,
requests and responses show their writer by address with its name beside it
(`agent#3 (Mira)`), `hand`, or `worker#id`; once an agent is erased, by
address alone. They show as agents' words, without the model's heading,
never as a chief's words that can be taken back.

**C31.** Every model call, including each summarising call, records the
model, where it was served, the input, cached, output and reasoning tokens,
the provider's own charge when available, the time to the first token, the
whole time, and why it ended. Failed and aborted attempts are recorded too.
Charges follow H8 and belong to the hamlet or the realm, the agent and the
task, even after a rewind.

**C32.** No credential appears in a conversation as it is kept or shown.
Known credentials are scrubbed from chief inputs, tool results (including
structured output), streamed and spilled command output, protocol messages,
the oversight record, and an assistant's own text, reasoning and tool-call
arguments.
