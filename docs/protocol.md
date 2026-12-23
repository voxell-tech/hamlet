# Client protocol

The window, `hamlet chat` and the CLI use one authenticated WebSocket to
Hamlet's server. There is no HTTP API. The wire carries JSON messages.

The contract is the Rust types in
[`hamlet_protocol::client`](../crates/hamlet_protocol/src/client.rs), one
module per area (`state`, `chat`, `waits`, `images`, `files`,
`documents`, `imports`, `limits`, `settings`, `terminals`,
`transcript`); the names below are their type names. Their doc comments
and generated schema say what each field means. The handshake's `v` is
`VERSION`, in semver; a server takes a client whose version is
compatible with its own by semver's caret. Objects reject extra fields.

## Transport and handshake

The server listens on `127.0.0.1` over plain `ws://`. Local clients
read the URL from `server.json` in the realm's folder and
`connection.token` from `credentials.json` there. The folder is
`HAMLET_HOME`, else `~/.hamlet`.

For a server on another machine, forward its loopback port through SSH.
Set `HAMLET_SERVER` to the tunnel's local `ws://127.0.0.1:<port>` URL and
`HAMLET_TOKEN` to that server's connection token. `HAMLET_SERVER` requires
`HAMLET_TOKEN` and bypasses local discovery. Keep the token private;
plain WebSocket is not encrypted.

A server also takes clients on the network when started with `--listen
<address:port>` (or `HAMLET_LISTEN`), `0.0.0.0:7314` for every interface
of the machine. That listener speaks `wss://` and nothing else, so the
server never takes a client off its own machine in plain. It is TLS 1.3
alone, with a key and certificate the server makes for itself on first use
(ECDSA P-256, kept in `credentials.json`). A client trusts no authority and
no address: it trusts the **pin**, the SHA-256 of the server's public key
(`SubjectPublicKeyInfo`) in 43 characters of unpadded URL-safe base64, which
an invitation gives it, and it still checks the handshake's signature, so
only the holder of that key is taken for the server. The certificate may be
made again with the same key and the pin stays. The TLS handshake is asked
for the name `hamlet`, and the name in the certificate is not checked. The
WebSocket and its `hello` follow as on loopback.

`--advertise <address:port>` (repeatable, or `HAMLET_ADVERTISE` separated by
commas) names the addresses an invitation gives for the listener; without
it the listener's own address is given, and for one bound to every address
the address the machine reaches the network by. `server.json` holds them
as `network`: `{"listen": "0.0.0.0:7314", "addresses": ["wss://…"], "pin":
"…"}`, and `null` when the server does not listen on the network.

An address list is tried in order, and a client never assumes the server is
reachable at any one of them: a later address may be of another kind.

Send `Hello` first, within 10 seconds:

```json
{"type":"hello","v":"0.1.0","token":"<connection token>"}
```

A successful hello receives a `welcome` (which device it is), then a
full `state` before live changes, which tells the client the server
speaks its version. The token is the connection token, which is the
local device's. A paired device sends `{"type":"hello","v":"0.1.0",
"device":2}` instead, with exactly one of `token` and `device`, and
proves it holds its key (see [Devices](#devices)).

| Failure | Answer and connection |
|---|---|
| No hello in time | `fault`; close **1008** |
| Another message first, or a malformed one | `fault`; close **1008** |
| Wrong token, an unknown device, or a wrong proof | `fault`; close **4001** |
| A `v` not compatible with the server's | `fault` naming both versions; close **4002** |
| A `pair` with a code that is wrong, used or expired | `fault`; close **4003** |
| A second hello or `pair`, or a `prove` with no `challenge` before it | `fault`; stays open |
| A revoked device says hello, or was revoked while connected | `fault`; close **4005** |
| More than 64 MiB of messages wait for the server to take them in, or 1024 wait for the client to read them | close **1013**; the client connects again for a full `state` |
| Unexpected connection failure | `fault`; close **1011** |

A client-to-server WebSocket message holds at most **1 MiB**. An
oversized one gets a best-effort `fault` and close **1009**. Images and
files travel in chunks (`PutImage`, `PutImagePart`, `PutFile`,
`PutFilePart`). A server shutdown closes clients with **1001**. These
rules are in
[`clients/connection.rs`](../crates/hamlet_server/src/clients/connection.rs).

## Devices

A chief's devices each hold a key of their own and one of three
levels (S31, S32). `State.devices` lists the living ones. The first is
the server's own machine, the `local` one, which the connection token
opens; it is `full` and cannot be revoked or renamed. The others are
paired.

A `full` device sends `device` with `kind: "invite"` and a `level`, and
gets an `invitation`: a code of eight characters from an alphabet
without look-alikes (`0 O 1 I L`), good for five minutes and one use,
for the level it was asked for. Ten wrong codes in a row burn every open code. The invitation also has `addresses`, a list of URLs where
the server may be reached, best first, and a `pin`, the SHA-256 of the
server's public key as 43 characters of unpadded URL-safe base64. A device pins the key, never an
address, so an address (a relay, another network) can be added to the
list later. The link an app shows as a QR or a share is

```text
hamlet://pair?a=<address>&a=<address>&k=<pin>&c=<code>
```

with each value percent-encoded, one `a` for each address in order, `k`
only when the invitation has a `pin`, and one `c`. `hamlet_protocol::client::InvitationLink`
writes and reads it; a link with no address or code, a bad pin or another
scheme is refused, and keys it does not know are left out. A device that opens a
link connects to the first address whose scheme it knows, sends `pair`
with the code, the name it was given and the public `key` of a keypair it
made, and keeps the private key; the server keeps only the public one. A
`name` that is taken is refused with a `fault` that suggests the next
free one (`iPhone` taken: `iPhone 2`), and the connection stays for
another try. A device connects afterwards with `hello` and its `device`;
the server answers a `challenge` of 32 random bytes (unpadded URL-safe
base64, good once and for this connection's hello window), and the
device sends `prove` with its signature. The signed bytes are
`"hamlet-device-v1"`, the challenge, the device's id as 8 big-endian
bytes, and the server's pin: a flag byte, then the 32 bytes of the pin
when the link is TLS and the flag is 1, so a proof cannot be used on
another connection, as another device, or at another server.

`revoke` stops the device's key at once and closes its open
connections with **4005**. `rename` keeps names unique among the living
devices. A client changes what it offers by its `welcome.level`; the
server enforces it. A message above the connection's level is answered
with an error `reply` ("This device may only view." or "This device may
only chat.") and the connection stays open.

| Level | May send |
|---|---|
| `view` | `hello`, `prove`, `pair`, `open`, `close`, `read`, `web-window`, `web` |
| `chat` | also `say` of a line that is not a `/` command, `put-image`, `put-image-part`, `put-file`, `put-file-part`, `stop`, `resume`, `rewind`, `compact`, `withdraw`, `steer-now`, `retry` |
| `full` | everything else: `/` commands, `answer`, `edit`, `login`, `check`, `mcp`, `move-worktrees`, `import-project`, `terminal`, `web-ide`, `device` |

The server stamps each chief line with the device it came from, apart
from the chief's name, which the client cannot set.

## Shared shapes

Ids are in `hamlet_protocol::client`: `AgentId`, `ProfileId` and
`DeviceId` are integers; `ImageId` and `FileId` are the SHA-256 of the bytes, in
lowercase hex; `RequestId` is a UUID in its 36-character hyphenated form
only. `ChatRef` is `{with: AgentId}`: the one conversation of that agent
(the Hand, an agent of a hamlet or a worker), shared by every chief and
every client, and kept, read as it was, after the agent leaves. The
server resolves typed addresses (`hand`, `lead@<hamlet>`, `agent#<id>`,
`worker#<id>`) in chief commands, and `<hamlet name>.<agent name>` for an
agent of a hamlet, as shown and whatever the case (`hamlet_protocol::address`
has `named`, `named_parts` and `same_name`; the nearest agents it names in a
refusal are found by `hamlet_protocol::fuzzy`, as the window's `@` finds
them); it refuses names that fit no agent or several, listing the agents
they might mean. Messages carry ids.
`Hamlet.channels` is the roads of the hamlet's agents with what each
carried (`messages`, `level`, `lastFrom`): a parent and a child and the Hand
and a lead (`tree`), two leads (`leads`), and every other pair of living
agents that sent each other messages (`messages`), which have no road to
walk, so the window walks the tree path between them.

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
| `hello` | Authenticate; no `id`; `welcome`, then full `state` |
| `prove` | The answer to a `challenge`; no `id`; `welcome`, then full `state` |
| `pair` | The first message in place of `hello` for a device not paired; no `id`; `paired`, `welcome`, then full `state` |
| `device` | Ask for an invitation (`invite`), revoke or rename a device; `full` level |
| `say` | A chief line or typed command; images and files sent before with `put-image` and `put-file` |
| `put-image`, `put-image-part` | Upload an image in chunks; `reply.upload`, then `reply.image` |
| `put-file`, `put-file-part` | Upload a file in chunks; `reply.upload`, then `reply.file` |
| `answer` | Answer a wait |
| `stop`, `resume` | Hold or release an agent's work, or all |
| `rewind` | Take back a chief input and what followed |
| `compact` | Compact an agent's conversation, at once, or once its running turn ends |
| `withdraw` | Take back a waiting line, queued or steering and not read yet: the chief's own, a compaction, or a message another agent sent |
| `import-project` | Bring in another program's project from uploaded `Imported` files |
| `retry` | Ask an agent to carry on |
| `edit` | Edit a chief-owned document or setting |
| `open` | Watch a conversation and fetch a page; `transcript` or `fault` |
| `close` | End a watch; no `id`; no answer |
| `login` | Start, answer or cancel a connection-owned sign-in, or remove a provider |
| `check` | Check a model, the connection or the providers' limits |
| `read` | Fetch one document or list; `read` or failure `reply` |
| `move-worktrees` | Copy worktrees to the workspace chosen in Settings |
| `terminal` | Open, type into, resize, watch, rename, close a terminal, or cancel a command in one |
| `mcp` | Add, change, remove or restart an MCP server, or find and import those other programs list |
| `web-ide` | The address of a web IDE on a hamlet's folders, those worked on before read-only, started if none runs or anew if they changed, drawn in the `theme` given (VS Code's colours), which one that runs takes at once; `reply` of kind `address`, or `error` |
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
`resize`, `watch`, `unwatch`, `close`, `cancel`); see `terminals`. `open` starts
the chief's own shell (their login shell; PowerShell on Windows), with
no sandbox. Columns and rows are 1 to 1000; `data` holds at most 65536
bytes. `input`, `resize` and `unwatch` carry no `id` and get no answer.
`cancel` carries the `terminal` of an agent's commands and a `call`, an
opaque name of at most 512 characters that the server issues in
`TerminalView.call`: the agent's newest shell call that still runs. The
server cancels only the run of that agent that the name matches, so a call of
another agent or conversation is never touched. The call fails for its agent
with a note that the chief cancelled it, without the output it had printed,
and the agent's turn goes on; its other running calls go on too, and the view
names the next newest once this one ends. After any remote worktree comes
home, the terminal prints `[stopped]`. `cancel` is answered with a notice, or
with an error when no such call runs.

### Questions and answers

A question wait's `detail` carries `questions`: one to ten questions
with at most six `options` each. Send `choice: "reply"` and `picks` in
question order, each `{kind: "offer", index}` (zero-based) or
`{kind: "words", text}`. Every question needs one valid answer; blank
words, unavailable options and words where `text_input` is false are
refused without closing the wait. Picks never accompany `text` or any
choice but `reply`. A plain `text` reply answers a single question that
accepts words. `dismiss` needs neither. A fault wait takes `dismiss`, or
`reply` with plain text: the words answer the fault and the agent goes on
from them (H34, H48). Known credentials are removed
before questions or answers are stored or sent.

### Edit, read and login forms

`edit` is discriminated by `doc` (`charter`, `character`, `memory`,
`limits`, `settings`, `catalogue`), `read` by `what` (`prompt`,
`models`, `image`, `papers`, `charter`, `history`, `diff`) and `login`
by its one field (`start`, `reply`, `cancel`, `forget`); their types are
in `documents`, `history`, `limits`, `settings` and `chat`. A rejected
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

## Server to client

All are members of `ServerMessage`.

| Type | Who receives it |
|---|---|
| `challenge` | A device that said hello with its `device`: what to sign |
| `welcome` | A client that said hello or paired: its device, name and level, before the state |
| `paired` | A client that paired: its device, name and level |
| `invitation` | The `full` device that asked: the code, its expiry, the server's addresses and key pin |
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
error response are not turns and go at once. Waiting inputs are the
transcript's last items, with `queued`, in run order. A compaction the
chief asked for during a turn waits among them, first, as a `notice`
item that reads "Compact" with `queued` and no `steering`; `withdraw`
takes it back, `steer-now` refuses it, and it runs once the turn ends.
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
`withdraw` takes back a queued line at once, a message another agent sent
(`notification`, `request` or `response`) as the chief's own. For a line the runtime
holds in its inbox, steering or queued behind the turn, the server
asks the runtime to take it out and answers the `withdraw` when the
runtime does: with no error, the line is gone from the queue; with an
error, the line was read first and stays in the transcript, or its
runtime stopped meanwhile and the line may be tried again. A line read
stops showing `steering` and `queued` in the same update that adds its
entry (`replaces` its queued item). A line the runtime still holds
queued when the turn ends in failure is no turn running: the agent is
not `busy`, the line stays `queued`, and the next line sent starts a
turn, which places it first.
`stop` holds the queue until the chief's next `say`, which runs first,
or `resume`; it also has the runtime take back the lines it still holds
queued. `status` carries `held` meanwhile. It also carries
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
   for both directions. Each is a `#[wire]` type, whose names' case,
   refusal of unknown fields and `Option` fields left out when `None`
   come from `hamlet_protocol_macros`. A rule a type can hold goes in the type, as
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
