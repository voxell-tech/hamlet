# Releases

`.github/workflows/release.yml` builds Hamlet for macOS (Apple Silicon),
Linux (x64) and Windows (x64), with `.github/scripts/` doing the
packaging. Each platform gets an installer and an archive of the same
programs:

| Platform | Installs with | Archive |
|---|---|---|
| macOS | `Hamlet-<version>.dmg` | `.zip` |
| Linux | `.deb` and `.rpm` | `.tar.gz` |
| Windows | `Hamlet-<version>-Setup.exe` | `.zip` |

Each holds `hamlet`, `hamlet_launch`, `hamlet_server`, `hamlet_app`,
`hamlet_tray`, the `node` of `harnesses/pi/.nvmrc`, `pi/` with its
production `node_modules`, and licenses. The Windows and macOS releases
also hold the web engine, `hamlet_web_helper` (on macOS as helper apps)
and the Files panel's IDE
([below](#the-web-engine-and-the-ide)); the Linux ones do not.

The server finds sibling `pi/src/main.ts`, then the macOS bundle's
`Contents/Resources/pi/src/main.ts`, then the checkout it was built
from, and refuses to start, naming `HAMLET_PI_HARNESS`, when none
exists. It runs pi with `HAMLET_NODE`, else the `node` beside it, else
Node on `PATH`.

pi's optional packages are left out: they carry Anthropic's Claude
program, whose terms are Anthropic's
([ADR 0014](adr/0014-claude-subscriptions-run-in-anthropics-own-program-under-pi.md)).
When a chief first signs in to Claude, or an agent first calls Claude in
a realm signed in before they were there, pi downloads them from npm
into its runtime's folder, `harnesses/pi-<id>/claude-program/` in the
realm: the files its `package-lock.json` names for that computer and C
library, each checked against the lockfile's integrity. Sign-ins and
calls share one download.

## The web engine and the IDE

The Windows and macOS releases are built with `hamlet_app`'s `web`
feature and hold CEF 154, which Web panels draw through, and the Files
panel's IDE, so neither is fetched on first use
([ADR 0021](adr/0021-windows-and-macos-releases-ship-the-web-engine-and-the-files-ide.md)).
Linux releases have neither: web panels are not built on Linux.

- CEF's runtime files and `locales/` sit beside `hamlet_app.exe` on
  Windows, with `hamlet_web_helper.exe` and CEF's `CREDITS.html` as
  `LICENSE-cef.html`. On macOS CEF is
  `Hamlet.app/Contents/Frameworks/Chromium Embedded Framework.framework`
  and the helper is five apps beside it in `Contents/Frameworks`:
  `Hamlet Helper.app` and its `(GPU)`, `(Renderer)`, `(Plugin)` and
  `(Alerts)` variants, each holding a copy of `hamlet_web_helper` named
  as its app. Chromium finds the variants from the main one's path, and
  starts no renderer from a plain program in `Contents/MacOS`. Each is
  signed, with the helper's entitlements, before the framework's
  signature is sealed into the app.
- The IDE is OpenVSCode Server, built from `voxell-tech/oss-code` and
  published there as the release `hamlet-ide-v1.109.5-2`. It is the
  folder `web-ide/` beside the programs on Windows and
  `Contents/Resources/web-ide` on macOS, and runs on its own `node`.
- Its viewer extensions come from Open VSX, pinned with a checksum in
  `.github/scripts/web-ide-extensions.txt`, and are installed into
  `web-ide-extensions/` beside it.

The server finds the IDE and its extensions there. `HAMLET_WEB_IDE`,
the IDE's `bin/openvscode-server` start script
(`bin/openvscode-server.cmd` on Windows), and
`HAMLET_WEB_IDE_EXTENSIONS`, the extensions folder, name others for
development, and `CEF_PATH` names another CEF for the window.

CEF adds about 420 MB unpacked on Windows, `libcef.dll` being about
277 MB of it, the IDE about 245 MB and its extensions about 316 MB.

To bump: CEF follows the `cef` crate's version; the IDE follows the
`oss-code` tag in `package.sh`; the extensions follow the pinned list.

## The launcher

`hamlet_launch` does what bare `hamlet` does, for a chief with no
terminal: it starts the realm's server or reuses the running one, and
opens the window. When the server does not start, a dialog gives the last
`Error:` in `server.log`. Given `--update <file>`, it first puts that
update in place (see [Updates](#updates)).

## What each installs

macOS: without a Developer ID the app is ad-hoc signed and Gatekeeper
refuses it until the chief chooses Open Anyway in Privacy & Security.

Linux: the packages depend on bubblewrap and OpenSSL, which MXC uses to
confine commands, and on `slirp4netns`, `iptables`, iproute2 and
util-linux, which it needs to give a command the network, open by default.

Windows: `.github/scripts/hamlet.iss` installs per account with no
administrator. The sandbox needs Windows 11 24H2 build 26100.9278 or
later; on other builds the server starts with its sandbox unavailable.

Remote workspaces need a separately run workspace worker, which is not
included.

## Building them

Build natively on the target platform: npm's optional and native
dependencies must match the target.

```sh
cargo xtask build --target x86_64-unknown-linux-gnu
.github/scripts/package.sh x86_64-unknown-linux-gnu v0.1.0
```

For macOS use `aarch64-apple-darwin`, and for Windows
`x86_64-pc-windows-msvc` with `RUSTFLAGS=-C target-feature=+crt-static`,
running the script in Git Bash. Both add
`-p hamlet_web --features hamlet_web/web --bin hamlet_web_helper` to
the build. The script writes under `dist/`.

`cargo xtask install` is for source development: it leaves pi in the
build checkout, so keep that checkout or set `HAMLET_PI_HARNESS`.

## Signing

The release signs when the repository has the secrets the workflow's
header names, and skips signing without them.

## Updates

An installed release looks for a newer one while its window is open,
when the chief picks **Check for Updates** in the Hamlet menu or in
Settings > Updates, and when the chief picks another channel there.
`hamlet_update` holds the looking, the download and the putting in place.

A banner at the bottom left of the window shows each step: the look
the chief asked for, and whether it found Hamlet up to date or could
not look; a newer release, with **Restart** (or **Download**, for a
copy that cannot update itself) and **Later**; the download with its
percent and a bar; the restart; and an update that could not be handed
over. **Later** and **Close** leave the banner until the chief asks
again. The hourly looks show the banner only when they find a release.

A copy follows one of three channels:

| Channel | Releases | Its manifest |
|---|---|---|
| Stable | tags with a version alone, as `v0.2.0` | GitHub's latest release |
| Beta | tags of a beta, as `v0.2.0-beta.1` | the release `beta` |
| Nightly | `main`'s newest commit to pass CI, at most every six hours, or one published by hand | the release `nightly` |

A copy follows the channel it was built for, `HAMLET_CHANNEL`, until the
chief picks another, which the window keeps in `view.toml`. It reads its
channel's manifest and every steadier channel's, and takes the newest
version, in semver's order: `0.2.0-beta.1` < `0.2.0-nightly.…` <
`0.2.0`. So a nightly takes a stable release newer than it, and a copy
moved to a steadier channel is offered nothing until that channel has a
release newer than it, and never an older one whose code may not open a
realm a newer one has changed. A copy's version is `HAMLET_VERSION` as
the workflow built it, with its pre-release, else `Cargo.toml`'s.

Each manifest is a `latest.json` beside `latest.json.sig`, an Ed25519
signature in base64. The window takes a manifest only when the
signature holds under the public key built into it, passing over one
that does not or cannot be fetched, and takes a release only when its
version is newer. It keeps the downloaded file only if its SHA-256 and
length match.

Restart hands the file to `hamlet_launch --update <file>`, which stops
the realm's server and puts the update in place. The launcher and the
installer are given no `HAMLET_SERVER` or `HAMLET_TOKEN` the window was
opened on, which would make `hamlet stop` refuse, and Hamlet opens again
on the realm's own server, started anew. On macOS and Linux the launcher
then hands on to the launcher the update put at its own path, so the new
build starts the server and opens the window; when that launcher cannot
run, the old one opens Hamlet. On Windows the window passes its process
as `--after <pid>` and the launcher waits for it to end, thirty seconds
at most, before it stops the server:

- macOS: the new app takes the old one's place once `codesign` finds it
  whole and, when the old app was signed by a developer, signed by the
  same team.
- Windows: the installer runs silently, with its log in
  `%LOCALAPPDATA%\Hamlet\updates\setup.log`. Before it removes or
  copies anything it runs `hamlet stop`, without `HAMLET_SERVER` and
  `HAMLET_TOKEN` however it was started, asks every program of the
  install folder that has a window to close it, and waits twenty
  seconds for them all to end. When one still runs, it fails with the
  old install whole. A failed silent update opens the copy that is
  there again.
- Linux: `pkexec` runs `apt-get install` or `dnf install`.

When the update fails, a dialog says why and the copy that is there
opens. When the installer fails, the next start says that Hamlet did
not update, and on Windows where the log is. An archive or a build from
source cannot replace itself: its toast links to the release's page.

Only a release looks: the workflow gives a published build the public
key, from the repository variable `HAMLET_UPDATE_KEY`, and a build
without it never looks. `HAMLET_NO_UPDATE` set to a non-empty value
stops a release from looking. `HAMLET_UPDATE_FEED` names another
manifest, read in place of every channel's, for trying an update before
it is published. The key pair is made once with OpenSSL;
the private key goes in the secret `HAMLET_UPDATE_SIGNING_KEY` and the
public one in the variable:

```sh
openssl genpkey -algorithm ed25519 -out hamlet-update.pem
openssl pkey -in hamlet-update.pem -pubout -outform DER | tail -c 32 | base64
```

Keep the private key out of the repository: whoever holds it can offer
every installed Hamlet a program to run.

## Publishing

The workflow runs for pushed `v*` tags, every hour, and by hand. Runs
never cancel one another, and nightlies run one at a time.

A tag must match the version in `Cargo.toml`'s `[workspace.package]`,
or be a semver pre-release of it. A tag with a suffix makes a GitHub
pre-release: `-beta.N` feeds the beta channel, and any other suffix,
as `-dev.1`, no channel. A release published on GitHub with a new tag
starts the same run, which adds the files to it and makes it a
pre-release or the latest release by its tag.

The hourly run publishes a nightly when `main` has a commit newer than
the last nightly's that passed CI on a push, and the last nightly is
six hours old (`NIGHTLY_HOURS`); it builds the newest such commit. A
nightly's version is `Cargo.toml`'s with `-nightly.`, the day in UTC
and the run's number, as `0.1.0-nightly.20261119.412`, so nightlies
order as they were published. Its files replace the last nightly's on
the release `nightly`, whose tag moves to its commit. Running the
workflow from the Actions tab with **nightly** ticked does the same
without waiting the six hours; it still publishes nothing when the last
nightly is already that commit. A run by hand with **skip_ci** ticked
publishes `main`'s newest commit as a nightly at once, whether or not
it passed CI; its build must still succeed on every platform. Until a
later commit passes CI, the hourly runs warn and publish nothing. A run
by hand without either only uploads workflow artifacts.

hamlet.gg reads the releases when it is built. Once a release or a
nightly is published, the workflow sends `voxell-tech/hamlet_site` the
`hamlet-changed` dispatch, which builds it again, when the repository
has the secret `SITE_DISPATCH_TOKEN`; the site also builds every hour.

A stable release is made on GitHub's releases page: draft a release
with a new tag such as `v0.2.0` on the commit to ship, usually the
nightly's, which nightly copies have run, and publish it. The tag
starts the workflow, which adds the files to that release and makes it
the latest.

`latest.json` is uploaded after the files, so installed copies find
the update only once every file it names is there. Pushing a tag or
running with **nightly** or **skip_ci** ticked is a publishing action, not a local
packaging check.

After a stable release, raise `Cargo.toml`'s version on `main`: a
nightly of a released version would be older than the release, so no
nightly is published until then, and each hourly run warns.

Validate an extracted archive from outside the checkout on a fresh
`HAMLET_HOME`. Never point release smoke tests at a personal realm.
