import test from "node:test";
import assert from "node:assert/strict";
import {confirmFieldLink} from "./field-links.js";
const link={alias:"read",component:"lab-counter",field:"score",unit:"percent",state:"locked"};
const offer={...link,sourceHash:"0123456789abcdef",ttlSec:60};

test("a field confirmation only forwards the declared alias and reviewed revision",()=>{
  const result=confirmFieldLink(link,{...offer,extra:"never",operation:"run"},"lab-view");
  assert.deepEqual(result.args,{alias:"read",sourceHash:offer.sourceHash});
  for (const s of ["lab-view","lab-counter","score","percent","60"]) assert.ok(result.description.includes(s));
});

test("a changed unit, participant, field, invalid lifetime or missing hash cannot be confirmed",()=>{
  for(const change of [{component:"other"},{unit:"seconds"},{field:"different"},{sourceHash:""},
                       {ttlSec:0},{ttlSec:3601},{ttlSec:1.5},{ttlSec:"60"}]){
    assert.throws(()=>confirmFieldLink(link,{...offer,...change},"lab-view"));
  }
  assert.throws(()=>confirmFieldLink({...link,state:"offline"},offer,"lab-view"));
});

import {visibleFieldSnapshot} from "./field-links.js";
test("failed polling clears direct and computed values but retains revoke metadata",()=>{
  const data={fieldLinks:[{...link,state:"ready"}], variables:{score:17,derived:"score=17"},
    values:{}, ui:{context:"prior"}, enabled:true, data:{}, collectionView:{}};
  const snapshot=visibleFieldSnapshot(data,false);
  assert.equal(snapshot.enabled,false);
  assert.equal(snapshot.fieldLinks[0].alias,"read");
  for(const key of ["variables","values","ui","data","collectionView"]) assert.ok(!(key in snapshot));
  assert.equal(visibleFieldSnapshot(data,true),data);
  const other={...data,fieldLinks:[]};
  assert.equal(visibleFieldSnapshot(other,false),other);
});
