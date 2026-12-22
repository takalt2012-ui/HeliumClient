# Helium Client for desktop

On Windows x64, run `HeliumClient-windows-x64-setup.exe`. Setup installs Helium for your Windows account and adds a Start menu shortcut. You can uninstall it from Installed apps.

If the Windows launcher exits during startup, its error dialog gives the startup log location when available. The default is `%LOCALAPPDATA%\helium-launcher\logs\desktop-startup.log`.

On Apple Silicon, open `HeliumClient-macos-arm64.pkg` and follow Installer. Open **Helium Client** from Applications. The app uses an ad hoc signature. The installer has no Developer ID signature or Apple notarization.

On Intel Macs, open `HeliumClient-macos-x64.pkg` instead. It is a separate build for x86_64; the Apple Silicon package does not run on Intel Macs and the other way round.

On Linux x86-64, the easiest way is `HeliumClient-Linux-x86_64.AppImage`: make it executable (`chmod +x`) and run it. It needs FUSE 2 (`libfuse2` on Debian and Ubuntu, `fuse-libs` on Fedora); without it, run `APPIMAGE_EXTRACT_AND_RUN=1 ./HeliumClient-Linux-x86_64.AppImage`. It is built on Ubuntu 24.04, so a distribution with an older glibc than 2.39 cannot run it, and it still needs the graphics, ALSA, X11/Wayland, Vulkan and fontconfig libraries listed below. It does not update itself: download the new file. `.deb` (Debian, Ubuntu, Mint) and `.rpm` (Fedora) packages may be offered as extra downloads; they install into `/opt/helium-client` and add a `helium-client` command. Otherwise extract the complete archive and run `./HeliumClient`. If you use a portable Windows or macOS ZIP, extract it completely before opening the executable or app.

Choose the Helium instance and press **Play**. Helium finds Minecraft Java Edition 26.4 and Java 25 or sets them up on first use. Existing prepared resources can be selected using `HORIZON_RESOURCES`. Microsoft sign-in uses Helium’s bundled public application ID. You can override it in **Connections** or through `HORIZON_MSA_CLIENT_ID`. The Versions page gets signed Helium game packages from [heliumversions](https://github.com/GxpixamoDev/heliumversions/releases).

Replay Studio needs FFmpeg and FFprobe on your PATH, with H.264 and AAC encoding enabled. Node.js is included with the desktop download. On Linux, the game needs a supported graphics driver, ALSA and libudev. The launcher also uses the X11/XCB, xkbcommon-x11, Wayland, Vulkan and fontconfig runtime libraries.

Helium 26.4 uses a new default game folder (`helium/game`). The native engine reads and writes Minecraft 26.4 saves (data version 5136). To bring over a 26.3 world, copy it into the new game folder. Helium can then upgrade the copy.

## Building

From `helium-main/`, run `bash helium/desktop/build-native` on the target OS with Rust 1.100.0. On Windows use a Visual Studio developer shell with Git Bash and set `RUSTFLAGS=-C target-feature=+crt-static`. On macOS use Xcode command line tools. On Ubuntu install the development packages for ALSA, libudev, Vulkan, fontconfig, Wayland, X11/XCB and xkbcommon-x11. Set `HORIZON_GAME_BUILD_ID` to the source revision when building from a source archive without Git metadata.

The script puts the native binaries in `native/`. On Linux run `bash helium/build-companion-linux` to build the portable Helium mod and its shared WebAssembly standard library. Copy `helium_companion.hmod` and `horizon-wasm-std.wasm` from `target/local-linux/` into each platform’s `native/` folder. All platforms must use artifacts from the same source revision.

To assemble a download locally, use Python 3.11+, Rust, Node.js and npm. Run `python helium/desktop/package.py NATIVE_OUTPUTS DOWNLOAD_DIRECTORY` from the `helium-main` folder on the target operating system. The native output directory layout matches the build workflow’s artifacts. macOS packaging uses Xcode command line tools and `pkgbuild`. Windows packaging uses Inno Setup 7. Set `ISCC` to its `ISCC.exe` path or add it to PATH.

## Download names and releases

Each workflow run publishes these artifacts: `HeliumClient-Windows-x64` (installer, zip and the other Windows files), `HeliumClient-Windows-x64-Standalone` (only `HeliumClient-Windows-x64.exe`, the launcher on its own; the full package stays the fallback), `HeliumClient-macOS-AppleSilicon`, `HeliumClient-macOS-Intel`, `HeliumClient-Linux-AppImage`, `HeliumClient-Linux-DEB`, `HeliumClient-Linux-RPM` and `HeliumClient-Linux-x64-Archive`. The Intel macOS build, `.deb` and `.rpm` do not fail the run if they fail.

To publish a development release, run **Helium development release** from the Actions tab with the ID of a successful **Helium desktop builds** run and a new tag. It creates a pre-release, never overwrites an existing tag and publishes nothing when a required package is missing. Share that release's link.

The Intel build downloads Node.js from nodejs.org and checks it against nodejs.org's own checksum list until its hash is pinned in `package.py` (the build log prints the hash).

## Licenses

Helium's original software is under MIT. The native game and launcher incorporate Horizon code under LGPL-3.0-or-later. The distribution includes the upstream license, its GPL supplement, third-party notices, the Helium MIT license and the Node.js license. Source for Helium and its Horizon changes is maintained at [GxpixamoDev/HeliumClient](https://github.com/GxpixamoDev/HeliumClient).


### App icons and player names

The installed app uses rounded Helium icons on Windows, Apple Silicon macOS and Linux x64. Lower **Video Settings → Resolution Scale** to reduce world rendering cost. Player names, shadows and the Helium mark use the display resolution.

In **PvP & HUD → General** or launcher **Client mods → Display mods**, Nick Hider can mask your own profile, other players, or both. In **Resource Packs**, nested folders appear in pack names. In **Helium Companion → Config**, enable world day, yaw and pitch, velocity, the build-height grid or the healing inventory counter.

Enable **Mumble positional audio** for voice with other Helium players using Mumble Link on the same server and dimension. Enable **WorldEdit selection outlines** in Client mods to see selections sent by a WorldEdit server.

## Launcher updates and uninstall

Choose **Update launcher** in the left sidebar. Helium checks its signed launcher feed, downloads the package for your system, and restarts when the launcher is idle. If the game is running, the update takes effect the next time you start the launcher. The game selected under Versions stays selected.

**Settings → Updates → Uninstall Helium and delete data** removes the desktop application, its saved accounts, launcher settings, caches, Helium worlds and instances. The launcher shows a confirmation before removal. External Minecraft installations and unrelated files in a portable installation are kept. Windows setup removes its Start menu shortcut and uninstall registry entry. macOS may ask for administrator access to remove the app and forget its installer receipt.

## Play without a purchase

Choose **Download free trial** on the sign-in or setup screen to get the official Minecraft Launcher for your computer. Sign in there with a free Microsoft account to try Java Edition for about 100 minutes. Online servers are unavailable in the trial. **Trial details** opens [Minecraft’s official trial page](https://www.minecraft.net/en-us/free-trial) with alternate downloads. The trial runs separately from Helium and keeps your selected profile and game version unchanged.

## Offline accounts

Choose **Sign in → Offline account (Cracked)** or use the player menu. Enter a name with 3–16 letters, numbers or underscores and select **Create account**. Switch players in the top bar and remove local profiles in **Settings → Account**. Press **Prepare & play**. Helium reuses existing game files. On a new computer, sign in when prompted with a Microsoft account that owns Minecraft Java Edition. Helium downloads and verifies the files, sets up Java if needed and starts the game with your offline name. No other launcher is needed. You can also choose the JAR of an existing Minecraft installation. Offline profiles work in singleplayer and on servers that accept offline players.

## Wardrove

Open **Wardrove** in the top bar. The page opens inside Helium. Click **Add classic skin** or **Add slim skin** for a 64×64 or legacy 64×32 skin, or **Add cape** for a 64×32 cape. You can also drop a PNG up to 64 KiB on the matching button. **Wear in Helium** saves the override for the selected profile. Home shows the player doll. Restart the game to wear the change. **Reset Helium skin** and **Reset Helium cape** restore the Minecraft appearance.

Signed-in owners can set their official skin or load and equip capes from their Minecraft account. Local profiles and offline players can use custom textures. The native Helium server exchanges those appearances directly with connected Helium players. On other servers the native client can discover appearances through the Helium network service. It retains a signed-in player's published appearance in memory for three minutes and refreshes it while they play. Local and offline profiles can publish and receive looks from that service under their offline-mode UUID; offline publications are not Mojang-verified. The active skin selection is stored on this device.
