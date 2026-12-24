# The server: where agents run

Agents run on a server and keep working whether or not a window is open;
the window is how chiefs see and steer them. The decisions behind these
requirements are in [`docs/adr/`](../adr/).

## The server and the window

**S1.** Agents run on a server, apart from the window. Closing every window
stops no agent; stopping the server stops them all.

**S2.** One server keeps one realm, and a realm is claimed by one server at
a time. The harnesses a server runs are part of its claim: each opens only
its own store, only while that server runs.

**S21.** A harness goes on working only while its server runs: one whose
connection to the server closes stops its work and exits.

**S3.** Nothing an agent does is shown before it is kept. A server that
stops mid-turn, in an orderly way or not, carries the work on from where it
stopped when it opens again. A tool call cut off in the middle runs again
only if running it twice is safe; otherwise the agent is told it was cut
off, with the output it had.

**S4.** A window connects to a server by its address and a token, the same
on one machine as across a network. A server refuses a connection without
the token.

**S5.** A window shows what the server sends and holds no rules of its own:
the state of the realm (the Hand, hamlets, profiles, living and ended
agents, budgets, the shared library, removed hamlets and what
waits) and its changes, the live events of turns (C30), and an agent's one
conversation on request, with the notifications, requests and responses in
it and the inputs that wait for a turn (C22, C23). A window that joins late
or connects again starts from the state as it is now, and always matches
what the server last sent, including a skill leaving the library, a hamlet
closing or coming back, and an agent leaving.

**S6.** Everything a chief does goes to the server: typed lines and
commands, answers to what waits, stopping, taking a conversation back,
where a chief sets a hamlet down in the world, and edits to the
charter, characters, memory, limits and settings.

**S15.** Local chat links and pictures resolve on the window's machine,
from existing absolute paths or paths under the received work folder. A path
inside the server's realm folder is never a link, even through a symbolic
link.

**S29.** An image a chief sends is kept once in the realm's folder, under
the SHA-256 of its bytes, however often it is sent. A client sends an image
once, in parts, then names it by that id on each line; the conversation
keeps ids and never bytes, and a client fetches an image by id to show it.
Only a PNG, JPEG, WebP or GIF of at most 20 MiB is kept (C33). The server
also keeps a small copy of each image, made once when a client first asks
for it, which the transcript shows; the image itself is read only when a
chief opens it. An image given to an agent is copied into that agent's own
folder, inside its sandbox's reach, and into its remote workspace when there
is one (an image too large to send there is only named); the realm's own
folder of images is never in any agent's reach. An image no kept input,
transcript item or agent's folder names, and last touched a day ago, is
removed, uploads never sent with a line included.

A file a chief attaches (C33) is kept the same way in the realm's `files/`
folder, of any kind and at most 256 MiB, and a client names it by its id and
the name the agent finds it under. The server copies each file a line names
into the `inbox/` of the agent's worktree, and into its remote workspace
when there is one; the realm's folder of files is never in any agent's
reach. A file named by no kept input, transcript item or tool result, last
touched a day ago, is removed.

**S30.** The server knows from its listing of a model whether it takes
images, and its limits: the width, height and bytes of one image and how
many a message holds. A chief can say that a model takes images and set its
limits, as a custom endpoint, whose listing says none, needs; the server
keeps what the chief said until they clear it, and a later listing leaves
it alone. A model whose provider lists its price keeps that price and the
listed images: a chief can change neither. It refuses a line with images to
a model that takes none, and gives a model each image only once made to fit
within its limits.

## Credentials

**S7.** The server keeps its credentials (model keys, subscription logins,
the connection token, the remote workspace's token) in one file of the
realm that only its owner can read, written whole on each change. No
credential the server keeps is ever in a store of the realm, in a
conversation (C32), or in a sandbox. The chief's own credentials on the
machine are covered by S16.

**S8.** A chief can reach any model provider pi-ai supports with an API key,
and can sign in with a ChatGPT subscription through Codex's own login (ADR
0019), and the server refreshes the login on its own.

## Over the network

**S36.** A server takes a client that is not on its machine only over TLS 1.3,
with a key and certificate it makes for itself; it never listens off its own
machine in plain. The client trusts the hash of the server's public key, its
pin, and never an address or an authority, and the handshake's signature is
checked against that key.

**S37.** An invitation names a list of addresses and the pin. A client tries
the addresses in order and does not assume the server is reachable directly
at any one of them, so an address of another kind can be added to the list.

**S38.** The server's TLS key is kept in the realm's credential file with the
rest (S7), and is no more shown, kept elsewhere or sent than they are.

## Where tools run

**S12.** Tools reach files and processes only through one interface, so
where they run can change without the agent noticing. On a chief's own
machine they run in the sandbox of C18, which is MXC on Windows, Linux
and macOS (ADR 0020). Where MXC cannot run, commands are refused, but an
agent a chief gave Full access runs its commands with no sandbox anywhere
(ADR 0018).

**S39.** The Hand has permissions of its own (C21), which only a chief sets,
with `/permissions hand <level>`; the Hand's `set_permissions` never reaches
it. It starts with Auto, and a change holds from the Hand's next call, with
no restart. Under Supervised and Auto-accept edits its commands wait for a
chief, and under Supervised so do its edits outside its own worktree, which
stay free inside it; the workers it starts run at Auto whatever its level;
under Full access its commands run with no sandbox and the network open. The
change is recorded as a decision.

## The realm's records and effects

**S26.** Everything the server keeps about who exists, who answers to whom,
conversations, waits and spend is in one database, and a
profile's knowledge is in git (ADR 0011). Every change to the database is
one transaction and is checked in one place before it is made; a refused
change leaves nothing. What the clients see again after a change is what
that transaction touched.

**S27.** A change that needs an effect after it commits, such as making a
repository, checking out or committing a worktree, merging or erasing, keeps
the effect as a job in the same transaction. Jobs run after the commit, on a
thread of their own, and again after a crash until they are done, and each
is safe to run twice (ADR 0012). A repository or a worktree is changed only
by the server.

**S28.** The client protocol, the runtime protocol, the workspace protocol
and the realm's database each carry a version in semver, and all stay at
0.1.0 until Hamlet's first release (ADR 0013). A peer or database is taken
on only when its version is compatible with the server's by semver's caret;
one that is not is refused in words.

## Harnesses

An agent's conversations run in a harness, apart from the server that keeps
the rules (ADR 0001).

**S17.** An agent has a harness for its new conversations. A conversation
stays with the harness it began in for as long as it is kept, and is
continued only by the version it last ran or a newer one compatible with it
by semver's caret. Changing an agent's harness changes only its later
conversations, and keeps its identity, worktree and permissions.

**S18.** The server allows every tool call and every change to the record
when it is carried out, under the permissions, waits, limits and budget as
they are then. A permission refused, taken back or lapsed by then allows
nothing, even for a call a harness began before a restart. Taking a
permission back undoes nothing it already allowed.

**S19.** A change to the record made by a tool call, and its charge, happen
once however often the call runs; running it again gives back its first
result. The same call asked for again with different arguments is refused.

**S20.** A model call's usage is charged once, however often its harness
reports it. Work that the budget decides does not go on while usage a
harness recorded is not yet charged.

**S22.** A harness that fails stops only the conversations it runs. The
rest of the realm goes on, and work waiting on an answer from those
conversations waits. They carry on from where they stopped when the harness
runs again (S3).

**S23.** A typed line, notification, request, response, reflection,
worker's task or dream is taken into its conversation once, in order,
however often it is delivered. A stopped turn stays stopped through a
restart: nothing it had queued is taken in again, and a conversation a
chief holds stopped stays held.

**S24.** A harness is used only if the server's permissions and budget
decide every tool call and model call it makes. What a harness cannot do,
such as taking a conversation back, is refused in words for a chief, never
done another way.

**S25.** A part of a realm that is missing, or belongs to another realm, is
an error, never replaced by an empty one.

## Working on Hamlet

**S13.** The `hamlet` command is a Rust binary in `crates/hamlet_cli`, run
with `cargo run -p hamlet_cli -- <command>` or installed with
`cargo xtask install`. It manages the server and window as separate
processes and uses the client protocol for terminal operations. The server
needs Node for the pi harness. `HAMLET_HOME` names the realm's folder;
development uses a scratch folder. The window's executable is `hamlet_app`.
Bare `hamlet` serves the realm in the background, or reuses its running
server, and opens a window; closing the window or terminal stops no agent.
While the server runs, `hamlet_tray` shows Hamlet's icon in the tray, or
the menu bar on a Mac, whose menu opens a window and stops the server. It
leaves when the server's process ends, never while it runs, and its menu
says when the server does not answer.
`hamlet stop` stops the server and `hamlet status` reports it. The commands
and their flags are in [`cli.md`](../cli.md):

| Command | Does |
|---|---|
| `hamlet` | Serves the realm in the background or reuses its server, and opens a window |
| `stop`, `status` | Stops the realm's server and waits for it to close in order; reports whether it runs |
| `server [--port <n>] [--faux <script.json>]` | Serves the realm; stopping it closes in order, and a second stop signal exits at once |
| `chat [--to <hand\|agent#id\|lead@hamlet>] [--attach <path>]...` | Chats with the Hand or the named agent and answers what waits, with no window; end of input waits for that client's submissions and leaves the server running |
| `import [--file <export>] [--all] [--sessions \| --suggested \| <project or conversation id>...]` | Lists the projects other programs worked on, or brings in the suggested or named ones (C35) |
| `dev [--port <n>] [--faux <script.json>] [--home <dir>] [--hot]` | Builds the checkout's server and window unless `HAMLET_SERVER_BIN` and `HAMLET_APP` select them, serves a scratch realm and opens its window; closing the window leaves the server running, and stopping the command closes both in order; `--hot` builds a window that reloads saved shaders and tuning files |
| `window` | Opens a window connected to a running server |
| `edit <charter\|limits\|settings>` (`limits --hamlet <id>` for a hamlet's), `edit character <profile#id>`, `edit memory <profile#id\|agent#id> [path]` | Opens the chief's document in `$EDITOR` and saves it through the server |
| `login <provider> [--key]` | Gives a key, or follows an offered sign-in |
| `models [try [model]\|refresh]` | Lists models, tries a one-word hello, or refreshes the list |
| `models images <model> [off \| [--width <px>] [--height <px>] [--mb <n>] [--per-line <n>]]` | Says that a model takes images and sets its limits, or clears them (S30) |

**S14.** No test contacts a model server or the internet, except those a
developer asks for by name.

## Git on the chief's machine

**S16.** In the folder (C20), agents use the chief's own git and whatever
credentials the chief's machine has, which their commands can read. Reaching
a git host needs the network like any other command (C19, H11). Agents may
write hooks and config, including in nested repositories; the chief accepts
that these may run under the chief's own git later (C18, ADR 0007).
Profiles' repositories are another matter: the server alone writes them, and
no git program is run on them (ADR 0011).

## Devices

**S31.** A chief reaches the server from devices, each with a name that is
unique among the living ones, a key of its own and a level: `view` reads,
`chat` also talks to agents (says, withdraws, steers, stops, resumes,
rewinds, compacts, retries and uploads), and `full` does everything else.
The connection token (S7) is the token of the realm's first device, the
`local` one named after the machine, which is `full` and cannot be
revoked or renamed, so the window, the CLI and tunnels work as before. A
message above a connection's level is refused with an error reply and the
connection stays. The level of every kind of client message is one table,
checked where the message is taken in.

**S32.** A `full` device asks for an invitation for a level: a code of
eight characters from an alphabet without look-alikes that lives five
minutes, works once for that level; ten wrong tries in a row burn every
open code. A new device sends it in `pair` as its first
message with the name it wants and its public key. A name another
device has is refused with the next free one suggested. The invitation
carries a list of addresses and the pin of the server's public key, never
one address alone, so a way of reaching the server can be added without
changing what a device holds. The server listens off loopback only over
TLS, never in plain.

**S33.** A paired device keeps a keypair and proves it holds the private
key to log in; the server keeps only the public key, from the pairing, and
no token. The proof is a signature over a challenge made for the
connection, the device's id and the server's pin, so it cannot be replayed.
No code or challenge is logged, written to a conversation or sent to a
model. A revoked device is refused, and its open connections close at once. Pairing and revoking are
decisions of the record. A device's last time seen is kept at most a
minute late.

**S34.** The server notes the device each chief line came from, apart from the
chief's name, and the log keeps the device's id. The client has no field to
claim a device.

