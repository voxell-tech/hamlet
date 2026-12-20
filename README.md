<p align="center">
  <picture>
    <source media="(prefers-color-scheme: dark)" srcset="brand/logo/hamlet-logo-transparent.png">
    <img src="brand/logo/hamlet-logo-light-transparent.png" alt="Hamlet" width="280">
  </picture>
</p>

# Hamlet

[![License](https://img.shields.io/badge/license-MIT%2FApache-blue.svg)](https://github.com/voxell-tech/hamlet#license)
[![CI](https://github.com/voxell-tech/hamlet/workflows/CI/badge.svg)](https://github.com/voxell-tech/hamlet/actions)
[![Hamlet Discord](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fdiscord.com%2Fapi%2Fv10%2Finvites%2FhJjjTkXRKw%3Fwith_counts%3Dtrue&query=%24.approximate_member_count&label=Hamlet&suffix=%20members&logo=discord&logoColor=ffffff&color=7389D8&labelColor=6A7EC2)](https://discord.gg/hJjjTkXRKw)
[![Voxell Discord](https://img.shields.io/badge/dynamic/json?url=https%3A%2F%2Fdiscord.com%2Fapi%2Fv10%2Finvites%2FMhnyp6VYEQ%3Fwith_counts%3Dtrue&query=%24.approximate_member_count&label=Voxell&suffix=%20members&logo=discord&logoColor=ffffff&color=7389D8&labelColor=6A7EC2)](https://discord.gg/Mhnyp6VYEQ)

**Hamlet** is an agent orchestrator. You lead hamlets of AI agents and
watch them work in a small 3D world where each agent is a robot. Free
and open-source forever.

<p align="center">
  <img src="brand/screens/hamlet-window.png" alt="The Hamlet window" width="860">
</p>

## Features

- **The Hand**: You are the chief and talk to the Hand, your own agent
  above every hamlet. It founds hamlets and starts workers for small
  jobs.
- **Profiles that learn**: An agent is of a profile, a git repository of
  a character, memory and skills. It works on a branch of its own, and
  what it learns is merged into the profile's `main`.
- **Hamlets that run themselves**: A hamlet's lead adds and directs
  agents.
- **Agents that grow**: Agents write their own skills, shared through a
  library.
- **Your code**: Give a hamlet folders and its agents work in them. An
  agent can propose another, and it is added only if you agree.
- **You stay in charge**: Each agent has its own permissions. Supervised
  waits for your approval of every edit and command; Auto-accept edits
  waits only for commands; Auto runs both in the sandbox; Full access
  runs one trusted agent's commands with no sandbox.
- **Any model**: Any OpenAI-compatible endpoint, a local
  [Ollama](https://ollama.com) by default.

The words are in [`CONTEXT.md`](CONTEXT.md).

Early and moving fast. The server owns the realm, the pi harness owns
conversations and model calls, and the window is a protocol client:
closing it stops no agent.

## Install

Download the file for your system from the
[latest release](https://github.com/voxell-tech/hamlet/releases/latest).
Each includes everything Hamlet needs, Node too. A build of the newest
changes is on the
[nightly release](https://github.com/voxell-tech/hamlet/releases/tag/nightly),
and **Settings > Updates** moves a copy between the Stable, Beta and
Nightly [channels](docs/releases.md#updates).

| System | File | Then |
| --- | --- | --- |
| macOS (Apple Silicon) | `Hamlet-<version>.dmg` | Open it and drag Hamlet onto Applications. |
| Ubuntu, Debian, Mint | `hamlet_<version>_amd64.deb` | Open it with Software Install (App Center). |
| Fedora | `hamlet-<version>-1.x86_64.rpm` | Open it with Software. |
| Windows (x64) | `Hamlet-<version>-Setup.exe` | Agents' commands need Windows 11 24H2 build 26100.9278 or later; see [Tools and platforms](#tools-and-platforms). |

Open Hamlet from your applications. It starts its server and opens the
window, which walks you through choosing a model. Until a release is
signed, macOS refuses the app the first time: choose **Open Anyway** in
**System Settings > Privacy & Security**. On Windows choose **More
info**, then **Run anyway**. Archives for a terminal are in
[releases](docs/releases.md).

## Quick start

You need Rust, git and Node **24.1.0** (pinned in `vendor/agent_runtime/pi/.nvmrc`).
From the repository root:

```sh
cargo xtask install
hamlet
```

This puts `hamlet`, `hamlet_server`, `hamlet_app` and `hamlet_tray` in `~/.cargo/bin`
and starts your realm in `~/.hamlet`. It uses the checkout's
`vendor/agent_runtime/pi/`: keep the checkout, and install again after pulling.

## Try it without installing

Use a scratch folder so your real `~/.hamlet` is untouched:

```sh
HAMLET_HOME=/tmp/hamlet-try cargo xtask dev
```

`dev` builds the local server and window and opens the window. Closing
the window leaves `hamlet dev` serving; Ctrl-C stops it. Other commands
run as `cargo run -p hamlet_cli -- <command>`; `hamlet --help` lists
them. Run `hamlet server` and `hamlet window` apart with both
`HAMLET_HOME` and `HAMLET_VIEW` set to scratch folders.

## Configuration

### Models and credentials

Use an API key, a local model endpoint, or sign in with ChatGPT, Claude
or OpenRouter. Credentials stay on the server.

### Tools and platforms

- Agents' commands run in a sandbox, Microsoft's MXC: a ProcessContainer
  on Windows 11 24H2 build 26100.9278 or later (25H2 26200.9278, 26H2
  26300.9550, 26H1 28000.2804), Seatbelt on macOS 15 or later, and
  bubblewrap 0.5.0 or later on Linux, where the kernel and host policy
  must allow unprivileged user namespaces. Linux also needs OpenSSL, and
  `slirp4netns`, `iptables`, iproute2 and util-linux for a command with
  the network open, which cannot reach the host's `localhost` there.
- Without MXC the server still starts and reports the sandbox is
  unavailable. Agents' commands, MCP servers, tools added by hand and the
  web IDE then refuse to run. Chat, git, providers and the file tools
  work, and you can give one agent Full access, which runs its commands
  with no sandbox.
- On Windows builds that offer it, MXC sends four required telemetry
  events to Microsoft, whatever its consent and policy settings. It sends
  nothing on macOS or Linux.
- A remote workspace chosen in Settings takes effect on restart and
  never falls back to local execution.

### Environment variables

| Variable | Meaning |
| --- | --- |
| `HAMLET_HOME` | The server's realm folder. Defaults to `~/.hamlet`. |
| `HAMLET_VIEW` | The window's size, layout and theme. Defaults to the OS's config folder. |
| `HAMLET_SERVER_BIN` | An existing server binary; `dev` skips its build. |
| `HAMLET_APP` | An existing window binary; `dev` skips its build. |
| `HAMLET_TRAY` | An existing tray binary. |
| `HAMLET_SERVER` | A remote WebSocket URL, never an executable. |
| `HAMLET_TOKEN` | The remote realm's token, which `HAMLET_SERVER` needs. |
| `HAMLET_PI_HARNESS` | Pi's `src/main.ts`. |
| `HAMLET_NODE` | A Node executable. |
| `HAMLET_NO_UPDATE` | Set, an installed release stops looking for [updates](docs/releases.md#updates). |

## Working on the code

Clone with `--recurse-submodules` (`vendor/fynix`, `vendor/agent_runtime`). `cargo xtask check`
runs the same checks as CI and `cargo xtask help` lists every task.
[`docs/tour.md`](docs/tour.md) is the map of the code,
[`docs/`](docs/README.md) lists every page and [`AGENTS.md`](AGENTS.md)
has the rules for working here.

## Join the community!

Join the [Hamlet](https://discord.gg/hJjjTkXRKw) or
[Voxell](https://discord.gg/Mhnyp6VYEQ) discord server.

## License

`hamlet` is dual-licensed under either:

- MIT License ([LICENSE-MIT](LICENSE-MIT) or
  [http://opensource.org/licenses/MIT](http://opensource.org/licenses/MIT))
- Apache License, Version 2.0 ([LICENSE-APACHE](LICENSE-APACHE) or
  [http://www.apache.org/licenses/LICENSE-2.0](http://www.apache.org/licenses/LICENSE-2.0))

You can select the license you prefer. Dual licensing is the standard in
the Rust ecosystem, for [good reasons](https://github.com/bevyengine/bevy/issues/2373).
