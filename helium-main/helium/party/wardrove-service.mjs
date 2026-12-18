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
        const bytes = await readLook(req);
        if (!bytes) return finish(413);
        if (!validLook(bytes)) return finish(400);
        const { uuid, name: verifiedName } = await verify(claim.name, claim.key);
        if (looks.size >= 2047 && !looks.has(uuid)) return finish(429);
        const look = { bytes, until: now + 180000 };
        looks.set(uuid, look);
        // Java's offline-mode UUID belongs to the verified account's current spelling here.
        looks.set(offlineLookId(verifiedName || claim.name), look);
        return finish(204);
      }
      if (req.method === "PUT" && req.url === "/wardrove/offline/look") {
        const claim = claimed(req);
        if (claim === null) return finish(403);
        const bytes = await readLook(req);
        if (!bytes) return finish(413);
        if (!validLook(bytes)) return finish(400);
        const id = offlineLookId(claim.name);
        if (looks.size >= 2047 && !looks.has(id)) return finish(429);
        looks.set(id, { bytes, until: now + 180000 });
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
          if (!look) continue;
          const header = Buffer.alloc(18);
          Buffer.from(id, "hex").copy(header);
          header.writeUInt16BE(look.bytes.length, 16);
          parts.push(header, look.bytes);
        }
        return finish(200, Buffer.concat(parts));
      }
      finish(404);
    } catch {
      if (!res.headersSent) finish(403);
      else res.end();
    }
  };
}
