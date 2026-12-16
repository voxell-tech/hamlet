---
status: accepted, amends [0016](0016-web-panels-draw-chromium-through-cef-in-the-scene.md)
---

# Windows and macOS releases ship the web engine and the Files panel's IDE

ADR 0016 left CEF out of the window: it was read from `CEF_PATH`, else
fetched into the user's caches the first time a Web panel opened, and
used from the next launch. A chief who installs Hamlet should have Web
panels and the Files panel's IDE the first time they open, with no
download that may fail or be blocked and no restart.

So the Windows and macOS releases carry both, and `hamlet_app` is built
with its `web` feature there. Linux releases carry neither, as web panels
are not built on Linux. The engine is CEF 154, which follows the `cef`
crate's version. The IDE is OpenVSCode Server, built from our fork
`voxell-tech/oss-code` and published as a release there; its own `node`
comes with it, as its native modules match that one, not Hamlet's. Its
viewer extensions are pinned in `.github/scripts/web-ide-extensions.txt`
from Open VSX, each by version and SHA-256, and are installed with the
IDE's own command when a release is packaged.

## Consequences

- An installed copy grows by about 420 MB for CEF (`libcef.dll` alone is
  about 277 MB on Windows), 245 MB for the IDE and 316 MB for its
  extensions, unpacked. These sizes are approximate.
- A release's packaging downloads the IDE and the extensions, so it needs
  the network and checks each download against its checksum.
- When its secrets exist, the release's signing covers CEF and the
  helper, as it does the rest of the app. On macOS it covers the IDE's
  programs too. On Windows they are not signed one by one: only the
  installer that carries them is.
- On macOS the helper is not one program in `Contents/MacOS` but five
  apps in `Contents/Frameworks`, `Hamlet Helper.app` and its `(GPU)`,
  `(Renderer)`, `(Plugin)` and `(Alerts)` variants, each a copy of
  `hamlet_web_helper`. Chromium derives the variants' paths from the app
  of the subprocess path and, with a plain program, never starts a
  renderer: the page stays blank. Each is signed with the helper's
  entitlements before the framework and the app are.
- The Chromium sandbox, the missing H.264 and the shared browser session
  of ADR 0016 stand.
- `CEF_PATH`, `HAMLET_WEB_IDE` and `HAMLET_WEB_IDE_EXTENSIONS` still
  override what a copy ships, for development.
- Bumping is three separate steps: CEF with the `cef` crate, the IDE
  with the `oss-code` tag in `package.sh`, and the extensions in the
  pinned list.
