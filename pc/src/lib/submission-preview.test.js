import assert from "node:assert/strict";
import test from "node:test";
import { createHash } from "node:crypto";
import { readSubmissionPreview } from "./submission-preview.js";

test("owner previews read only the requested action and verify content across same-name records", async () => {
  const good = Uint8Array.of(7);
  const hash = createHash("sha256").update(good).digest("hex");
  const records = ["one", "two"].map(id => ({ id, name: "同名", families: ["idle","wave"].map(family => ({
    family, videoPath: `custom-appearances/${id}/${family}.mp4`
  })) }));
  const paths = [];
  const read = async path => { paths.push(path); return path.includes("/two/") ? good : Uint8Array.of(8); };
  assert.deepEqual(await readSubmissionPreview(hash, "wave", records, read, () => true), good);
  assert.deepEqual(paths, ["custom-appearances/one/wave.mp4","custom-appearances/two/wave.mp4"]);
  assert.equal(await readSubmissionPreview(hash, null, records.slice(0,1), read, () => true), null);
  assert.deepEqual(await readSubmissionPreview(hash, null, records.slice(1), read, () => true), good);
  assert.equal(await readSubmissionPreview(hash, "wave", records, () => assert.fail(), () => false), null);
});
