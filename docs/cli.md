# The `hamlet` command

The Rust crate `hamlet_cli` supplies `hamlet`. It manages the server and
the window as separate processes and uses [the client protocol](protocol.md)
for everything it asks the server. For local work, from the repository
root (see AGENTS.md for the Node setup):

```sh
HAMLET_HOME=/tmp/hamlet-try cargo run -p hamlet_cli -- dev
```

`dev` builds the server, window and tray; the server starts its Node pi
harness as a child process. `cargo xtask install` installs all four
binaries; `hamlet_cli` alone has no server, window or tray.

The CLI selects the server by `HAMLET_SERVER_BIN`, then a sibling
`hamlet_server`, then PATH. The server selects pi's `src/main.ts` by
`HAMLET_PI_HARNESS`, then the one shipped beside it, then its build
checkout's, and refuses to start when that entry does not exist.
`HAMLET_NODE` selects Node. A release leaves out the optional packages
that carry Claude's program, and pi downloads them into the realm when
Claude is first signed in to or called; `HAMLET_CLAUDE_EXECUTABLE` selects another
program.

Bare `hamlet` starts the realm's server in the background, or reuses its
running server, and opens a window. The realm's folder is `HAMLET_HOME`,
else `~/.hamlet`; the server appends output to `<folder>/server.log`.
Closing the window or terminal stops no agent; `hamlet stop` stops the
server, whichever build it is. A running server is the realm's when it
takes the realm's token, and its build is the version in `server.json`.
Bare `hamlet` reuses a server of its own build, stops one of an older
version, of no version or of its version with a state it cannot read,
and starts its own; a server of a newer version keeps running, and
`hamlet` fails, naming both versions. An installed app opens `hamlet_launch`, which does
the same (see [releases](releases.md#the-launcher) and
[updates](releases.md#updates)).

| Command | Does |
|---|---|
| `hamlet` | Serves the realm in the background or reuses its server, and opens a window |
| `hamlet stop` | Stops the realm's server in order |
| `hamlet status` | Reports whether it runs |
| `hamlet server [--port <n>] [--faux <script.json>]` | Starts a server on a realm; a faux script answers offline for tests and demos |
| `hamlet chat [--to <hand\|agent#<id>\|lead@<hamlet>>] [--attach <path>]...` | Chats in the terminal; each `--attach` goes with the first line |
| `hamlet dev [--port <n>] [--faux <script.json>] [--home <dir>] [--hot] [--web] [--dictation]` | Serves a scratch realm and opens its window; `--hot` reloads saved shaders and tuning files; `--web` builds one with Web panels; `--dictation` builds one that dictates into the composer |
| `hamlet window` | Opens a window connected to a running server |
| `hamlet import [--file <export>] [--all] [--sessions]` | Lists projects other programs worked on; `--file` reads a ChatGPT or Claude export |
| `hamlet import [--file <export>] [--all] --suggested \| <project or conversation id>...` | Brings in projects, each as a hamlet with an agent per conversation, or one conversation by id (C35) |
| `hamlet edit <charter\|limits\|settings> [--hamlet <id>]` | Opens the chief's document in `$EDITOR`; also `edit character <profile#id>` |
| `hamlet edit memory <profile#id\|agent#<id>> [path]` | Opens a memory file, `notes.md` by default |
| `hamlet login <provider> [--key]` | Gives a key or follows a sign-in; `hamlet login claude` prints a link to open on the server's machine |
| `hamlet models [try [model]\|refresh]` | Lists models, tries one, or refreshes the list |
| `hamlet models images <model> [off\|[--width <px>] [--height <px>] [--mb <n>] [--per-line <n>]]` | Says a custom endpoint's model takes images |

Import finds Claude Code's conversations under `CLAUDE_CONFIG_DIR` or
`~/.claude`, Codex's under `CODEX_HOME` or `~/.codex`, and pi's under
`PI_CODING_AGENT_SESSION_DIR`, else `PI_CODING_AGENT_DIR`, else
`~/.pi/agent`.

`hamlet server` listens on `127.0.0.1` at port 7313 unless given another
port; bare `hamlet` uses a free port. Remote clients use `HAMLET_SERVER`
and `HAMLET_TOKEN` through an SSH tunnel. With `HAMLET_LISTEN=<address:port>`
in its environment the server also takes clients on the network, in TLS
alone ([the protocol](protocol.md#transport-and-handshake)).

A server starts on any machine. Where MXC cannot run, the sandbox is
unavailable and the commands of agents without Full access are refused
with the reason (C18,
[`sandbox.md`](sandbox.md#an-unavailable-sandbox)). Bare `hamlet` prints
the reason when the server it starts or reuses has no sandbox. On Windows,
`hamlet stop` ends the server's process, and the job it runs in ends pi
and every command.

## Typed commands

The server advertises its actions in the state it sends and
`crates/hamlet_server/src/clients/commands.rs` carries them out; see
[`society.md`](society.md) and [`spec/hamlet.md`](spec/hamlet.md#chiefs).
The terminal handles only `/hand`, `/hamlet <hamlet>`, `/agent
<address>`, `/attach` and `/unsend`.

The server takes `/permissions hand <supervised|accept-edits|auto|full>`,
which sets how far the Hand goes without asking, from its next call (S39):
Supervised and Auto-accept edits make its commands wait, Supervised also its
edits outside its own worktree, and Full access runs with no sandbox; the
terminal does not type it, and the window sends it.

`/attach <path>` attaches an image, a file or a folder to the next line
(C33). More than 32 MiB or 1000 files, images aside, asks `y/N` first.
In a line of words, `#path` or `#"path with spaces"` attaches the same
way; a path that does not exist stays in the words, and `#3`, a wait, is
never a path. A line that begins with `/` has no such tokens.

## The window

`hamlet dev` chooses its realm folder from `--home`, then `HAMLET_HOME`,
then a per-user temporary folder. It refuses `~/.hamlet` and sets
`HAMLET_VIEW=<folder>/window`. Closing its window keeps the server
running, with its tray, which opens the same window on the same view;
Ctrl-C stops both, and the windows the tray opened close with them.
`HAMLET_SERVER_BIN` or `HAMLET_APP` skips a build; the tray is built
beside the window, or chosen by `HAMLET_TRAY`.
`hamlet window` finds the app by `HAMLET_APP`, then beside the CLI, then
PATH, and passes the server address and token through the environment,
never argv.

The window's layout and appearance live on its own machine
under `HAMLET_VIEW`, else the OS's config folder, read once at launch; a
file that does not parse stops it with an error naming the file. Local
links and pictures resolve there, never into the server's realm folder.

## The tray

Bare `hamlet`, `hamlet_launch` and `hamlet dev` also start
`hamlet_tray`, found by `HAMLET_TRAY`, then beside the CLI, then PATH
(`hamlet dev` looks beside its window instead of the last two);
a copy without it serves the same. It puts Hamlet's
icon in the tray, or the menu bar on a Mac, while the realm's server
runs, so a server with no window open is still seen. Its menu opens a
window and stops the server; on Linux a click on the icon opens a
window too. The tray holds the server's process by a handle that names
it alone (a pidfd on Linux, a kqueue on a Mac, a process handle on
Windows), and leaves the moment that process ends and never before:
a server that hangs keeps its icon. It holds only a server it has heard
answer, as only that shows the process is the server: one silent for
the tray's first 30 seconds gets no icon. Every five seconds it sends the
server a message that is no hello, which the server refuses without
working out a state. Its menu says "Hamlet is not
responding" after two unanswered asks in a row, and "Hamlet is
stopping" once the server is asked to stop or takes down
`server.json`. While it says either, the menu offers Force Stop, which
ends the server at once (SIGKILL; on Windows the server's job ends
its commands too), and the tray removes the `server.json` it left.
A tray holds `tray.lock` in the realm's folder while it runs,
so a realm shows one icon, and `hamlet stop` waits up to five seconds
for it to leave, as Windows replaces no program that runs. On Linux
the icon is a StatusNotifierItem over D-Bus: KDE and most other
desktops show it, and GNOME with the AppIndicator extension.
