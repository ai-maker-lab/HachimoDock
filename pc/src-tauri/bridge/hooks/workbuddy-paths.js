"use strict";
const path = require("node:path");
const os = require("node:os");

const DESKTOP_NAMES = ["WorkBuddy", "WorkBuddy-app"];
const WINDOWS_IMAGES = DESKTOP_NAMES.map(name => `${name}.exe`);
const WINDOWS_IMAGE_NAMES = new Set(WINDOWS_IMAGES.map(name => name.toLowerCase()));

function isWorkBuddyWindowsImage(name) {
  return WINDOWS_IMAGE_NAMES.has(name.toLowerCase());
}

function workbuddyPaths({ env = process.env, platform = process.platform,
  // WorkBuddy uses os.homedir(): on Windows this is USERPROFILE, not a
  // Git Bash / shell HOME override. Keep explicit test/embedding homes intact.
  home = (platform === "win32" ? env.USERPROFILE : env.HOME) || os.homedir() } = {}) {
  // WorkBuddy is a separate product: never fall back to CodeBuddy's config.
  const root = env.WORKBUDDY_CONFIG_DIR?.trim() || path.join(home, ".workbuddy");
  const apps = [];
  if (platform === "win32") {
    const folders = [
      env.WORKBUDDY_INSTALL_DIR,
      env.LOCALAPPDATA && path.join(env.LOCALAPPDATA, "Programs", "WorkBuddy"),
      env.ProgramFiles && path.join(env.ProgramFiles, "WorkBuddy"),
    ];
    for (const folder of folders.filter(Boolean)) {
      for (const name of WINDOWS_IMAGES) apps.push(path.join(folder, name));
    }
  } else if (platform === "darwin") {
    const bundles = DESKTOP_NAMES.map(name => `${name}.app`);
    if (env.WORKBUDDY_INSTALL_DIR) {
      for (const name of [...DESKTOP_NAMES, ...bundles]) apps.push(path.join(env.WORKBUDDY_INSTALL_DIR, name));
    }
    for (const bundle of bundles) {
      apps.push(path.join("/Applications", bundle), path.join(home, "Applications", bundle));
    }
  } else if (env.WORKBUDDY_INSTALL_DIR) {
    apps.push(path.join(env.WORKBUDDY_INSTALL_DIR, "WorkBuddy"));
  }
  return { root, settings: path.join(root, "settings.json"), apps };
}
module.exports = { workbuddyPaths, isWorkBuddyWindowsImage };
