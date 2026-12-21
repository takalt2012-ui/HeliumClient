"""Assemble the native desktop download on a runner of the matching OS."""
import argparse
import gzip
import hashlib
import json
import os
from pathlib import Path
import platform
import plistlib
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
import urllib.request
import zipfile

ROOT = Path(__file__).resolve().parents[2]
VERSION = "26.4.9"  # Bundled game version, independent of the launcher.
LAUNCHER_VERSION = "26.4.12"
NODE = "24.24.0"
RUNTIMES = {
    ("Linux", "x86_64"): ("linux-x64.tar.xz", "e18f625c59096773a08eabc889e41a9b44a265478ca3ad36441b66f8216dde17"),
    ("Windows", "amd64"): ("win-x64.zip", "97cde0e6f2bfc44422cdb37ea507ca06f257b8bd70852ee532d44684e46561fc"),
    ("Darwin", "arm64"): ("darwin-arm64.tar.gz", "a729e07b7a04780eaf657544ab0a6d6c25a64a06f835cbc4caf50d9fe4126e14"),
    # Intel Macs. No hash is pinned yet: node_runtime() then checks the archive against the
    # SHASUMS256.txt that nodejs.org publishes for the same version, and prints the hash to pin.
    ("Darwin", "x86_64"): ("darwin-x64.tar.gz", None),
}

def platform_label(system, machine):
    """The platform name in download file names and in the launcher update feed."""
    if system == "Darwin":
        return "macos-arm64" if machine in ("arm64", "aarch64") else "macos-x64"
    return {"Windows": "windows-x64", "Linux": "linux-x64"}[system]

def copy(source, dest):
    dest.parent.mkdir(parents=True, exist_ok=True)
    shutil.copy2(source, dest)

def node_runtime(temp, dest, suffix):
    archive = temp / ("node-v" + NODE + "-" + suffix)
    urllib.request.urlretrieve("https://nodejs.org/dist/v" + NODE + "/" + archive.name, archive)
    expected = RUNTIMES[platform.system(), platform.machine().lower()][1]
    with archive.open("rb") as stream:
        actual = hashlib.file_digest(stream, "sha256").hexdigest()
    if expected is None:
        sums = temp / "SHASUMS256.txt"
        urllib.request.urlretrieve("https://nodejs.org/dist/v" + NODE + "/SHASUMS256.txt", sums)
        listed = {line.split()[1]: line.split()[0] for line in sums.read_text().splitlines() if len(line.split()) == 2}
        expected = listed[archive.name]
        print("Node.js " + archive.name + " is not pinned; pin sha256 " + actual)
    if actual != expected:
        raise RuntimeError("Node.js download failed checksum verification")
    windows = os.name == "nt"
    prefix = archive.name.split(".zip")[0] if windows else archive.name.split(".tar.")[0]
    binary = "node.exe" if windows else "bin/node"
    with (zipfile.ZipFile(archive) if windows else tarfile.open(archive)) as bundle:
        for entry, path in [(binary, dest / "bin" / Path(binary).name), ("LICENSE", dest / "LICENSES/Node-LICENSE")]:
            path.parent.mkdir(parents=True, exist_ok=True)
            key = prefix + "/" + entry
            with (bundle.open(key) if windows else bundle.extractfile(key)) as src, path.open("wb") as out:
                shutil.copyfileobj(src, out)
    (dest / "bin" / Path(binary).name).chmod(0o755)

def verify_windows_icon(executable, icon):
    import ctypes
    from ctypes import wintypes
    dll = ctypes.WinDLL("kernel32", use_last_error=True)
    dll.LoadLibraryExW.argtypes = [wintypes.LPCWSTR, wintypes.HANDLE, wintypes.DWORD]
    dll.LoadLibraryExW.restype = wintypes.HMODULE
    dll.FindResourceW.argtypes = [wintypes.HMODULE, ctypes.c_void_p, ctypes.c_void_p]
    dll.FindResourceW.restype = wintypes.HRSRC
    dll.LoadResource.argtypes = [wintypes.HMODULE, wintypes.HRSRC]
    dll.LoadResource.restype = wintypes.HGLOBAL
    dll.LockResource.argtypes = [wintypes.HGLOBAL]
    dll.LockResource.restype = ctypes.c_void_p
    dll.SizeofResource.argtypes = [wintypes.HMODULE, wintypes.HRSRC]
    dll.SizeofResource.restype = wintypes.DWORD
    dll.FreeLibrary.argtypes = [wintypes.HMODULE]
    module = dll.LoadLibraryExW(str(executable), None, 0x02)  # LOAD_LIBRARY_AS_DATAFILE
    if not module:
        raise ctypes.WinError(ctypes.get_last_error())
    def resource(number, kind):
        handle = dll.FindResourceW(module, number, kind)
        if not handle:
            raise ctypes.WinError(ctypes.get_last_error())
        size = dll.SizeofResource(module, handle)
        data = dll.LockResource(dll.LoadResource(module, handle))
        if not data or not size:
            raise RuntimeError(f"Could not read icon from {executable.name}")
        return ctypes.string_at(data, size)
    try:
        group = resource(1, 14)
        count, = struct.unpack_from("<H", group, 4)
        images = set()
        for i in range(count):
            image_id, = struct.unpack_from("<H", group, 6 + 14 * i + 12)
            images.add(resource(image_id, 3))
        expected = set()
        count, = struct.unpack_from("<H", icon, 4)
        for i in range(count):
            length, offset = struct.unpack_from("<II", icon, 6 + 16 * i + 8)
            expected.add(icon[offset:offset + length])
        if images != expected:
            raise RuntimeError(f"Unexpected embedded app icon in {executable.name}")
    finally:
        dll.FreeLibrary(module)


def verify_bundle(app):
    mac = platform.system() == "Darwin"
    ext = ".exe" if os.name == "nt" else ""
    entry = (app / "Contents/MacOS" if mac else app) / ("HeliumClient" + ext)
    bindir = (app / "Contents/Resources" if mac else app) / "bin"
    with tempfile.TemporaryDirectory() as home:
        env = dict(os.environ, HORIZON_LAUNCHER_HOME=str(Path(home) / "launcher"), HORIZON_HOME=str(Path(home) / "game"), XDG_DATA_HOME=home,
                   XDG_CONFIG_HOME=home, HORIZON_LAUNCHER_NO_SELF_UPDATE="1", HORIZON_NO_AUDIO="1",
                   HORIZON_LAUNCHER_DESKTOP=home, HORIZON_LAUNCHER_TRASH=home, HORIZON_LAUNCHER_CLIPBOARD=home)
        brand = ROOT / "helium/brand"
        if mac:
            with (app / "Contents/Info.plist").open("rb") as info:
                name = plistlib.load(info)["CFBundleIconFile"]
            if (bindir.parent / name).read_bytes() != (brand / "helium.icns").read_bytes():
                raise RuntimeError("macOS bundle references the wrong app icon")
        elif os.name == "nt":
            for binary in [entry, bindir / "helium-launcher-native.exe", bindir / "horizon-official.exe"]:
                verify_windows_icon(binary, (brand / "helium.ico").read_bytes())
        version = subprocess.check_output([str(entry), "--version"], cwd=home, env=env, timeout=60, text=True)
        if "helium" not in version.lower() or LAUNCHER_VERSION not in version:
            raise RuntimeError(f"Unexpected launcher version: {version!r}")
        for legacy in ("v0.2.97", "nightly-2026-11-10-abcdef0", "helium-local"):
            marker = Path(home) / "launcher/versions" / legacy / ".installed"
            marker.parent.mkdir(parents=True)
            marker.touch()

        if os.name != "nt":
            # Upgrade a preview-1 install, which registered the game as a symlink.
            previous = Path(home) / f"launcher/versions/helium-{VERSION}/horizon-client"
            previous.parent.mkdir(parents=True, exist_ok=True)
            previous.symlink_to(bindir / "horizon-official")

        registration = subprocess.check_output([str(entry), "--helium-feature-list"], cwd=home, env=env, timeout=60)
        keys = {item["key"] for item in json.loads(registration)}
        if not {"hudArmour", "systemRam", "compactHearts", "directionalSubtitles"}.issubset(keys):
            raise RuntimeError("The packaged native launcher is missing Helium settings from this release")
        for installed in [Path(home) / f"launcher/versions/helium-{VERSION}" / ("horizon-client" + ext),
                          Path(home) / "game/horizon-mods/helium_companion.hmod"]:
            if not installed.is_file():
                raise RuntimeError(f"First launch did not register {installed.name}")
        mod_list = Path(home) / "game/horizon-mods.txt"
        if "mod.helium_companion:true" not in mod_list.read_text().splitlines():
            raise RuntimeError("Zoom is unavailable in a fresh Helium profile")
        mod_list.write_text("mod.helium_companion:false\n")
        # The native runtime holds the marker beside the canonical game path while playing.
        registered = Path(home) / f"launcher/versions/helium-{VERSION}"
        for name in ["horizon-client", "horizon-server"]:
            executable = registered / (name + ext)
            if executable.resolve().parent != registered.resolve() or not (executable.resolve().parent / ".installed").is_file():
                raise RuntimeError(f"{name} cannot find the registered installation marker")
        listed = subprocess.check_output([str(entry), "--json", "versions", "--installed"], cwd=home, env=env, timeout=60)
        if mod_list.read_text() != "mod.helium_companion:false\n":
            raise RuntimeError("Restarting changed an existing mod preference")
        versions = json.loads(listed)
        if versions["installed"] != ["helium-" + VERSION] or versions["selected"] != "helium-" + VERSION:
            raise RuntimeError(f"Unexpected installed catalog: {versions}")
        local = subprocess.check_output([str(entry), "--json", "account", "local", "Alex"], cwd=home, env=env, timeout=60)
        profile = subprocess.check_output([str(entry), "--helium-skin-account"], cwd=home, env=env, timeout=60)
        if json.loads(local) != json.loads(profile) or json.loads(profile) != {
            "name": "Alex", "uuid": "36532b5ec4423dbba24cc7e55d0f979a", "online": False,
        }:
            raise RuntimeError("Offline login did not persist the selected Wardrove profile")
        api = json.loads(subprocess.check_output([str(bindir / ("horizon-official" + ext)), "--launch-api"], cwd=home, env=env, timeout=60))
        if (api["client"], api["minecraft"], api["client_version"]) != ("Helium", "26.4", VERSION):
            raise RuntimeError("The bundled game does not identify as the native Helium 26.4 release")
        if platform.system() == "Linux":
            subprocess.run([str(entry), "desktop-entry"], cwd=home, env=env, check=True, timeout=60)
            for size in [64, 256]:
                installed_icon = Path(home) / f"icons/hicolor/{size}x{size}/apps/helium-launcher.png"
                if installed_icon.read_bytes() != (brand / f"icon-{size}.png").read_bytes():
                    raise RuntimeError(f"Wrong Linux app icon at {size}px")

def game_archive(root, temp, system, ext):
    # The launcher installs a single top-level folder next to each version's prepared resources.
    game = temp / f"Helium-{VERSION}"
    game.mkdir()
    for source, target in [("horizon-official", "horizon-client"), ("horizon-prepare", "horizon-prepare"),
                           ("horizon-server", "horizon-server")]:
        copy(root / "bin" / (source + ext), game / (target + ext))
    for name in ["horizon-wasm-std.wasm", "helium_companion.hmod"]:
        copy(root / "bin" / name, game / name)
    for path in ("research-lock.json", "LICENSE", "THIRD_PARTY_NOTICES.md", "helium/LICENSE"):
        copy(root / path, game / path)
    for path in ("mods", "LICENSES"):
        shutil.copytree(root / path, game / path)
    if system == "Windows":
        for path in [root / "bin/dxcompiler.dll", *(root / "bin").glob("DXC-*.txt")]:
            copy(path, game / path.name)
    label = "linux-x86_64" if system == "Linux" else platform_label(system, platform.machine().lower())
    kind = "gztar" if system == "Linux" else "zip"
    return Path(shutil.make_archive(str(temp / ("helium-" + label)), kind, root_dir=temp, base_dir=game.name))

def windows_icon_resource(temp):
    compiler = os.environ.get("RC_PATH") or shutil.which("rc.exe")
    if not compiler:
        kits = Path(os.environ["ProgramFiles(x86)"]) / "Windows Kits/10/bin"
        installed = sorted((p for p in kits.glob("*/x64/rc.exe") if all(part.isdigit() for part in p.parents[1].name.split("."))),
                           key=lambda p: tuple(map(int, p.parents[1].name.split("."))))
        if not installed:
            raise RuntimeError("Install the Windows SDK resource compiler to embed the Helium icon")
        compiler = installed[-1]
    result = temp / "desktop.res"
    resource = temp / "desktop.rc"
    resource.write_text('1 ICON "helium.ico"\n', encoding="ascii")
    copy(ROOT / "helium/brand/helium.ico", temp / "helium.ico")
    subprocess.run([compiler, "/nologo", "/fo", result, resource], cwd=temp, check=True)
    return result


def windows_installer(app, temp):
    compiler = os.environ.get("ISCC") or shutil.which("ISCC.exe")
    if not compiler:
        raise RuntimeError("Set ISCC to the path of the Inno Setup compiler (ISCC.exe).")
    subprocess.run([compiler, f"/DPayload={app}", f"/DHeliumVersion={LAUNCHER_VERSION}", f"/O{temp}",
                    str(ROOT / "helium/desktop/installer.iss")], check=True)
    return temp / "HeliumClient-windows-x64-setup.exe"

def mac_installer(app, temp):
    subprocess.run(["codesign", "--verify", "--strict", str(app)], check=True)
    payload = temp / "payload"
    payload.mkdir()
    app.rename(payload / app.name)
    components = temp / "components.plist"
    with components.open("wb") as out:
        plistlib.dump([{"RootRelativeBundlePath": app.name, "BundleIsRelocatable": False,
                        "BundleHasStrictIdentifier": True, "BundleIsVersionChecked": True,
                        "BundleOverwriteAction": "upgrade"}], out)
    dest = temp / ("HeliumClient-" + platform_label("Darwin", platform.machine().lower()) + ".pkg")
    subprocess.run(["pkgbuild", "--root", str(payload), "--component-plist", str(components),
                    "--identifier", "click.playhelium.client", "--version", LAUNCHER_VERSION,
                    "--install-location", "/Applications", "--ownership", "recommended", str(dest)], check=True)
    return dest

def launcher_package(root, temp, label, ext):
    files = [root / "bin" / ("helium-launcher-native" + ext), root / "helium/platform.mjs"]
    files.extend(root / "helium/desktop" / name for name in ["runtime.mjs", "updates.mjs", "uninstall.mjs", "sessions.mjs"])
    for group in ["party", "launcher", "brand"]:
        files.extend(sorted(p for p in (root / "helium" / group).rglob("*") if p.is_file()))
    header = {"version":LAUNCHER_VERSION,"platform":label,"files":[[p.relative_to(root).as_posix(),p.stat().st_size] for p in files]}
    dest = temp / ("HeliumLauncher-" + label + ".gz")
    with gzip.open(dest,"wb",compresslevel=6) as archive:
        archive.write((json.dumps(header,separators=(",", ":")) + "\n").encode())
        for path in files:
            with path.open("rb") as src:
                shutil.copyfileobj(src,archive)
    return dest

def package(native, output):
    system = platform.system()
    suffix, _ = RUNTIMES[system, platform.machine().lower()]
    windows = system == "Windows"
    mac = system == "Darwin"
    ext = ".exe" if windows else ""
    label = platform_label(system, platform.machine().lower())
    output.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(dir=output) as scratch:
        temp = Path(scratch).resolve()
        app = temp / ("Helium Client.app" if mac else "HeliumClient")
        root = app / "Contents/Resources" if mac else app
        bindir = root / "bin"
        bindir.mkdir(parents=True)
        for name in ["horizon-official", "horizon-prepare", "horizon-server", "horizon-relay", "helium-party-link", "helium-launcher-native"]:
            dest = bindir / (name + ext)
            copy(native / dest.name, dest)
            dest.chmod(0o755)
        for name in ["horizon-wasm-std.wasm", "helium_companion.hmod"]:
            copy(native / name, bindir / name)
        (bindir / "replay-terrain-v2").touch()
        if windows:
            subprocess.run([sys.executable, str(ROOT / "tools/ci/fetch_dxc.py"), str(bindir)], check=True)
        for path in ["helium/brand", "helium/launcher", "helium/shaders", "helium/network", "helium/party", "LICENSES", "mods/horizon/src/test/java/dev/horizonlab/parity"]:
            shutil.copytree(ROOT / path, root / path, ignore=shutil.ignore_patterns("node_modules"))
        node_runtime(temp, root, suffix)
        for path in ["helium/desktop/start.mjs", "helium/desktop/runtime.mjs", "helium/desktop/updates.mjs", "helium/desktop/uninstall.mjs", "helium/desktop/sessions.mjs", "helium/platform.mjs", "helium/site/public/village.jpg", "helium/LICENSE", "research-lock.json", "LICENSE", "THIRD_PARTY_NOTICES.md"]:
            copy(ROOT / path, root / path)
        copy(ROOT / "helium/README.md", root / "README.md")
        copy(ROOT / "helium/desktop/README.md", root / "START-HERE.md")
        copy(ROOT / "helium/desktop/README.md", root / "helium/desktop/README.md")
        npm = shutil.which("npm.cmd" if windows else "npm")
        subprocess.run([npm, "ci", "--ignore-scripts", "--omit=dev", "--no-audit", "--no-fund"], cwd=root / "helium/party", check=True)
        entry = (app / "Contents/MacOS" if mac else app) / ("HeliumClient" + ext)
        entry.parent.mkdir(parents=True, exist_ok=True)
        # The Windows desktop entry shares the native launcher's console attachment module.
        rustc = ["rustc", "--edition=2021", "-C", "opt-level=s"]
        if windows:
            rustc += ["-C", f"link-arg={windows_icon_resource(temp)}"]
        subprocess.run([*rustc, str(ROOT / "helium/desktop/main.rs"), "-o", str(entry)], check=True)
        inventory = root / "helium/desktop/installed-files.json"
        manifest = [p.relative_to(root).as_posix() for p in root.rglob("*") if p.is_file()]
        inventory.write_text(json.dumps({"product":"click.playhelium.client","files":sorted(manifest + ["helium/desktop/installed-files.json"])}))
        if mac:
            copy(ROOT / "helium/brand/helium.icns", root / "Helium.icns")
            with (app / "Contents/Info.plist").open("wb") as out:
                plistlib.dump({"CFBundleName": "Helium Client", "CFBundleDisplayName": "Helium Client",
                               "CFBundleExecutable": "HeliumClient", "CFBundleIdentifier": "click.playhelium.client",
                               "CFBundleIconFile": "Helium.icns", "CFBundlePackageType": "APPL", "CFBundleVersion": LAUNCHER_VERSION, "CFBundleShortVersionString": LAUNCHER_VERSION,
                               "NSMicrophoneUsageDescription": "Helium uses the microphone for party voice when you enable it."}, out)
            subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
        verify_bundle(app)
        stem = "HeliumClient-" + label
        if windows:
            dest = Path(shutil.make_archive(str(temp / stem), "zip", root_dir=temp, base_dir=app.name))
        elif mac:
            dest = temp / (stem + ".zip")
            subprocess.run(["ditto", "-c", "-k", "--keepParent", "--norsrc", str(app), str(dest)], check=True)
        else:
            dest = temp / (stem + ".tar.gz")
            with tarfile.open(dest, "w:gz", compresslevel=6) as tar:
                tar.add(app, arcname=app.name)
        artifacts = [dest, game_archive(root, temp, system, ext), launcher_package(root, temp, label, ext)]
        if windows:
            artifacts.append(windows_installer(app, temp))
        if mac:
            artifacts.append(mac_installer(app, temp))
        for artifact in artifacts:
            artifact.replace(output / artifact.name)
            print(output / artifact.name)

if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("native", type=Path, help="Matching game, launcher, helper and Companion build outputs")
    parser.add_argument("output", type=Path, help="Directory for the finished archive")
    args = parser.parse_args()
    package(args.native.resolve(), args.output.resolve())
