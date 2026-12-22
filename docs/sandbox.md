# What an agent's tools can reach

## The process sandbox

The crate `hamlet_sandbox` owns tool confinement, through MXC, Microsoft's
`mxc-sdk` crate, used in-process (ADR 0020). One API starts a command in a
ProcessContainer on Windows, bubblewrap on Linux and Seatbelt on macOS;
Hamlet writes no bubblewrap argument list or Seatbelt profile. The crate
holds the `Policy` of a command, the `Env` that carries out file operations
and commands under it, the `Leftovers` a Full access agent's command
leaves running, and `scrub`, which takes secrets out of what commands give
back (C32). `Sandbox::detect` probes MXC at startup; where it cannot run,
the sandbox is unavailable (see [An unavailable sandbox](#an-unavailable-sandbox)).

MXC needs:

- Windows 11 24H2 build 26100.9278 or later (25H2 26200.9278, 26H2
  26300.9550, 26H1 28000.2804).
- macOS 15 or later.
- Linux with `bwrap` 0.5.0 or later, on a kernel and host policy that
  allows unprivileged user namespaces; the executable alone is not enough.

`mxc-sdk` links `native-tls`: OpenSSL on Linux (`libssl` at run time,
`libssl-dev` and `pkg-config` to build), schannel on Windows and
Security.framework on macOS.

`tools/builtin.rs` builds the policy from the server-owned `Place`: the
agent's worktree (or a worker's scratch folder), the folder its hamlet
works on, the realm's folder (never read), and what is only read: the
library and the tools added by hand. An MCP server runs under the policy
its entry in `mcp/servers.json` declares, writing its own folder; see
[the MCP servers](mcp.md). Images and files saved with a line
are in the agent's own worktree under `inbox/`, so an agent reads only
what was given to it. What another agent sends lands under
`inbox/from-<sender>/`, read from the sender's own reach without
following links. The realm's `images/` and `files/` folders are never in
reach. The pi harness has no host-tool implementation; it submits
operations to the server (see [the harness](harness.md)).
`society/oversight/gate.rs` decides admission and `calls/execution.rs`
checks permissions at execution, including after approval or replay.

Commands read the machine's files but the realm's folder, as Codex's and
Claude Code's sandboxes let theirs, and run with the chief's own `PATH`
and `HOME`, so the chief's programs and toolchains are found. They write
their own worktree, the hamlet's folders, and a private
temporary space. Other worktrees, credentials and the database are in
the realm's folder, and not readable. Network use is
open by default and gated separately by the settings and permissions; a
shell request that needs the network while a chief has turned it off can wait for the chief's grant. An
approval does not remove filesystem confinement.

`crates/hamlet_sandbox/src/mxc.rs` maps a `Policy` to MXC's:

- `ro` paths are MXC's readonly paths.
- `rw` paths are readwrite paths, with a private temporary folder.
- `locked` paths are readonly paths nested in a readwrite one; MXC's
  deepest path wins over a parent's grant.
- `open` makes the machine's root readable (`/`, or the system drive on
  Windows), and `hidden` is denied. On Linux each entry of `/` is read
  but `/dev` and `/proc`, which bubblewrap makes its own: a bind of the
  host's `/dev` would take the use of its devices away. A hidden
  folder inside which a command is granted something, as the realm's
  folder holds the agent's own worktree, is denied whole on Linux, where
  bubblewrap masks it and mounts the grants inside the mask. Elsewhere a
  deny wins over a grant, so the folder is carved: each entry of it that
  no grant is in is denied one by one when the command starts, and an
  entry made there while the command runs is not hidden from it. So the
  server writes its files in the realm (credentials, its address)
  through a temporary file in the realm's `writes` folder, which is there
  before any command runs and so hidden whole.
- `net` sets MXC's egress default to allow or deny, with ingress and the
  host's loopback following it: all or nothing, with no host filter. On
  Linux, bubblewrap gives a command a network namespace of its own that
  the host's loopback and inbound connections do not reach, so there
  ingress and the host's loopback stay denied; a command with the network
  open reaches out, but not the services on the host's `localhost`, and
  the web IDE, which the window reaches on the host's `localhost`, does
  not run. A command with the network open also needs `slirp4netns`,
  `unshare` and `nsenter` (util-linux), `ip` (iproute2), `iptables` and
  `ip6tables`, and conntrack in the kernel; one with the network closed
  needs none of them. On Windows the container's loopback is closed to
  the host, so the web IDE listens on a named pipe in the container's
  namespace, which the server relays to a port on the host's
  `localhost`.
- MXC's UI policy is denied on Linux and macOS. On Windows a command may
  make Win32k calls, since MXC's default turns them off and then any
  program that loads `user32` (Node, PowerShell, `whoami`) fails to
  start. The clipboard and input injection stay closed to it.
- The environment is the policy's complete one and nothing is inherited;
  `TEMP`, `TMP` and `TMPDIR` name the private temporary folder.
- A command is one string MXC runs: `exec 'arg' ...` through `sh -c` on
  Unix, a command line on Windows.

On macOS, MXC's baseline Seatbelt profile is small, so Hamlet passes the
system services commands need as extra Mach lookups: users and groups,
logging, trust, preferences, audio, and name resolution when the network
is open, and the trust evaluation service that certificate checks use.

## Terminals

`crates/hamlet_server/src/terminals/shell.rs` starts shells on
pseudo-terminals: a pty on Unix, a ConPTY on Windows. A terminal a
person opens is the chief's own login shell, run by the server's account
with no sandbox, as any terminal emulator's is. On Windows that is the
first shell the agents' tools offer, PowerShell (`pwsh`, else Windows
PowerShell) or Git Bash, else `cmd`, started in `%USERPROFILE%`. Only
the chief opens one; no agent tool reaches it, and nothing the chief
types is gated. Agents have no shells of their own: each `bash` call
runs under the sandbox, and the agent's commands terminal only shows it,
read-only. The chief's shell always runs on the server's machine,
whichever workspace the agents use.

## The folders a hamlet works on

The chief chooses local folders for a hamlet, and an agent may propose
one with `propose_folder`, which waits for a chief. Its agents then work
there, with their own memory, skills and inbox still in their worktrees:
relative paths go to the first folder, the project, except one whose
first part, as `memory/`, `skills/` or `inbox/`, is missing from the
project and present in the worktree, which goes to the worktree. A full
path reaches the worktree whatever the project holds, and reaches the
other folders.

Each agent has its own permissions, which a chief sets:

- **Supervised** asks before edits to the folders and before commands;
  reading and worktree edits stay available.
- **Auto-accept edits** runs edits and asks before commands.
- **Auto** runs both without those waits but does not remove the sandbox.
- **Full access** runs both, with no sandbox and the network open, for
  that agent alone (ADR 0018). Its commands reach whatever the server's
  account can, and the policy hash names `unconfined`. A remote workspace
  keeps its own policy, so there it only opens the network.

With folders, commands also write the folders. A worker goes as
far as the agent that started it. An agent a parent adds starts with its
parent's permissions, lowered from Full access to Auto. A lead starts at Auto.

Agents use the chief's own git and machine credentials in the folders,
and, where a chief has turned the network off, it still needs permission short of Full access. Agents can write
git hooks and config in the folders, including nested repositories, and
those can later run under the chief's own git (C19, H11, ADR 0007).

## File operations and leftovers

`Env` anchors file operations to opened directory descriptors and rejects
unsafe traversal and replacement; the server's `tools/builtin/files.rs`,
`search.rs` and `find.rs` use it, and they check paths in-process, so they
need no MXC. Shell commands run in MXC with bounded output and time;
cancellation ends the command and every process it started. A command
interrupted around an effect is not replayed as a safe transaction.

MXC holds no process-count or file-size limit, except through Windows
job objects. On Linux and macOS, Hamlet holds those limits by wrapping
the command in a `ulimit` script. On Windows it holds none, and each
result names them in `details.degraded`. Nothing limits a command's CPU
time or memory: the sandbox confines only its files and network.

A sandboxed command ends with all the processes it started: bubblewrap
and the Windows container end them, and on macOS the command's process
group is killed when its leader ends. Only the commands of a Full access
agent keep leftovers. The server keeps those per agent (`AllLeftovers`)
and kills them when it stops; a process that calls `setsid` or joins
another group is not among them, and a server that crashes, or exits on a
second signal, leaves them running.

The server owns the credentials and the database and exposes only the
confined operations it implements. Credentials are scrubbed before tool
output or provider text is persisted or sent to clients.

On Windows the server offers `powershell`, and `bash` when Git Bash is
installed. `bash` runs the `bin\bash.exe` beside the `cmd\git.exe` on
`PATH`, or in Git for Windows' install folders; the server never
searches by name and refuses anything under `%SystemRoot%`, since
`System32\bash.exe` is the WSL launcher.

## An unavailable sandbox

A server always starts. When MXC cannot run on the machine (see the
requirements above), `Sandbox::detect` gives an unavailable sandbox with
the reason (ADR 0020). The server logs the reason as a warning, clients
are told `Confinement::Unavailable { reason }`, and each agent's prompt
reports the sandbox is unavailable.

Everything that would start a process in the sandbox refuses with the
reason: agents' shell commands (`bash`, `powershell`), MCP servers, tools
added by hand, and the web IDE. Chat, the world, git, providers and the
built-in file tools (`read`, `write`, `search`, `find`) keep working.

A chief can still have an agent run commands by giving it Full access
(ADR 0018): its commands run with no sandbox and the network open, on any
platform, and the policy hash names `unconfined`. A remote workspace
keeps its own policy.

## Remote workspaces

Settings can name a workspace URL and token (kept in `credentials.json`).
The server then runs the agents' tools on that machine: `realm/workspace/`
sends authenticated requests to the worker (`hamlet_workspace`, typed in
`hamlet_workspace_wire`), which gives each agent a `/worktree`, its
hamlet's `/project` and the library at `/library`. The worker makes those
paths with its own bubblewrap call, which remaps mounts; MXC binds paths
at their own location and cannot.

The server's worktree holds what git keeps; the remote `/worktree` is
where the tools write during a turn, so the two are kept in step
(`realm/workspace/worktrees.rs`). A push sends what the server changed
since the last match, and a pull brings home what the remote copy
changed; neither undoes the other's changes. A worktree not in step since
the server started is pushed whole before its first remote call. A dream
works on the server's checkout of its profile, never remotely. Remote
execution never falls back to the host's files or commands.

The worker's deployment notes are in
[`crates/hamlet_workspace/README.md`](../crates/hamlet_workspace/README.md).
