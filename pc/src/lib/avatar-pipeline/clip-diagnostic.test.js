import test from "node:test";
import assert from "node:assert/strict";
import { probeClip } from "./clip-diagnostic.js";

function box(type, payload=Buffer.alloc(0), extended=false) {
  const header=Buffer.alloc(extended?16:8);
  header.writeUInt32BE(extended?1:8+payload.length);
  if(extended) header.writeUInt32BE(16+payload.length,12);
  header.write(type,4,4,"ascii");
  return Buffer.concat([header,payload]);
}
function clip(codec) {
  let track=box("stsd", Buffer.concat([Buffer.alloc(8),box(codec)]));
  for(const name of ["stbl","minf","mdia","trak","moov"]) track=box(name,track);
  return Buffer.concat([box("ftyp"),box("mdat", Buffer.from("avc1 PRIVATE"),true),track]);
}
test("bounded clip metadata respects byte offsets and actual video sample entry",()=>{
  for(const [tag,codec] of [["avc1","h264"],["hev1","hevc"],["av01","av1"],["vp09","vp9"],["xxxx","unknown"]]){
    const bytes=Buffer.concat([Buffer.from("xx"),clip(tag)]).subarray(2);
    assert.deepEqual(probeClip(bytes),{container:"mp4",structure:"complete",codec});
    assert.equal(probeClip(bytes.subarray(0,-1)).structure,"truncated");
  }
  assert.equal(probeClip(box("ftyp")).structure,"missing_boxes");
  assert.equal(probeClip(Buffer.concat(Array(3000).fill(box("free")))).structure,"unknown");
});
test("error responses and untrusted input yield no content",()=>{
  for(const [data,container] of [["  <!doctype html>PRIVATE","html"],['\ufeff {"private":"PRIVATE"}',"json"],["PRIVATE","unknown"]]){
    const info=probeClip(Buffer.from(data));
    assert.equal(info.container,container);
    assert.ok(!JSON.stringify(info).includes("PRIVATE"));
  }
  for(const input of [null,{},new Uint8Array(0),Buffer.from([0,0,0,2,109,100,97,116])])assert.doesNotThrow(()=>probeClip(input));
});
