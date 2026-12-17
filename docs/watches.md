# Watches

An agent that waits for something outside its conversation registers a
watch and ends its turn. The server keeps the watch, checks it, and
wakes the agent's conversation once when it ends (H49). Code:
`hamlet_server/src/society/watches.rs` (rows and states),
`watches.rs` (timer and polls), `calls/society/watches.rs` (tools).

## Tools

| Tool | |
|---|---|
| `watch` | Registers one. `kind` is `timer` (`after_s`) or `command` (`command`, `interval_s`, `until`, `pattern`, `timeout_s`, `network`); `note` and `key` are common. |
| `read_watches` | Its active watches and the last five that ended. |
| `cancel_watch` | Cancels an active one; nobody is woken. |

## States

```text
active -> fired      the timer came, or the command's condition held
       -> failed     the command could not run three polls in a row, or
                     the agent's permissions no longer let it run
       -> timed-out  the deadline passed first
       -> cancelled  cancel_watch, or the agent left
```

The end and the wake are one transaction. The wake is the input
`watch:<id>` of the agent's current conversation (kind `watch`, task
origin `watch`), kept once, whatever the restart. It reads as
`[A watch of yours ended: watch#7]`; the transcript shows it as a
notification from `watch#7`.

## Polls

The runner sleeps until the soonest `next_due` or `timeout_at` of an
active watch (`app/timers.rs`). A due command watch is polled on a task
(`app/tasks.rs`): the agent's shell, in its workplace and sandbox, for
at most 60 seconds, with the network only if the watch asked and the
agent may. One poll runs at a time per watch, and its result comes back
as an input. A poll that was running at a crash runs again. Polls are
checks: they do not pull changes of a remote worktree home.

## Permissions

A command watch is classified as a shell call at registration
(`gate::call_of`), so a chief approves it exactly as the command alone.
Each poll checks again (`Core::poll_watch`): a watch registered while
the agent's commands needed no approval fails if they need one now.
