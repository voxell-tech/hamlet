# Client protocol

The window, `hamlet chat` and the CLI use one authenticated WebSocket to
Hamlet's server. There is no HTTP API. The wire carries JSON messages.

The contract is the Rust types in
[`hamlet_protocol::client`](../crates/hamlet_protocol/src/client.rs), one
module per area (`state`, `chat`, `waits`, `images`, `files`,
`documents`, `imports`, `limits`, `settings`, `terminals`,
`transcript`, `outfit`, `vault`); the names below are their type names.
Their doc comments
and generated schema say what each field means. The handshake's `v` is
`VERSION`, in semver; a server takes a client whose version is
compatible with its own by semver's caret. Objects reject extra fields.

## Transport and handshake

The server listens on `127.0.0.1` only, over plain `ws://`. Local clients
read the URL from `server.json` in the realm's folder and
`connection.token` from `credentials.json` there. The folder is
`HAMLET_HOME`, else `~/.hamlet`.

For a server on another machine, forward its loopback port through SSH.
Set `HAMLET_SERVER` to the tunnel's local `ws://127.0.0.1:<port>` URL and
`HAMLET_TOKEN` to that server's connection token. `HAMLET_SERVER` requires
`HAMLET_TOKEN` and bypasses local discovery. Keep the token private;
plain WebSocket is not encrypted.

Send `Hello` first, within 10 seconds:

```json
{"type":"hello","v":"0.1.0","token":"<connection token>"}
```

A successful hello receives a full `state` before live changes, which
tells the client the server speaks its version.

| Failure | Answer and connection |
|---|---|
| No hello in time | `fault`; close **1008** |
| Another message first, or a malformed one | `fault`; close **1008** |
| Wrong token | `fault`; close **4001** |
| A `v` not compatible with the server's | `fault` naming both versions; close **4002** |
| A second hello | `fault`; stays open |
| More than 64 MiB of messages wait for the server to take them in, or 1024 wait for the client to read them | close **1013**; the client connects again for a full `state` |
| Unexpected connection failure | `fault`; close **1011** |

A client-to-server WebSocket message holds at most **1 MiB**. An
oversized one gets a best-effort `fault` and close **1009**. Images and
files travel in chunks (`PutImage`, `PutImagePart`, `PutFile`,
`PutFilePart`). A server shutdown closes clients with **1001**. These
rules are in
[`clients/connection.rs`](../crates/hamlet_server/src/clients/connection.rs).

## Shared shapes

Ids are in `hamlet_protocol::client`: `AgentId` and `ProfileId` are
integers; `ImageId` and `FileId` are the SHA-256 of the bytes, in
lowercase hex; `RequestId` is a UUID in its 36-character hyphenated form
only. `ChatRef` is `{with: AgentId}`: the one conversation of that agent
(the Hand, an agent of a hamlet or a worker), shared by every chief and
every client, and kept, read as it was, after the agent leaves. The
server resolves typed addresses (`hand`, `lead@<hamlet>`, `agent#<id>`,
`worker#<id>`) in chief commands; messages carry ids.

An `AttachedImage` or `AttachedFile` has `at`, a byte offset into the
line's `text`, on a character boundary and at most its length; any other
`at` refuses the line. An attachment without `at` goes after the text.

Every client message except `hello`, `close` and the `terminal` ops
`input`, `resize` and `unwatch` carries `id: RequestId`.
The answer's `to` matches it; `Say.to` is an `AgentId`, a different
thing. A `reply` settles the request, not necessarily all work in a
conversation. The server makes the durable inputs' own ids
(`chief:<say id>`, `retry:<UUID>` and so on) in
`conversations/chats.rs` and `conversations/reflections.rs`; clients
send UUIDs, never these.

`State.epoch` identifies the running state watcher. Revision starts at
zero and increases when the realm state changes. A full `state` replaces
the client's snapshot; `change` applies its updates with
`hamlet_protocol::client::State::apply`. These counters describe realm
state, not transcripts. Reconnect with hello, which brings a full
`state`, and reopen watches.

## Client to server

All are members of `ClientMessage`. Unless marked, add
`id: RequestId`. Expected failures answer with `reply`; malformed
messages and watch failures can answer with `fault` (see
[Errors](#errors)).

| Type | Does |
|---|---|
| `hello` | Authenticate; no `id`; full `state` |
| `say` | A chief line or typed command; images and files sent before with `put-image` and `put-file` |
| `put-image`, `put-image-part` | Upload an image in chunks; `reply.upload`, then `reply.image` |
| `put-file`, `put-file-part` | Upload a file in chunks; `reply.upload`, then `reply.file` |
| `answer` | Answer a wait |
| `stop`, `resume` | Hold or release an agent's work, or all |
| `rewind` | Take back a chief input and what followed |
| `compact` | Compact an agent's conversation now |
| `withdraw` | Take back the chief's own queued line |
| `import-project` | Bring in another program's project from uploaded `Imported` files |
| `retry` | Ask an agent to carry on |
| `edit` | Edit a chief-owned document or setting, or what an agent of a hamlet or a hamlet wears |
| `open` | Watch a conversation and fetch a page; `transcript` or `fault` |
| `close` | End a watch; no `id`; no answer |
| `login` | Start, answer or cancel a connection-owned sign-in, remove a provider, or keep an account's OpenRouter key |
| `check` | Check a model, the connection or the providers' limits |
| `read` | Fetch one document or list; `read` or failure `reply` |
| `move-worktrees` | Copy worktrees to the workspace chosen in Settings |
| `terminal` | Open, type into, resize, watch, rename or close a terminal |
| `mcp` | Add, change, remove or restart an MCP server, or find and import those other programs list |
| `web-ide` | The address of a web IDE on a hamlet's folders, those worked on before read-only, started if none runs or anew if they changed, drawn in the `theme` given (VS Code's colours), which one that runs takes at once; `reply` of kind `address`, or `error` |
| `settle`, `settle-part` | Settle a package bought from the bazaar's server: `settle` sends metadata and receives an upload token, `settle-part` sends chunks; the last part's reply says the outcome or rejection ([Settling packages](#settling-packages-from-the-bazaars-server)) |
| `take-skill` | Put a skill in the library, brought from the Agent Bazaar; `reply` ([Agent Bazaar](#the-agent-bazaar)) |
| `found-from` | Found a hamlet from a template, with its lead and agents; `reply` ([Agent Bazaar](#the-agent-bazaar)) |
| `web-window`, `web` | A window that draws Web panels came to the front, or answers a server `web`; no `id`; no answer |

Limits a client must respect on `say`: at most 20 images, each within
what the agent's model takes (a line with images is rejected when it
takes none); at most 10,000 files, 256 MiB each and 1 GiB together. A
client asks its chief before sending more than 32 MiB or 1000 files.
Files are copied into the agent's worktree under `inbox/` and are not
given to the model as content. Uploads: an image is at most 20 MiB (PNG,
JPEG, WebP or GIF), a file at most 256 MiB, and an `import-project`
file at most 16 MiB (50 files, 128 MiB together). `/compact` typed
through `say` does what `compact` does. A `say` with `deferCompaction`
keeps the whole conversation for the line's turn, though it is past its
compaction point (C28).

`mcp` carries an `act` discriminated by `do` (`put`, `remove`,
`restart`, `sign-in`, `find`, `import`); see `mcp`. A `sign-in` puts the
address to sign in at in the server's `signIn` once it is known. `state.settings.mcp` shows each
server, its state and tools, and what `find` last found; an `env` value
is never sent, and a `null` value in `put` keeps the one the entry has.

`terminal` is discriminated by `op` (`open`, `input`, `rename`,
`resize`, `watch`, `unwatch`, `close`); see `terminals`. `open` starts
the chief's own shell (their login shell; PowerShell on Windows), with
no sandbox. Columns and rows are 1 to 1000; `data` holds at most 65536
bytes. `input`, `resize` and `unwatch` carry no `id` and get no answer.

### Questions and answers

A question wait's `detail` carries `questions`: one to ten questions
with at most six `options` each. Send `choice: "reply"` and `picks` in
question order, each `{kind: "offer", index}` (zero-based) or
`{kind: "words", text}`. Every question needs one valid answer; blank
words, unavailable options and words where `text_input` is false are
refused without closing the wait. Picks never accompany `text` or any
choice but `reply`. A plain `text` reply answers a single question that
accepts words. `dismiss` needs neither. Known credentials are removed
before questions or answers are stored or sent.

### Edit, read and login forms

`edit` is discriminated by `doc` (`charter`, `character`, `memory`,
`limits`, `settings`, `catalogue`, `outfit`), `read` by `what` (`prompt`,
`models`, `image`, `papers`, `charter`, `history`, `diff`, `sealed`) and
`login` by its one field (`start`, `reply`, `cancel`, `forget`,
`unseal`); their types are
in `documents`, `history`, `limits`, `settings`, `outfit`, `vault` and
`chat`. A rejected
`edit` changes nothing and replies with an error. `charter` with `null`
restores the built-in one; an empty memory `text` removes the file. The
settings' `model`, `agentModel` and `workerModel` are the models the Hand
and new leads, new agents under a parent, and workers run (H29); the
first `model` saved ends setup.

`history` answers with a profile's latest 300 commits across `main` and
its agents' branches, each before its parents, with the branches' tips,
the branch commit each agent's last dream took home, and the versions'
commits. `diff` answers with the files a commit
changed against its first parent, or an agent's branch against where it
left `main`: each side as text, or `binary`, or `large` past 256 KiB.
Both read an archived profile too.

Login sessions belong to the initiating connection; disconnecting
cancels them. The provider `claude` signs in with `method:
"subscription"` alone: the server sends one `url` step, then `done` once
the Claude program has the login, and asks for no `reply`. It completes
only in a browser on the server's machine. `forget` names a provider:
the server forgets its sign-in or key and its limits, and for `claude`
the Claude program signs out too.

`unseal` carries `{dataKey, sealed}`: an OpenRouter key sealed in a Hamlet
account's vault ([The OpenRouter key of an
account](#the-openrouter-key-of-an-account)). The server opens it with
the data key, keeps the key as the realm's OpenRouter credential, as an
OpenRouter sign-in does, and replies `OpenRouter is connected.`; a key
that does not open with the data key, or opens to nothing, is rejected.
`sealed` is a `read` with `dataKey`, answered by `sealed: string | null`,
the realm's OpenRouter key sealed with that data key, or `null` where the
realm has none; a data key that is not one is rejected.

## Outfits

What an agent of a hamlet, and a hamlet, wears: official assets of the
Agent Bazaar's server, each named by its id and version, `id@version`,
such as `agent-skin-sakura@1.0.0`, at most 160 characters. The id says who
wears it and as what: `<agent|hamlet>-<skin|mesh|emote>-<name>`, in
lowercase letters, digits and hyphens, the version in letters, digits,
`.`, `+` and `-`. A `skin` colours the robot or the houses, a `mesh`
replaces their shape and an `emote` is a motion they make
([`outfits.md`](outfits.md)).

An `edit` with `doc: "outfit"` changes the parts its `set` names:

```json
{"type":"edit","id":"<uuid>","doc":"outfit",
 "wearer":{"agent":2},
 "set":{"skin":"agent-skin-sakura@1.0.0","emote":null}}
```

`wearer` is `{agent: AgentId}` of an agent of a hamlet, or `{hamlet:
string}` of a hamlet. Each part of `set` has three states: an asset puts
it on, `null` takes it off, and a part left out stays as it is. Wearing
what is already worn changes nothing and is not recorded; a change is a
decision of the hamlet, "changed the outfit of". The reply is the usual
`reply`, `Saved.` or a rejection.

A string that is not an asset's id and version, or is too long, is
rejected (`BadAsset`), as is an id of another part or another wearer
(`Misfit`), and so is an agent that is the Hand or a worker, which wear
nothing (`NotWearer`). Also rejected: an agent that is not there or has
left, a hamlet that is removed, and a chief who has no say over the
hamlet. The server cannot see
what the chief owns at the bazaar's server; the window offers only what is
owned, and fetches each worn asset's file from there. Agents have no tool
to change an outfit.

What is worn is kept with the hamlet or the agent in the realm's database
and comes in the state as `outfit: {skin?, mesh?, emote?}` on `Agent` and
on `Hamlet`, left out when nothing is worn. `society/outfits.rs` owns it.

## The OpenRouter key of an account

A Hamlet account keeps its OpenRouter key at the bazaar's server, sealed
with a data key only the window holds (`hamlet_protocol::vault`: a
`DataKey` seals and opens, a `PasswordKey` made of the account's password
locks the data key). The realm owns provider keys, so the window never sees
the key itself: it hands the realm the data key, which seals the realm's
key for upload (a `sealed` read) or opens one downloaded (an `unseal`
login). Sealed values are `v1:` and base64. The realm keeps the data key
only for that request, and removes it, like every credential, from what it
shows and logs. A `forget` login of `openrouter` forgets the realm's key;
the window forgets the account's copy at the bazaar's server on its own
([`bazaar.md`](bazaar.md#the-openrouter-key-on-every-computer)).

## The Agent Bazaar

What the chief brings home from the Agent Bazaar. Both messages are
answered by a `reply`, and both are made once for the chief's request
`id`: the same request sent again gets the same answer and changes
nothing more, and another request under a used `id` is rejected. They
are not typed commands, as they carry files.

`take-skill` carries `name`, `from` and `files`. `name` is the skill's
folder in the library, letters, digits, hyphens and underscores, 1 to
64. `from` is where it came from, at most 512 characters, and the
library keeps it as the reason, `Brought from <from>`. `files` holds 1
to 256 text files, each `{path, text}` by its path in that folder with
`/` between folders; one is `SKILL.md`, whose front matter gives a name
and a description. A name the library has or is judging, a path that
leaves the folder, comes twice or is a folder of another file, a
`SKILL.md` without a name and a description, and more than 4 MiB of
text are rejected, and nothing is written. The skill is then put on the
shelves by a job, as the chief's, and the shelf comes to every client as
the state changes.

`found-from` carries a `template`:

| Schema | Shape |
|---|---|
| `Template` | `{name, title, purpose, lead: Settler, agents: Settler[]}`: its own name, the name the founded hamlet is shown by (1 to 40 characters), what the hamlet is for, its lead and up to 64 agents under the lead. |
| `Settler` | `{name, purpose, character, notes, skills: SettlerSkill[]}`: an agent's name (1 to 40 characters), what it is for (the lead's is the template's), its character (at most 4000 characters), what it keeps in `memory/notes.md`, and up to 64 skills for its worktree. |
| `SettlerSkill` | `{name, description, body}`: a skill's folder and front matter name (1 to 64 characters), and what its `SKILL.md` says after its front matter. |

Everything is checked before anything is written: a name that cannot
be an agent's, an agent named twice in the template, a skill whose
folder is not letters, digits, hyphens and underscores or comes twice
for one agent, a skill without a description, the chief's limit on
hamlets, and every rejection of founding a hamlet and adding an agent.
The hamlet and its agents, each with a blank profile of its name and
character, are then recorded in one change. The notes and skills are
put into each worktree by a job once the worktree exists. The new hamlet
is the chief's, and comes to every client as the state changes.

## Settling packages from the bazaar's server

The app buys agents, hamlets or tools from the bazaar's server
and settles them into the realm. `settle` begins the settlement
with the package's metadata, and `settle-part` sends its bytes in order,
at most `PACKAGE_PART` (512 KiB) each, base64-encoded. The last part's
reply says the settlement's outcome or rejection.

`settle` carries `id`, `listing` (the server listing's id), `title`,
`version`, `sha256` (lowercase hex), `size` (1 to 10 MiB), and `into`
(the hamlet id an agent moves into, or `null` for a hamlet or tools).
The generic `ServerMessage::Reply` has `upload: Some(upload_string)`,
which each `settle-part` sends back in its `upload` field. The server
keeps at most 4 unsettled packages in flight per connection.

`settle-part` carries `id`, `upload`, `offset` and `data` (base64,
at most 699,052 characters for 512 KiB). Each non-last part gets a Notice
reply "Received the part." The last part's reply is a Notice naming what
the settlement came to (a list of `AgentId`s settled, or the hamlet id
or tools count), or an Error rejection with a reason. A `settle` already
settled under the same `id` is answered at once with the words and no
`upload`; the same `id` with other fields is rejected.

A settled package is validated against its `sha256` and `size`, and the app
downloads it from the server. The app reads the package bytes, a JSON file
with `format: 1`, `kind` ("agent", "hamlet", or "tools" / "plugin"), and
the payload, with agent and hamlet files base64-encoded by path, the hamlet
lead under the key `mayor`, and agent files only `CHARACTER.md`,
`workspace/NOTES.md` and `workspace/skills/<name>/...`.

Settlement creates agents under the given hamlet or founds a new hamlet, with
the app sending the request and the server settling in one transaction
(`market::settle::settle`, `market::settle::all_bought`, `society::bazaar::once`,
`society::bazaar::found_hamlet`). Tools are stored in the realm's `tools/` folder.
Settlement runs jobs `unpack` (for agents and hamlets) and `install-tools` (for tools).

### Reading settled packages

The `read` message with `what: "bought"` returns `ReadResult::Bought` with a
list of `Bought` objects, one per settled listing. `Bought` has `listing`,
`title`, `version`, `kind` (`PackageKind`: "agent", "hamlet", or "tools"),
`agents` (the settled agent ids, with the hamlet's lead first; empty for tools),
`hamlet` (the hamlet id the agent moved into or the founded hamlet, or `null`
for tools), and `names` (what each was called when settled). Read `what: "tools"`
to list `PackableTool` objects by name and description in the realm's tools,
those that can be packed for resale.

The `read` message with `what: "package"` and `of: Packing` returns one or more
`ReadResult::Package` messages in order, each with a `PackagePart`: `data` (base64),
`offset` and `size` (the whole package bytes). The last part's `offset + data` length
equals `size`. Packing is an enum: `{what: "agent", agent: AgentId, notes: bool}`,
`{what: "hamlet", hamlet: hamlet_id, kind: "...", notes: bool}`, or
`{what: "tools", tools: ["name1", "name2"]}`. The app packs and uploads what
the chief chose, then publishes versions for resale.

## Server to client

All are members of `ServerMessage`.

| Type | Who receives it |
|---|---|
| `state` | Every client that said hello: the full realm snapshot |
| `change` | Every client that said hello: `Update`s since the previous revision |
| `transcript` | A page, or the replacement after a reset; only watchers of that chat, a requested page to its requester |
| `turn` | Live transcript operations, in order; only watchers of that chat |
| `reply` | Receipt, rejection (`kind: "error"`) or words recovered by rewind (`"rewound"`); only the asker |
| `read` | The requested document; only the asker |
| `login` | Sign-in progress; only the connection that started it |
| `fault` | Protocol, watch or connection failure; only the affected connection |
| `terminal` | A terminal's output in base64; only watchers |
| `web` | Act on an agent's page in its own Web tab; only the window that sent `web-window` last |

A `Terminal` message with `reset` redraws the terminal from a blank
screen: the answer to a watch, or a catch-up for a connection whose
queue filled. The redraw marks each resize as
`ESC ] hamlet;size;<cols>;<rows> BEL` (`hamlet_protocol::client::replayed`
splits them). The server keeps the last 512 KB a terminal printed. Both
ends resize a screen with `hamlet_protocol::screen::resize`.

`Update` replaces the named view or removes it. Library and
closed-hamlet list changes, and hamlet removal, send a whole `state`
instead. `Confinement` (`sandbox`, `unavailable` with a `reason`, or `remote`)
says what keeps agents' commands from the rest of the machine. `SettingsView.workspace`
never holds the token. `Hamlet`, `Agent`, `Wait`, `Grant`, `Profile`,
`SettingsView`, `ProviderView` and `TerminalView` are complete views in
`hamlet_protocol`. A signed-in `ProviderView` carries `limits` once its
provider told them: when they were `checked`, the `plan`'s name, a
`state` and its `windows`, each with how much is `used`, when it
`resets` and, for a key's cap, the `money` left of it.

An `Item`'s ids are opaque cursors (`<entryId>:<block>`); the transcript
holds ids and never image or file bytes. A message from another agent is
a `user` item with `author`, `from` and `message` (`notification`,
`request`, `response` or `error-response`) instead of `chief`. `queued`
marks an input no turn has taken up yet.

`TranscriptOperation` is discriminated by `op`, not `type` (`add`,
`append`, `close`, `remove`, `status`, `usage`, `reset`). Clients apply
them with `hamlet_protocol::client::transcript::apply`. An `add` with
`replaces` swaps a provisional or queued item; a queued item goes last,
any other before the queued ones. `reset` clears the transcript and a
new `transcript` follows.

## Conversations

State carries agents' summaries, not transcripts. `open {chat}` watches
one conversation and returns the newest page first. A connection can keep
several watches and receives live `turn` operations only for those
chats. `close {chat}` ends that connection's watch; disconnect ends all.

A page holds at most **50 items**, not 50 turns
(`clients/requests.rs`). The server reads a conversation's entries from
the store only as far back as the pages asked for. Pages are fetched newest first, but **items
inside each page stay oldest to newest**. `earlier` is the first
returned item's id if older items remain, else `null`; send
`open {chat, before: earlier}` for the preceding page. An unknown cursor
is a fault. Paging leaves the live watch running, even if the page
request fails.

A conversation runs one turn at a time: a chief's lines and retries
first, then agents' messages as they came. Notices, a merge's input, an
error response and compactions are not turns and go at once. Waiting
inputs are the transcript's last items, with `queued`, in run order.
A `say` sent while the agent's turn runs steers that turn: the line
reaches the model after the call the turn is making, and shows as
waiting (`queued`, with `steering`) only until the runtime places it.
With no turn running, or a stopped one, it is an ordinary `say` and
starts a turn. A `say` with `queue` set waits for the turn to end
instead, as a queued item without `steering`; `steer-now` with that
item's id (`chat`, `id`, `item`, as `withdraw` has them) sends it into
the running turn as a steer, or leaves it the next turn's when none
runs. It is refused for a line the runtime has been sent already and
for one a stop holds.
`stop` holds the queue until the chief's next `say`, which runs first,
or `resume`; `status` carries `held` meanwhile. It also carries
`compacting` while the earlier messages are summarized, and `context`,
the tokens the model's context held when last measured. A client finds
the compaction point from `context`, the model's window and the
settings' `contextCap`: the cap or three quarters of the window,
whichever is less, or three quarters of the window alone when the cap
is 0.

Without a watch, conversation activity appears only through realm
`change` messages (activity, saying, spend, busy). Turns of
notifications, requests and responses count toward activity and spend
even when no chief watches.

## Ordering and notices

An empty notice `reply` to a `say` acknowledges that its submission
settled, not that all work ended. A request's reply is not ordered
against a chat's `turn` and `transcript` messages. A reset and its
replacement transcript are sent together, with no message between them.

A `Wait` has a `detail` discriminated by `kind`: `approval`, `fault`,
`question`, `objection`, `newcomer` or `mcp-server` (see `waits`). An
`approval` has `reason`, what the agent says the call is for, `risk`,
what makes it risky, and `effect`, what allowing it lets happen, each
left out when there is none. A `check` replies in
words and changes the connection status in settings; a model check
waits at most 90 s. `what: "limits"` asks each signed-in provider that
keeps limits how much is used, unless it told so in the last minute,
and replies once each answered.

`State.realm` names the realm's folder on the server's machine so local
links and pictures can exclude it, including through symlinks.
Archived agents remain in state with `left` until erased.

`hamlet_client` reconciles state and changes into entities. Each event
that sends a line, an answer, a stop, a resume, a rewind, a compaction or
a withdrawal carries the `RequestId` its caller made. On reconnecting it
sends `hello` again, keeps unsent requests in its Outbox and reopens its
watched chats. A lost connection retries; a refused token stops retries
and shows the server's words.

## Errors

Errors come two ways: `reply` with kind `error`, and `fault`. Both carry
readable `text` and no machine error code.

| Envelope | Use |
|---|---|
| `reply`, kind `error`, with `to` | An ordinary requested operation is rejected |
| `fault` with `to` | A malformed request with a recoverable UUID, an open/page rejection, a watch failure still tied to its request, or a request-handler failure, a panic included |
| `fault` without `to` | A handshake or connection failure, input with no valid request ID, or a watch failure after its opening request was answered |

A fault does not itself imply disconnect. Malformed input after hello,
a second hello and handler failures leave the connection open;
handshake rejections, size violations and unexpected failures close it as
above. Watch failures use `fault`, even when the cause is an ordinary
access rejection. See `clients/connection.rs` and `clients/requests.rs`.

## Changing the protocol

1. Edit the types in `crates/hamlet_protocol/src/client/`, the authority
   for both directions. A rule a type can hold goes in the type, as
   `RequestId` holds its UUID form. A limit serde cannot check, such as a
   list's length, goes in a `#[schemars(...)]` attribute: the server
   checks every client message against the schema derived from them.
2. `cargo test -p hamlet_protocol` keeps a sha256 of the client schema
   with `VERSION` in `crates/hamlet_protocol/client_schema.fingerprint`.
   When the shapes change it rewrites the file and fails once: commit
   the file. `VERSION` stays at 0.1.0 until Hamlet's first release.
3. Re-record `crates/hamlet_protocol/frames/` when the wire sessions
   change; the command is in the
   [acceptance README](../crates/hamlet_acceptance/README.md#recording-protocol-frames).
4. Update this page. `cargo test -p hamlet_protocol` checks that every
   client and server message type is named here.
