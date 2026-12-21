import assert from "node:assert/strict";
import { createHash } from "node:crypto";
import test from "node:test";
import { appearanceService, validLook } from "./wardrove-service.mjs";

const SKIN = 64 * 64 * 4;
const CAPE = 64 * 32 * 4;
const PEER = "203.0.113.7";
const offlineId = (name) => {
  const id = createHash("md5").update("OfflinePlayer:" + name).digest();
  id[6] = (id[6] & 15) | 48;
  id[8] = (id[8] & 63) | 128;
  return id.toString("hex");
};
const look = (fill, flags = 1) => {
  const data = Buffer.alloc(1 + (flags & 1 ? SKIN : 0) + (flags & 2 ? CAPE : 0), fill);
  data[0] = flags;
  return data;
};
// A stand-in for Mojang's hasJoined: the "account" proves it holds the challenge.
const accounts = { Alex: "a".repeat(32), Steve: "b".repeat(32) };
const verify = async (name) => {
  if (!accounts[name]) throw Error("Minecraft account lookup failed");
  return { uuid: accounts[name], name };
};

function setup() {
  const handle = appearanceService(verify);
  const call = async (method, url, { headers = {}, body = [], peer = PEER } = {}) => {
    const req = Object.assign((async function* () { for (const part of body) yield part; })(), {
      method, url, headers,
    });
    const out = { status: 0, body: Buffer.alloc(0) };
    const res = {
      headersSent: false,
      setHeader() {},
      writeHead(status) { out.status = status; this.headersSent = true; },
      end(value = "") { out.body = Buffer.from(value); },
    };
    await handle(req, res, peer);
    return out;
  };
  const challenge = async (peer = PEER) => (await call("POST", "/wardrove/challenge", { peer })).body.toString();
  const put = async (path, name, bytes, { visible, peer = PEER } = {}) => {
    const key = await challenge(peer);
    const headers = { "x-helium-challenge": key, "x-helium-player": name };
    if (visible !== undefined) headers["x-helium-visible"] = visible;
    return call("PUT", path, { headers, body: bytes.length ? [bytes] : [], peer });
  };
  const nearby = async (ids) => {
    const { status, body } = await call("GET", "/wardrove/nearby/" + ids.join(","));
    assert.equal(status, 200);
    const found = new Map();
    for (let rest = body; rest.length; ) {
      const length = rest.readUInt16BE(16);
      found.set(rest.subarray(0, 16).toString("hex"), rest.subarray(18, 18 + length));
      rest = rest.subarray(18 + length);
    }
    return found;
  };
  const present = async (ids) => {
    const { status, body } = await call("GET", "/wardrove/present/" + ids.join(","));
    assert.equal(status, 200);
    const found = [];
    for (let at = 0; at < body.length; at += 16) found.push(body.subarray(at, at + 16).toString("hex"));
    return found.sort();
  };
  return { put, nearby, present, challenge, call };
}

test("look sizes and flags", () => {
  assert.ok(validLook(look(1, 1)) && validLook(look(1, 2)) && validLook(look(1, 3)));
  assert.ok(validLook(look(1, 5)), "slim skin");
  assert.ok(!validLook(look(1, 4)), "slim without a skin");
  assert.ok(!validLook(look(1, 0)) && !validLook(look(1, 8)));
  assert.ok(!validLook(Buffer.concat([look(1, 1), Buffer.from([0])])));
});

test("a challenge works once, for the address that asked", async () => {
  const s = setup();
  const key = await s.challenge();
  const headers = { "x-helium-challenge": key, "x-helium-player": "Alex" };
  assert.equal((await s.call("PUT", "/wardrove/offline/look", { headers, body: [look(1)], peer: "198.51.100.9" })).status, 403);
  // Another address using the key burned nothing: it is still the asker's.
  assert.equal((await s.call("PUT", "/wardrove/offline/look", { headers, body: [look(1)] })).status, 204);
  assert.equal((await s.call("PUT", "/wardrove/offline/look", { headers, body: [look(1)] })).status, 403, "replayed");
});

test("a verified account is found under its real and its offline UUID", async () => {
  const s = setup();
  assert.equal((await s.put("/wardrove/look", "Alex", look(7, 3))).status, 204);
  const found = await s.nearby([accounts.Alex, offlineId("Alex")]);
  assert.equal(found.size, 2);
  for (const data of found.values()) assert.ok(data.equals(look(7, 3)));
});

test("an unverified offline name cannot overwrite a verified account", async () => {
  const s = setup();
  await s.put("/wardrove/look", "Alex", look(1));
  assert.equal((await s.put("/wardrove/offline/look", "Alex", look(9))).status, 409);
  assert.ok((await s.nearby([offlineId("Alex")])).get(offlineId("Alex")).equals(look(1)));
});

test("offline profiles share looks and may update their own", async () => {
  const s = setup();
  assert.equal((await s.put("/wardrove/offline/look", "Local_1", look(2))).status, 204);
  assert.equal((await s.put("/wardrove/offline/look", "Local_1", look(3))).status, 204);
  assert.ok((await s.nearby([offlineId("Local_1")])).get(offlineId("Local_1")).equals(look(3)));
  // A different name is a different UUID: nothing leaks between players.
  assert.equal((await s.nearby([offlineId("Local_2")])).size, 0);
});

test("a verified account replaces an offline claim of the same name", async () => {
  const s = setup();
  await s.put("/wardrove/offline/look", "Steve", look(4));
  await s.put("/wardrove/look", "Steve", look(5));
  assert.ok((await s.nearby([offlineId("Steve")])).get(offlineId("Steve")).equals(look(5)));
});

test("a name Mojang does not confirm publishes nothing on the verified route", async () => {
  const s = setup();
  assert.equal((await s.put("/wardrove/look", "Mallory", look(1))).status, 403);
  assert.equal((await s.nearby([offlineId("Mallory")])).size, 0);
});

test("bad uploads are refused: size, shape, name and header", async () => {
  const s = setup();
  assert.equal((await s.put("/wardrove/offline/look", "Local_1", look(1).subarray(0, 100))).status, 400);
  assert.equal((await s.put("/wardrove/offline/look", "Local_1", Buffer.alloc(SKIN + CAPE + 2, 1))).status, 413);
  assert.equal((await s.put("/wardrove/offline/look", "bad name!", look(1))).status, 403);
  assert.equal((await s.put("/wardrove/offline/look", "Local_1", look(1), { visible: "yes" })).status, 400);
  assert.equal((await s.nearby([offlineId("Local_1")])).size, 0);
});

test("presence needs no skin and never shows up as an appearance", async () => {
  const s = setup();
  const id = offlineId("Plain_1");
  assert.deepEqual(await s.present([id]), []);
  assert.equal((await s.put("/wardrove/offline/look", "Plain_1", Buffer.alloc(0))).status, 204);
  assert.deepEqual(await s.present([id]), [id]);
  // Old clients read /nearby and fail on a record they cannot parse: it must not be listed.
  assert.equal((await s.nearby([id])).size, 0);
});

test("a custom skin alone does not make someone visible when they opted out", async () => {
  const s = setup();
  const id = offlineId("Shy_1");
  assert.equal((await s.put("/wardrove/offline/look", "Shy_1", look(6), { visible: "0" })).status, 204);
  assert.ok((await s.nearby([id])).has(id), "the appearance is still shared");
  assert.deepEqual(await s.present([id]), [], "but no Helium identification");
});

test("opting out removes a presence-only record and keeps the textures of a look", async () => {
  const s = setup();
  const plain = offlineId("Plain_2"), dressed = offlineId("Dressed_1");
  await s.put("/wardrove/offline/look", "Plain_2", Buffer.alloc(0));
  await s.put("/wardrove/offline/look", "Plain_2", Buffer.alloc(0), { visible: "0" });
  assert.deepEqual(await s.present([plain]), []);
  await s.put("/wardrove/offline/look", "Dressed_1", look(8));
  await s.put("/wardrove/offline/look", "Dressed_1", Buffer.alloc(0));
  assert.ok((await s.nearby([dressed])).get(dressed).equals(look(8)), "presence refresh keeps the skin");
  assert.deepEqual(await s.present([dressed]), [dressed]);
});

test("present lists only ids that were asked for, at most 64, as hex", async () => {
  const s = setup();
  await s.put("/wardrove/offline/look", "Local_1", Buffer.alloc(0));
  const ids = Array.from({ length: 65 }, (_, i) => String(i).padStart(32, "0"));
  assert.equal((await s.call("GET", "/wardrove/present/" + ids.join(","))).status, 400);
  assert.equal((await s.call("GET", "/wardrove/present/not-hex")).status, 400);
  assert.deepEqual(await s.present([offlineId("Local_1"), offlineId("Local_2")]), [offlineId("Local_1")]);
  const sixtyFour = Array.from({ length: 64 }, (_, i) => String(i + 1).padStart(32, "0"));
  assert.equal((await s.call("GET", "/wardrove/present/" + sixtyFour.join(","))).status, 200);
});

test("records expire", async (t) => {
  t.mock.timers.enable({ apis: ["Date"], now: 1_000_000 });
  const s = setup();
  const id = offlineId("Local_1");
  await s.put("/wardrove/offline/look", "Local_1", look(1));
  assert.equal((await s.nearby([id])).size, 1);
  t.mock.timers.setTime(1_000_000 + 179_000);
  assert.equal((await s.nearby([id])).size, 1);
  t.mock.timers.setTime(1_000_000 + 181_000);
  assert.equal((await s.nearby([id])).size, 0);
  assert.deepEqual(await s.present([id]), []);
});
