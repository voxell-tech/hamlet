---
status: accepted
---

# The sandbox is MXC

Commands run in MXC, Microsoft's `mxc-sdk` crate, used in-process by
`hamlet_sandbox`. One API starts a command in a ProcessContainer on
Windows, in bubblewrap on Linux and in Seatbelt on macOS. Hamlet writes no
bubblewrap argument list and no Seatbelt profile of its own.

`--insecure` and the `Isolation` type are gone on every platform. A server
always starts. When MXC cannot run on the machine, the sandbox is
unavailable with a reason: the server logs a warning, clients are told
`Confinement::Unavailable { reason }`, the agent's prompt says so, and
everything that would start a process in the sandbox refuses with the
reason: agents' shell commands, MCP servers, tools added by hand and the
web IDE. Chat, the world, git, providers and the built-in file tools keep
working. A chief can still have an agent run commands by giving it Full
access (ADR 0018), the explicit per-agent choice.

This replaces ADR 0008.

## Considered options

- Keep bubblewrap and Seatbelt and add MXC only for Windows. Rejected:
  three policy translations to keep right, and no single place to fix a
  hole.
- Keep `--insecure` as a fallback. Rejected: a server-wide unconfined mode
  is the default people inherit, and Full access already is the explicit
  per-agent choice.
- Refuse to start when MXC is unavailable. Rejected: chat, files and git
  do not need it.

## Consequences

- MXC sends four "Required" telemetry events to Microsoft on eligible
  Windows builds, whatever the consent or policy settings, and sends
  nothing on macOS or Linux. The README tells the chief.
- MXC needs Windows 11 24H2 build 26100.9278 or later (25H2 26200.9278,
  26H2 26300.9550, 26H1 28000.2804), macOS 15 or later, and on Linux
  `bwrap` 0.5.0 or later on a host that allows unprivileged user
  namespaces. Windows 10, older Windows 11 builds and macOS before 15 get
  no sandbox, so no commands except for an agent with Full access. The
  Linux packages depend on OpenSSL as well as bubblewrap, since `mxc-sdk`
  links `native-tls`.
- MXC has no process-count or file-size limits, except through Windows
  job objects. Hamlet holds process and file limits on Unix by wrapping
  the command in a `ulimit` script, and holds none on Windows, which each
  result reports in `details.degraded`. Neither CPU time nor memory is
  limited: like Claude Code's and Codex's sandboxes, this one confines
  only files and the network.
- A `fixed` root is one a command can rename or remove. The server's check
  of its pinned roots (the root is no longer its real directory) now only
  detects that, and no longer prevents it.
- Linux's bubblewrap gives each command a network namespace of its own,
  reached through `slirp4netns`. A command with the network open reaches
  out, but not the host's `localhost`, and MXC refuses inbound
  connections there. So the web IDE, which the window reaches on the
  host's `localhost`, does not run in a Linux sandbox. A command with the
  network open also needs `slirp4netns`, util-linux, iproute2 and
  `iptables`, which the Linux packages recommend.
- A hidden folder inside which a command is granted something (the
  realm's folder holds the agent's own worktree) is denied whole on
  Linux, where bubblewrap masks it and mounts the grants inside the mask.
  Elsewhere a deny wins over a grant, so it is carved: each entry of it
  that no grant is in is denied one by one when the command starts, and
  an entry made there while a command runs is not hidden from that
  command.
- Every sandboxed command ends with all the processes it started. Linux
  and Windows already did; on macOS the command's process group is killed
  when its leader ends. Only the commands of a Full access agent keep
  leftovers (`AllLeftovers`).
- MXC's baseline Seatbelt profile is smaller than the one Hamlet wrote, so
  Hamlet passes the system services commands need as extra Mach lookups:
  users and groups, logging, trust, preferences, audio, and name
  resolution when the network is open.
- The remote workspace worker (`hamlet_workspace`, Linux, Docker) keeps
  its own bubblewrap call. It remaps mounts to `/worktree`, `/project` and
  `/library`, which MXC's same-path binds cannot do.
- A Windows ProcessContainer has no PTY mode. No Hamlet path needs one,
  since agents have no terminals of their own.
- The CI Windows runner may not offer MXC process isolation, so Windows is
  built and linted there but its sandbox is not proven by the acceptance
  suite.
- C18's "a server without a sandbox does not start" no longer holds, and
  ADR 0008's server-wide insecure mode is gone.
