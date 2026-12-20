import { createHash, randomUUID } from "node:crypto";
import {
  mkdir,
  readdir,
  readFile,
  writeFile,
  rename,
  unlink,
} from "node:fs/promises";
import { join } from "node:path";
import { spawn } from "node:child_process";
import { connectionEnv } from "./connections.mjs";

export class Skins {
  constructor(dir, launcher) {
    this.dir = join(dir, "helium-skins");
    this.launcher = launcher;
  }
  path(id) {
    if (!/^[0-9a-f]{64}$/.test(id)) throw Error("Unknown skin");
    return join(this.dir, id + ".json");
  }
  async list() {
    await mkdir(this.dir, { recursive: true, mode: 0o700 });
    const files = (await readdir(this.dir)).filter((f) =>
      /^[0-9a-f]{64}\.json$/.test(f),
    );
    const result = [];
    for (const f of files) {
      const skin = JSON.parse(await readFile(join(this.dir, f), "utf8"));
      result.push({ id: f.slice(0, -5), name: skin.name, model: skin.model });
    }
    return result.sort((a, b) => a.name.localeCompare(b.name));
  }
  async save({ name, model, png }) {
    if (
      typeof name !== "string" ||
      !name.trim() ||
      name.length > 64 ||
      !["classic", "slim", "cape"].includes(model)
    )
      throw Error("Enter a skin name and model.");
    if (typeof png !== "string" || png.length > 90000)
      throw Error("Skin exceeds 64 KiB.");
    const bytes = Buffer.from(png, "base64");
    if (
      bytes.length < 33 ||
      bytes.length > 65536 ||
      bytes.subarray(0, 8).toString("hex") !== "89504e470d0a1a0a" ||
      bytes.readUInt32BE(16) !== 64 ||
      !(model === "cape" ? [32] : [32, 64]).includes(bytes.readUInt32BE(20))
    )
      throw Error("Choose a 64×32 or 64×64 PNG.");
    const id = createHash("sha256").update(model).update(bytes).digest("hex");
    await mkdir(this.dir, { recursive: true, mode: 0o700 });
    const temp = join(this.dir, randomUUID() + ".tmp");
    try {
      await writeFile(temp, JSON.stringify({ name: name.trim(), model, png }), {
        mode: 0o600,
        flag: "wx",
      });
      await rename(temp, this.path(id));
    } finally {
      await unlink(temp).catch(() => {});
    }
    return id;
  }
  async local(slot, id, expected) {
    const { uuid } = await this.account();
    if (uuid !== expected || !(uuid === "local" || /^[a-f0-9]{32}$/.test(uuid)))
      throw Error("Player changed. Open Wardrobe again.");
    if (!["skin", "cape"].includes(slot)) throw Error("Unknown slot.");
    const dir = join(this.dir, "wearing", uuid);
    await mkdir(dir, { recursive: true, mode: 0o700 });
    if (id === null) {
      await unlink(join(dir, slot)).catch((e) => {
        if (e.code !== "ENOENT") throw e;
      });
      return;
    }
    const { model, png } = await this.read(id);
    if ((model === "cape") !== (slot === "cape"))
      throw Error("Choose the matching texture type.");
    const tmp = join(dir, randomUUID() + ".tmp");
    try {
      await writeFile(tmp, Buffer.from(png, "base64"), {
        flag: "wx",
        mode: 0o600,
      });
      await rename(tmp, join(this.dir, id + ".png"));
      await writeFile(tmp, JSON.stringify({ id, model }), {
        flag: "wx",
        mode: 0o600,
      });
      await rename(tmp, join(dir, slot));
    } finally {
      await unlink(tmp).catch(() => {});
    }
  }
  async read(id) {
    return JSON.parse(await readFile(this.path(id), "utf8"));
  }
  async remove(id) {
    const entries = await readdir(join(this.dir, "wearing"), {
      withFileTypes: true,
    }).catch((e) => {
      if (e.code === "ENOENT") return [];
      throw e;
    });
    for (const entry of entries.filter((e) => e.isDirectory())) {
      for (const slot of ["skin", "cape"]) {
        const file = join(this.dir, "wearing", entry.name, slot);
        const selected = await readFile(file, "utf8").catch((e) => {
          if (e.code === "ENOENT") return null;
          throw e;
        });
        if (selected && JSON.parse(selected).id === id)
          throw Error(
            "Reset this appearance on its player before removing it from the library.",
          );
      }
    }
    await unlink(this.path(id));
    await unlink(join(this.dir, id + ".png")).catch((e) => {
      if (e.code !== "ENOENT") throw e;
    });
  }
  async command(args, bytes) {
    const env = await connectionEnv();
    return new Promise((resolve, reject) => {
      const child = spawn(this.launcher, args, { env, stdio: "pipe" });
      let out = "",
        err = "";
      child.stdout.on("data", (b) => {
        out = (out + b).slice(-65536);
      });
      child.stderr.on("data", (b) => {
        err = (err + b).slice(-2048);
      });
      child.stdin.on("error", () => {});
      child.once("error", reject);
      child.once("close", (code) =>
        code === 0
          ? resolve(out)
          : reject(
              Error(
                err.trim().split("\n").pop() || "Account operation failed.",
              ),
            ),
      );
      child.stdin.end(bytes);
    });
  }
  async account() {
    const account = JSON.parse(await this.command(["--helium-skin-account"]));
    const dir = join(this.dir, "wearing", account.uuid);
    for (const slot of ["skin", "cape"]) {
      try {
        const { id } = JSON.parse(await readFile(join(dir, slot), "utf8"));
        account[slot] = (await this.read(id)).name;
      } catch (e) {
        if (e.code !== "ENOENT") throw e;
      }
    }
    return account;
  }
  async apply(id, uuid) {
    const { model, png } = await this.read(id);
    if (model === "cape") throw Error("Select a skin first.");
    await this.command(
      ["--helium-apply-skin", uuid, model],
      Buffer.from(png, "base64"),
    );
  }
}
