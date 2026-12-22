// SPDX-License-Identifier: MIT
import { createHash, randomUUID } from "node:crypto";
import { createReadStream, constants } from "node:fs";
import {
  access,
  copyFile,
  link,
  lstat,
  mkdir,
  readFile,
  readlink,
  rename,
  rm,
  stat,
  symlink,
  writeFile,
} from "node:fs/promises";
import { basename, dirname, join, resolve } from "node:path";
import { homedir } from "node:os";
import { spawn } from "node:child_process";
import { once } from "node:events";
import { pathToFileURL } from "node:url";

const env = process.env;
const root = env.HELIUM_INSTALL_ROOT;
const launcherRoot = env.HELIUM_LAUNCHER_ROOT;
const sourceRun = env.HELIUM_SOURCE_RUN === "1";
const data =
  env.XDG_DATA_HOME ||
  (process.platform === "win32"
    ? env.LOCALAPPDATA
    : process.platform === "darwin"
      ? join(homedir(), "Library/Application Support")
      : join(homedir(), ".local/share"));
const config =
  env.XDG_CONFIG_HOME ||
  (process.platform === "linux" ? join(homedir(), ".config") : data);
env.HELIUM_BIN_DIR = sourceRun
  ? join(root, "target/local-linux")
  : join(root, "bin");
env.HORIZON_LAUNCHER_HOME ||= join(data, "helium-launcher");
env.HORIZON_LAUNCHER_LOCATION_FILE ||= join(
  config,
  "helium-launcher",
  "location.json",
);
env.HORIZON_HOME ||= env.HELIUM_GAME_DIR || join(data, "helium/game");
env.HELIUM_GAME_DIR = env.HORIZON_HOME;
env.HORIZON_LAUNCHER_NO_SELF_UPDATE = "1";
env.HELIUM_BUNDLED_CLIENT = "1";
env.HORIZON_LAUNCHER_DESKTOP_EXEC = env.HELIUM_LAUNCHER_ENTRY;
env.HORIZON_LAUNCHER_DESKTOP_ENTRY = "1";

env.HELIUM_NATIVE_LAUNCHER = join(
  launcherRoot === root ? env.HELIUM_BIN_DIR : join(launcherRoot, "bin"),
  process.platform === "win32"
    ? "helium-launcher-native.exe"
    : "helium-launcher-native",
);
const tool = (path) => pathToFileURL(join(launcherRoot, "helium", path)).href;
const { binaryPath, exe } = await import("../platform.mjs");
const { connectionEnv } = await import("../party/connections.mjs");
const savedEnv = await connectionEnv();
for (const key of [
  "HORIZON_MSA_CLIENT_ID",
  "HORIZON_RELAY_URL",
  "HORIZON_FRIENDS_PATH",
  "HELIUM_NETWORK_ORIGIN",
]) {
  if (savedEnv[key]) env[key] = savedEnv[key];
}
const game = env.HELIUM_GAME_DIR;
const version = join(
  env.HORIZON_LAUNCHER_HOME,
  "versions",
  "helium-" + env.HELIUM_BASE_GAME_VERSION,
);
const resources = join(version, ".local/horizon-client/26.4");
const args = process.argv.slice(2);

async function info(path, follow = false) {
  try {
    return await (follow ? stat : lstat)(path, { bigint: true });
  } catch (e) {
    if (e.code === "ENOENT") return null;
    throw e;
  }
}
async function digest(path) {
  const hash = createHash("sha256");
  for await (const chunk of createReadStream(path)) hash.update(chunk);
  return hash.digest("hex");
}
async function register(source, dest, kind = "file") {
  const directory = kind === "directory";
  // The game opens the installation marker beside its real executable.
  const realFile =
    !directory && (kind === "executable" || process.platform === "win32");
  const current = await info(dest);
  if (
    !realFile &&
    current?.isSymbolicLink() &&
    resolve(dirname(dest), await readlink(dest)) === resolve(source)
  )
    return;
  // Keep local resources and any regular file the old Unix launcher did not manage.
  if (current?.isDirectory() || (!realFile && current?.isFile())) return;
  const marker = join(dirname(dest), "." + basename(dest) + ".helium-sha256");
  let fingerprint;
  const temp = dest + "." + randomUUID();
  try {
    if (!realFile) {
      await symlink(source, temp, directory ? "junction" : "file");
    } else {
      const from = await info(source, true);
      if (
        current &&
        from &&
        current.dev === from.dev &&
        current.ino === from.ino
      )
        return;
      fingerprint = await digest(source);
      if (current?.isFile()) {
        const existing = await digest(dest);
        if (existing === fingerprint) return;
        if (
          !(await info(marker)) ||
          (await readFile(marker, "utf8")).trim() !== existing
        )
          return;
      }
      try {
        await link(source, temp);
      } catch (e) {
        if (!["EXDEV", "EPERM", "ENOTSUP", "EACCES"].includes(e.code)) throw e;
        await copyFile(source, temp, constants.COPYFILE_EXCL);
      }
    }
    if (process.platform === "win32" && directory && current?.isSymbolicLink())
      await rm(dest);
    await rename(temp, dest);
    if (fingerprint) {
      await writeFile(temp, fingerprint + "\n", { flag: "wx" });
      await rename(temp, marker);
    }
  } finally {
    await rm(temp, { force: true });
  }
}
async function installCompanion() {
  const dir = join(game, "horizon-mods");
  await mkdir(dir, { recursive: true });
  const file = join(dir, "helium_companion.hmod");
  const src = join(env.HELIUM_BIN_DIR, "helium_companion.hmod");
  const marker = join(dir, ".helium-companion.sha256");
  const expected = await digest(src);
  const installed = await info(file);
  if (installed?.isSymbolicLink()) return;
  if (installed) {
    const old = await digest(file);
    if (old === expected) return true;
    const previous = (await info(marker))
      ? (await readFile(marker, "utf8")).trim()
      : "eb47a96e7025eba5eacec4719776d800fb6d34acfe71e89a45c35b9aea378aa3";
    if (old !== previous) return;
  }
  const temp = file + "." + randomUUID();
  const tempMarker = marker + "." + randomUUID();
  try {
    await copyFile(src, temp, constants.COPYFILE_EXCL);
    await writeFile(tempMarker, expected + "\n", { flag: "wx" });
    await rename(temp, file);
    await rename(tempMarker, marker);
  } finally {
    await Promise.all([temp, tempMarker].map((p) => rm(p, { force: true })));
  }
  return true;
}
async function native(program, argv, { windowsHide = false } = {}) {
  const child = spawn(program, argv, { stdio: "inherit", windowsHide });
  const [code] = await once(child, "exit");
  if (argv.length === 0 && code === 75) {
    await usage.leave();
    const child = spawn(env.HELIUM_LAUNCHER_ENTRY, [], { stdio: "inherit" });
    const [status] = await once(child, "exit");
    process.exitCode = status ?? 1;
  } else if (argv.length === 0 && code === 76) {
    const { uninstall } = await import("./uninstall.mjs");
    const release = await usage.exclusive();
    try {
      await uninstall(root, program, data, config, sourceRun);
    } finally {
      await release();
    }
  } else process.exitCode = code ?? 1;
}
const tracked = ![
  "--version",
  "--help",
  "--network-server",
  "--friend-directory",
].includes(args[0]);
if (tracked) {
  for (const owned of [env.HORIZON_LAUNCHER_HOME, game]) {
    if (!(await info(owned))) {
      await mkdir(owned, { recursive: true });
      await writeFile(join(owned, ".helium-owned-directory"), resolve(owned), {
        flag: "wx",
      }).catch((e) => {
        if (e.code !== "EEXIST") throw e;
      });
    }
  }
}
const { enter } = await import("./sessions.mjs");
const usage = tracked ? await enter(env.HORIZON_LAUNCHER_HOME) : null;
try {
  if (args[0] === "--helium-update-launcher") {
    // Upstream's launcher updates are off in this build (see start.mjs).
    console.log("current");
  } else if (["--network-server", "--friend-directory"].includes(args[0])) {
    await import(tool("party/directory.mjs"));
  } else if (
    [
      "--client-mods",
      "--friends",
      "--skins",
      "--connections",
      "--radio",
      "--party",
    ].includes(args[0])
  ) {
    await import(tool("party/start.mjs"));
  } else if (args[0] === "--share-server") {
    await native(binaryPath("helium-party-link"), ["share-server"], {
      windowsHide: true,
    });
  } else if (args[0] === "--replays") {
    env.HORIZON_RESOURCES ||= resources;
    await import(tool("launcher/start.mjs"));
  } else if (args[0] === "--version" || args[0] === "--help") {
    await native(binaryPath("helium-launcher-native"), args);
  } else {
    await mkdir(dirname(resources), { recursive: true });
    for (const [source, target] of [
      ["horizon-official", "horizon-client"],
      ["horizon-prepare", "horizon-prepare"],
      ["horizon-server", "horizon-server"],
    ]) {
      if (
        sourceRun &&
        source === "horizon-server" &&
        !(await info(binaryPath(source)))
      )
        continue;
      await access(binaryPath(source), constants.X_OK);
      await register(
        binaryPath(source),
        join(version, exe(target)),
        "executable",
      );
    }
    if (process.platform === "win32")
      await register(
        join(env.HELIUM_BIN_DIR, "dxcompiler.dll"),
        join(version, "dxcompiler.dll"),
      );
    if (
      !sourceRun ||
      (await info(join(env.HELIUM_BIN_DIR, "horizon-wasm-std.wasm")))
    )
      await register(
        join(env.HELIUM_BIN_DIR, "horizon-wasm-std.wasm"),
        join(version, "horizon-wasm-std.wasm"),
      );
    await register(
      join(root, "research-lock.json"),
      join(version, "research-lock.json"),
    );
    await register(join(root, "mods"), join(version, "mods"), "directory");
    if (
      env.HORIZON_RESOURCES &&
      resolve(env.HORIZON_RESOURCES) !== resolve(resources)
    ) {
      await access(join(env.HORIZON_RESOURCES, "horizon-resources.json"));
      await register(resolve(env.HORIZON_RESOURCES), resources, "directory");
    }
    if (
      (!sourceRun ||
        (await info(join(env.HELIUM_BIN_DIR, "helium_companion.hmod")))) &&
      (await installCompanion())
    ) {
      // Only seed a fresh mod list. An existing profile can explicitly enable Companion in Mods.
      try {
        await writeFile(
          join(game, "horizon-mods.txt"),
          "mod.helium_companion:true\n",
          { flag: "wx" },
        );
      } catch (e) {
        if (e.code !== "EEXIST") throw e;
      }
    }
    await mkdir(join(game, "shaderpacks"), { recursive: true });
    await register(
      join(root, "helium/shaders/Helium-Optics"),
      join(game, "shaderpacks/Helium-Optics"),
      "directory",
    );
    if (
      !(await info(join(game, "options.txt"))) &&
      !(await info(join(game, "horizon-graphics.txt")))
    ) {
      const { applyProfile } = await import("../launcher/runtime.mjs");
      await applyProfile("performance", game);
    }
    await writeFile(join(version, ".installed"), "");
    await native(binaryPath("helium-launcher-native"), args);
  }
} finally {
  if (
    ![
      "--skins",
      "--party",
      "--radio",
      "--connections",
      "--client-mods",
      "--friends",
      "--replays",
    ].includes(args[0])
  )
    await usage?.leave();
}
