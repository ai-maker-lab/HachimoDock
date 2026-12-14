// Compile the actual ESM declarations (including re-exports and aliased imports)
// and replace only dependency modules in this isolated state-machine fixture.
import { readFileSync } from "node:fs";
import vm from "node:vm";
import { transformSync } from "esbuild";
import * as generationIssues from "../src/lib/generation-issue.js";
import * as jobs from "../src/lib/appearance-jobs.js";
import * as motionRecovery from "../src/lib/avatar-pipeline/motion-recovery.js";
import * as image from "../src/lib/avatar-pipeline/image.js";

const source = readFileSync(new URL("../src/lib/generation-task.js", import.meta.url), "utf8");
const injectedModules = new Set([
  "./avatar-pipeline/run.js", "./avatar-pipeline/families.js",
  "./appearance-store.js", "./avatar-pipeline/diagnostics.js",
  "./avatar-pipeline/session.js", "./avatar-pipeline/provider-config.js",
]);

export function loadGenerationTaskFixture(context, expose) {
  context.module = { exports: {} };
  context.File = File;
  context.require = name => {
    if (name === "./appearance-jobs.js") return jobs;
    if (name === "./generation-issue.js") return generationIssues;
    if (name === "./avatar-pipeline/motion-recovery.js") return motionRecovery;
    if (name === "./avatar-pipeline/image.js") return image;
    if (!injectedModules.has(name)) throw Error("Unexpected generation dependency: " + name);
    return context;
  };
  const { code } = transformSync(source + "\n" + expose, { format: "cjs", target: "es2022", supported: { "dynamic-import": false } });
  vm.runInContext(code, context);
  return context.api;
}
