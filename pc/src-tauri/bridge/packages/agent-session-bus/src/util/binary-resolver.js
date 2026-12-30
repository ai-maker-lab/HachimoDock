"use strict";

const fs = require("fs");
const os = require("os");
const path = require("path");
const { execFile } = require("child_process");
const { resolveSpawnCommand } = require("./windows-cmd-spawn");

/**
 * Locate an executable across the wide variety of places different package
 * managers and ad-hoc installers leave it. The order of precedence is:
 *
 *   1. An explicit env var override (highest priority — power users always win).
 *   2. The current PATH (`which`/`where`), but ONLY after we augment it with
 *      well-known fallback dirs because Tauri-launched processes inherit a
 *      stripped-down PATH on macOS that often misses npm-global/homebrew.
 *   3. Each fallback path checked individually, expanding ~ in the process.
 *
 * If nothing matches we return null. Callers should treat that as
 * "agent not installed", not as an error.
 *
 * @typedef {object} ResolveOpts
 * @property {string} binName             e.g. "claude"
 * @property {string} [envVar]            e.g. "CLAUDE_CLI_PATH"
 * @property {string[]} [fallbackPaths]   ordered list, may use ~
 * @property {string[]} [extraPathDirs]   dirs to merge into PATH for `which`
 * @property {NodeJS.ProcessEnv} [env]    inject for tests; defaults to process.env
 * @property {NodeJS.Platform} [platform] inject for tests; defaults to process.platform
 *
 * @param {ResolveOpts} opts
 * @returns {string | null}
 */
function findExecutable(opts) {
  const env = opts.env || process.env;
  const platform = opts.platform || process.platform;
  const home = env.HOME || env.USERPROFILE || os.homedir();

  if (opts.envVar) {
    const override = (env[opts.envVar] || "").trim();
    if (override) {
      const value = platform === "win32" ? override.replace(/^"(.*)"$/, "$1") : override;
      const found = resolveEntry(expandHome(value, home), platform, env);
      if (found) return found;
    }
  }

  const inherited = env.PATH || (platform === "win32" && env.Path) || "";
  const npmPrefix = platform === "win32" && (env.npm_config_prefix || env.NPM_CONFIG_PREFIX);
  const extra = opts.extraPathDirs || [];
  const augmentedPath = augmentPath(inherited, npmPrefix ? [npmPrefix, ...extra] : extra, home, platform);
  const viaPath = whichOnAugmentedPath(opts.binName, augmentedPath, platform, env);
  if (viaPath) return viaPath;

  for (const candidate of opts.fallbackPaths || []) {
    const found = resolveEntry(expandHome(candidate, home), platform, env);
    if (found) return found;
  }

  return null;
}

/**
 * Resolve the version string of a CLI by spawning it with `--version`.
 * Returns null on any failure (binary not found, exit code != 0, no
 * recognizable version in stdout, etc). Never throws.
 *
 * @param {string} binPath
 * @param {object} [opts]
 * @param {number} [opts.timeoutMs=4000]
 * @param {string[]} [opts.args]   defaults to ["--version"]
 * @param {NodeJS.ProcessEnv} [opts.env]   env to pass to the spawned process
 * @returns {Promise<string | null>}
 */
const VERSION_CACHE = new Map();
const VERSION_CACHE_MAX = 128;

async function readVersion(binPath, opts = {}) {
  if (!binPath || !looksExecutable(binPath)) return null;
  let cacheKey = null;
  if (!opts.env) {
    try {
      const stat = fs.statSync(binPath);
      const argsKey = Array.isArray(opts.args) ? opts.args.join("\0") : "--version";
      cacheKey = `${binPath}\0${argsKey}\0${stat.size}\0${stat.mtimeMs}`;
      if (VERSION_CACHE.has(cacheKey)) {
        return VERSION_CACHE.get(cacheKey);
      }
    } catch {
      return null;
    }
  }
  try {
    // .cmd/.bat launchers (often under paths with spaces) go through the
    // hardened cmd.exe / npm cmd-shim resolver instead of `shell: true`.
    const command = resolveSpawnCommand(binPath, opts.args || ["--version"], opts.env || process.env);
    const output = await new Promise((resolve, reject) => {
      const child = execFile(command.file, command.args, {
        ...command.options, encoding: "utf8", timeout: opts.timeoutMs || 4000,
        killSignal: "SIGKILL", windowsHide: true,
      }, (error, stdout, stderr) => {
        if (error) reject(error);
        else resolve(`${stdout}\n${stderr}`);
      });
      child.stdin?.end();
    });
    const match = output.match(/(\d+\.\d+(?:\.\d+)?)/);
    const version = match ? match[1] : null;
    if (cacheKey) {
      if (VERSION_CACHE.size >= VERSION_CACHE_MAX) {
        VERSION_CACHE.delete(VERSION_CACHE.keys().next().value);
      }
      VERSION_CACHE.set(cacheKey, version);
    }
    return version;
  } catch {
    return null;
  }
}

/**
 * Compare semver-ish "X.Y.Z" strings. Returns -1 / 0 / +1 like a comparator.
 * Missing components (e.g. "1.2") are treated as zero.
 */
function compareVersions(a, b) {
  const pa = String(a).split(".").map((p) => Number.parseInt(p, 10) || 0);
  const pb = String(b).split(".").map((p) => Number.parseInt(p, 10) || 0);
  const len = Math.max(pa.length, pb.length);
  for (let i = 0; i < len; i++) {
    const x = pa[i] || 0;
    const y = pb[i] || 0;
    if (x < y) return -1;
    if (x > y) return 1;
  }
  return 0;
}

function expandHome(p, home) {
  if (!p) return p;
  if (p === "~") return home;
  if (p.startsWith("~/")) return path.join(home, p.slice(2));
  if (p.startsWith("~\\")) return path.join(home, p.slice(2));
  return path.normalize(p);
}

function looksExecutable(p, platform = process.platform) {
  if (!p) return false;
  try {
    const stat = fs.statSync(p);
    if (!stat.isFile()) return false;
    if (platform === "win32") return /\.(exe|cmd|bat|com)$/i.test(p);
    fs.accessSync(p, fs.constants.X_OK);
    return true;
  } catch {
    return false;
  }
}

function augmentPath(currentPath, extra, home, platform) {
  const sep = platform === "win32" ? ";" : ":";
  const current = currentPath.split(sep).filter(Boolean);
  const expanded = (extra || []).map((p) => expandHome(p, home));
  // dedupe while preserving order: extra first (so they take precedence in
  // resolution order — power users symlinking into ~/.local/bin shouldn't be
  // shadowed by stale homebrew installs).
  const seen = new Set();
  const out = [];
  for (const dir of [...expanded, ...current]) {
    if (!dir) continue;
    if (seen.has(dir)) continue;
    seen.add(dir);
    out.push(dir);
  }
  return out.join(sep);
}

// npm also creates a POSIX shell script with no suffix and a .ps1 file.
// Neither can be executed by our shell-free Windows launcher. Apply the
// same rule to explicit overrides, PATH entries and home-directory fallbacks.
function resolveEntry(candidate, platform, env) {
  if (!candidate) return null;
  if (platform !== "win32" || /\.(exe|cmd|bat|com)$/i.test(candidate)) {
    return looksExecutable(candidate, platform) ? candidate : null;
  }
  const base = candidate.replace(/\.ps1$/i, "");
  const extensions = (env.PATHEXT || "").split(";").map((ext) => ext.trim());
  for (const suffix of [".exe", ".cmd", ".bat", ".com"]) {
    // PATHEXT can contain .PS1 or arbitrary file associations. Only use it
    // for the casing of executable suffixes that the launcher supports.
    const preferred = extensions.find((ext) => ext.toLowerCase() === suffix);
    for (const ext of new Set([preferred, suffix, suffix.toUpperCase()])) {
      if (ext && looksExecutable(base + ext, platform)) return base + ext;
    }
  }
  return null;
}

function whichOnAugmentedPath(binName, augmentedPath, platform, env = process.env) {
  const sep = platform === "win32" ? ";" : ":";
  for (const raw of augmentedPath.split(sep)) {
    const dir = platform === "win32" ? raw.replace(/^"(.*)"$/, "$1") : raw;
    if (!dir) continue;
    const found = resolveEntry(path.join(dir, binName), platform, env);
    if (found) return found;
  }
  return null;
}

module.exports = {
  findExecutable,
  readVersion,
  compareVersions,
  // exported for tests
  _internal: { expandHome, looksExecutable, augmentPath, whichOnAugmentedPath },
};
