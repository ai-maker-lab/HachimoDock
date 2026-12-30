"use strict";

/**
 * [Input] Target CLI binary path, argument array, and child environment map.
 * [Output] Safe child_process.spawn parameters (`{ file, args, options }`) with `shell: false`.
 * [Pos] Shared Windows `.cmd`/`.bat` spawn hardening in agent-session-bus/src/util.
 *
 * Security rationale:
 * Passing `shell: true` to `child_process.spawn(bin, args)` on Windows concatenates `args`
 * into a `cmd.exe` command string without escaping `%ENV%`, `&`, `|`, `>`, `<`, or `^`.
 * 1. If `bin` is an npm `cmd-shim` wrapping a `.js`/`.mjs`/`.cjs` entrypoint, we invoke
 *    `process.execPath` directly with `shell: false` (zero `cmd.exe` involvement).
 * 2. Otherwise, for custom `.cmd`/`.bat` scripts on Windows, we invoke `cmd.exe /d /v:on /s /c`
 *    using delayed variable expansion (`!HACHIMI_CMD_ARG_i!`), which expands *after* `cmd.exe`
 *    parses shell operators and percent variables, preventing command injection.
 */

const fs = require("node:fs");
const path = require("node:path");

function isWindowsBatchFile(bin, platform = process.platform) {
  return platform === "win32" && typeof bin === "string" && /\.(cmd|bat)$/i.test(bin);
}

function tryResolveNpmCmdShimScript(bin) {
  try {
    const stat = fs.statSync(bin);
    if (!stat.isFile() || stat.size > 16384) return null;
    const content = fs.readFileSync(bin, "utf8");
    const dir = path.dirname(bin);
    // Match standard npm/pnpm/yarn cmd-shim patterns:
    //   "%_prog%" "%dp0%\node_modules\...\cli.js" %*
    //   node "%~dp0\..\pkg\bin.mjs" %*
    const match = content.match(/"%(?:~)?dp0%[\\/]?([^"\r\n]+?\.(?:c|m)?js)"\s+%\*/i);
    if (!match || !match[1]) return null;
    const relativeTarget = match[1].replace(/[\\/]+/g, path.sep);
    const candidate = path.resolve(dir, relativeTarget);
    if (fs.existsSync(candidate) && fs.statSync(candidate).isFile()) {
      return candidate;
    }
  } catch {
    // Fall back to hardened cmd.exe delayed-expansion invocation.
  }
  return null;
}

function sanitizeDelayedExpansionArg(value) {
  // Strip NUL and CR/LF (which terminate cmd.exe lines) and escape double quotes for CRT argv.
  return String(value ?? "")
    .replace(/\0/g, "")
    .replace(/\r?\n/g, " ")
    .replace(/"/g, '""');
}

function resolveSpawnCommand(bin, args = [], baseEnv = process.env, opts = {}) {
  const platform = opts.platform || process.platform;
  const env = { ...baseEnv };
  if (!isWindowsBatchFile(bin, platform)) {
    return {
      file: bin,
      args: Array.from(args),
      options: {
        env,
        shell: false,
        ...(platform === "win32" ? { windowsHide: true } : {}),
      },
    };
  }

  const resolvedNodeScript = tryResolveNpmCmdShimScript(bin);
  if (resolvedNodeScript) {
    return {
      file: opts.execPath || process.execPath,
      args: [resolvedNodeScript, ...args],
      options: {
        env,
        shell: false,
        windowsHide: true,
      },
    };
  }

  env.HACHIMI_CMD_BIN = String(bin).replace(/\0/g, "");
  const parts = ['"!HACHIMI_CMD_BIN!"'];
  for (let i = 0; i < args.length; i += 1) {
    const key = `HACHIMI_CMD_ARG_${i}`;
    env[key] = sanitizeDelayedExpansionArg(args[i]);
    parts.push(`"!${key}!"`);
  }
  const pathImpl = platform === "win32" ? path.win32 : path;
  const sysRoot = env.SystemRoot || process.env.SystemRoot || "C:\\Windows";
  const cmdExe = pathImpl.join(sysRoot, "System32", "cmd.exe");
  const commandLine = `"${parts.join(" ")}"`;
  return {
    file: cmdExe,
    args: ["/d", "/v:on", "/s", "/c", commandLine],
    options: {
      env,
      shell: false,
      windowsVerbatimArguments: true,
      windowsHide: true,
    },
  };
}

module.exports = {
  isWindowsBatchFile,
  tryResolveNpmCmdShimScript,
  resolveSpawnCommand,
};
