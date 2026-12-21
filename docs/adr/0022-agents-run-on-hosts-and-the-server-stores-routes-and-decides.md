---
status: proposed, supersedes [0001](0001-agents-run-on-a-rust-server-and-harnesses-run-their-conversations.md) and [0003](0003-agents-and-their-tools-run-apart.md)
---

# Agents run on hosts, and the server stores, routes and decides

Hamlet has three roles. A chief's machines and rented machines can each be
any of them, and one machine can be several.

- The **server** stores the realm and its conversations, routes clients to
  hosts, checks every device's level, revokes tokens, keeps the record of
  decisions and of every tool call, and proxies model calls (below). It
  runs on a chief's machine, an always-on box or the cloud. It runs no
  agent and no command.
- A **host** runs agents: their conversations in a harness (ADR 0002), the
  loop, and their commands in the sandbox (ADR 0020), next to the files
  they touch. A host dials out to the server; it listens to no one. Each
  agent lives on exactly one host, and a host that is offline pauses only
  its own agents.
- A **client** (the window, a phone, a laptop) is paired with the server
  at the level `view`, `chat` or `full`, which the server enforces and a
  client's word about its level is never taken (ADR 0004).

The server decides what is allowed, and the host enforces it. The server
gives a host the policy of each of its agents: its permissions (the level of
ADR 0018 and C21), the folders it reaches, the tools it may use and what it
may spend, as a grant that runs to an expiry. The host keeps the policy and
rules on every tool call and every change to the record by it, on its own,
so the server being down does not pause a call. It reports each call, with
its policy and result, to the server's record, and keeps the reports it
cannot send until it can. A host holds no provider API keys; a chief-owned
host may hold its chief's subscription login. It holds no other device's
token, and its token opens only the agents on it.

A call that a policy holds for a chief waits for the chief's answer, which
needs the server and a client; it waits while either is away.

## Model calls

A model call that uses an API key may go through the server's proxy: the
host sends the call, the server adds the key, counts the spend against the
budget, and streams the answer back. A key never leaves the server (S7).

A subscription login stays on a host the chief owns and has signed in on,
and the call goes direct from there to the provider, unless that provider
explicitly supports Hamlet as a server-side OAuth client. This is caution
about providers' policies and terms, not a claim that holding OAuth
credentials on a server is illegal. Anthropic allows a Claude subscription
through its own program (ADR 0014), and ChatGPT's sign-in token is the
chief's own on the machine that signed in (ADR 0019), so Hamlet does not
move either login to its server. The server still allows, prices and counts
the call from the host's report. A rented host has no subscription login:
it gets only API-key models whose calls are proxied through the server.

## Considered options

- Every model call direct from the host. Rejected: every host would hold
  every key, and a rented machine would hold the chief's keys.
- Every model call through the proxy. Rejected for providers that do not
  explicitly support Hamlet as a server-side OAuth client: Hamlet does not
  move a chief's subscription login from the chief-owned machine where the
  provider's program signed in (ADRs 0006, 0014, 0019).
- The agent loop stays on the server (ADRs 0001 and 0003), with hosts
  running only tools. Rejected: every step of a tool run crosses the network
  twice, a server is a single place whose outage pauses every agent, and
  one host's loss cannot be told from the server's. ADR 0001 put the loop
  there so agents keep working while the chief's machine is off; a rented
  host does that, for the agents on it.
- The server allows each tool call. Rejected: an outage of the server pauses
  every agent's every call.
- Agents free to move between hosts at any moment. Rejected for now: an
  agent's conversation is in its host's store, so a move is a decision of
  its own (open decision 3).

## Consequences

- ADR 0001 and ADR 0003 are superseded. What stays of them: the server and
  a harness meet through a private, versioned interface, the server never
  takes a harness's hooks as the last word, a tool call and a change to the
  record are each safe to ask twice, a conversation stays with the harness
  and version it began in, and a harness holds no host tools of its own. It
  runs in the host's sandbox, and the reach rules of `docs/sandbox.md` are
  now enforced by the host and chosen by the server.
- The host is the truth of a conversation. pi-durable's store, on the host,
  holds it (ADR 0002 stands: pi owns the conversation), and the loop
  recovers from it. The server keeps a copy that clients read, in order and
  once, and that a client sees while the host is offline. The copy is
  rebuilt from the host and never edited: a rewind is asked of the host, and
  a copy lost with the server is made again when the host reconnects. ADR
  0005 changes in this one part: the server's store keeps Hamlet's records,
  and for a conversation only a copy.
- The host enforces a policy it holds, so an agent on an online host keeps
  working when the server is away. Two things follow. A change of policy by
  a chief (a lower level, a tool turned off, a spent budget) reaches a host
  only when it is connected, so a grant is short and a host that cannot
  renew one stops its agents at its expiry, and a cost the host cannot yet
  report is held to the grant's allowance. A model call through the proxy
  still needs the server (open decision 1).
- A client's request for an agent whose host is offline is kept and tells
  the chief that the host is offline; a paused agent's budget and timeouts
  do not run (open decision 2).
- Every tool call is logged by the server per host, from the host's reports.
  A host's token is minted when a chief grants the role, shown once, kept
  on the host and stored as a hash, and revoked in one act.
- The server and a host are separate programs. A server on a chief's own
  machine is the first build (ADR 0001's last consequence still holds) and a
  host runs on the same machine, reached by a local socket; moving the
  server to a cloud service changes its address and not its protocol.
- Client, host and server speak protocols that are versioned (ADR 0013); the
  client protocol, the host protocol and the model proxy are three, and a
  server of any kind must pass the same acceptance tests.

## Open decisions

1. What a host does when it reconnects mid-command, and what a paused
   agent's budget and timeouts do.
2. Moving an agent between hosts, and how its conversation and its worktree
   go with it.
3. Rotating the server's key.
4. Backing up the server's database.
5. How long a grant lasts, and what a host does at its expiry while the
   server is away.
6. Whether the server on the cloud is a new program, a Rust one compiled for
   it, or today's server in a container.

## To check before this is accepted

The plan this comes from (`hamlet_spec/devices-hosts-cloudflare-plan.md`,
21 December 2026) gives its Cloudflare figures from memory. Each is to be
read in Cloudflare's own documentation on the day it is relied on:

- the size of a Durable Object's SQLite database, its request rate, and the
  largest row or value (the plan says 8 MB; the SQLite row limit may be 2 MB,
  which an attachment or a long tool result would meet);
- the largest WebSocket message and how long a hibernating socket's state
  lives, since a pairing code and a connection's state are in memory today;
- whether a Worker may stream a long model call through, and its limits on
  time and on subrequests;
- the price of Workers Paid, the Durable Object, R2 and the products the
  plan says are worth testing (AI Gateway, Tunnel, Realtime TURN,
  Containers), and which are still in beta;
- that TLS ends at Cloudflare, so a server there has a certificate Hamlet
  does not hold and cannot pin, and that
  Cloudflare can read what passes through and is stored there (S36 to S38
  say a server is reached in TLS under a key it made and a device pins).
