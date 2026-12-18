"""Create the signed launcher-only channel from the published desktop release metadata."""
import argparse
import base64
import json
from pathlib import Path
import re
import subprocess
import tempfile

def build(tag, public_key, signing_key):
    match = re.fullmatch(r"v(\d+\.\d+\.\d+)(?:-preview\.\d+)?", tag)
    if not match:
        raise ValueError("Invalid Helium desktop tag")
    release = json.loads(subprocess.check_output([
        "gh", "release", "view", tag, "--repo", "GxpixamoDev/HeliumClient",
        "--json", "isDraft,assets,tagName",
    ]))
    if release["isDraft"] or release["tagName"] != tag:
        raise ValueError("Publish the desktop release before signing it")
    metadata = {a["name"]: a for a in release["assets"]}
    checks = subprocess.check_output([
        "gh", "release", "download", tag, "--repo", "GxpixamoDev/HeliumClient",
        "--pattern", "SHA256SUMS", "--output", "-",
    ], text=True)
    digests = {name: digest for digest, name in (line.split() for line in checks.splitlines())}
    files = {}
    for platform in ["linux-x64", "windows-x64", "macos-arm64", "macos-x64"]:
        name = f"HeliumLauncher-{platform}.gz"
        asset = metadata[name]
        if not re.fullmatch(r"[0-9a-f]{64}", digests[name]) or asset["digest"] != "sha256:" + digests[name]:
            raise ValueError(f"Release digest mismatch for {name}")
        files[name] = {"size": asset["size"], "digest": asset["digest"]}
    payload = json.dumps({"version": match[1], "tag": tag, "assets": files}, separators=(",", ":")).encode()
    public = subprocess.check_output(["openssl", "pkey", "-in", signing_key, "-pubout", "-outform", "DER"])
    if public != bytes.fromhex("302a300506032b6570032100") + base64.b64decode(public_key.read_bytes()):
        raise ValueError("The signing key does not match the Helium release key")
    with tempfile.TemporaryDirectory() as temp:
        message = Path(temp) / "manifest"
        message.write_bytes(payload)
        signature = subprocess.check_output(["openssl", "pkeyutl", "-sign", "-rawin", "-inkey", signing_key, "-in", message])
    return {"manifest": base64.b64encode(payload).decode(), "signature": base64.b64encode(signature).decode()}

if __name__ == "__main__":
    args = argparse.ArgumentParser()
    args.add_argument("tag")
    args.add_argument("release_feed", type=Path)
    args.add_argument("signing_key", type=Path)
    options = args.parse_args()
    channel = build(options.tag, options.release_feed / "release-key.pub", options.signing_key)
    destination = options.release_feed / "launcher.json"
    temporary = destination.with_suffix(".tmp")
    temporary.write_text(json.dumps(channel, indent=2) + "\n")
    temporary.replace(destination)
