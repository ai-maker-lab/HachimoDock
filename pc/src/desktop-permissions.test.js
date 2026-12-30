import test from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";

const load = file => JSON.parse(readFileSync(new URL("../src-tauri/" + file, import.meta.url)));
const capability = load("capabilities/default.json");
const ids = capability.permissions.map(entry => entry.identifier ?? entry);
const paths = id => capability.permissions.find(entry => entry.identifier === id).allow.map(rule => rule.path);

test("the bundled main window uses Rust for model requests, including custom endpoints", () => {
  assert.deepEqual(capability.windows, ["main"]);
  assert.equal(capability.remote, undefined);
  assert.equal(ids.some(id => id.startsWith("http:")), false);
  const commands = load("permissions/local-app-commands.json").permission.find(p => p.identifier === "local-app-commands");
  assert.ok(ids.includes(commands.identifier));
  for (const command of ["http_request_text", "download_bytes"]) assert.ok(commands.commands.allow.includes(command));
});

test("only appearance storage, installation staging and global audio share read/write access", () => {
  assert.ok(ids.includes("fs:deny-default"));
  assert.ok(!ids.includes("fs:default"));
  const roots = ["custom-appearances", "appearance-install-staging", "global-audio-cues"];
  assert.deepEqual(paths("fs:scope"), roots.flatMap(dir => ["$APPLOCALDATA/" + dir, "$APPLOCALDATA/" + dir + "/**"]));
  assert.deepEqual(paths("fs:allow-read-file"), ["$APPLOCALDATA/community-preview-cache/*.mp4"]);
  assert.deepEqual(paths("fs:allow-watch"), ["$HOME/.claw-pet/components/library", "$HOME/.claw-pet/components/library/**"]);
});

test("asset URLs cover appearance media and cached previews without exposing configuration files", () => {
  const assets = load("tauri.conf.json").app.security.assetProtocol;
  assert.equal(assets.enable, true);
  assert.deepEqual(assets.scope, [
    ...["png", "jpg", "jpeg", "webp", "gif", "mp4", "wav"].map(ext => "$APPLOCALDATA/custom-appearances/**/*." + ext),
    "$APPLOCALDATA/community-preview-cache/*.mp4",
    "$APPLOCALDATA/global-audio-cues/audio-overrides/*.wav",
  ]);
});
