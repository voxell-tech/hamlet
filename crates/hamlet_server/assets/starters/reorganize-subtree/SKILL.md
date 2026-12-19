---
name: reorganize-subtree
description: Tidy a tree of agents (a hamlet or the agents under one agent), above all conversations brought in from Claude Code, Codex, pi or T3 Code: find raw names, first-prompt purposes, duplicates and one-offs, then rename, set purposes, merge, reparent, end and erase.
usage: python3 -I skills/reorganize-subtree/scripts/survey.py scratch/agents.json --root agent#70
---

# Reorganize a subtree of agents

A conversation brought in becomes an agent named after its first prompt
cut at 40 characters, with the purpose "Carry on the conversation brought
in from <tool>: <first prompt>". After a few imports a hamlet fills with
agents named `hi` or `[File Screen Recording ...`, duplicates of one
thread, and one-off questions. This skill finds them and fixes the tree.

## 1. Survey

1. Call `read_agents`: scope `subtree` (a lead's own tree), `hamlet`, or
   `all` (the Hand).
2. `write` its JSON as it came to a file in your worktree, such as
   `scratch/agents.json`.
3. Run it from your worktree. The `Run:` line beside this skill in your
   prompt gives the script's full path in the library; below it is short:

```sh
python3 -I skills/reorganize-subtree/scripts/survey.py scratch/agents.json --root agent#70
python3 -I skills/reorganize-subtree/scripts/survey.py scratch/agents.json --hamlet FSL
```

`--root` keeps one agent and everything under it, `--hamlet` one hamlet,
neither the whole file. `--similar 0.4` finds looser pairs (default 0.5).
It prints the tree with each agent's topic and its flags, the pairs that
look alike, and a count. It exits 1 with `error:` when the file or root
is wrong.

| Flag | Means | Usual fix |
|---|---|---|
| `imported:<tool>` | brought in from that tool | read it, then decide below |
| `purpose=first-prompt` | purpose is the first prompt | `set_purpose` to a standing role |
| `purpose=a-message` / `no-purpose` | purpose is a message sent to it, or empty | `set_purpose` |
| `name=from-prompt` / `name=raw` | name is the prompt, a file tag, `hi`... | `rename_agent` |
| `name>24` | longer than `rename_agent` takes | shorter name |
| `name=duplicate` | same name twice in the hamlet | rename or merge |
| `SAME THREAD` pair | two imports of one T3/Codex thread | merge |
| likeness pair | topics look alike | read both; merge if one job |

## 2. Learn each flagged agent without waking it

Use `read_papers` (its memory and what it learned), `read_record` of the
hamlet (who added, merged or told it what) and `read_prompt` (its latest
instructions). Do not `notify` or `request` an idle agent to ask what it
does: that starts a turn and spends money. Ask it only if a chief agrees.

## 3. Decide, one line per agent

- **Keep**: `rename_agent` (at most 24 letters, names the work: "Point
  Cloud Timezones", not "Developer") and `set_purpose` (the standing role
  in a line or two, never the first prompt).
- **Merge** (`merge_agents absorbed into`): two agents doing one job, or
  two imports of one thread. Keep the one with more memory or the longer
  conversation; the kept agent takes the other's learning and its agents.
  `restore_agent` splits it out again.
- **Reparent** (`reparent_agent`): put an agent under the one that owns
  its area. Same hamlet only. Give an area a head once it has 3 or more
  agents; keep the tree 3 levels deep at most.
- **End** (`end_agent`): a one-off that is done (a `hi`, an answered
  question, a finished task). It dreams first, so its learning reaches its
  profile; `dream: false` only when it learned nothing. `restore_agent`
  brings it back.
- **Erase** (`erase_agent`): ended or merged agents only, for good, and
  waits for a chief. Only when a chief asks.
- **Make a profile** (`make_profile`): an agent that grew a role worth
  hiring again.

Imported patterns:
- `Context handoff (full_thread_summary) ... Thread: <id>`: a T3 Code
  provider handoff. Same thread id as another agent = merge into the one
  with the most context.
- `[T3 Code: the agent in T3 thread "<id>" sent this message ...]`: a
  sub-agent of that thread. Reparent it under the agent holding the
  thread, or merge it in when its task is done.
- A purpose that reads like an order ("Please audit...", "Chief says:
  continue...") came from a message; give it a real purpose.

## 4. Show the plan, then act

Write the plan as a table (agent, now, action, new name or target, why)
and show it to the chief before changing anything. Mark agents that are
working now: never merge or end one mid-turn.

Act in this order, each call with a `reason`:
1. end the one-offs,
2. merge,
3. reparent,
4. rename and set purposes on what is left.

## 5. Check

Call `read_agents` again, save it, rerun the survey. Only flags you chose
to keep should remain. Report the moves done and anything left for a chief.

## Limits

- A lead changes only its own subtree; the Hand reaches every hamlet.
  `merge_agents` and `end_agent` take agents under you; `reparent_agent`
  stays inside one hamlet.
- Erasing, and a model a chief chose, are a chief's.
- Renamed agents need no message: they see their name and purpose in
  their prompt.
