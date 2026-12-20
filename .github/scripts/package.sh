#!/usr/bin/env bash
# Packs the CLI, server, window, the app's launcher, pi and Node into
# dist/: the archive for every platform, and what a chief installs
# without a terminal: a disk image on macOS, an installer on Windows,
# a .deb and an .rpm on Linux.
# Run on the target platform so npm installs its native dependencies.
#
# On Windows and macOS it also packs the web engine (CEF, with the
# helper program that runs it) and the web IDE with its extensions, which
# the app's Web and Files panels need. CEF_PATH is the folder of the CEF
# the build used. Linux has no Web or Files panels, so it packs none.
#
# Usage: package.sh <target> <version> [profile]
# `version` is a tag (v0.1.0) or a commit. `profile` is the folder of
# the build under target/<target>/, release unless given.
#
# On macOS, APPLE_SIGNING_IDENTITY signs with a Developer ID in the
# keychain, and APPLE_ID, APPLE_TEAM_ID and APPLE_APP_PASSWORD then
# have Apple notarize the disk image. Without them the app is signed
# for this machine only.
set -euo pipefail

target=$1
version=$2
profile=${3:-release}

case $target in
  aarch64-apple-darwin|x86_64-unknown-linux-gnu|x86_64-pc-windows-msvc) ;;
  *) echo "Unsupported release target: $target" >&2; exit 1 ;;
esac
[[ $version =~ ^[a-zA-Z0-9._-]+$ ]] || { echo "Invalid version" >&2; exit 1; }

# The web IDE is a pre-release of voxell-tech/oss-code, built from source
# there. Raise the tag to take a newer one.
ide_tag=hamlet-ide-v1.109.5-2

# A commit is told by its first seven letters.
case $version in
  v*) ;;
  *) version=${version:0:7} ;;
esac

# The version packages compare: the tag's, or for a commit the
# workspace's with the commit after it, which sorts before the tag's.
# A pre-release's suffix follows a tilde, so that 0.1.0~dev.1 sorts
# before 0.1.0 for apt and rpm.
cargo_version=$(sed -n '/^version = "/{s/^version = "\([^"]*\)".*/\1/p;q;}' Cargo.toml)
case $version in
  v*) package_version=${version#v} ;;
  *) package_version=$cargo_version~g$version ;;
esac
package_version=${package_version/-/\~}
# The version in file names and where a tilde is not allowed: the
# tag's as it is, which latest.json's addresses name.
named_version=${package_version//\~/-}

built=${CARGO_TARGET_DIR:-target}/$target/$profile
name=hamlet-$version-$target
scratch=$(mktemp -d)
trap 'rm -rf "$scratch"' EXIT
scratch=$(cd "$scratch" && pwd -P)
stage=$scratch/$name
mkdir -p "$stage"
mkdir -p dist
cp LICENSE-MIT LICENSE-APACHE "$stage/"

required=$(tr -d '\r\n' < vendor/agent_runtime/pi/.nvmrc)
[[ $(node --version) == "v$required" ]] || {
  echo "Packaging requires Node $required (vendor/agent_runtime/pi/.nvmrc)" >&2
  exit 1
}

sha256() {
  if command -v sha256sum >/dev/null; then
    sha256sum "$1" | cut -d' ' -f1
  else
    shasum -a 256 "$1" | cut -d' ' -f1
  fi
}

# Node itself, as nodejs.org builds it, checked against its sums.
case $target in
  aarch64-apple-darwin) node_dist=node-v$required-darwin-arm64.tar.gz ;;
  x86_64-unknown-linux-gnu) node_dist=node-v$required-linux-x64.tar.xz ;;
  x86_64-pc-windows-msvc) node_dist=node-v$required-win-x64.zip ;;
esac
node_url=https://nodejs.org/dist/v$required
curl -fsSL --retry 3 -o "$scratch/$node_dist" "$node_url/$node_dist"
curl -fsSL --retry 3 -o "$scratch/SHASUMS256.txt" "$node_url/SHASUMS256.txt"
expected=$(awk -v file="$node_dist" '$2 == file { print $1 }' "$scratch/SHASUMS256.txt")
[[ -n $expected && $(sha256 "$scratch/$node_dist") == "$expected" ]] || {
  echo "$node_dist does not match nodejs.org's SHASUMS256.txt" >&2
  exit 1
}
node_dir=$scratch/${node_dist%.tar.*}
node_dir=${node_dir%.zip}
case $node_dist in
  *.zip) (cd "$scratch" && 7z x -bso0 "$node_dist") ;;
  *) tar -C "$scratch" -xf "$scratch/$node_dist" ;;
esac

if [[ $target == *-apple-darwin ]]; then
  app=$stage/Hamlet.app
  bin=$app/Contents/MacOS
  pi=$app/Contents/Resources/pi
  ide=$app/Contents/Resources/web-ide
  ide_extensions=$app/Contents/Resources/web-ide-extensions
  framework="$app/Contents/Frameworks/Chromium Embedded Framework.framework"
else
  bin=$stage
  pi=$bin/pi
  ide=$bin/web-ide
  ide_extensions=$bin/web-ide-extensions
fi
mkdir -p "$bin" "$pi"
exe=
[[ $target == *-windows-* ]] && exe=.exe
# Only Windows and macOS have the Web and Files panels.
web=true
[[ $target == *-linux-* ]] && web=false
for binary in hamlet hamlet_server hamlet_app hamlet_launch hamlet_tray; do
  cp "$built/$binary$exe" "$bin/"
done
# On macOS the helper is not a plain program but five bundles, made below.
if $web && [[ $target != *-apple-darwin ]]; then
  cp "$built/hamlet_web_helper$exe" "$bin/"
fi
# The server runs pi with the Node beside it.
if [[ -n $exe ]]; then
  cp "$node_dir/node.exe" "$bin/"
else
  cp "$node_dir/bin/node" "$bin/"
fi
cp "$node_dir/LICENSE" "$stage/LICENSE-node"
cp -R vendor/agent_runtime/pi/src "$pi/"
cp vendor/agent_runtime/pi/{package.json,package-lock.json,.nvmrc} "$pi/"
# The Claude program is Anthropic's, under its own terms: pi downloads its
# optional packages when Claude is first signed in to or called (ADR 0014).
npm ci --omit=dev --omit=optional --prefix "$pi"

if $web; then
  # A path as a program expects it: on Windows, with drive letter and
  # backslashes, which Git's bash does not convert for cmd's arguments.
  native() {
    if [[ -n $exe ]]; then cygpath -w "$1"; else echo "$1"; fi
  }

  # CEF, from the folder the build used: its CREDITS.html sits in the
  # folder with the runtime files (Windows) or the framework (macOS).
  [[ -n ${CEF_PATH:-} ]] || { echo "CEF_PATH is not set" >&2; exit 1; }
  cef_root=$CEF_PATH
  [[ -n $exe ]] && cef_root=$(cygpath -u "$CEF_PATH")
  [[ -d $cef_root ]] || { echo "CEF_PATH $CEF_PATH is not a folder" >&2; exit 1; }
  cef_credits=$(find "$cef_root" -maxdepth 4 -name CREDITS.html | sed -n 1p)
  [[ -n $cef_credits ]] || {
    echo "No CEF found under CEF_PATH $CEF_PATH (no CREDITS.html)" >&2
    exit 1
  }
  cef_dir=$(dirname "$cef_credits")
  cp "$cef_credits" "$stage/LICENSE-cef.html"
  if [[ -n $exe ]]; then
    # The files CEF loads, beside the program that does. They come from
    # the build's folder, where the .dll files are already signed.
    for file in chrome_100_percent.pak chrome_200_percent.pak \
      chrome_elf.dll d3dcompiler_47.dll dxcompiler.dll dxil.dll \
      icudtl.dat libcef.dll resources.pak v8_context_snapshot.bin \
      vk_swiftshader.dll vk_swiftshader_icd.json vulkan-1.dll; do
      [[ -f $built/$file ]] || {
        echo "CEF's $file is not in $built" >&2
        exit 1
      }
      cp "$built/$file" "$bin/"
    done
    [[ -d $built/locales ]] || {
      echo "CEF's locales folder is not in $built" >&2
      exit 1
    }
    cp -R "$built/locales" "$bin/"
  else
    [[ -d $cef_dir/Chromium\ Embedded\ Framework.framework ]] || {
      echo "No Chromium Embedded Framework.framework in $cef_dir" >&2
      exit 1
    }
    mkdir -p "$app/Contents/Frameworks"
    # ditto keeps the framework's symbolic links.
    ditto "$cef_dir/Chromium Embedded Framework.framework" "$framework"
  fi

  # The IDE, built by oss-code and checked against its sums.
  case $target in
    aarch64-apple-darwin) ide_asset=openvscode-hamlet-darwin-arm64.tar.gz ;;
    x86_64-pc-windows-msvc) ide_asset=openvscode-hamlet-win32-x64.zip ;;
  esac
  ide_url=https://github.com/voxell-tech/oss-code/releases/download/$ide_tag
  curl -fsSL --retry 3 -o "$scratch/$ide_asset" "$ide_url/$ide_asset"
  curl -fsSL --retry 3 -o "$scratch/SHA256SUMS" "$ide_url/SHA256SUMS"
  expected=$(awk -v file="$ide_asset" \
    '$2 == file || $2 == "*" file { print $1 }' "$scratch/SHA256SUMS")
  [[ -n $expected && $(sha256 "$scratch/$ide_asset") == "$expected" ]] || {
    echo "$ide_asset does not match oss-code's SHA256SUMS for $ide_tag" >&2
    exit 1
  }
  mkdir "$scratch/ide"
  case $ide_asset in
    *.zip) (cd "$scratch/ide" && 7z x -bso0 "../$ide_asset") ;;
    *) tar -C "$scratch/ide" -xf "$scratch/$ide_asset" ;;
  esac
  [[ -d $scratch/ide/openvscode-hamlet ]] || {
    echo "$ide_asset has no openvscode-hamlet folder" >&2
    exit 1
  }
  mv "$scratch/ide/openvscode-hamlet" "$ide"

  # The extensions: each pinned .vsix from Open VSX, checked against its
  # sum, installed by the IDE's own command. Its user data goes to the
  # scratch folder, not to the package.
  mkdir -p "$ide_extensions" "$scratch/ide-user" "$scratch/ide-data"
  install=(--extensions-dir "$(native "$ide_extensions")"
    --user-data-dir "$(native "$scratch/ide-user")"
    --server-data-dir "$(native "$scratch/ide-data")")
  pinned=()
  while read -r id extension_version sum _; do
    [[ -z $id || $id == \#* ]] && continue
    vsix=$id-$extension_version.vsix
    curl -fsSL --retry 3 -o "$scratch/$vsix" \
      "https://open-vsx.org/api/${id%%.*}/${id#*.}/$extension_version/file/$vsix"
    [[ $(sha256 "$scratch/$vsix") == "$sum" ]] || {
      echo "$vsix does not match the sum in web-ide-extensions.txt" >&2
      exit 1
    }
    install+=(--install-extension "$(native "$scratch/$vsix")")
    pinned+=("$id")
  done < <(tr -d '\r' < .github/scripts/web-ide-extensions.txt)
  [[ ${#pinned[@]} -gt 0 ]] || {
    echo "web-ide-extensions.txt pins no extension" >&2
    exit 1
  }
  if [[ -n $exe ]]; then
    MSYS2_ARG_CONV_EXCL='*' cmd /c \
      "$(native "$ide/bin/openvscode-server.cmd")" "${install[@]}"
  else
    "$ide/bin/openvscode-server" "${install[@]}"
  fi
  # Every pinned extension must be in the list the IDE reads.
  node -e '
    const listed = JSON.parse(require("fs").readFileSync(process.argv[1], "utf8"))
      .map((entry) => entry.identifier.id.toLowerCase());
    const missing = process.argv.slice(2).filter((id) => !listed.includes(id));
    if (missing.length) {
      console.error("Not installed: " + missing.join(", "));
      process.exit(1);
    }
  ' "$(native "$ide_extensions/extensions.json")" "${pinned[@]}"
fi

cat > "$stage/README.txt" <<INFO
Hamlet $version

To install Hamlet without a terminal, use the installer for your system
instead of this archive: Hamlet.dmg on macOS, the Setup .exe on Windows,
the .deb or .rpm on Linux.

This archive holds the same programs. Keep its layout: the five binaries,
Node and pi/ side by side, with pi/ under Hamlet.app/Contents/Resources
on macOS. Node $required is included; HAMLET_NODE selects another.

Windows and macOS also have the Web and Files panels, which need more
beside the programs: hamlet_web_helper, web-ide/ (the IDE the Files panel
shows) and web-ide-extensions/ (its extensions), with web-ide/ and
web-ide-extensions/ under Hamlet.app/Contents/Resources on macOS. There
hamlet_web_helper is five small apps, Hamlet Helper.app and its (GPU),
(Renderer), (Plugin) and (Alerts) variants, under Hamlet.app/Contents/Frameworks,
because Chromium starts its processes from apps of those names. The
web engine, CEF, is the files of its runtime and locales/ beside the
programs on Windows, and Chromium Embedded Framework.framework under
Hamlet.app/Contents/Frameworks on macOS. Its license is LICENSE-cef.html.
Linux has no Web or Files panels, so none of this is packed there.

hamlet_launch is what the installed app opens: it starts the server, or
reuses the one running, and opens the window, showing any failure in a
dialog. hamlet is the same from a terminal, and more: hamlet --help.
hamlet_tray is Hamlet's icon in the tray while the server runs; its
menu opens a window and stops the server.

Sandbox: agents' commands run in MXC, Microsoft's process isolation. It needs
Windows 11 24H2 build 26100.9278 or later, macOS 15 or later, or on Linux
working bubblewrap (bwrap). Without it the server still starts, but commands
do not run, except an agent given Full access. On Windows MXC sends Microsoft
four required diagnostic events. Agents get PowerShell on Windows, and bash
too where Git for Windows is installed.

The default home is ~/.hamlet. For a disposable trial, set HAMLET_HOME to a new
scratch directory and HAMLET_VIEW to a scratch window directory. hamlet stop
stops the home's server; closing its window does not.

Remote workspaces need a separately run workspace worker.
INFO

case $target in
  *-apple-darwin)
    mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
    cp "$stage"/LICENSE-* "$app/Contents/Resources/"
    # The icon, at every size the system asks for.
    icons=$scratch/Hamlet.iconset
    mkdir -p "$icons"
    for size in 16 32 128 256 512; do
      sips -z $size $size brand/icon/hamlet-icon.png \
        --out "$icons/icon_${size}x${size}.png" >/dev/null
      sips -z $((size * 2)) $((size * 2)) brand/icon/hamlet-icon.png \
        --out "$icons/icon_${size}x${size}@2x.png" >/dev/null
    done
    iconutil -c icns "$icons" -o "$app/Contents/Resources/Hamlet.icns"

    # The web engine's helper, as the five apps Chromium starts its
    # processes from: it finds the variants beside the main one by name.
    helper_app() {
      local name=$1 id=$2
      local helper="$app/Contents/Frameworks/$name.app"
      mkdir -p "$helper/Contents/MacOS"
      cp "$built/hamlet_web_helper" "$helper/Contents/MacOS/$name"
      cat > "$helper/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>$name</string>
  <key>CFBundleDisplayName</key><string>$name</string>
  <key>CFBundleIdentifier</key><string>$id</string>
  <key>CFBundleExecutable</key><string>$name</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$named_version</string>
  <key>CFBundleVersion</key><string>$named_version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>LSUIElement</key><true/>
</dict>
</plist>
PLIST
    }
    helper_names=("Hamlet Helper" "Hamlet Helper (GPU)"
      "Hamlet Helper (Renderer)" "Hamlet Helper (Plugin)"
      "Hamlet Helper (Alerts)")
    helper_ids=(gg.hamlet.app.helper gg.hamlet.app.helper.gpu
      gg.hamlet.app.helper.renderer gg.hamlet.app.helper.plugin
      gg.hamlet.app.helper.alerts)
    [[ -f $built/hamlet_web_helper ]] || {
      echo "hamlet_web_helper is not in $built" >&2
      exit 1
    }
    for i in "${!helper_names[@]}"; do
      helper_app "${helper_names[$i]}" "${helper_ids[$i]}"
    done

    # The usage descriptions: macOS ends an app that asks for Bluetooth,
    # the camera, the microphone or the location without one. Sites in the
    # web panels ask for them, as a sign-in's passkey asks for Bluetooth,
    # and the window's dictation listens to the microphone.
    cat > "$app/Contents/Info.plist" <<PLIST
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>CFBundleName</key><string>Hamlet</string>
  <key>CFBundleDisplayName</key><string>Hamlet</string>
  <key>CFBundleIdentifier</key><string>gg.hamlet.app</string>
  <key>CFBundleExecutable</key><string>hamlet_launch</string>
  <key>CFBundleIconFile</key><string>Hamlet</string>
  <key>CFBundlePackageType</key><string>APPL</string>
  <key>CFBundleShortVersionString</key><string>$named_version</string>
  <key>CFBundleVersion</key><string>$named_version</string>
  <key>LSMinimumSystemVersion</key><string>11.0</string>
  <key>NSHighResolutionCapable</key><true/>
  <key>NSBluetoothAlwaysUsageDescription</key><string>A website in Hamlet wants to use Bluetooth, such as for a passkey on your phone.</string>
  <key>NSCameraUsageDescription</key><string>A website in Hamlet wants to use your camera.</string>
  <key>NSMicrophoneUsageDescription</key><string>Hamlet listens to your microphone to turn your speech into text when you dictate, and a website in Hamlet may want to use it too.</string>
  <key>NSLocationUsageDescription</key><string>A website in Hamlet wants to know your location.</string>
</dict>
</plist>
PLIST
    if [[ -n ${APPLE_SIGNING_IDENTITY:-} ]]; then
      # A Developer ID signature with the hardened runtime, which
      # notarization asks of every program in the app, pi's native
      # modules and the IDE's among them. Node compiles JavaScript as it
      # runs, and so do the web engine's helper apps, which also load
      # CEF's libraries. hamlet_app loads CEF's framework too, but the
      # same Developer ID signs both, which library validation accepts.
      cat > "$scratch/node.entitlements" <<ENTITLEMENTS
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.cs.allow-jit</key><true/>
  <key>com.apple.security.cs.allow-unsigned-executable-memory</key><true/>
</dict>
</plist>
ENTITLEMENTS
      # The window listens to the microphone for dictation, which the
      # hardened runtime allows only with this entitlement.
      cat > "$scratch/app.entitlements" <<ENTITLEMENTS
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.device.audio-input</key><true/>
</dict>
</plist>
ENTITLEMENTS
      cat > "$scratch/helper.entitlements" <<ENTITLEMENTS
<?xml version="1.0" encoding="UTF-8"?>
<!DOCTYPE plist PUBLIC "-//Apple//DTD PLIST 1.0//EN" "http://www.apple.com/DTDs/PropertyList-1.0.dtd">
<plist version="1.0">
<dict>
  <key>com.apple.security.cs.allow-jit</key><true/>
  <key>com.apple.security.cs.allow-unsigned-executable-memory</key><true/>
  <key>com.apple.security.cs.disable-library-validation</key><true/>
</dict>
</plist>
ENTITLEMENTS
      sign() {
        codesign --force --timestamp --options runtime \
          --sign "$APPLE_SIGNING_IDENTITY" "$@"
      }
      sign_macho() {
        while IFS= read -r -d '' file; do
          if file -b "$file" | grep -q Mach-O; then
            sign "$file"
          fi
        done < <(find "$1" -type f -print0)
      }
      sign_macho "$pi"
      sign_macho "$ide"
      sign_macho "$ide_extensions"
      sign --entitlements "$scratch/node.entitlements" "$bin/node"
      sign --entitlements "$scratch/node.entitlements" "$ide/node"
      # CEF's libraries first, then the framework that holds them.
      # CEF's framework has no Versions folder: its libraries are in
      # Libraries at its top.
      [[ -d $framework/Libraries ]] || {
        echo "CEF's framework has no Libraries folder" >&2
        exit 1
      }
      sign_macho "$framework/Libraries"
      sign "$framework"
      # Each helper app: its program, then the app that holds it, with
      # the entitlements on both, as signing the app signs its program
      # again.
      for helper in "${helper_names[@]}"; do
        sign --entitlements "$scratch/helper.entitlements" \
          "$app/Contents/Frameworks/$helper.app/Contents/MacOS/$helper"
        sign --entitlements "$scratch/helper.entitlements" \
          "$app/Contents/Frameworks/$helper.app"
      done
      for binary in hamlet hamlet_server hamlet_tray; do
        sign "$bin/$binary"
      done
      sign --entitlements "$scratch/app.entitlements" "$bin/hamlet_app"
      sign "$app"
    else
      # Signed for this machine only. Without a developer's signature
      # the system asks before it opens the app the first time.
      codesign --force --sign - "$framework"
      for helper in "${helper_names[@]}"; do
        codesign --force --sign - "$app/Contents/Frameworks/$helper.app"
      done
      for binary in hamlet hamlet_server hamlet_app hamlet_tray; do
        codesign --force --sign - "$bin/$binary"
      done
      codesign --force --sign - "$app"
    fi
    codesign --verify --deep --strict "$app"
    ditto -c -k --keepParent "$stage" "$scratch/$name.zip"
    mv "$scratch/$name.zip" "dist/$name.zip"

    # The disk image: the app beside a link to Applications, to drag
    # it onto.
    image=$scratch/image
    mkdir -p "$image"
    ditto "$app" "$image/Hamlet.app"
    ln -s /Applications "$image/Applications"
    dmg=dist/Hamlet-$version.dmg
    # hdiutil fails with "Resource busy" while macOS still scans the
    # files just copied, so it is given a few tries.
    for try in 1 2 3 4 5; do
      if hdiutil create -volname Hamlet -srcfolder "$image" -ov \
        -format UDZO "$dmg"; then
        break
      fi
      [[ $try -lt 5 ]] || exit 1
      sleep $((try * 10))
    done
    if [[ -n ${APPLE_SIGNING_IDENTITY:-} ]]; then
      codesign --force --timestamp --sign "$APPLE_SIGNING_IDENTITY" "$dmg"
      if [[ -n ${APPLE_ID:-} ]]; then
        xcrun notarytool submit "$dmg" --wait \
          --apple-id "$APPLE_ID" --team-id "$APPLE_TEAM_ID" \
          --password "$APPLE_APP_PASSWORD"
        xcrun stapler staple "$dmg"
      fi
    fi
    ;;
  *-windows-*)
    (cd "$scratch" && 7z a -bso0 "$name.zip" "$name")
    mv "$scratch/$name.zip" "dist/$name.zip"
    # ISCC cannot read a path over 260 characters, and the deepest
    # extension file under a nightly's folder name passes it.
    mv "$stage" "$scratch/s"
    stage=$scratch/s
    cp brand/hamlet-icon.ico "$stage/hamlet.ico"
    iscc=$(command -v iscc || echo "/c/Program Files (x86)/Inno Setup 6/ISCC.exe")
    # Git's bash would turn each /option into a path; ISCC then reads
    # it as a second script.
    MSYS2_ARG_CONV_EXCL='*' "$iscc" /Q \
      "/DVersion=$named_version" \
      "/DStage=$(cygpath -w "$stage")" \
      "/DIcon=$(cygpath -w "$PWD/brand/hamlet-icon.ico")" \
      "/O$(cygpath -w "$PWD/dist")" \
      "/FHamlet-$version-Setup" \
      .github/scripts/hamlet.iss
    ;;
  *)
    tar -C "$scratch" -czf "$scratch/$name.tar.gz" "$name"
    mv "$scratch/$name.tar.gz" "dist/$name.tar.gz"

    # The installed tree the .deb and the .rpm share: the programs in
    # /opt/hamlet, the command on the path, and the menu's entry.
    tree=$scratch/tree
    mkdir -p "$tree/opt" "$tree/usr/bin" "$tree/usr/share/applications" \
      "$tree/usr/share/pixmaps"
    cp -al "$stage" "$tree/opt/hamlet"
    # Installed as root's: writable by root alone, whatever the umask.
    chmod -R u=rwX,go=rX "$tree"
    ln -s /opt/hamlet/hamlet "$tree/usr/bin/hamlet"
    cp brand/icon/hamlet-icon.png "$tree/usr/share/pixmaps/hamlet.png"
    cat > "$tree/usr/share/applications/hamlet.desktop" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Hamlet
Comment=Lead a hamlet of AI agents
Exec=/opt/hamlet/hamlet_launch
Icon=hamlet
Terminal=false
Categories=Development;
StartupWMClass=hamlet
DESKTOP
    summary="Lead a hamlet of AI agents"
    about="Hamlet is an agent orchestrator. You lead a hamlet of AI agents and
watch them work in a small 3D world where each agent has a house and a
robot."

    deb=$scratch/deb
    cp -al "$tree" "$deb"
    mkdir -p "$deb/DEBIAN"
    cat > "$deb/DEBIAN/control" <<CONTROL
Package: hamlet
Version: $package_version
Section: devel
Priority: optional
Architecture: amd64
Maintainer: Voxell <https://github.com/voxell-tech/hamlet>
Installed-Size: $(du -sk "$tree" | cut -f1)
Depends: bubblewrap, libssl3t64 | libssl3, libc6 (>= 2.35), libasound2t64 | libasound2, libudev1, libwayland-client0, libxkbcommon0, libx11-6, libxcursor1, libxi6, libxrandr2, libvulkan1
Recommends: zenity, mesa-vulkan-drivers, slirp4netns, iptables, iproute2, util-linux
Homepage: https://github.com/voxell-tech/hamlet
Description: $summary
$(sed 's/^/ /' <<< "$about")
CONTROL
    dpkg-deb --root-owner-group -Zxz --build "$deb" \
      "dist/hamlet_${named_version}_amd64.deb"

    cat > "$scratch/hamlet.spec" <<SPEC
Name: hamlet
Version: $package_version
Release: 1
Summary: $summary
License: MIT OR Apache-2.0
URL: https://github.com/voxell-tech/hamlet
# pi's native modules would add what they link against; these are
# what the window and the sandbox need.
AutoReqProv: no
Requires: bubblewrap, openssl-libs, alsa-lib, systemd-libs, libwayland-client, libxkbcommon, libX11, libXcursor, libXi, libXrandr, vulkan-loader
Recommends: zenity, mesa-vulkan-drivers, slirp4netns, iptables, iproute, util-linux
%global debug_package %{nil}
%global __os_install_post %{nil}
%global __arch_install_post %{nil}

%description
$about

%install
mkdir -p %{buildroot}
cp -a $tree/opt $tree/usr %{buildroot}/

%files
/opt/hamlet
/usr/bin/hamlet
/usr/share/applications/hamlet.desktop
/usr/share/pixmaps/hamlet.png
SPEC
    rpmbuild -bb --quiet \
      --define "_topdir $scratch/rpm" \
      --define "_rpmdir $PWD/dist" \
      --define "_build_name_fmt hamlet-${named_version//-/_}-%%{RELEASE}.%%{ARCH}.rpm" \
      "$scratch/hamlet.spec"
    ;;
esac

ls -l dist
