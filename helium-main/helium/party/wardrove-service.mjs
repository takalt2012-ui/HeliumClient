// Transient appearance discovery for Helium clients on ordinary Minecraft servers.
import { createHash, randomBytes } from "node:crypto";
import { joinedProfile } from "./profile.mjs";

const skinBytes = 64 * 64 * 4,
  capeBytes = 64 * 32 * 4,
  maxLook = 1 + skinBytes + capeBytes;
export function validLook(data) {
  const flags = data[0];
  return (
    flags > 0 &&
    flags < 8 &&
    (!(flags & 4) || !!(flags & 1)) &&
    data.length === 1 + (flags & 1 ? skinBytes : 0) + (flags & 2 ? capeBytes : 0)
  );
}
function offlineLookId(name) {
  const id = createHash("md5")
    .update("OfflinePlayer:" + name)
    .digest();
  id[6] = (id[6] & 15) | 48;
  id[8] = (id[8] & 63) | 128;
  return id.toString("hex");
}
// Presence only: the player is a Helium client with nothing to show. Never listed by /nearby.
const presenceOnly = (bytes) => bytes.length === 0;
const visibility = (req) => {
  const value = req.headers["x-helium-visible"];
  return value === undefined || value === "1" ? true : value === "0" ? false : null;
};
async function readLook(req) {
  const parts = [];
  let length = 0;
  for await (const part of req) {
    length += part.length;
    if (length > maxLook) return null;
    parts.push(part);
  }
  return Buffer.concat(parts);
}
export function appearanceService(verify = joinedProfile) {
  const challenges = new Map(),
    looks = new Map();
  const expire = (map, now) => {
    for (const [k, v] of map) if (v.until <= now) map.delete(k);
  };
  // A presence-only write keeps the textures a live record already has.
  const store = (id, bytes, visible, verified, now) => {
    const old = looks.get(id);
    if (presenceOnly(bytes)) {
      if (old && !presenceOnly(old.bytes)) bytes = old.bytes;
      else if (!visible) return void looks.delete(id);
    }
    looks.set(id, { bytes, until: now + 180000, visible, verified });
  };
  return async function handle(req, res, peer) {
    const now = Date.now();
    expire(challenges, now);
    expire(looks, now);
    res.setHeader("Cache-Control", "no-store");
    const finish = (s, value = "") => {
      res.writeHead(s);
      res.end(value);
    };
    const claimed = (req) => {
      const key = req.headers["x-helium-challenge"],
        name = req.headers["x-helium-player"];
      const entry = challenges.get(key);
      if (
        !entry ||
        entry.peer !== peer ||
        typeof name !== "string" ||
        !/^\w{1,16}$/.test(name)
      )
        return null;
      challenges.delete(key);
      return { key, name };
    };
    try {
      if (req.method === "POST" && req.url === "/wardrove/challenge") {
        if (challenges.size >= 1024) return finish(429);
        const key = "helook" + randomBytes(16).toString("hex");
        challenges.set(key, { peer, until: now + 30000 });
        return finish(200, key);
      }
      if (req.method === "PUT" && req.url === "/wardrove/look") {
        const claim = claimed(req);
        if (claim === null) return finish(403);
        const visible = visibility(req);
        if (visible === null) return finish(400);
        const bytes = await readLook(req);
        if (!bytes) return finish(413);
        if (!presenceOnly(bytes) && !validLook(bytes)) return finish(400);
        const { uuid, name: verifiedName } = await verify(claim.name, claim.key);
        const ids = [uuid, offlineLookId(verifiedName || claim.name)];
        // A verified account may fill the table, but never past its capacity.
        if (looks.size + ids.filter((id) => !looks.has(id)).length > 2047)
          return finish(429);
        // Java's offline-mode UUID belongs to the verified account's current spelling here.
        for (const id of ids) store(id, bytes, visible, true, now);
        return finish(204);
      }
      if (req.method === "PUT" && req.url === "/wardrove/offline/look") {
        const claim = claimed(req);
        if (claim === null) return finish(403);
        const visible = visibility(req);
        if (visible === null) return finish(400);
        const bytes = await readLook(req);
        if (!bytes) return finish(413);
        if (!presenceOnly(bytes) && !validLook(bytes)) return finish(400);
        const id = offlineLookId(claim.name);
        // A name nobody can prove is never allowed to replace a Microsoft-verified account's.
        if (looks.get(id)?.verified) return finish(409);
        if (looks.size >= 2047 && !looks.has(id)) return finish(429);
        store(id, bytes, visible, false, now);
        return finish(204);
      }
      if (req.method === "GET" && req.url.startsWith("/wardrove/nearby/")) {
        const ids = req.url
          .slice("/wardrove/nearby/".length)
          .split(",");
        if (ids.length > 16 || ids.some((id) => !/^([0-9a-f]{32})$/.test(id)))
          return finish(400);
        const parts = [];
        for (const id of new Set(ids)) {
          const look = looks.get(id);
          if (!look || presenceOnly(look.bytes)) continue;
          const header = Buffer.alloc(18);
          Buffer.from(id, "hex").copy(header);
          header.writeUInt16BE(look.bytes.length, 16);
          parts.push(header, look.bytes);
        }
        return finish(200, Buffer.concat(parts));
      }
      if (req.method === "GET" && req.url.startsWith("/wardrove/present/")) {
        const ids = req.url.slice("/wardrove/present/".length).split(",");
        // Presence is asked about everyone in the player list, not only who is nearby.
        if (ids.length > 64 || ids.some((id) => !/^([0-9a-f]{32})$/.test(id)))
          return finish(400);
        // Only Helium clients that chose to be seen. A skin or a cape never counts.
        const present = [...new Set(ids)].filter((id) => looks.get(id)?.visible);
        return finish(200, Buffer.concat(present.map((id) => Buffer.from(id, "hex"))));
      }
      finish(404);
    } catch {
      if (!res.headersSent) finish(403);
      else res.end();
    }
  };
}
