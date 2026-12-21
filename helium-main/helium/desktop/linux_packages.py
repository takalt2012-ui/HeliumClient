"""Build the optional .deb and .rpm from the Linux archive that package.py produced.

Usage: linux_packages.py HeliumClient-linux-x64.tar.gz OUTPUT_DIRECTORY
The application is installed in /opt/helium-client with /usr/bin/helium-client pointing at it.
"""
import argparse
from pathlib import Path
import shutil
import subprocess
import tarfile
import tempfile

ROOT = Path(__file__).resolve().parents[2]
LAUNCHER_VERSION = "26.4.12"
DESKTOP = """[Desktop Entry]
Type=Application
Name=Helium Client
Comment=Minecraft: Java Edition launcher and client
Exec=helium-client
Icon=helium-client
Categories=Game;
Terminal=false
"""
DEB_DEPENDS = ("libxkbcommon-x11-0, libx11-xcb1, libasound2t64 | libasound2, libfontconfig1, "
               "libvulkan1, libwayland-client0, libudev1")
RPM_REQUIRES = ["libxkbcommon-x11", "libxcb", "alsa-lib", "fontconfig", "vulkan-loader", "libwayland-client", "systemd-libs"]


def stage(archive, tree):
    app = tree / "opt"
    app.mkdir(parents=True)
    with tarfile.open(archive) as tar:
        tar.extractall(app, filter="tar")
    (app / "HeliumClient").rename(app / "helium-client")
    (tree / "usr/bin").mkdir(parents=True)
    (tree / "usr/bin/helium-client").symlink_to("/opt/helium-client/HeliumClient")
    (tree / "usr/share/applications").mkdir(parents=True)
    (tree / "usr/share/applications/helium-client.desktop").write_text(DESKTOP)
    for size in (64, 256):
        icons = tree / f"usr/share/icons/hicolor/{size}x{size}/apps"
        icons.mkdir(parents=True)
        shutil.copy2(ROOT / f"helium/brand/icon-{size}.png", icons / "helium-client.png")


def deb(archive, output):
    with tempfile.TemporaryDirectory() as scratch:
        tree = Path(scratch) / "tree"
        stage(archive, tree)
        (tree / "DEBIAN").mkdir()
        (tree / "DEBIAN/control").write_text(
            f"Package: helium-client\nVersion: {LAUNCHER_VERSION}\nSection: games\nPriority: optional\n"
            f"Architecture: amd64\nDepends: {DEB_DEPENDS}\nMaintainer: Helium Client\n"
            "Description: Helium Client\n Minecraft: Java Edition launcher and client.\n")
        dest = output / "HeliumClient-Linux-amd64.deb"
        subprocess.run(["dpkg-deb", "--root-owner-group", "-Zxz", "--build", str(tree), str(dest)], check=True)
        return dest


def rpm(archive, output):
    with tempfile.TemporaryDirectory() as scratch:
        top = Path(scratch)
        tree = top / "tree"
        stage(archive, tree)
        spec = top / "helium-client.spec"
        spec.write_text(
            "Name: helium-client\n"
            f"Version: {LAUNCHER_VERSION}\nRelease: 1\nSummary: Helium Client\nLicense: MIT and LGPL-3.0-or-later\n"
            "BuildArch: x86_64\nAutoReqProv: no\n"
            + "".join(f"Requires: {name}\n" for name in RPM_REQUIRES)
            + "%description\nMinecraft: Java Edition launcher and client.\n"
            "%install\ncp -a %{_sourcedir}/tree/. %{buildroot}/\n"
            "%files\n/opt/helium-client\n/usr/bin/helium-client\n/usr/share/applications/helium-client.desktop\n"
            "/usr/share/icons/hicolor/64x64/apps/helium-client.png\n/usr/share/icons/hicolor/256x256/apps/helium-client.png\n")
        subprocess.run(["rpmbuild", "-bb", "--define", f"_topdir {top}/rpmbuild", "--define", f"_sourcedir {top}",
                        "--define", "_build_id_links none", "--define", "__os_install_post %{nil}",
                        "--define", "debug_package %{nil}", str(spec)], check=True)
        built, = (top / "rpmbuild/RPMS").rglob("*.rpm")
        dest = output / "HeliumClient-Linux-x86_64.rpm"
        shutil.copy2(built, dest)
        return dest


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("archive", type=Path)
    parser.add_argument("output", type=Path)
    parser.add_argument("--only", choices=["deb", "rpm"])
    args = parser.parse_args()
    args.output.mkdir(parents=True, exist_ok=True)
    for kind, build in (("deb", deb), ("rpm", rpm)):
        if args.only in (None, kind):
            print(build(args.archive.resolve(), args.output.resolve()))
