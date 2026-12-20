---
status: accepted
---

# Claude subscriptions run in Anthropic's own program, under pi

A chief may run agents on their own Claude subscription. Anthropic allows
that only through its own program: an app may run the unmodified Claude
Code that the Agent SDK starts, and the chief signs in inside it. An app
may not offer its own Claude sign-in, nor hold, store or pass on the
chief's Claude credentials. pi's Claude Pro/Max sign-in does both, which is
why ADR 0006 keeps it off.

So pi has a provider `claude`, in `vendor/agent_runtime/pi/src/claude.ts`: each model
call of a `claude::` model is answered by Claude Code, run by
`@anthropic-ai/claude-agent-sdk` pinned to an exact release, unmodified,
with none of its sign-in methods removed. Its models are pi-ai's Anthropic
models. Every agent stays on pi, so pi keeps the transcript, compaction,
recovery and every tool call (ADR 0002, ADR 0003). User-facing text says
the agent runs Claude, never that a feature of Hamlet is Claude Code.

**Calls.** Claude Code's own tools are off (`tools: []`), no Claude Code
settings, MCP servers or slash commands load (`settingSources: []`,
`strictMcpConfig`, `verbatimPrompts`), and it compacts nothing
(`DISABLE_AUTO_COMPACT`). The conversation's tools reach Claude through an
in-process MCP server. When Claude calls them, the call ends as pi's answer
with those tool calls, and Claude Code's query waits in the MCP server. pi
runs the tools as with any provider; its next call brings their results,
which the waiting query takes. Claude Code makes its next request only once
it has those results, so each of its requests is one call of pi, which the
server allows first. After a finished answer the query waits the same way
for the conversation's next input, so a chat's next turn skips starting
the program; it stops after two minutes without one, as a tool wait stops
after five. Any other call starts a new query.

**Sessions.** At a completed answer or a tool wait, the harness keeps a
checkpoint linking pi's conversation to the Claude Code transcript. The
checkpoint survives a runtime restart. It records the model and digests
of pi's history, instructions and tools. Message digests compare JSON
objects independently of key order so the server's scrubbing round trip
preserves reuse. The harness consumes the checkpoint before continuing
the transcript. When a parked process has exited, the harness appends
pi's tool results if the Claude transcript still ends at the matching
tool calls, then resumes it. If validation fails, the harness writes a
replacement from pi's history and removes the superseded transcript.
The runtime logs the resume or rebuild decision with the call's cache
counts.

**Sign-in.** The provider runs `claude auth login` with `BROWSER` set to a
one-line script that writes the sign-in link to a file, and sends only that
link to the window as a sign-in step. The chief signs in on Anthropic's
pages, and the browser returns to the Claude program's own listener on the
server's machine. The code and the token stay in the Claude program. The
server keeps only a credential that marks that the sign-in was made: random
words, no token. The login is Hamlet's own, never the chief's `~/.claude`:
the Claude program runs with `CLAUDE_CONFIG_DIR` in the runtime's folder,
and without the chief's `ANTHROPIC_*` and `CLAUDE_*` variables, so each
realm has one Claude login.

**Billing.** A call Claude Code reports as billed beyond the plan, to extra
usage, fails, and the waiting query is not resumed. The server prices
Claude's models at list prices, as it does ChatGPT's, so budgets count what
the agents do though the plan bills no tokens.

## Considered options

- pi's own Claude Pro/Max sign-in. Rejected: it takes the chief's Claude
  token into Hamlet and imitates Claude Code, which Anthropic's terms
  forbid.
- An API key from the chief's Console organisation. Kept: it works today
  and bills the key; this provider is for the subscription.
- A second harness running Claude Code's whole agent loop. Rejected: the
  server could not allow each model call first, a turn could run past a
  spent budget, and Hamlet's compaction and recovery would not apply.
- A loopback relay on `ANTHROPIC_BASE_URL`, holding Claude Code to one
  request per call. Rejected: the relay would see and rewrite the
  authenticated requests.
- A session written from pi's history for every input. Rejected: each input
  would resend the whole conversation uncached and drop Claude's earlier
  thinking.
- Keeping a session past history pi rewrote. Not taken: Hamlet rewrites
  history only by compaction, after which little would be kept.

## Consequences

- An input after a compaction or a change to the model, instructions or
  tools may rebuild the conversation's cache. Agents look up the current
  realm and city with `read_realm` (C11).
- The sign-in completes only in a browser on the server's machine, since
  the Claude program listens there for Anthropic's answer.
- Signing out in Hamlet forgets the marker, not the Claude program's login.
- The Claude program is not in Hamlet's release archives: its packages are
  optional. Where they are not installed, pi downloads them from npm into
  the realm when Claude is first signed in to or called, so each chief gets
  Anthropic's program from Anthropic's package.
- A hosted Hamlet needs Anthropic's agreement first, as ADR 0006 says of
  ChatGPT's sign-in.
