# Hamlet

AI agents that live as hamlets, overseen by the humans they belong to and
shown as a world of hamlets.

## Language

### People

**Chief**:
A human a realm answers to. Can overrule anything. Never an agent.
_Avoid_: user, owner, admin

### Agents

**Agent**:
An AI the server runs. The Hand and workers are agents too.
_Avoid_: hire, citizen, resident, bot, member, employee

**Hand**:
The chiefs' own agent, above every lead.
_Avoid_: assistant, root agent, admin agent

**Profile**:
Who an agent is: a git repository of a character, memory and skills.
Named by id, `profile#<id>`.
_Avoid_: scholar, persona, house

**Blank agent**:
An agent of a hamlet whose profile is made for it alone, outside the
Hall.
_Avoid_: blank profile, temp agent

**Address**:
How an agent or profile is named, by id and never by name: `hand`,
`lead@<hamlet>`, `agent#<id>`, `worker#<id>`, `profile#<id>`.
_Avoid_: handle, username

**Name**:
The changeable, repeatable label an entity is shown by. It never finds
anything.
_Avoid_: nickname, alias

**Lead**:
The agent at the top of a hamlet's tree.
_Avoid_: mayor, orchestrator, main agent

**Parent**:
An agent with agents under it, or the Hand.
_Avoid_: lead (the top of a hamlet), manager, supervisor

**Worker**:
An agent started for one task, which ends with its answer.
_Avoid_: subagent, helper, runtime

**Conversation**:
What an agent's model reads and answers, kept by its harness.
_Avoid_: session, chat history, thread (the Hub's thread is where one is
shown)

**Queued**:
Said of an input its conversation has not taken up yet.
_Avoid_: pending, backlog

**Stopped**:
Said of an agent a chief stopped: nothing queued starts until resumed.
_Avoid_: paused, frozen

**Compaction**:
A summary standing for the earlier part of a conversation.
_Avoid_: new session, reset, clearing

**Errand**:
A one-off conversation not an agent's, such as a parent's review.
_Avoid_: job (a job is the server's outbox)

### Profiles and their memory

**Character**:
`CHARACTER.md` in a profile's repository.

**Memory**:
The files under a profile's `memory/`.
_Avoid_: notes, `NOTES.md`

**Version**:
A tag on a profile's `main`.
_Avoid_: release (for a profile)

**Pin**:
Holding an agent at one version.

**Worktree**:
The checkout of an agent's branch, a folder of the realm. Not the
**Workspace**.
_Avoid_: lodge, house, home

**Dream**:
A task in which an agent brings what it learned to its profile's `main`.
_Avoid_: sleep, sync

**Merge**:
Making one agent of two. **Split** undoes it (`/restore`).

### Places

**Realm**:
Everything one chief keeps, in one folder (`HAMLET_HOME`).
_Avoid_: home, world, server

**Hall**:
Where the profiles live, apart from any hamlet. In the world, the building
on the **Terrace** that holds every profile of the realm.
_Avoid_: city, town, guild

**Island**:
The one island, where the hamlets stand.
_Avoid_: mainland, city island

**Terrace**:
The rise by the harbor that holds the **Hall**, the Library and the
**Hearth**.

**Lighthouse**:
The Hand's tower, in the cove cut into the terrace's seaward side.

**Hearth**:
A chief's own house on the terrace.

**Harbor**:
The pier out from the Lighthouse, where newcomers wait.

**Newcomer**:
A profile a parent made, waiting at the harbor until let in.
_Avoid_: applicant, guest

**Agent Bazaar**:
The place on the island where a chief brings things home: models,
skills, hamlets, outfits, and agents and tools to look at. In the world,
a pavilion ringed by **Stall**s; in the window, a panel with a tab for
each stall.
_Avoid_: market, store, shop, marketplace

**Stall**:
One of the six counters of the Agent Bazaar, by what it offers: Models,
Agents, Tools, Skills, Hamlets and Outfits.
_Avoid_: booth, shop

**Stallholder**:
The figure who keeps a **Stall** in the world. Not a robot or an agent.
_Avoid_: vendor, seller, shopkeeper, keeper

**Costumier**:
The **Stallholder** of the Outfits stall, Madame Perpetua.
_Avoid_: tailor, dresser

**Merchant**:
The figure under the Agent Bazaar's pavilion, who cheers a purchase. Not
an agent.
_Avoid_: owner, vendor

**Template**:
A hamlet laid out ahead, with its lead and agents, that a chief founds a
hamlet from at the Agent Bazaar. Not a **Profile**.
_Avoid_: preset, blueprint

**Hamlet**:
A group of agents under one lead, with its own record, limits and folders.
_Avoid_: team, project, town

**Workspace**:
Where agents' tools run: this machine, or a remote one. Not a
**Worktree**.
_Avoid_: sandbox, worktree

**Sandbox**:
What holds an agent's commands to the reach the spec gives them: MXC
(ADR 0020).
_Avoid_: jail, container, workspace

**Sandbox unavailable**:
A machine MXC cannot run on. The server still starts, and refuses what
would start a process in the sandbox, with the reason.
_Avoid_: insecure mode, no-sandbox mode, unsafe mode

**MCP server**:
A program a chief lists in `mcp/servers.json`, which runs under the
sandbox for as long as it is listed and whose tools agents are offered.
_Avoid_: plugin, connector, extension

**Permissions**:
How far an agent's edits and commands go before a chief answers: Supervised,
Auto-accept edits, Auto or Full access, T3 Code's words. Each agent's own.
Not a **Grant**.
_Avoid_: mode, approvals, autonomy

**Full access**:
The permissions of one agent whose commands run with no sandbox and the
network open, given by a chief (ADR 0018). Not **Sandbox unavailable**.
_Avoid_: unconfined, root, yolo

**Leftover**:
A process an agent's command started that outlives the command.
_Avoid_: orphan, survivor, lingering process, background job, daemon

### Outfits and accounts

**Outfit**:
What a **Wearer** has on: at most one **Skin**, one **Mesh** and one
**Emote**, each an official asset of the Agent Bazaar's server, named by
its id and version (`agent-skin-sakura@1.0.0`). Bought at the Outfits
stall, put on by a chief.
_Avoid_: look, costume, cosmetics

**Wearer**:
An agent of a hamlet, or a hamlet, that has an outfit on. Not the Hand, a
worker or a profile.

**Skin**:
The colours of an **Outfit**, put over a wearer's own, and for an agent
how its paint takes the light. Not a **Theme**.
_Avoid_: theme, appearance

**Mesh**:
The shape of an **Outfit**, which stands in for a wearer's own. Not what
an agent runs.
_Avoid_: model

**Emote**:
The motion of an **Outfit**: what an agent's robot does now and then, or
what moves about a hamlet's houses.
_Avoid_: animation, gesture

**Hamlet account**:
A chief's email, password and username at the Agent Bazaar's server,
kept by the window rather than the realm. Needed to buy and sell, and
keeps the realm's OpenRouter key, locked with the password, for the
chief's other computers. The username is not an **Address**.
_Avoid_: bazaar login, user

**Vault**:
What a **Hamlet account** keeps that its server cannot open: a data key
locked with the password, and the OpenRouter key locked with that.
_Avoid_: keychain, wallet

**Checks**:
What the Agent Bazaar's server runs on a version of a listing before it
is called verified, which end in a yes or in a no with reasons. A seller
can ask a person at the bazaar to look again at a version the checks
rejected. Not a **Rejection**.
_Avoid_: moderation, scan

**Listing**:
What a seller puts up at the Agent Bazaar for others to buy: an agent, a
hamlet or tools, with a title, a price and its versions, each a numbered
upload of the package. Not a profile's **Version**.
_Avoid_: ad, offer, product

**Draft**:
A version of a **Listing** that is uploaded and not published. Its
details can still change; it is published unverified, paid to be
verified, or discarded. A listing has one at a time.
_Avoid_: unpublished, pending

### Running agents

**Harness**:
The kind of program an agent's conversations run in, apart from the server.
_Avoid_: engine, backend

**Runtime**:
One running harness, serving the conversations bound to it.
_Avoid_: worker, harness process

**Client protocol**:
The messages the window and the CLI exchange with the server.

**Runtime protocol**:
The messages the server exchanges with a runtime.
_Avoid_: link, harness link

**Binding**:
The tie between a conversation and the runtime it began in.

**Marker**:
What is kept of an operation's result, keyed by source and key, so asking
again gives it back.
_Avoid_: receipt

**Job**:
A step the server has recorded to do after a change, so a crash loses none.
_Avoid_: task (a task is an agent's work)

### Between agents

**Channel**:
A link between two agents along which they send notifications and
requests. The world draws one as a road.
_Avoid_: road, link

**Notification**:
A message along a channel (`notify`) that expects no response.
_Avoid_: letter, mail, DM

**Request**:
A message along a channel that expects a response (`request`).
_Avoid_: question (a question is what an agent puts to a chief), ask

**Response**:
The answer to a request.
_Avoid_: reply, answer (for one agent's to another)

### Work, waits and grants

**Task**:
A chief's instruction and everything done for it.
_Avoid_: job, ticket

**Wait**:
A question or act held until a chief answers. Waits survive a restart.
_Avoid_: petition, pending item, approval request

**Grant**:
A chief's allowing of an act that waits: once, for the conversation, or
for good.
_Avoid_: permission, whitelist

**Session grant**:
A grant for the rest of an agent's conversation.
_Avoid_: trust

### Actions and rejections

**Action**:
Something a chief asks the realm to carry out, advertised by the server.
_Avoid_: deed, operation

**Rejection**:
An answer saying why an action cannot be carried out.
_Avoid_: refusal, denial

### Records and the library

**Record**:
A hamlet's account of its agents, channels and lead, with the
**Decision**s (a lead's or chief's choice and its reason) that changed
them.

**Library**:
The skills shared by every agent of the realm. The **Librarian** judges
those offered to it.

**Archive**:
What is kept of agents and hamlets that left, so they can be restored.
_Avoid_: trash, deleted agents

**Terminal**:
A shell on a pseudo-terminal the server runs, which the window shows.
_Avoid_: console, tty, pane

### The window

**Desk**:
A named arrangement of the window's panels.
_Avoid_: workspace, layout

**Appearance**:
A theme, and light, dark or the color scheme. Kept with the window.
_Avoid_: look

**Color scheme**:
Whether the computer is set light or dark.
_Avoid_: system appearance

**Theme**:
A family of colours for the panels, a file under `assets/themes/`. Not
a **Skin**.

**Variant**:
A theme's light or dark palette.
_Avoid_: flavor

**Hub**:
A panel of the realm's agents: a rail, and beside it a thread, profile,
hamlet or the library. One Hub of each desk follows the world's selection
and opens what toasts, menus and links name.
_Avoid_: inspector, sidebar

**Toast**:
A card in a corner of the window that tells of something new.
_Avoid_: notification, popup

**Town**:
Only in the world's code: how a hamlet is drawn. Never in what a person
reads.
_Avoid_: using it for the hamlet itself

**Web**:
A panel that shows a web page: an agent's page, a site an agent serves
while it builds, or any site. Every Web panel shares the chief's one
browsing session.
_Avoid_: browser, webview
