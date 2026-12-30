import test from "node:test";
import assert from "node:assert/strict";
import { cpuSeconds,sumTree,summarize } from "../scripts/benchmark-runtime.mjs";
test("process-tree sampler counts only selected roots and descendants once",()=>{
  const row=(id,parent)=>({id,parent,cpu:id,rssKiB:1024});
  const rows=[row(5,4),row(1,0),row(4,2),row(2,1),row(9,1),row(11,9)];
  const tree=sumTree(rows,[2,4]);
  assert.equal(tree.rssMiB,3);
  assert.equal(tree.count,3);
  assert.equal(sumTree(rows,[2,9]).count,5);
  assert.throws(()=>sumTree(rows,[3]));
});
test("CPU time uses one core and marks incomplete intervals",()=>{
  assert.equal(cpuSeconds("02:04.72"),124.72);
  assert.equal(cpuSeconds("1-02:05:07"),93907);
  const before={at:0,cpu:new Map([[1,1],[2,3]]),rssMiB:30,count:2};
  const after={at:5000,cpu:new Map([[1,1.5],[9,99]]),rssMiB:30,count:2};
  const result=summarize([before,after]);
  assert.equal(result.cpuOneCorePercent,10);
  assert.equal(result.missingTailIntervals,1);
});
