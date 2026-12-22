"""Downloads a link-shared Google Drive folder and packs all of it into a ZIP, then verifies it."""

import hashlib
import html
import re
import sys
import time
import urllib.request
import zipfile
from pathlib import Path

# Classes found only in Mojang's own game and server JARs, which may not be redistributed.
MOJANG_CLASSES = {
    "net/minecraft/client/main/Main.class",
    "net/minecraft/server/Main.class",
    "net/minecraft/server/MinecraftServer.class",
    "net/minecraft/bundler/Main.class",
}


def fetch(url):
    for attempt in range(4):
        try:
            return urllib.request.urlopen(url, timeout=120)
        except OSError:
            if attempt == 3:
                raise
            time.sleep(5 * (attempt + 1))


def safe_name(name):
    name = re.sub(r'[\x00-\x1f/\\<>:"|?*]', "_", name)
    return "_" if name in ("", ".", "..") else name


def listing(folder_id):
    page = fetch(f"https://drive.google.com/embeddedfolderview?id={folder_id}").read().decode()
    if "flip-entries" not in page:
        sys.exit("Drive did not list the folder: share it with 'Anyone with the link'.")
    for chunk in page.split('id="entry-')[1:]:
        entry_id = chunk.split('"', 1)[0]
        href = re.search(r'href="([^"]*)"', chunk).group(1)
        name = html.unescape(re.search(r'class="flip-entry-title">([^<]*)<', chunk).group(1))
        if "/folders/" in href:
            yield entry_id, name, True
        elif href.startswith("https://drive.google.com/file/"):
            yield entry_id, name, False
        else:
            sys.exit(f"{name} is a Google Docs file or shortcut and cannot be downloaded as is.")


def download(folder_id, directory, depth=0):
    if depth > 16:
        sys.exit("The folder is nested too deeply.")
    directory.mkdir(parents=True, exist_ok=True)
    for entry_id, name, is_folder in listing(folder_id):
        path = directory / safe_name(name)
        if path.exists():
            sys.exit(f"Two entries are both named {path}: rename one.")
        if is_folder:
            download(entry_id, path, depth + 1)
            continue
        lower = [part.lower() for part in path.parts]
        if len(lower) > 2 and lower[-3] == "versions" and lower[-1] == lower[-2] + ".jar":
            sys.exit(f"{path} is an installed Minecraft version. Not publishing: share only the mod.")
        url = f"https://drive.usercontent.google.com/download?id={entry_id}&export=download&confirm=t"
        with fetch(url) as response, path.open("wb") as out:
            if response.headers.get_content_type() == "text/html" and path.suffix.lower() not in (".html", ".htm"):
                sys.exit(f"Drive sent a web page instead of {path} (sharing or download quota).")
            while chunk := response.read(1 << 20):
                out.write(chunk)


def check_jar(path):
    with zipfile.ZipFile(path) as jar:
        if jar.testzip():
            sys.exit(f"{path} is corrupted.")
        if MOJANG_CLASSES & set(jar.namelist()):
            sys.exit(f"{path} is Minecraft's own game JAR. Not publishing: remove it from the folder.")


def digest(stream):
    result = hashlib.sha256()
    while chunk := stream.read(1 << 20):
        result.update(chunk)
    return result.hexdigest()


def pack(root, target):
    paths = sorted(root.rglob("*"))
    files = [p for p in paths if p.is_file()]
    jars = [p for p in files if p.suffix.lower() == ".jar"]
    if not jars:
        sys.exit("No JAR in the folder.")
    for path in files:
        relative = path.relative_to(root).as_posix().lower()
        if "assets/objects/" in relative or "assets/indexes/" in relative:
            sys.exit(f"{path} is one of Minecraft's own assets. Not publishing: remove the assets folder.")
        if path.name.lower().startswith(("launcher_accounts", "accounts.json", "launcher_msa_credentials")):
            sys.exit(f"{path} can hold sign-in tokens. Not publishing: remove it from the folder.")
    for jar in jars:
        check_jar(jar)
    with zipfile.ZipFile(target, "w", zipfile.ZIP_DEFLATED) as archive:
        for path in paths:
            archive.write(path, f"{root.name}/{path.relative_to(root).as_posix()}")
    with zipfile.ZipFile(target) as archive:
        if archive.testzip():
            sys.exit("The ZIP is corrupted.")
        packed = {i.filename for i in archive.infolist() if not i.is_dir()}
        if packed != {f"{root.name}/{p.relative_to(root).as_posix()}" for p in files}:
            sys.exit("The ZIP does not hold exactly the downloaded files.")
        for path in files:
            name = f"{root.name}/{path.relative_to(root).as_posix()}"
            with path.open("rb") as disk, archive.open(name) as zipped:
                if digest(disk) != digest(zipped):
                    sys.exit(f"{name} differs inside the ZIP.")
            print(f"{path.stat().st_size:>12}  {name}")
    print(f"Verified {len(files)} files ({len(jars)} JAR), ZIP {target.stat().st_size} bytes")


if __name__ == "__main__":
    folder, root, target = sys.argv[1], Path(sys.argv[2]), Path(sys.argv[3])
    download(folder, root)
    pack(root, target)
