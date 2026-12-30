"use strict";

const os = require("node:os");
const path = require("node:path");

// MiniMax Code stores Desktop and CLI data in one selected profile. Never
// enumerate different accounts or inspect the provider configuration file.
function miniMaxDataDir(env = process.env, platform = process.platform) {
  const win = platform === "win32";
  const paths = win ? path.win32 : path.posix;
  // A Windows drive-relative or current-drive path can resolve to a different
  // profile after launch. Match the native client's absolute-root requirement.
  const absolute = dir => paths.isAbsolute(dir) && (!win || paths.parse(dir).root.length > 1);
  const override = env.MINIMAX_DATA_DIR?.trim() || env.MAVIS_DATA_DIR?.trim();
  if (override) return absolute(override) ? paths.normalize(override) : null;
  const profile = env.MINIMAX_PROFILE?.trim();
  if (profile && !/^[\w.-]{1,64}$/.test(profile)) return null;
  const home = (win ? env.USERPROFILE : env.HOME) || os.homedir();
  if (!absolute(home)) return null;
  return paths.join(home, profile ? ".minimax-" + profile : ".minimax");
}

function miniMaxRuntimePaths(dir, paths = path) {
  const root = paths.join(dir, "v2");
  const sqlite = paths.join(root, "sqlite");
  return { root, sessions: paths.join(root, "sessions"), sqlite, file: paths.join(sqlite, "runtime-state.sqlite") };
}

function miniMaxLocations(env = process.env, platform = process.platform) {
  const dir = miniMaxDataDir(env, platform);
  const paths = platform === "win32" ? path.win32 : path.posix;
  const data = [];
  if (dir) {
    const { sessions, file } = miniMaxRuntimePaths(dir, paths);
    data.push(sessions, file);
  }
  if (platform === "darwin") {
    for (const name of ["MiniMax Code.app", "MiniMax Agent.app"]) {
      data.push(paths.join("/Applications", name), paths.join(env.HOME || os.homedir(), "Applications", name));
    }
  } else if (platform === "win32") {
    for (const root of [env.LOCALAPPDATA && paths.join(env.LOCALAPPDATA, "Programs"), env.ProgramFiles].filter(Boolean)) {
      for (const name of ["MiniMax Code", "MiniMax Agent"]) data.push(paths.join(root, name, name + ".exe"));
    }
  }
  return data;
}

module.exports = { miniMaxDataDir, miniMaxLocations, miniMaxRuntimePaths };
