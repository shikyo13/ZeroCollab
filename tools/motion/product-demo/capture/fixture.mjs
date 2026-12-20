import {spawn} from 'node:child_process';
import {createServer} from 'node:http';
import fs from 'node:fs/promises';
import os from 'node:os';
import path from 'node:path';
import {setTimeout as wait} from 'node:timers/promises';
import {check,finite,geometry,anchorRects,size} from './media.mjs';

const types={'.html':'text/html','.js':'text/javascript','.mjs':'text/javascript','.css':'text/css','.svg':'image/svg+xml','.jpg':'image/jpeg','.jpeg':'image/jpeg','.png':'image/png','.webp':'image/webp','.woff2':'font/woff2','.json':'application/json','.mp4':'video/mp4','.webm':'video/webm'};
const within=(root,file)=>{const rel=path.relative(root,file);return !rel.startsWith('..'+path.sep)&&rel!=='..'&&!path.isAbsolute(rel);};

async function serverFor(root,entry){
  root=await fs.realpath(root);
  const input=await fs.realpath(path.resolve(root,entry));
  check(within(root,input)&&/\.html?$/i.test(input),'Fixture entry must be an HTML file within its dedicated root.');
  const server=createServer(async(req,res)=>{
    try{
      check(req.method==='GET'||req.method==='HEAD','Read-only fixture');
      const pathname=decodeURIComponent(new URL(req.url,'http://fixture.invalid').pathname);
      const target=await fs.realpath(path.join(root,pathname));check(within(root,target),'Outside fixture directory');
      const bytes=await fs.readFile(target);
      res.writeHead(200,{'content-type':types[path.extname(target).toLowerCase()]||'application/octet-stream','cache-control':'no-store','content-security-policy':"default-src 'self' data: blob:; script-src 'self' 'unsafe-inline'; style-src 'self' 'unsafe-inline'; connect-src 'self'; frame-src 'self'; form-action 'self'; object-src 'none'; base-uri 'self'"});
      res.end(req.method==='HEAD'?undefined:bytes);
    }catch{res.writeHead(404);res.end();}
  });
  await new Promise((ok,no)=>{server.once('error',no);server.listen(0,'127.0.0.1',ok);});
  const origin='http://127.0.0.1:'+server.address().port;
  return {url:origin+'/'+path.relative(root,input).split(path.sep).map(encodeURIComponent).join('/'),origin,close:()=>{server.closeAllConnections();return new Promise(ok=>server.close(ok));}};
}
export async function findBrowser(configured,preferHeadless=false){
  if(configured)return configured;
  const candidates=[];
  if(preferHeadless){
    const cache=process.env.PLAYWRIGHT_BROWSERS_PATH|| (process.platform==='win32'
      ?path.join(process.env.LOCALAPPDATA||os.homedir(),'ms-playwright')
      :path.join(os.homedir(),...(process.platform==='darwin'?['Library','Caches']:['.cache']),'ms-playwright'));
    const versions=(await fs.readdir(cache).catch(()=>[])).filter(n=>n.startsWith('chromium_headless_shell-')).sort((a,b)=>b.localeCompare(a,undefined,{numeric:true}));
    for(const version of versions){
      const folder=path.join(cache,version),platforms=await fs.readdir(folder,{withFileTypes:true});
      for(const platform of platforms.filter(p=>p.isDirectory())){
        const sub=path.join(folder,platform.name);
        for(const exe of ['chrome-headless-shell','headless_shell','chrome-headless-shell.exe','headless_shell.exe'])candidates.push(path.join(sub,exe));
      }
    }
  }
  candidates.push(...['chrome','google-chrome','chromium','chromium-browser','msedge']
    .flatMap(n=>(process.env.PATH||'').split(path.delimiter).map(d=>path.join(d,n+(process.platform==='win32'?'.exe':'')))));
  for(const dir of [process.env.PROGRAMFILES,process.env['PROGRAMFILES(X86)'],process.env.LOCALAPPDATA].filter(Boolean)){
    candidates.push(path.join(dir,'Google/Chrome/Application/chrome.exe'),path.join(dir,'Microsoft/Edge/Application/msedge.exe'));
  }
  candidates.push('/Applications/Google Chrome.app/Contents/MacOS/Google Chrome','/Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge');
  for(const file of candidates){try{await fs.access(file);return file;}catch{}}
  throw Error('Supply --browser with a locally installed Chrome, Chromium or Edge executable.');
}
async function connect(url){
  const ws=new WebSocket(url);await new Promise((ok,no)=>{ws.addEventListener('open',ok,{once:true});ws.addEventListener('error',()=>no(Error('Private Chromium endpoint unavailable')),{once:true});});
  const pending=new Map();const listeners=new Set();let id=0;
  const send=(method,params={},sessionId)=>new Promise((ok,no)=>{
    const n=++id;const timer=setTimeout(()=>{pending.delete(n);no(Error('Browser command timed out: '+method));},15000);
    pending.set(n,{ok,no,timer});ws.send(JSON.stringify({id:n,method,params,sessionId}));
  });
  ws.addEventListener('message',evt=>{const msg=JSON.parse(evt.data);if(!msg.id){for(const listener of listeners)listener(msg);return;}
    const job=pending.get(msg.id);if(!job)return;pending.delete(msg.id);clearTimeout(job.timer);
    if(msg.error)job.no(Error(msg.error.message));else job.ok(msg.result);
  });
  ws.addEventListener('close',()=>{for(const job of pending.values()){clearTimeout(job.timer);job.no(Error('Private Chromium session closed'));}pending.clear();});
  return {send,listen:callback=>listeners.add(callback),close:()=>ws.close()};
}
async function launch(binary,profile,viewport,origin){
  const args=['--headless=new','--disable-gpu','--disable-background-networking','--disable-sync','--no-first-run','--no-default-browser-check','--do-not-de-elevate','--remote-debugging-port=0','--remote-debugging-address=127.0.0.1','--disable-features=msImplicitSignin','--host-resolver-rules=MAP * ~NOTFOUND, EXCLUDE 127.0.0.1','--user-data-dir='+profile,'about:blank'];
  const child=spawn(binary,args,{stdio:'ignore',windowsHide:true});let failed;child.once('error',e=>{failed=e;});
  let conn;
  const close=async()=>{if(conn){await conn.send('Browser.close').catch(()=>{});conn.close();}if(child.exitCode===null&&!failed){await Promise.race([new Promise(ok=>child.once('exit',ok)),wait(850)]);if(child.exitCode===null)child.kill();}};
  try{
    let endpoint;for(let n=0;n<170;n++){if(failed)throw failed;
      try{const [port,route]=(await fs.readFile(path.join(profile,'DevToolsActivePort'),'utf8')).trim().split(/\r?\n/);if(port&&route){endpoint='ws://127.0.0.1:'+port+route;break;}}catch{}
      await wait(70);
    }
    check(endpoint,'Private Chromium startup timed out');conn=await connect(endpoint);
    const {browserContextId}=await conn.send('Target.createBrowserContext',{disposeOnDetach:true});
    const {targetId}=await conn.send('Target.createTarget',{url:'about:blank',browserContextId});
    const {sessionId}=await conn.send('Target.attachToTarget',{targetId,flatten:true});
    const send=(m,p)=>conn.send(m,p,sessionId);
    conn.listen(msg=>{
      if(msg.sessionId!==sessionId||msg.method!=='Fetch.requestPaused')return;
      const {request,requestId}=msg.params;
      const allowed=new URL(request.url).origin===origin;
      send(allowed?'Fetch.continueRequest':'Fetch.failRequest',allowed?{requestId}:{requestId,errorReason:'BlockedByClient'}).catch(()=>{});
    });
    await send('Network.setBypassServiceWorker',{bypass:true});
    await send('Fetch.enable',{patterns:[{urlPattern:'http*',requestStage:'Request'}]});
    await send('Page.enable');await send('Runtime.enable');await send('Emulation.setDeviceMetricsOverride',{...viewport,deviceScaleFactor:1,mobile:false});
    const evaluate=async expression=>{const result=await send('Runtime.evaluate',{expression,returnByValue:true,awaitPromise:true});if(result.exceptionDetails)throw Error(result.exceptionDetails.exception?.description||result.exceptionDetails.text);return result.result.value;};
    return {send,evaluate,close};
  }catch(e){await close();throw e;}
}

const nextPaint='(async()=>{await document.fonts.ready; await Promise.all([...document.images].map(img=>img.decode().catch(()=>{})));await new Promise(ok=>requestAnimationFrame(()=>requestAnimationFrame(ok)));})()';
async function element(page,selector,scroll=false,expected){
  check(typeof selector==='string'&&selector.length>0,'A fixture selector is required');
  for(let n=0;n<80;n++){
    const result=await page.evaluate(`(()=>{const els=document.querySelectorAll(${JSON.stringify(selector)});if(els.length>1)throw Error('Selector must identify one element');const e=els[0];if(!e)return null;
      if(${scroll})e.scrollIntoView({block:'nearest',inline:'nearest'});const r=e.getBoundingClientRect();const css=getComputedStyle(e);
      if(r.width<=0||r.height<=0||css.display==='none'||css.visibility==='hidden'||Number(css.opacity)===0)return null;
      const x=r.x+r.width/2,y=r.y+r.height/2;const text=(e.innerText??e.textContent??'').trim();
      return {rect:[r.x,r.y,r.width,r.height],point:[x,y],hittable:e.contains(document.elementFromPoint(x,y)),matches:${expected===undefined?'true':'text.includes('+JSON.stringify(expected)+')'}};})()`);
    if(result&&result.matches)return result;await wait(50);
  }
  throw Error('Expected visible fixture element or text did not appear: '+selector);
}
async function anchors(page,spec={},viewport){
  const pairs=await Promise.all(Object.entries(spec).map(async([name,selector])=>[name,(await element(page,selector)).rect]));
  return anchorRects(Object.fromEntries(pairs),viewport);
}
export async function captureFixture(request,base,out,binary){
  const viewport=size(request.viewport),fixture=request.fixture;
  check(typeof fixture.root==='string'&&typeof fixture.entry==='string','Provide fixture.root and fixture.entry for a local disposable site.');
  const serve=await serverFor(path.resolve(base,fixture.root),fixture.entry);
  const profile=await fs.mkdtemp(path.join(os.tmpdir(),'product-capture-'));
  let page;
  try{
    page=await launch(await findBrowser(binary),profile,viewport,serve.origin);
    await page.send('Page.navigate',{url:serve.url});
    await page.evaluate(nextPaint);
    const shots=[];let last=[viewport.width/2,viewport.height/2];
    const shot=async file=>{await page.evaluate(nextPaint);const {data}=await page.send('Page.captureScreenshot',{format:'png',fromSurface:true});await fs.writeFile(path.join(out,file),Buffer.from(data,'base64'));};
    for(const item of request.shots){
      const {id,action,expect}=item;
      check(action&&['click','fill'].includes(action.kind),'Fixture action.kind must be click or fill');
      check(expect&&typeof expect.selector==='string'&&(expect.text===undefined||typeof expect.text==='string'),'Each interaction needs an expect.selector and optional expect.text naming its visible result.');
      if(action.kind==='fill')check(typeof action.text==='string','fill needs action.text');
      const target=await element(page,action.selector,true);check(target.hittable,'Control center is covered or outside viewport: '+action.selector);
      const before='shots/'+id+'-before.png',after='shots/'+id+'-after.png';
      const prior=await anchors(page,item.anchors?.before,viewport);await shot(before);
      const t0=performance.now(),pointer=[];
      for(let i=0;i<=8;i++){const u=i/8;const x=last[0]+(target.point[0]-last[0])*u,y=last[1]+(target.point[1]-last[1])*u;
        await page.send('Input.dispatchMouseEvent',{type:'mouseMoved',x,y});pointer.push({type:'move',ms:Math.round(performance.now()-t0),point:[x,y]});if(i<8)await wait(15);
      }
      const [x,y]=target.point;for(const type of ['mousePressed','mouseReleased']){
        await page.send('Input.dispatchMouseEvent',{type,x,y,button:'left',buttons:type==='mousePressed'?1:0,clickCount:1});pointer.push({type:type==='mousePressed'?'down':'up',ms:Math.round(performance.now()-t0),point:[x,y]});
      }
      if(action.kind==='fill'){
        const selected=await page.evaluate(`(()=>{const e=document.querySelector(${JSON.stringify(action.selector)});if(document.activeElement!==e||typeof e.select!=='function'||e.type==='password')return false;e.select();return true;})()`);
        check(selected,'fill requires a focused non-password text input or textarea');await page.send('Input.insertText',{text:action.text});
      }
      const achieved=await element(page,expect.selector,false,expect.text);
      check(await page.evaluate('location.origin')===serve.origin,'Fixture navigated outside its private origin');
      const settle=item.settleMs??0;check(finite(settle)&&settle>=0&&settle<=10000,'settleMs must be 0–10000');if(settle)await wait(settle);
      await shot(after);const following=await anchors(page,item.anchors?.after,viewport);last=target.point;
      const result={kind:'observed-dom',selector:expect.selector,...(expect.text===undefined?{}:{visibleText:expect.text}),...geometry(undefined,achieved.rect,viewport)};
      shots.push({id,before,after,action:{kind:action.kind,selector:action.selector,...geometry(target.point,target.rect,viewport),provenance:'dispatched-dom',pointer},anchors:{before:prior,after:following},result});
    }
    return {viewport,shots};
  }finally{try{await page?.close();}finally{await serve.close();await fs.rm(profile,{recursive:true,force:true,maxRetries:6,retryDelay:150});}}
}
