---
status: accepted
---

# A watch is a row the server keeps and wakes once

An agent that waits for a time, a build or a review used to hold its turn
open or poll in a loop. A watch lets it register a condition and end its
turn (H49).

The watch is a row of `watch` in the realm's database, not a task in the
harness: the server already owns timers, the gate and the realm's
restarts, and pi owns only the conversation. Its wake is one input of a new
kind, `watch`, with its own task origin, kept in the agent's current
conversation under the request `watch:<id>`. Ending the watch and keeping
that input are one change, and the input's key is unique per conversation,
so a watch wakes at most once across a crash and a restart.

A new kind rather than a `notification` from the agent to itself: a
notification counts against the 20-message cap and the repeated-words rule
between agents, and its sender is an agent, which a clock is not. The new
kind is written to `input.kind` and `task.origin`, so removing it later
means rewriting those rows.

Adapters are an enum in the row's `spec` (`timer`, `command`), so a new
adapter is a new arm and no new table. A command is the agent's own shell
command, ruled on by the gate when registered and checked again at each
poll, never a way around its permissions.
