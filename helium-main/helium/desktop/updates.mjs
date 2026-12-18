// SPDX-License-Identifier: MIT
import { createHash, createPublicKey, verify } from "node:crypto";
import {
  cp,
  lstat,
  mkdir,
  readdir,
  rename,
  rm,
  writeFile,
  mkdtemp,
  stat,
} from "node:fs/promises";
import { dirname, join, relative, sep } from "node:path";
import { gunzipSync } from "node:zlib";

export const bundled = "26.4.13";
const channel =
  "https://raw.githubusercontent.com/GxpixamoDev/heliumversions/main/launcher.json";
const key = createPublicKey({
  format: "der",
  type: "spki",
  key: Buffer.concat([
    Buffer.from("302a300506032b6570032100", "hex"),
    Buffer.from("fb6olB5exPxo+aEUGkTm6EECYZ+lpOKfVnAwAkKu+FA=", "base64"),
  ]),
});
export function release(envelope) {
  const bytes = Buffer.from(envelope.manifest, "base64");
  if (
    bytes.length > 8192 ||
    !verify(null, bytes, key, Buffer.from(envelope.signature, "base64"))
  )
    throw Error("Invalid launcher release signature.");
  const result = JSON.parse(bytes);
  if (
    !validVersion(result.version) ||
    !/^v\d+\.\d+\.\d+(?:-preview\.\d+)?$/.test(result.tag) ||
    result.tag.split("-")[0] !== "v" + result.version
  )
    throw Error("Invalid launcher release.");
  return result;
}
const platform = {
  linux: "linux-x64",
  win32: "windows-x64",
  darwin: process.arch === "arm64" ? "macos-arm64" : "macos-x64",
}[process.platform];
const native =
  "bin/helium-launcher-native" + (process.platform === "win32" ? ".exe" : "");
const runtimeFiles = ["runtime", "updates", "uninstall", "sessions"].map(
  (name) => "helium/desktop/" + name + ".mjs",
);
const limit = 160 * 1024 * 1024;
const validVersion = (s) =>
  typeof s === "string" && /^\d{1,5}\.\d{1,5}\.\d{1,5}$/.test(s);
function compare(a, b) {
  const x = a.split(".").map(Number),
    y = b.split(".").map(Number);
  return x[0] - y[0] || x[1] - y[1] || x[2] - y[2];
}
export async function active(home) {
  const dir = join(home, "launcher-updates");
  try {
    const versions = (await readdir(dir, { withFileTypes: true }))
      .filter(
        (e) =>
          e.isDirectory() &&
          validVersion(e.name) &&
          compare(e.name, bundled) > 0,
      )
      .map((e) => e.name)
      .sort((a, b) => compare(b, a));
    for (const v of versions) {
      try {
        const root = join(dir, v);
        if (
          (await stat(join(root, native))).isFile() &&
          (await stat(join(root, runtimeFiles[0]))).isFile()
        )
          return { v, root };
      } catch (e) {
        if (e.code !== "ENOENT") throw e;
      }
    }
  } catch (e) {
    if (e.code !== "ENOENT") throw e;
  }
  return { v: bundled, root: null };
}
export function unpack(bytes, version) {
  const raw = gunzipSync(bytes, { maxOutputLength: limit });
  const split = raw.indexOf(10);
  if (split < 1 || split > 256 * 1024) throw Error("Invalid launcher header.");
  const header = JSON.parse(raw.subarray(0, split).toString());
  if (
    header.version !== version ||
    header.platform !== platform ||
    !Array.isArray(header.files)
  )
    throw Error("Wrong launcher package.");
  const files = new Map();
  let pos = split + 1;
  for (const [name, size] of header.files) {
    if (
      typeof name !== "string" ||
      !(
        name === native ||
        runtimeFiles.includes(name) ||
        /^helium\/(party|launcher|brand)\//.test(name) ||
        name === "helium/platform.mjs"
      ) ||
      name
        .split("/")
        .some((p) => !/^[-.\w]+$/.test(p) || p === "." || p === "..") ||
      files.has(name) ||
      !Number.isSafeInteger(size) ||
      size < 0 ||
      pos + size > raw.length
    )
      throw Error("Invalid launcher file.");
    files.set(name, raw.subarray(pos, pos + size));
    pos += size;
  }
  if (
    pos !== raw.length ||
    !files.has(native) ||
    !runtimeFiles.every((file) => files.has(file)) ||
    !files.has("helium/party/start.mjs")
  )
    throw Error("Incomplete launcher package.");
  return files;
}
async function directory(path) {
  try {
    return (await lstat(path)).isDirectory();
  } catch (e) {
    if (e.code !== "ENOENT") throw e;
    return false;
  }
}

// A one-time safety copy travels with the locally staged update. Only copy
// Wardrove's own regular files, never links, credentials, or other user data.
const pending = ".wardrove-restore";
export async function stageWardrove(home, stage) {
  const library = join(home, "helium-skins");
  if (!(await directory(library))) return;
  await cp(library, join(stage, pending), {
    recursive: true,
    filter: async (path) => {
      const name = relative(library, path).split(sep).join("/");
      const info = await lstat(path);
      if (info.isDirectory())
        return name === "" || /^wearing(\/(local|[a-f0-9]{32}))?$/.test(name);
      return (
        info.isFile() &&
        info.size <= 96 * 1024 &&
        (/^[a-f0-9]{64}\.(json|png)$/.test(name) ||
          /^wearing\/(local|[a-f0-9]{32})\/(skin|cape|\.imported-legacy)$/.test(name))
      );
    },
  });
}

// Never roll back a later selection or resurrect an intentional reset. Restore
// only if the library itself disappeared across the launcher handoff.
export async function finishWardroveUpdate(home) {
  const backup = join(home, "launcher-updates", bundled, pending);
  if (!(await directory(backup))) return;
  const library = join(home, "helium-skins");
  if (await directory(library)) {
    await rm(backup, { recursive: true, force: true });
  } else {
    try {
      await rename(backup, library);
    } catch (e) {
      if (!(await directory(library))) throw e;
    }
  }
}

export async function update(home) {
  const current = await active(home);
  const res = await fetch(channel, {
    signal: AbortSignal.timeout(20000),
    cache: "no-store",
  });
  if (!res.ok)
    throw Error(
      "Could not check for launcher updates (HTTP " + res.status + ").",
    );
  const latest = release(await res.json());
  if (compare(latest.version, current.v) <= 0) return false;
  const name = "HeliumLauncher-" + platform + ".gz",
    v = latest.version,
    tag = latest.tag;
  const asset = latest.assets[name];
  if (
    !/^sha256:[0-9a-f]{64}$/.test(asset.digest) ||
    !Number.isSafeInteger(asset.size) ||
    asset.size < 1 ||
    asset.size > limit
  )
    throw Error("Invalid release metadata.");
  const response = await fetch(
    "https://github.com/GxpixamoDev/HeliumClient/releases/download/" +
      tag +
      "/" +
      name,
    { signal: AbortSignal.timeout(180000) },
  );
  if (!response.ok) throw Error("Launcher download failed.");
  const parts = [];
  let count = 0;
  for await (const chunk of response.body) {
    count += chunk.length;
    if (count > asset.size) throw Error("Invalid download length.");
    parts.push(chunk);
  }
  const data = Buffer.concat(parts);
  if (
    count !== asset.size ||
    "sha256:" + createHash("sha256").update(data).digest("hex") !== asset.digest
  )
    throw Error("Launcher checksum mismatch.");
  const files = unpack(data, v),
    dir = join(home, "launcher-updates");
  await mkdir(dir, { recursive: true, mode: 0o700 });
  const stage = await mkdtemp(join(dir, "stage-"));
  try {
    for (const [file, bytes] of files) {
      const path = join(stage, file);
      await mkdir(dirname(path), { recursive: true });
      await writeFile(path, bytes, {
        flag: "wx",
        mode: file === native ? 0o755 : 0o600,
      });
    }
    await stageWardrove(home, stage);
    try {
      await rename(stage, join(dir, v));
    } catch (e) {
      if (
        !["EEXIST", "ENOTEMPTY", "EPERM"].includes(e.code) ||
        !(await stat(join(dir, v, native))).isFile()
      )
        throw e;
    }
    return true;
  } finally {
    await rm(stage, { recursive: true, force: true });
  }
}
