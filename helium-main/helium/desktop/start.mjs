// SPDX-License-Identifier: MIT
// The base installation owns its game payload. Launcher updates supply a separate runtime.
import { existsSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath, pathToFileURL } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const env = process.env;
const data =
  env.XDG_DATA_HOME ||
  (process.platform === "win32"
    ? env.LOCALAPPDATA
    : process.platform === "darwin"
      ? join(homedir(), "Library/Application Support")
      : join(homedir(), ".local/share"));
env.HORIZON_LAUNCHER_HOME ||= join(data, "helium-launcher");
env.HELIUM_INSTALL_ROOT = root;
env.HELIUM_SOURCE_RUN =
  !existsSync(
    join(root, "bin", process.platform === "win32" ? "node.exe" : "node"),
  ) && existsSync(join(root, "launcher/Cargo.toml"))
    ? "1"
    : "0";
env.HELIUM_BASE_GAME_VERSION = "26.4.9";
// This build never switches to a downloaded launcher: the update channel is upstream's, and its
// releases would replace this launcher's own changes.
env.HELIUM_LAUNCHER_ROOT = root;
await import(
  pathToFileURL(join(env.HELIUM_LAUNCHER_ROOT, "helium/desktop/runtime.mjs"))
);
