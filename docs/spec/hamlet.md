# The hamlet: the society of agents

Chiefs, the Hand, the Hall of profiles, hamlets with their agents, the
messages between them, the tasks and budgets that bound their
work, the library, dreams, and what waits for a chief. One agent on its own
is in [`core.md`](core.md).

## Chiefs

**H23. Rule one.** A chief can overrule anything in its hamlets: stop any
or all of their agents, end and restore their agents or the hamlets
themselves, take back any permission, and bring back the agent ended last.
A chief overrules the Hand, parents and leads alike.

**H22.** A chief's limits bound a hamlet, and only a human changes them;
every check reads them as they are now. They can reserve to a chief what a
parent may otherwise do alone: adding agents, ending agents and merging
them. A reserved act waits for a chief (H11). The realm has a limit of its
own: the budget of the Hand and of the workers started outside a hamlet
(H8).

**H24.** Only a line a human types can be a command. A message between
agents is words, whatever it begins with.

**H26.** A chief has these commands. A command that names an agent takes
its address (H14); one that names no hamlet means the hamlet of the agent
the chief is talking to.

| Command | Does |
|---|---|
| `/hand`, `/hamlet <hamlet>`, `/agent <address>` | Talk to the Hand, to a hamlet's lead, or to an agent |
| `/to <address> <instruction>` | Instruct an agent directly |
| `/compact` | Summarize the earlier part of the agent's conversation, once its current work is done (C23, C24, C28) |
| `/retry`, `/reflect` | Carry on a failed or stopped turn as a visible new input, reflect now (C26, C5) |
| `/stop [address\|all]` | Stop an agent's work and hold what waits for it, or all agents' (H23, C25) |
| `/resume [address\|all]` | Let a stopped agent, or every one, take what waits again (C25) |
| `/queue`, `/allow`, `/always`, `/deny`, `/go`, `/withdraw`, `/reply`, `/dismiss` | Answer what waits (H11, H10) |
| `/grants`, `/revoke <address> <network\|unconfined>` | The lasting permissions, and taking one back |
| `/hamlets`, `/create-hamlet [profile#id\|blank] <name>[: purpose]` | List hamlets with their ids, or create one named `<name>` with a profile as its lead, a blank agent named Lead by default (H6, H36) |
| `/name-hamlet <hamlet> <name>`, `/move-hamlet <hamlet> <x> <z>` | Give a hamlet another name to be shown by, or set it down elsewhere on the island (H32) |
| `/remove-hamlet <hamlet> [reason]`, `/restore-hamlet <hamlet> [reason]`, `/erase-hamlet <hamlet>` | Remove, restore or permanently erase a hamlet (H19, H20) |
| `/tier <50\|100\|200\|500>` | Set how many agents the hamlet holds (H40) |
| `/lead <address> [reason]` | Give the hamlet's office to another agent (H18) |
| `/reparent <address> <new parent> [reason]` | Move an agent, and those under it, under another agent of its hamlet (H41) |
| `/add-agent <profile#id>[@<version>]\|blank [in <hamlet>] [under <address>] [purpose]` | Add an agent of a profile to the hamlet, or a blank agent (H40) |
| `/end <address> [dream] [reason]`, `/merge <address> into <address> [reason]` | End an agent, with `dream` dreaming once more first (H40, H43), or make one of two (H5) |
| `/restore <address> [reason]`, `/erase <address>` | Bring an ended agent back, or split a merged one out again, or erase it for good (H20) |
| `/model <address> <model\|none> [reason]`, `/tools <address> -<tool> +<tool>`, `/allowance <address> <dollars\|none>` | An agent's model, tools and allowance (H29, H41, H44) |
| `/effort <address> <off\|minimal\|low\|medium\|high\|xhigh\|max\|none>`, `/fast <address> <on\|off>` | How hard an agent's model thinks, and whether it asks for the provider's fast tier (H29a) |
| `/name-agent <address> [name]` | What an agent or a worker is called in the world, or none to go by its own again (H46) |
| `/purpose <address> <purpose>` | What an agent is for (H40) |
| `/worker <task>` | Start a worker on a task in the hamlet (H42) |
| `/folder <add <folder>\|drop <folder>\|none>` | The folders the hamlet works on (C20) |
| `/permissions <address> <supervised\|accept-edits\|auto\|full>` | How far an agent, or the Hand, goes without asking (C21, S39, ADR 0018) |
| `/budget`, `/reset-budget` | The hamlet's spend, and starting its period again (H8) |
| `/history` | The record: who was added, ended, merged and restored, and the other decisions (H17) |
| `/profiles`, `/profile new <name>[: <character>]`, `/name-profile <profile#id> <name>` | List the Hall's profiles, make one, or give one a new name (H38) |
| `/make-profile <address> [name]` | Make a profile of the Hall of what an agent learned (H38) |
| `/adopt <address> <profile#id> [reason]` | Make an agent an agent of another profile, keeping only what it learned (H47) |
| `/welcome <profile#id> [reason]`, `/turn-away <profile#id> [reason]` | Let a profile at the harbor into the Hall, or send one back there (H45) |
| `/remove-profile <profile#id> <reason>`, `/restore-profile <profile#id> [reason]`, `/erase-profile <profile#id>` | Archive a profile and end its agents, bring it back, or erase it for good (H38) |
| `/tag`, `/versions`, `/pin`, `/revert`, `/fork`, `/purge` | A profile's versions and history (H39) |
| `/dream <profile#id\|address>` | Have an agent bring its learning home, or a profile's agents and then the profile, now or in its turn (H43) |
| `/unshelve <skill> [reason]` | Take a skill out of the library (H33) |

The server advertises its supported command names, and the window offers
only the actions it advertises.

## The Hand

**H37.** A realm is made with the Hand, the chiefs' own agent, and the Hand
is always there: it cannot be ended or removed. A new realm has the Hand, an
empty Hall and no hamlet.

- The Hand has a profile of its own, never added to a hamlet or listed in
  the Hall, whose character starts from the app's default for it, and a
  worktree. A chief edits its character as any profile's.
- Every chief talks to the Hand first. It stands over each lead (H3), and
  can send to any agent (H30).
- It can do in any hamlet what a parent can (H41), and what a chief can in
  the realm: found hamlets (H6), give a hamlet's office to another agent
  (H18), name, move, remove, restore and erase a hamlet (H19), set its tier,
  folders, limits and budget, read a hamlet's record, read and change
  profiles and let newcomers into the Hall (H38, H39, H45), restore and
  erase agents, pin, dream, reflect and stop, read an agent's prompt and
  papers, and change the realm's settings and charter (H35).
- It never signs in or sets a credential, an endpoint or the network, never
  answers what waits for a chief or takes back a grant, and never chooses
  its own model, effort or fast tier.
- Its changes to a profile's `main`, a purge, removing or erasing anything,
  a hamlet's tier, folders, limits and budget, and the realm's
  settings and charter are reserved: they wait for a chief (H11). It asks
  for a chief's word before it touches what a chief owns.
- Its spend and that of the workers it starts are charged to the realm's
  budget, not a hamlet's (H8).

## The Hall

**H38.** The Hall holds the realm's profiles. A profile is a git repository
that the server alone writes, holding what the profile knows with its whole
history:

```text
CHARACTER.md              the character, at most 4000 characters
memory/                   files at the root are in every prompt
memory/<topic>/MEMORY.md  a folder's index; its files are read when needed
skills/<name>/SKILL.md    one folder per skill, with its files
```

- Every memory file and `MEMORY.md` opens with a front matter
  `description:` line, which the prompt shows for folders.
- `main` is what the profile knows. An agent's branch is
  `agents/<agent id>`. A version is a tag. A commit names who made it: a
  chief, an agent, the Hand, a dream or the realm.
- A profile belongs to the chief who made it. One an agent or the Hand
  makes belongs to the chief whose task the turn works on, else the chief
  who founded that hamlet, else the realm's first chief. Only its chief
  edits it, tags, reverts, forks, purges, archives, restores, erases or
  adds agents of it.
- A chief makes one (`/profile new <name>[: <character>]`), or the Hand or
  a parent does (`create_profile`). It starts with one commit holding its
  character and an empty `memory/`. One a chief or the Hand makes has a
  place in the Hall at once; one a parent makes may wait at the harbor
  (H45).
- A chief, the Hand or a parent over an agent, living or ended, can make a
  profile of the Hall of what it has become (`/make-profile`,
  `make_profile`). A blank agent's own profile joins the Hall with the
  agent's branch merged into its `main`. An agent of a Hall profile starts a
  new profile from its branch's tip instead, and stays its old profile's.
  Either arrives as a profile newly made by its maker does.
- A blank agent is an agent of a hamlet that is not of a profile of the
  Hall: `/add-agent blank`, `add_agent` with no profile, or a hamlet
  founded with no profile named. It is a profile of its own all the same,
  made for that agent alone, from the realm's default character for one an
  agent makes, and named Lead, or Agent and its number, unless a name is
  given. Until a profile of the Hall is made of its agent, it never waits
  at the harbor, is not listed with the Hall's profiles and no other agent
  is added of it.
- `main` changes by a chief's edit of the character or a memory file, a
  dream (H43), or a revert (H39), never by an agent's tool.
- Archiving a profile ends its living agents first, each with a final
  commit of its worktree; it is refused while one of its agents holds a
  hamlet's office. Restoring brings back the agents its archiving ended in
  hamlets that still live. Erasing deletes its repository, its archived
  agents and their worktrees, and cannot be undone.

**H45.** A profile a parent makes is a newcomer, which the realm's
`newcomers` setting lets into the Hall:

- `open`: it moves in at once.
- `chief` [the default]: it waits at the harbor, and a wait asks a
  chief to welcome it, or to leave it there for later.
- `hand`: the Hand judges it in one call with no tools, given the Hall's
  profiles and the newcomer's character, and lets it in or turns it away
  with a reason the record keeps.

A newcomer's agents work in their hamlet all the same. A chief can let any
profile at the harbor in (`/welcome`), and send one back to it
(`/turn-away`), which undoes either verdict of the Hand.

**H47.** A chief, or an agent, can make a living agent of a hamlet an
agent of another profile of the Hall, as if it had been added of it: a
chief with `/adopt <address> <profile#id> [reason]`, into a profile of its
own, and an agent of a hamlet, the Hand included, with the `adopt` tool,
into a profile the agent's hamlet could add an agent of (H38). An agent
adopts itself; a parent over an agent of its subtree, and the Hand over
any, adopts it with `agent`.

- **What it keeps.** Only what the agent learned: what its branch changed
  since the last `main` of its old profile it took in, or all its branch
  holds for a blank agent, whose dreams took it into its own profile's
  `main`. Its old profile's own memory and skills stay there.
- **Its branch** starts again in the new profile's repository on its
  `main`, with what it learned on top. Where both changed a file, the
  agent's side wins, and the commit names the path. Its worktree then holds
  the new profile's `main` with what it learned, and its pin is gone.
- **Its character** is the new profile's from its next turn, and what it
  learned joins that profile at its next dream, as for any of its agents.
- **Its old profile.** A blank agent's own profile is archived, keeping its
  branch. A profile of the Hall keeps its `main` and its history, and loses
  the agent's branch.
- **Refused** for another chief's profile, one archived, at the harbor or a
  blank agent's own, the Hand's, the profile the agent is of already, and
  an agent ended, with a turn kept or running, or dreaming. An agent
  adopting itself is in its own turn, which goes on in its worktree as
  the new profile's, and its call is no block for itself.
- Its house, robot and name stay as they were. The record keeps the
  decision with its reason and who made it.

**H39.** A chief can name, hold to, undo, copy and cut out parts of a
profile's history:

- **Tag.** `/tag <profile#id>[@<commit>] <version> [note]` names `main`, or
  a commit, as a version.
- **Pin.** Adding an agent of `profile#id@version` starts the agent's
  branch at that version and records the pin; a pinned agent takes in no
  later learning. `/pin <address> <version|main>` changes the pin, merging
  the new target into the agent's branch and keeping the agent's side where
  both changed.
- **Revert.** `/revert <profile#id> <commit|version>` makes a commit on
  `main` that undoes that one. A path changed again since keeps its newer
  lines and is named as a clash.
- **History.** A chief can read a profile's commits and the diff between
  any two.
- **Fork.** `/fork <profile#id>[@<version>] <new name>` makes a new profile
  whose first commit is that version's files.
- **Purge.** `/purge <profile#id> <path>` rewrites every commit of every
  branch without that path and replaces the repository, so nothing of the
  path remains.

## Hamlets and their agents

**H6.** A chief, or the Hand, can found a hamlet. A hamlet has a lead, an
agent made when it is founded, who answers to the Hand: the chief names an
existing profile of its own, one at a version, or none for a blank agent
(H38). A hamlet answers to the chief who founded it, or, when the Hand
founds it, to the chief whose task the Hand works on (C7). A hamlet has a
tier, its most agents: 50, 100, 200 or 500, which a chief raises (H40).

**H36.** A hamlet's ID is a UUID made when it is founded, never reused,
even after the hamlet is erased; commands and tools name a hamlet by it. A
hamlet also has a name, given when it is founded: a label that may repeat,
never finds the hamlet, and is the only thing the window shows it by. Its
spend and records belong only to it.

**H27.** The lead is the agent at the root of a hamlet's tree, and the
address `lead` reaches whoever holds the office. The lead is the parent of
the whole hamlet (H41). It cannot be ended, merged away or archived with its
profile until the office is given to another agent.

**H18.** A chief, or the Hand, can give the lead's office to another agent
of the hamlet. The new lead takes the root; the old lead, and the agents
under the old lead, go under it.

**H40.** An agent of a hamlet is a profile working in it, for a purpose,
with a branch of its profile's repository and a worktree of its own (C8).

- **Adding.** A chief adds an agent of its own profile to a hamlet it is
  chief of. The Hand adds one of any chief's profile, and a parent of any
  profile of its hamlet's chiefs. A parent says what the agent is for; a
  chief may leave the purpose out, and the agent takes the first line of the
  first message it is given as its purpose. A chief, the Hand or a parent
  above an agent can change its purpose later, with a reason kept in the
  record. A hamlet holds at most its tier
  of living agents, the whole tree counted, workers not.
- **Its branch** `agents/<agent id>` starts at `main`, or at its pin.
- **Its worktree** is a checkout of its branch, without `CHARACTER.md`, plus
  an `inbox/` that is never committed. Its tools write there. It is a
  folder of the realm, not the workspace the tools run on.
- **After each turn** that changed the worktree, the server commits it to
  the branch. What the agent learned is the difference between its branch
  and `main`; a chief can read it.
- **Taking in `main`.** When an unpinned agent is idle and `main` has moved
  since its branch last took it in, the server merges `main` into the
  branch, keeping the agent's side where both changed, and writes the merged
  files into the worktree. A turn never sees `main` change under it.
- **Ending** an agent stops its turns, lets its waits lapse, takes back its
  grants (H28), makes a final commit of its worktree and archives it. Its
  worktree and branch stay until erased, with what it learned. The agents
  under it go to its parent. Ended with a dream, it reflects (C5) and then
  dreams once more (H43); otherwise its profile's `main` gets nothing from
  it.
- **Restoring** it brings it back under the same id and number, when its
  profile lives, its hamlet lives and holds fewer than its tier. Its parent
  is its old parent when that lives, else the lead.
- **Erasing** an ended agent deletes its worktree and branch; the record
  keeps its number.

**H41.** The agents of a hamlet form a tree under its lead, as deep as its
parents make it. An agent with agents under it is a parent.

- A parent has the lead's powers over the agents under it, and only those:
  to add agents under itself or under an agent of its tree, make profiles of
  the agents under it too (H38), end agents, merge them, choose their
  models, turn their tools off and give them allowances. Every agent of a
  hamlet has these tools (H35), so any of them can become a parent.
- A parent sends work to the agent under it that owns the area, even small
  work, and does work itself, or with a worker, only when no agent under it
  owns the area. A task is split only into pieces that do not depend on each
  other, and two agents never change the same files at once.
- The Hand is above every lead, and a chief overrules anything (H23).
- A chief, the Hand, or an agent above both can move an agent, and all
  under it, under another living agent of its hamlet (`reparent_agent`,
  `/reparent`), so a parent reshuffles only inside its own subtree. It is
  refused for the lead (the office moves by H18), for a new parent that is
  the agent itself or anywhere under it, one of another hamlet, one that has
  left, or one it is already under. The agent's own allowance and all spend
  stay as they were; the allowances that bound it
  (H44) are now its new parents'. An agent on a chief's task may be moved.
  The move is kept in the record (H17).
- An agent stands next to its parent and to each agent under it while they
  live (H3).
- A chief's instruction to an agent is reviewed by its parent (H10).

**H42.** A worker is an agent started for one task, a child of whoever
started it, which ends when the task is answered.

- Any agent but a worker starts one (`start_worker`), or a chief does
  (`/worker`). The starter says what it is to do and which of its own
  built-in tools it may use, and may give it another model or effort; it
  runs the realm's worker model otherwise, else the starter's (H29).
- It has one conversation, with the task as its first input. Its last
  answer goes back to its starter: as the tool's answer when the starter
  waits, else as a response. A chief's worker answers in its own
  conversation, which the chief watches.
- It has the built-in tools its starter gave it and no society tools, so it
  starts no workers and sends no messages.
- It works in the hamlet's folder as its starter does, reads its starter's
  worktree and the library, and writes a scratch folder that is removed when
  it ends.
- Its spend is charged to its starter's task, hamlet and allowance.
- It is not counted among a hamlet's agents, and has no branch, worktree,
  memory.

**H17.** Every decision of a chief, the Hand or a parent is kept in the
hamlet's record with its reason, when one was given, and a chief can read
the record in words. Each agent is told the decisions of the last [7] days
that touched its hamlet, at most twelve, and a parent is told a chief's
recent instructions to the agents under it.

**H5.** A parent, or a chief, can end an agent or merge one into another of
the same hamlet at once, subject to the chief's limits (H22) and tasks
(H7). A reason may be given, and the record keeps it; none is needed, here
or for any other decision.

In a merge the kept agent takes the absorbed agent's agents and its inbox, and takes in what the absorbed agent learned: when
both are of one profile, the absorbed branch is merged into the kept one,
keeping the kept side where both changed; when they are of different
profiles, what the absorbed agent learned since its branch took in `main` is
committed to the kept branch, a clashing file kept aside as
`<name>.from-<absorbed>` and a clashing skill as `<skill>-from-<absorbed>`.
The absorbed agent is archived as merged. No model rewrites memory at a
merge; a dream tidies it later (H43).

The kept agent's conversation is given the absorbed agent's without a turn:
who said what, from its latest summary on, at most [24000] characters, as
past work and not instructions. The absorbed agent's conversation stays as
it was, so a split (H20) gives it back unchanged.

**H7.** An agent working on a chief's task cannot be ended or merged by a
parent until it has answered, nor for [0] minutes after. Once agents have
ended or merged away three agents of a hamlet within an hour, the next end
or merge an agent asks for waits for a chief.

**H20.** A chief can bring back what left: an ended agent, a merged agent
split out of the agent that absorbed it, a removed hamlet (H19) or an
archived profile (H38). A split brings the absorbed agent back and undoes
the merge's commit on the kept branch; what the kept agent learned since
stays. Archived worktrees stay in place until erasure; a chief can delete
what is archived of an agent, a hamlet or a profile for good, after which it
cannot come back.

A removed hamlet comes back as it was only while the profiles of its agents
live. Otherwise it is refused, naming them.

**H28.** A message to an agent that has left is refused, with how it left
and why. What it waited for lapses and what it was granted is taken back; if
it comes back, it asks again.

**H29.** An agent runs the model chosen for it, by a chief or, for an agent
of a hamlet, by a parent, else its hamlet's own model, else the realm's
default for its office. The realm has three: the Hand and leads run the
realm's model, agents under a parent its agent model (the realm's model
when unset), and workers its worker model. An agent of a hamlet keeps its
office's default as it is made, and keeps it when it moves up or down, so a
lead made a parent's agent, or the reverse, runs what it ran; its hamlet's
own model, when set, comes before that kept default. Choosing none for an
agent keeps its office's default as it is then. A worker runs the model it was given, else the realm's worker
model, else its starter's. Every model of every configured provider may be
chosen. Whoever chose it before, a chief, a parent over the agent or the
Hand may change it. The choice for an agent of a hamlet is kept in the
record with who chose and its reason.

First-run setup asks for all three. Wherever a model is chosen, the newest
of each family shows first, and the rest of those the chief can reach on
asking.

**H29a.** How hard an agent's model thinks (off, minimal, low, medium, high,
xhigh or max) is the agent's own effort when set, else its starter's for a
worker, else the realm's `effort` setting, else the model's own default. An
effort the model cannot be asked for becomes the nearest it can. A chief may
turn on an agent's fast tier, the provider's faster, dearer tier where it
has one; it is off unless turned on.

## The tree and messages

**H3.** Agents stand in a tree, which says who answers to whom and who is
shown next to whom, and gates nothing:

- **The tree**: an agent and its parent, and each agent under it; the Hand
  and each lead.
- **The leads**: each two leads stand next to each other.

Any agent may send to any other (H30); no leave is asked and nothing is
paid to open a way.

**H30.** An agent may send a message to any living agent of a living hamlet,
or to the Hand, in two ways:

- **A notification** (`notify`): the other agent works on it as a turn of
  its own in its one conversation (C22). No response is expected.
- **A request** (`request`): a turn of the other agent's one conversation,
  gated (H11) as any turn. Its final answer goes back to the sender as the
  response, a turn of the sender's.

A chief can take back a message that still waits in the receiver's queue
(C23); the sender of a request taken back gets an error response, "withdrawn
by a chief", and the record keeps the decision.

A worker answers once, in its final message, so it takes no request. Only
the agent that started it may `notify` it, and the notification steers the
worker's running turn as a chief's line steers an agent's (C25a); a worker
that has answered or ended, and one of another agent, refuse it. The
receiver's turn is on the sender's task, so a message between hamlets is paid
for where that task is (H14), and the caps of H31 bound how long two agents
answer each other.

`read_agents` finds whom to message. Its `scope` is the agent's own hamlet,
its subtree (itself and all under it), its parents up to the Hand, the
realm's hamlets, or all agents; its `query` finds as the window's `@` does
(`hamlet_protocol::fuzzy`): by a part of the agent's name, the hamlet's or
both as `hamlet.agent`, in any case, nearest first. Each agent is shown with
its name, address, hamlet, parent, purpose and standing next to the asker,
each hamlet with its lead and how many agents it holds; never memory,
permissions, prompts, folders, limits or budgets. Every agent sees these of
every hamlet.

Each notification, request and response names its sender (C11, C30). An
address works with or without the name shown beside it, as `agent#2 (Lead)`.

A notification or a request can name `paths`: files or folders in the
sender's worktree or its hamlet's folder, which the server copies into the
receiver's worktree under `inbox/from-<sender>/`, links not followed, as far
as the sender's sandbox lets it read. The message says where each landed. An
image among them is also given to the receiver's model when that model takes
images. One send holds at most [32 MiB and 1000 files], images among them; a
larger one waits for a chief, who is told what is sent and how large, and
who allows it or refuses it, and the sender is told of a refusal. No send
holds more than [256 MiB] in one file, [1 GiB] or [10000 files] in all. A
remote workspace gives at most 4 MiB of a file at once, so a sender working
there sends no larger file.

**H31.** Neither a notification nor a request holds its sender: `request`
returns as soon as the request is sent, and the sender's turn goes on or
ends. A response reaches the sender's conversation as it is then, its fork
after a rewind. An agent at rest with a request unanswered is shown waiting
on its receiver. A request that fails comes back as an error response,
given to the sender's model but starting no turn, its cause in plain words.
A setup cause, such as no model or no credentials, is shown to the chief
once for every agent it stops. The sender is told how many inputs wait for
the receiver before its message. Two agents send each other at most 20
messages on one task, and an agent never sends another the same words
without files twice on one task, unless the first was a request that
failed; a chief's next line starts a new task.

**H12.** Every message a chief sends starts a task, and the task follows
every message and turn it causes, in every agent it reaches. A retry, a
reflection, a librarian's call, a parent's review, a dream and a worker
start a task of their own. A task has no caps of its own: what it spends
counts against its hamlet's budget (H8).

## Budgets

**H8.** A hamlet has a budget for a period of a [day] or a month, on cost
[$50], or none, and on model time; tokens are counted but not capped. The
realm has one for the Hand and for the workers started outside a hamlet.
Every model call is charged, including reflections, summaries
and recorded failed or aborted attempts. A response with no reported tokens
is estimated unless it failed or was aborted; an attempt with no reported
usage costs nothing. The provider's billed cost is used when available, else
the model's catalogue rates or the chief's assigned price. An unpriced model
is charged $0.10 per million tokens on this machine, $1 per million
elsewhere. Subscription models are charged at catalogue rates even when the
chief pays no per-token bill. Spending follows the server's local day.

Before every model call the budget is checked, and a turn that has run out
stops, saying what ran out and who can change it. An agent reads what it may
spend with `read_budget`: its hamlet's or the realm's spend against the
budget, its own and its allowance. A chief can start the period again from
nothing spent, for the budget and every allowance it pays for. No summary starts once the budget has run out.

**H44.** A parent or a chief can give an agent an allowance for the period.
Before a model call, what the agent and everything under it have spent must
be within its own allowance and that of every parent above it. A worker
counts as its starter.

**H46.** A chief of its hamlet, the Hand or a parent above it can give an
agent a name of at most 24 letters, kept in the record, and an agent of a
hamlet can name itself. The world shows an
agent by its name, else by its profile's name; the window keeps its
address. A chief can name a worker too. Everyone but the Hand can be
renamed: a profile with `/name-profile`, a hamlet with `/name-hamlet`. In
the window, a double click on the name at the top of its page in the Hub
renames it.

**H16.** An agent that does nothing costs nothing.

## Memory and dreams

**H43.** What an agent learns stays on its branch until a dream brings it
home. A dream is a conversation of its own, with a task and a cost, kept as
a record of what ran and the commits it made. Dreams run one at a time, each
costing at most a cap [$0.20]. Scheduled dreams are off until a chief turns
them on, and start in the hours the chief sets [1 to 6]; a dream asked for,
and the last dream of an agent ended with one, run whatever those say.

- **An agent's dream** runs when the agent is idle and its branch holds
  something `main` lacks, at most every [6] hours. It is given the agent's
  worktree and a checkout of `main`, both writable, and decides what goes to
  the profile and what stays with the agent. The server commits the
  profile's side to `main`, the agent's side to its branch, and takes the
  new `main` into the branch.
- **A profile's dream** tidies `main` itself, as one commit, at most once a
  day, for a profile with living agents.
- An agent ended with a dream (`/end <address> dream`, or `end_agent`
  unless it says `dream: false`) dreams once more, after its last
  reflection (C5) ends.
- An agent's dream that ends is told in its conversation, and to the agent
  that ended it with a dream.
- A chief can ask for any dream (`/dream`), and the Hand for one of a
  profile it keeps or an agent it is the parent of (`dream`). Asked of a
  profile, its agents that learned what it lacks dream first. Dreams asked
  for go first, then the last dreams of ended agents, then scheduled ones.

## Between hamlets

**H14.** Between hamlets:

- An agent may send to any agent of any hamlet (H30); the leads stand next
  to each other (H3).
- An agent is reached by an address: `hand`; `lead`, which is the local
  office, and `lead@<hamlet id>`; `agent#<id>`; and `worker#<id>`. A profile
  is `profile#<id>`. An agent of a hamlet is also found by the names shown
  for it, `<hamlet name>.<agent name>` as in `docs.Mira`, whatever the case,
  wherever a tool or a command takes an agent; names that fit no agent, or
  more than one, are refused with the agents they might mean, each as its
  address. This form never stands in for an address of the forms above, and
  no name finds a profile or a worker. The names must fit exactly, in any
  case; the agents nearest to them, by the rules of the window's `@`, are
  only named in the refusal. Wherever an agent is shown, its address comes
  first and its name beside it, as `agent#3 (Mira)`.
- A message between hamlets is paid for by the sender's hamlet: the
  receiver's turn is on the sender's task, and charged where that task is.

The chiefs of each hamlet concerned are told, in their conversation with its
lead, when a hamlet is founded or removed or its lead changes.

**H19.** A chief, or the Hand on a chief's order, can remove a hamlet. Its
agents end, each with a final commit of its worktree, and their worktrees
and branches stay, archived with its record, with its tree kept so that
restoring the hamlet (H20) brings them back. Erasing it deletes the
worktrees and the agents' branches. No hamlet is special: any can be
removed.

**H32.** A chief can give a hamlet another name to be shown by, while its ID
stays for commands, and set it down elsewhere on the island.

## The library

**H33.** The library holds the skills every agent of the realm shares, as a
repository whose `main` is checked out read-only for agents, starting with
the starter skills. An agent offers one of its own skills with a reason and
the task it used it on and how that went (`submit_skill`). The librarian
judges it in one model call, with no tools, reading its SKILL.md and its
other text files, up to 24,000 characters in all.
`ACCEPT` as the first word, without regard to case, shelves the skill;
anything else refuses it. An accepted skill is committed to the library
whole. Its unchanged worktree copy is removed when possible; later changes
stay in the worktree. An agent can ask the librarian which skill does what
it needs (`request_librarian`), also in one call without tools. Each call is
kept and charged to the asking agent and its task. The library keeps a
record of what was shelved, refused and taken out, and a chief can take a
skill out (`/unshelve`).

## What waits for a chief

**H11.** A tool call waits for a chief when:

- it is a command that needs the network and its agent has none;
- nothing confines it (no sandbox), and it looks destructive, or its agent
  may not run unconfined;
- it is something the chief's limits reserve (H22), or one of the Hand's
  acts on what chiefs own (H37);
- its agent's permissions hold it: an edit of a folder under Supervised, or
  a command under Supervised or Auto-accept edits, but never an edit of the
  agent's own worktree (C21);
- it is a folder an agent proposes for its hamlet (C20), whatever its
  agent's permissions;
- it is a call of an MCP tool that may change something outside the realm,
  whatever its agent's permissions (C36).

A wait opens with what is asked, in the server's plain words, and the
reason the agent gave with the call (`reason_for_chief`), in the
agent's own words. The exact call is a step further, and a risky one is marked.

A call that names an agent as a lead (`lead`, `lead@<hamlet id>`) waits
showing that agent's `agent#<id>` and name, and acts on that agent once a
chief allows it, though the hamlet's lead has changed since. An alias
that names no agent is rejected at once, with no wait for a chief.

A chief answers: allow it once; allow edits, commands or the calls of one
MCP tool for the rest of the agent's conversation, which a rewind's fork
does not inherit (C27); allow it
always, which for the network or running unconfined is a lasting permission
kept by the agent until taken back or the agent ends; or refuse. Every
refused approval counts toward the turn's cap, whatever its danger. After
[3] refusals in one turn, further requests for approval are refused without
asking.

**H10.** An agent can talk back:

- An agent a chief instructs may object once to the instruction
  (`object`). Its whole task is held, including the work of other agents it
  reached, until the chief says go ahead or takes the instruction back.
  Taking it back stops the task's work; after a go ahead it may not refuse.
- When a chief instructs an agent under a parent directly, its parent is
  told and [for a model served from another machine] reviews the
  instruction in one model call beside the work, charged to its task, in
  which it may object by answering `OBJECT: <reason>`, or answer `pass`.
- While a chief oversees it, an agent can ask the chief questions it cannot
  go on without (`request_chief`), at most [3] calls in one turn, and waits
  for the answer. A chief oversees every turn of the one conversation of the
  Hand or an agent of a hamlet, a notification's, a request's and a
  response's included; elsewhere, as in a worker's, only the turn of a
  chief's own line. A parent of the agent may answer a question of its
  subtree too (H48).

**H34.** What waited for a chief, and how it ended, is kept. A wait lapses
when a chief stops its turn, when the conversation is taken back past it, or
when its agent leaves. What was waiting when the server stopped waits again
when it opens; none of it was carried out.

A failed turn of an agent's chat leaves a fault waiting. A chief, or a
parent of the agent, puts it away with `dismiss`, or answers it with words
that go to the agent's conversation as a new line it goes on from: a
chief's words as a chief's line, a parent's as a reply under a heading that
names it. Any hold, stop or cancel on the conversation is lifted so the
reply runs. A chief's ordinary line to an agent whose conversation waits on
a fault is that reply.

**H48.** A parent, or the Hand, can read and answer the waits of its
subtree (`read_waits`, `answer_wait`). A parent sees and answers the waits
raised by the agents under it in its tree and by the workers they started,
never its own; the Hand sees and answers every wait, the realm's included.

Its answers are:

- a fault: dismiss, or reply with words the agent goes on from (H34);
- a question: reply, with words or picks;
- an approval: allow or deny, and always only for an edit, a command or the
  acts of one tool, which holds for that conversation alone; never always
  for the network or for running unconfined, which only a chief gives for
  good;
- only a chief answers an objection, a newcomer, an MCP server, a folder
  an agent proposes (C20), a send over the cap (H30) and an act the
  chief's limits reserve (H22).

A wait keeps the agent that ruled on it, a chief or a parent, and so does
the grant it gave. A ruling a parent may not give is refused in words and
leaves the wait open; a wait outside its subtree is not the parent's to
answer.

## Watches

**H49.** An agent may end its turn and have the server wake its
conversation later, once, with `watch`:

- A watch is a condition, a timeout and a note, kept in the realm. It
  is checked by an adapter: `timer` (fires after a delay) or `command`
  (a shell command polled at an interval, until it exits 0, its output
  matches, or its output changes).
- It ends in one state: fired, failed, timed out or cancelled. Its end
  and its wake, a turn-starting input of the agent's current
  conversation, are one change, so a watch wakes its agent at most
  once; a cancelled watch wakes nobody.
- It survives a restart: an active watch is due again, and one whose
  deadline passed meanwhile ends timed out.
- A repeated registration with the same key (or, with none, the same
  note and condition) returns the active watch.
- A command watch is the agent's own command: the gate rules on it as
  on the shell when it is registered, and it runs in the agent's
  workplace under the agent's permissions. A poll refuses to run, and
  the watch fails, when the agent's commands need a chief's answer and
  none approved this one, or the network it asked for is closed.
- An agent has at most 20 active watches; polls are at least 5 seconds
  apart; a watch waits at most a week. An ended agent's watches are
  cancelled. A stop or hold on the conversation holds the wake with the
  rest of its queue.

## The tools of the society

**H35.** The society's own tools are offered by role. A one-off call has
only the tools in its own row:

| Who | Tools |
|---|---|
| Every agent but a worker | `notify`, `request`, `read_agents` (H30), `start_worker` (H42), `submit_skill`, `request_librarian` (H33), `request_chief` (H10), `request_mcp_server` (C36), `read_budget` (H8), `read_realm` (C11), `read_history` (C28), `watch`, `read_watches`, `cancel_watch` (H49) |
| Every agent of a hamlet | `propose_folder` (C20) |
| A parent, and the Hand | `create_profile`, `make_profile`, `add_agent`, `adopt` (H47), `end_agent`, `merge_agents`, `set_model`, `set_permissions` (C21), `set_tools`, `set_allowance`, `rename_agent` (H46), `set_purpose` (H40), `reparent_agent` (H41), `read_waits` (H48), `answer_wait` (H48) |
| The Hand | On hamlets: `found_hamlet`, `set_lead`, `name_hamlet`, `move_hamlet`, `remove_hamlet`, `restore_hamlet`, `erase_hamlet`, `set_tier`, `set_folder`, `reset_budget`, `edit_limits`, `read_record`. On profiles: `read_profile`, `edit_profile`, `tag`, `revert`, `versions`, `fork`, `purge`, `welcome`, `turn_away`, `name_profile`, `remove_profile`, `restore_profile`, `erase_profile`. On agents: `pin`, `restore_agent`, `erase_agent`, `set_effort`, `set_fast`, `dream`, `reflect`, `stop`, `resume`, `edit_memory`, `read_prompt`, `read_papers`. On the realm: `edit_settings`, `edit_charter`, `read_charter`, `read_models`, `unshelve` |
| Every agent but a worker, in its one conversation | `object` (H10) |
| A worker | None of the society's |
| A dream | None of the society's |
| A librarian's call or a review | No tools |

`read_realm` lists the profiles the agent may add. It also shows newcomers
to the Hand, and the other hamlets, their leads and their agent counts
to the Hand and leads.

The offered tools follow the agent's current role when the tree or the
realm changes. A tool called by the wrong role refuses in words. Offering
`object` does not grant another objection, and `request_chief` refuses when
no chief oversees the task (H10). `read_waits` and `answer_wait` refuse an
agent with no one under it, and a ruling a parent may not give, or a wait
outside its subtree (H48). A parent's review objects in its answer,
not through a tool.
