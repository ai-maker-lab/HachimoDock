// Passive sampler for an already running client. No application launch,
// recordings, desktop automation or command-line data. Only report aggregates.
import { execFile } from "node:child_process";
import { promisify } from "node:util";
import { setTimeout as wait } from "node:timers/promises";
import { performance } from "node:perf_hooks";
import { pathToFileURL } from "node:url";
import { realpathSync } from "node:fs";
import { join } from "node:path";

const run=promisify(execFile);
export function cpuSeconds(clock) {
  const match=/^(?:(\d+)-)?(?:(\d+):)?(\d+):(\d+(?:\.\d+)?)$/.exec(clock);
  if (!match) throw Error("Unexpected CPU time");
  const [,days=0,hours=0,minutes,seconds]=match;
  return Number(days)*86400+Number(hours)*3600+Number(minutes)*60+Number(seconds);
}
export function sumTree(rows, roots) {
  const included=new Set(roots);
  if (!roots.every(pid=>rows.some(row=>row.id===pid))) throw Error("A requested process is not running");
  let before;
  do {
    before=included.size;
    for (const {parent,id} of rows) if(included.has(parent)) included.add(id);
  } while(included.size!==before);
  const selected=rows.filter(row=>included.has(row.id));
  const rssMiB=selected.reduce((total,row)=>total+row.rssKiB,0)/1024;
  const cpu=new Map(selected.map(({id,cpu})=>[id,cpu]));
  return {cpu,rssMiB,count:selected.length};
}
async function sample(roots) {
  const options={timeout:10000,encoding:"utf8",maxBuffer:8*1024*1024,windowsHide:true,env:{...process.env,LC_ALL:"C"}};
  let rows;
  if (process.platform==="win32") {
    const command="Get-CimInstance Win32_Process -Property ProcessId,ParentProcessId,WorkingSetSize,KernelModeTime,UserModeTime | ForEach-Object { '{0} {1} {2} {3} {4}' -f $_.ProcessId,$_.ParentProcessId,$_.WorkingSetSize,$_.KernelModeTime,$_.UserModeTime }";
    const shell=join(process.env.SystemRoot,"System32","WindowsPowerShell","v1.0","powershell.exe");
    const {stdout}=await run(shell,["-NoProfile","-NonInteractive","-Command",command],options);
    rows=stdout.trim().split(/\r?\n/).map(line=>{
      const [id,parent,rss,kernel,user]=line.trim().split(/\s+/).map(Number);
      return {id,parent,rssKiB:rss/1024,cpu:(kernel+user)/1e7};
    });
  } else {
    const {stdout}=await run("/bin/ps",["-axo","pid=,ppid=,rss=,time="],options);
    rows=stdout.trim().split(/\r?\n/).map(line=>{
      const [id,parent,rss,clock]=line.trim().split(/\s+/);
      return {id:Number(id),parent:Number(parent),rssKiB:Number(rss),cpu:cpuSeconds(clock)};
    });
  }
  const result=sumTree(rows,roots);
  if(!Number.isFinite(result.rssMiB)||Array.from(result.cpu.values()).some(x=>!Number.isFinite(x)))
    throw Error("Missing CPU or working set values");
  return {...result,at:performance.now()};
}
export function summarize(history) {
  const rss=history.map(h=>h.rssMiB).sort((a,b)=>a-b);
  const duration=(history.at(-1).at-history[0].at)/1000;
  if (!(duration>0)) throw Error("Insufficient elapsed time");
  let cpu=0,dropped=0;
  for(let i=1;i<history.length;i++) {
    for (const [id,prior] of history[i-1].cpu) {
      const current=history[i].cpu.get(id);
      if(current==null || current<prior) { dropped++;continue; }
      cpu+=current-prior;
    }
  }
  const rounded=x=>Math.round(x*1000)/1000;
  return {samples:history.length,seconds:rounded(duration),cpuOneCorePercent:rounded(cpu*100/duration),
    rssMedianMiB:rounded(rss[Math.floor(rss.length/2)]),rssP95MiB:rounded(rss[Math.ceil(.95*rss.length)-1]),
    minProcesses:Math.min(...history.map(h=>h.count)),maxProcesses:Math.max(...history.map(h=>h.count)),
    missingTailIntervals:dropped};
}
if (process.argv[1] && import.meta.url===pathToFileURL(realpathSync(process.argv[1])).href) {
  const roots=(process.argv[2]||"").split(",").map(Number);
  const duration=Number(process.argv[3]||1800);
  if (!roots.every(id=>Number.isSafeInteger(id)&&id>1)||!Number.isInteger(duration)||duration<2||duration>86400)
    throw Error("Usage node scripts/benchmark-runtime.mjs CLIENT_PID[,EXTRA_WEBVIEW_PID] [SECONDS]");
  const history=[await sample(roots)];
  const end=history[0].at+duration*1000;
  do {
    await wait(Math.max(1,Math.min(5000,end-performance.now())));
    history.push(await sample(roots));
  } while(performance.now()<end);
  console.log(JSON.stringify({platform:process.platform,rootCount:roots.length,...summarize(history)},null,2));
}
