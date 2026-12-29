import { launch } from 'blitsen/test';
import { createRequire } from 'node:module';
import path from 'node:path';
import { fileURLToPath } from 'node:url';
import { mkdtemp, mkdir, cp, rm, writeFile } from 'node:fs/promises';
import os from 'node:os';
const require = createRequire(import.meta.url);
const platform = {linux:'linux',darwin:'darwin',win32:'win32'}[process.platform];
const arch = process.arch;
const runtime=path.join(path.dirname(require.resolve(`@blitsen/${platform}-${arch}/package.json`)),
  platform==='win32'?'blitsen-runtime.exe':'blitsen-runtime');
const fixture=fileURLToPath(new URL('../../examples/html-app/',import.meta.url));
const out=fileURLToPath(new URL('../../evidence/',import.meta.url));
const temp=await mkdtemp(path.join(os.tmpdir(),'rex-preview-html-'));
await mkdir(out,{recursive:true});
const options={width:800,height:420,timeout:20_000,env: {HOME:temp,XDG_CONFIG_HOME:temp,XDG_DATA_HOME:temp}};
try {
  const positive=path.join(temp,'positive');await cp(fixture,positive,{recursive:true});
  const app=await launch(runtime,{...options,args:[positive]});
  try {
    await app.waitFor(()=>!!document.querySelector('#filter'));
    await app.assert(()=>document.querySelector('#out').textContent==='未筛选');
    await app.screenshot(path.join(out,'html-before.png'));
    await app.click('#filter');
    await app.assert(()=>document.querySelector('#out').textContent==='已筛选');
    await app.screenshot(path.join(out,'html-after.png'));
    const events=await app.eventLog();
    if(!events.some(e=>e.type==='click'&&e.target?.id==='filter')) throw Error('No pointer click receipt');
    await writeFile(path.join(out,'html-positive-events.json'),JSON.stringify(events,null,2));
    console.log('PASS: module script and native pointer click');
  } finally { await app.close(); }
  const negative=path.join(temp,'negative');await mkdir(negative);
  await cp(path.join(fixture,'inline-handler-negative.html'),path.join(negative,'index.html'));
  const app2=await launch(runtime,{...options,args:[negative]});
  try {
    await app2.waitFor(()=>!!document.querySelector('#filter'));
    await app2.click('#filter');
    const output=await app2.evaluate(()=>document.querySelector('#out').textContent);
    await writeFile(path.join(out,'html-inline-result.json'), JSON.stringify({output,expected:"已筛选",matches:output==="已筛选"},null,2));
    console.log('Inline classic onclick compatibility:',output==="已筛选"?"PASS":"FAIL (documented limitation)");
  } finally { await app2.close(); }
} finally { await rm(temp,{recursive:true,force:true}); }
