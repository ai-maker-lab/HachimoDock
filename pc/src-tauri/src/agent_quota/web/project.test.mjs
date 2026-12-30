// Run with node --test src/agent_quota/web/project.test.mjs.
// A synthetic first-party context only. No real browser, account, or HTTP.
import test from 'node:test';
import assert from 'node:assert/strict';
import vm from 'node:vm';
import { readFileSync } from 'node:fs';
const source = readFileSync(new URL('./project.js', import.meta.url), 'utf8');
const work = 'https://www.workbuddy.cn/profile/plans-usage';
const doubao = 'https://www.doubao.com/member/quota-management';
const balanced = {code:0,data:{Packages:[
  {CapacityUnit:'credits',CycleTotalCapacity:'200.5',CycleRemainCapacity:'130',CycleFrozenCapacity:'2',Private:'secret'},
  {CapacityUnit:'requests',CycleTotalCapacity:1000,CycleRemainCapacity:500}],
  CreditGroups:[{Kind:'benefit',CycleTotalCapacity:900}],Private:'secret'}};
const period = {window_type:1,used_percent:0,start_time:1000,end_time:8000,less_than_one_percent:true};
const week = {window_type:2,used_percent:20,start_time:1000,end_time:604801000,less_than_one_percent:false};
const groups = (...gs) => ({code:0,data:{window_limit_section:{window_limit_groups:gs}}});
const group = (...windows) => ({feature_group:'general',window_limits:windows});
async function run(provider, body, {href, frame, display=[], status=200, redirected=false, target}={}) {
  const page = provider === 'workbuddy' ? work : doubao;
  const window = {};
  window.top = frame ? {} : window;
  const requests=[];
  const document = {readyState:'complete',body:{},createTreeWalker(){
    const nodes = display.map(([label,line]) => ({
      length:label.length, data:label, parentElement:{
        innerText:line, childElementCount:2, closest(){return null},getClientRects(){return [1]}
      }}));
    return {nextNode(){return nodes.shift()}};
  }};
  const context=vm.createContext({document,window,location:new URL(href || page),AbortController,TextDecoder,
    setTimeout,clearTimeout,NodeFilter:{SHOW_TEXT:4},
    async fetch(url,opts) {
      requests.push([url,opts]);
      const result=new Response(JSON.stringify(body), {status,headers:{'Content-Type':'application/json'}});
      return Object.defineProperties(result,{url:{value:target || url},redirected:{value:redirected}});
    }});
  const js = new vm.Script(source.replace('__PROVIDER__',provider).replace('__INTERACTIVE__','false')
    .replace('__GENERATION__','quota-official-test'));
  js.runInContext(context);
  await new Promise(resolve=>setImmediate(resolve));
  const projected=js.runInContext(context);
  js.runInContext(context);
  assert.ok(requests.length<=1);
  for (const [url,opts] of requests) {
    assert.equal(new URL(url).origin,new URL(page).origin);
    assert.equal(opts.method,'POST');
    assert.equal(opts.credentials,'same-origin');
    assert.equal(opts.mode,'same-origin');
    assert.equal(opts.redirect,'error');
    assert.equal(opts.body,provider==='workbuddy'?'{}':'{"product_line":"membership"}');
  }
  return {value:JSON.parse(JSON.stringify(projected)),calls:requests.length};
}
test('WorkBuddy projects only credit packages, without rewards duplication or private fields',async()=>{
  assert.deepEqual(await run('workbuddy',balanced),{calls:1,value:{packages:[{total:'200.5',remaining:'130',frozen:'2'}]}});
  for(const input of [{...balanced,code:401},{code:0,data:{Packages:[]}},
    {code:0,data:{Packages:[{CapacityUnit:'credits',CycleTotalCapacity:'-3',CycleRemainCapacity:'7'}]}},
    {code:0,data:{Packages:[{CapacityUnit:'credits',CycleTotalCapacity:'3',CycleRemainCapacity:{text:'secret'}}]}}]){
    assert.equal((await run('workbuddy',input)).value,null);
  }
});
test('Doubao returns only the two distinct general quota windows',async()=>{
  const body=groups(group({...period,Private:'secret'},week),{feature_group:'message',window_limits:[period]});
  assert.deepEqual((await run('doubao-work',body)).value,{windows:[period,week]});
  for (const input of [groups(group(period),group(week)),groups(group(period,period)),groups(group({...week,used_percent:-1})),
    groups(group({...period,used_percent:70})),groups(group({...week,used_percent:undefined})),groups(group({...week,start_time:'secret'}))])
    assert.equal((await run('doubao-work',input)).value,null);
});
test('Other origins, paths and subframes do not start a query',async()=>{
  for(const opts of [{href:doubao},{href:work.replace('.cn/','.cn.invalid/')},{href:work.replace('https','http')},
    {href:work+'/notes'},{frame:true}])
    assert.deepEqual(await run('workbuddy',balanced,opts),{calls:0,value:null});
});
test('Invalid responses and redirects are discarded',async()=>{
  for(const opts of [{status:401},{redirected:true},{target:'https://www.workbuddy.cn/other'}])
    assert.equal((await run('workbuddy',balanced,opts)).value,null);
  assert.equal((await run('workbuddy',{...balanced,padding:'a'.repeat(280000)})).value,null);
});
test('Visible fallback requires explicit units and never confuses remaining with consumed',async()=>{
  const credit=['剩余积分','剩余积分\n1,520.5 / 2,000 积分'];
  assert.deepEqual((await run('workbuddy',{}, {display:[credit]})).value,{packages:[{remaining:'1520.5',total:'2000'}]});
  assert.equal((await run('workbuddy',{}, {display:[credit,credit]})).value,null);
  for(const line of ['7 天 剩余 28%','7 天 已用 120%', '7 天 28%'])
    assert.equal((await run('doubao-work',{}, {display:[['7 天',line]]})).value,null);
  assert.deepEqual((await run('doubao-work',{}, {display:[['当前时段','当前时段 已用 < 1%']]})).value,
    {windows:[{window_type:1,used_percent:0,less_than_one_percent:true}]});
});
