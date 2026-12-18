import test from "node:test";
import assert from "node:assert/strict";
import {
  mkdir,
  mkdtemp,
  writeFile,
  readFile,
  symlink,
  rm,
  stat,
} from "node:fs/promises";
import { join } from "node:path";
import { tmpdir } from "node:os";
import { gzipSync } from "node:zlib";
import { createServer } from "node:http";
import { eraseData, erasePackage } from "./uninstall.mjs";
import { active, bundled, unpack, release, stageWardrove, finishWardroveUpdate } from "./updates.mjs";
import { appearanceService, validLook } from "../party/wardrove-service.mjs";

const native =
  "bin/helium-launcher-native" + (process.platform === "win32" ? ".exe" : "");
const platform = {
  linux: "linux-x64",
  darwin: process.arch === "arm64" ? "macos-arm64" : "macos-x64",
  win32: "windows-x64",
}[process.platform];
function pkg(files, version = "26.4.20") {
  const header = {
    version,
    platform,
    files: files.map(([name, buf]) => [name, buf.length]),
  };
  return gzipSync(
    Buffer.concat([
      Buffer.from(JSON.stringify(header) + "\n"),
      ...files.map(([, buf]) => buf),
    ]),
  );
}
async function temp(t) {
  const dir = await mkdtemp(join(tmpdir(), "helium-desktop-test-"));
  t.after(() => rm(dir, { recursive: true, force: true }));
  return dir;
}
test("launcher payload excludes the game, checks its version and cannot escape staging", async (t) => {
  const files = [
    [native, Buffer.from("launcher")],
    ...["runtime", "updates", "uninstall", "sessions"].map((n) => [
      "helium/desktop/" + n + ".mjs",
      Buffer.from("runtime"),
    ]),
    ["helium/party/start.mjs", Buffer.from("sidecar")],
  ];
  assert.equal(
    unpack(pkg(files), "26.4.20").get(native).toString(),
    "launcher",
  );
  for (const name of [
    "bin/horizon-official",
    "helium/party/../bad",
    "helium/party/C:/outside",
    native,
  ]) {
    assert.throws(() =>
      unpack(pkg([...files, [name, Buffer.alloc(0)]]), "26.4.20"),
    );
  }
  assert.throws(() => unpack(pkg(files), bundled));
  assert.throws(() => release({ manifest: "e30=", signature: "AA==" }));
  const home = await temp(t);
  const data = join(home, "versions", "test-game");
  await mkdir(data, { recursive: true });
  await writeFile(join(data, ".installed"), "original");
  assert.equal((await active(home)).v, bundled);
  for (const version of ["26.4.20", "26.4.21"]) {
    let dir = join(home, "launcher-updates", version, "bin");
    await mkdir(dir, { recursive: true });
    await writeFile(join(home, "launcher-updates", version, native), "native");
    const scripts = join(home, "launcher-updates", version, "helium/desktop");
    await mkdir(scripts, { recursive: true });
    await writeFile(join(scripts, "runtime.mjs"), "runtime");
  }
  await mkdir(join(home, "launcher-updates", "26.4.22"));
  assert.equal((await active(home)).v, "26.4.21");
  assert.equal(await readFile(join(data, ".installed"), "utf8"), "original");
});
test("updating restores a lost Wardrove library and keeps newer choices and resets", async (t) => {
  const home = await temp(t);
  const library = join(home, "helium-skins");
  const stage = join(home, "launcher-updates", bundled);
  const player = join(library, "wearing", "a".repeat(32));
  const texture = join(library, "c".repeat(64) + ".json");
  await mkdir(player, { recursive: true });
  await mkdir(stage, { recursive: true });
  await writeFile(texture, "saved artwork");
  await writeFile(join(player, "skin"), "slim");
  await writeFile(join(player, "cape"), "custom");
  await writeFile(join(library, "unrelated"), "private");
  await stageWardrove(home, stage);
  await rm(library, { recursive: true });
  await finishWardroveUpdate(home);
  assert.equal(await readFile(texture, "utf8"), "saved artwork");
  assert.equal(await readFile(join(player, "skin"), "utf8"), "slim");
  assert.equal(await readFile(join(player, "cape"), "utf8"), "custom");
  await assert.rejects(stat(join(library, "unrelated")), { code: "ENOENT" });
  await stageWardrove(home, stage);
  await writeFile(join(player, "skin"), "classic");
  await rm(join(player, "cape"));
  await finishWardroveUpdate(home);
  await finishWardroveUpdate(home);
  assert.equal(await readFile(join(player, "skin"), "utf8"), "classic");
  await assert.rejects(stat(join(player, "cape")), { code: "ENOENT" });
});

test("uninstall removes owned files and keeps shared Minecraft and unrelated portable files", async (t) => {
  const home = await temp(t),
    data = join(home, "data"),
    config = join(home, "config"),
    cache = join(home, "cache");
  const owned = [
    join(data, "helium-launcher"),
    join(data, "helium/game"),
    join(config, "helium-launcher"),
    join(cache, "helium-launcher"),
  ];
  for (const dir of [
    ...owned,
    join(data, "minecraft/saves"),
    join(home, "external"),
  ]) {
    await mkdir(dir, { recursive: true });
    await writeFile(join(dir, "sentinel"), "keep");
  }
  if (process.platform !== "win32")
    await symlink(join(data, "minecraft"), join(owned[0], "linked-minecraft"));
  await eraseData({ data, config, cache, extra: [join(home, "external")] });
  for (const dir of owned) await assert.rejects(stat(dir), { code: "ENOENT" });
  assert.equal(
    await readFile(join(data, "minecraft/saves/sentinel"), "utf8"),
    "keep",
  );
  assert.equal(await readFile(join(home, "external/sentinel"), "utf8"), "keep");
  const app = join(home, "portable");
  await mkdir(join(app, "bin"), { recursive: true });
  await writeFile(join(app, "bin", "launcher"), "");
  await writeFile(join(app, "other"), "keep");
  await erasePackage(app, ["bin/launcher"]);
  assert.equal(await readFile(join(app, "other"), "utf8"), "keep");
  await assert.rejects(erasePackage(app, ["../external/sentinel"]));
});
test("appearance directory binds publication to a verified player and sends only requested looks", async (t) => {
  const uuid = "a".repeat(32),
    look = Buffer.alloc(1 + 8192);
  look[0] = 2;
  look[9] = 120;
  const handle = appearanceService(async (name, challenge) => {
    assert.equal(name, "Player");
    assert.match(challenge, /^helook[0-9a-f]{32}$/);
    return { uuid };
  });
  const server = createServer((req, res) => void handle(req, res, "client"));
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => server.close());
  const origin = "http://127.0.0.1:" + server.address().port;
  const challenge = await (
    await fetch(origin + "/wardrove/challenge", { method: "POST" })
  ).text();
  const put = () =>
    fetch(origin + "/wardrove/look", {
      method: "PUT",
      headers: { "x-helium-challenge": challenge, "x-helium-player": "Player" },
      body: look,
    });
  assert.equal((await put()).status, 204);
  assert.equal((await put()).status, 403);
  const result = Buffer.from(
    await (await fetch(origin + "/wardrove/nearby/" + uuid)).arrayBuffer(),
  );
  assert.equal(result.subarray(0, 16).toString("hex"), uuid);
  assert.equal(result.readUInt16BE(16), look.length);
  assert.deepEqual(result.subarray(18), look);
  assert.equal(
    (
      await (
        await fetch(origin + "/wardrove/nearby/" + "b".repeat(32))
      ).arrayBuffer()
    ).byteLength,
    0,
  );
  assert.equal(validLook(Buffer.alloc(33000)), false);
});

test("appearance directory publishes offline looks under their offline UUID without asking Mojang", async (t) => {
  const look = Buffer.alloc(1 + 64 * 64 * 4);
  look[0] = 1;
  look[17] = 42;
  let verifyCalls = 0;
  const handle = appearanceService(async () => {
    verifyCalls++;
    throw new Error("offline publication must not ask Mojang");
  });
  const server = createServer((req, res) => void handle(req, res, "client"));
  await new Promise((resolve) => server.listen(0, "127.0.0.1", resolve));
  t.after(() => server.close());
  const origin = "http://127.0.0.1:" + server.address().port;
  const challenge = await (
    await fetch(origin + "/wardrove/challenge", { method: "POST" })
  ).text();
  const put = () =>
    fetch(origin + "/wardrove/offline/look", {
      method: "PUT",
      headers: {
        "x-helium-challenge": challenge,
        "x-helium-player": "Offline_Player",
      },
      body: look,
    });
  const offlineUuid = "4a62092611e93917998bc4551e3de872";
  assert.equal((await put()).status, 204);
  assert.equal(verifyCalls, 0);
  assert.equal((await put()).status, 403);
  const result = Buffer.from(
    await (
      await fetch(origin + "/wardrove/nearby/" + offlineUuid)
    ).arrayBuffer(),
  );
  assert.equal(result.subarray(0, 16).toString("hex"), offlineUuid);
  assert.equal(result.readUInt16BE(16), look.length);
  assert.deepEqual(result.subarray(18), look);
  assert.equal(
    (
      await (
        await fetch(origin + "/wardrove/nearby/" + "b".repeat(32))
      ).arrayBuffer()
    ).byteLength,
    0,
  );
  const verifiedChallenge = await (
    await fetch(origin + "/wardrove/challenge", { method: "POST" })
  ).text();
  assert.equal(
    (
      await fetch(origin + "/wardrove/look", {
        method: "PUT",
        headers: {
          "x-helium-challenge": verifiedChallenge,
          "x-helium-player": "Notch",
        },
        body: look,
      })
    ).status,
    403,
  );
  assert.equal(verifyCalls, 1);
  assert.equal(
    (
      await (
        await fetch(
          origin + "/wardrove/nearby/" + "b50ad385829d3141a2167e7d7539ba7f",
        )
      ).arrayBuffer()
    ).byteLength,
    0,
  );
});
