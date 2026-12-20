#!/usr/bin/env node
import {execFile,spawn} from 'node:child_process';
import {createRequire} from 'node:module';
import {fileURLToPath} from 'node:url';
import {promisify} from 'node:util';
import fs from 'node:fs/promises';
import {watch} from 'node:fs';
import os from 'node:os';
import path from 'node:path';
import {randomUUID} from 'node:crypto';
import Ajv from 'ajv/dist/2020.js';
import {makeScore} from './score.mjs';
import {findBrowser} from '../capture/fixture.mjs';
const kit=path.dirname(path.dirname(fileURLToPath(import.meta.url))),require=createRequire(import.meta.url),exec=promisify(execFile);
const help='node scripts/film.mjs validate|storyboard|render|studio [--manifest demo.json] [--output path] [--browser executable] [--scale 0.5] [--concurrency 4] [--overwrite]';
const check=(ok,msg)=>{if(!ok)throw Error(msg);};
const within=(root,file)=>{const r=path.relative(root,file);return r!==''&&!path.isAbsolute(r)&&r!=='..'&&!r.startsWith('..'+path.sep);};
const assets=f=>[...new Set([f.logo,f.soundtrack,...f.shots.flatMap(s=>[s.before,s.after])].filter(Boolean))];
async function exists(file){try{await fs.lstat(file);return true;}catch(e){if(e.code==='ENOENT')return false;throw e;}}
async function realAssets(film,root){
  const dir=await fs.realpath(root),found=[];
  for(const ref of assets(film)){
    let actual;try{actual=await fs.realpath(path.resolve(dir,ref));}catch{throw Error('Missing public asset '+ref);}
    check(within(dir,actual)&&(await fs.stat(actual)).isFile(),'Asset escapes the public directory: '+ref);found.push([ref,actual]);
  }
  return found;
}
async function validate(film,dir){
  const schema=JSON.parse(await fs.readFile(path.join(kit,'demo.schema.json'),'utf8')),ajv=new Ajv({allErrors:true,strict:false});
  const ok=ajv.compile(schema);check(ok(film),ajv.errorsText(ok.errors,{separator:'\n'}));
  const ids=new Set();let total=0;
  for(const shot of film.shots){
    check(!ids.has(shot.id),'Duplicate shot id '+shot.id);ids.add(shot.id);total+=shot.frames;
    if(shot.actionAt!==undefined)check(shot.actionAt<shot.frames,'actionAt must occur before the end of '+shot.id);
    for(const rect of [shot.target,...(shot.layers||[]).map(x=>x.rect)].filter(Boolean)){
      const [x,y,w,h]=rect;check(w>0&&h>0&&x+w<=1.000001&&y+h<=1.000001,'Rectangle exceeds the source viewport in '+shot.id);
    }
    if(shot.kind==='interaction')check(shot.after||/\.(mp4|m4v|mov|webm)$/i.test(shot.before),'Interaction '+shot.id+' needs a captured after image or recorded footage');
    if(shot.startFrame!==undefined||shot.speed!==undefined)check(/\.(mp4|m4v|mov|webm)$/i.test(shot.before),'Video timing used with a still image in '+shot.id);
  }
  const files=await realAssets(film,dir);return {files,total};
}
function story(film){
  let from=0;const chosen=[];
  for(const shot of film.shots){
    const pick=(local,phase)=>chosen.push({id:shot.id,phase,frame:from+Math.max(0,Math.min(shot.frames-1,Math.round(local))),proof:shot.proof});
    if(shot.kind==='interaction'){pick(shot.actionAt-1,'before-action');pick(shot.actionAt+Math.min(15,shot.frames-shot.actionAt-1),'after-action');}
    else pick(shot.frames*(shot.kind==='close'?.73:.50),shot.kind);
    from+=shot.frames;
  }
  return chosen;
}
async function stagePublic(files,pub){
  for(const [ref,from] of files){const dest=path.join(pub,ref);await fs.mkdir(path.dirname(dest),{recursive:true});await fs.copyFile(from,dest);}
  await fs.cp(path.join(kit,'public','fonts'),path.join(pub,'fonts'),{recursive:true});
}
async function publishFile(temp,dest,overwrite){
  if(overwrite)await fs.rename(temp,dest);else{await fs.link(temp,dest);await fs.unlink(temp);}
}
async function main(){
  const [verb,...argv]=process.argv.slice(2);if(verb==='--help'||argv.includes('--help')){console.log(help);return;}
  check(['validate','studio','storyboard','render'].includes(verb),help);const opts={};
  for(let i=0;i<argv.length;i++){const k=argv[i];if(k==='--overwrite'){opts.overwrite=true;continue;}
    check(['--manifest','--output','--out','--browser','--scale','--concurrency','--port','--ffmpeg'].includes(k)&&argv[i+1],help);
    opts[(k==='--out'?'--output':k).slice(2)]=argv[++i];
  }
  const manifest=path.resolve(opts.manifest??'demo.json'),dir=path.dirname(manifest),film=JSON.parse((await fs.readFile(manifest,'utf8')).replace(/^\uFEFF/,''));
  const {files,total}=await validate(film,path.join(dir,'public'));
  if(verb==='validate'){console.log(JSON.stringify({manifest,valid:true,frames:total,fps:60,seconds:total/60,shots:film.shots.length,files:files.length},null,2));return;}
  const scale=Number(opts.scale??(verb==='storyboard'?.5:1)),concurrency=Number(opts.concurrency??3);
  check(Number.isFinite(scale)&&scale>0&&scale<=2,'--scale must be greater than zero and at most 2');
  check(Number.isInteger(concurrency)&&concurrency>=1&&concurrency<=16,'--concurrency must be 1–16');
  const output=path.resolve(opts.output??path.join(dir,'outputs',verb==='storyboard'?'storyboard':'demo.mp4'));
  if(verb!=='studio'){check(!await exists(output)||(verb==='render'&&opts.overwrite),'Output already exists; use a new destination or --overwrite for a movie.');await fs.mkdir(path.dirname(output),{recursive:true});}
  const work=await fs.mkdtemp(path.join(os.tmpdir(),'product-demo-')),pub=path.join(work,'public');
  let browser,tempFile,storyDir,retained=false;
  try{
    await fs.mkdir(pub,{recursive:true});await stagePublic(files,pub);
    const inputProps={film};
    if(!film.soundtrack){await makeScore(film.shots,path.join(pub,'score.wav'));inputProps.score='score.wav';}
    if(verb==='studio'){
      const propsFile=path.join(work,'props.json');await fs.writeFile(propsFile,JSON.stringify(inputProps));
      const cli=path.join(path.dirname(require.resolve('@remotion/cli/package.json')),'remotion-cli.js');
      const args=[cli,'studio',path.join(kit,'src/index.ts'),'--props',propsFile,'--public-dir',pub,'--no-open',...(opts.port?['--port',opts.port]:[])];
      const child=spawn(process.execPath,args,{cwd:kit,stdio:'inherit',windowsHide:true});
      let timer,updates=Promise.resolve(),generation=0;
      const watcher=watch(dir,(_event,name)=>{
        if(name&&String(name)!==path.basename(manifest))return;
        clearTimeout(timer);
        timer=setTimeout(()=>{
          updates=updates.then(async()=>{
            const film=JSON.parse((await fs.readFile(manifest,'utf8')).replace(/^\uFEFF/,''));
            const updated=await validate(film,path.join(dir,'public'));
            await stagePublic(updated.files,pub);
            const props={film};
            if(!film.soundtrack){
              props.score='score-'+(++generation)+'.wav';
              await makeScore(film.shots,path.join(pub,props.score));
            }
            const tmpProps=propsFile+'.partial';
            await fs.writeFile(tmpProps,JSON.stringify(props));await fs.rename(tmpProps,propsFile);
          }).catch(error=>console.error('Film edit: '+error.message));
        },180);
      });
      const cleanup=()=>{if(child.exitCode===null)child.kill();};process.once('SIGINT',cleanup);process.once('SIGTERM',cleanup);
      try{await new Promise((resolve,reject)=>{child.once('error',reject);child.once('exit',c=>c===0||c===null?resolve():reject(Error('Studio exited '+c)));});}
      finally{watcher.close();clearTimeout(timer);await updates;process.off('SIGINT',cleanup);process.off('SIGTERM',cleanup);}return;
    }
    const [{bundle},{openBrowser,selectComposition,renderMedia,renderStill}]=await Promise.all([import('@remotion/bundler'),import('@remotion/renderer')]);
    const serveUrl=await bundle({entryPoint:path.join(kit,'src/index.ts'),rootDir:kit,publicDir:pub,outDir:path.join(work,'bundle'),enableCaching:true});
    const binary=opts.browser??process.env.PRODUCT_DEMO_BROWSER??await findBrowser(undefined,true).catch(()=>undefined);
    const chromeMode=binary&&!/headless[-_]shell/i.test(path.basename(binary))?'chrome-for-testing':'headless-shell';
    const chromiumOptions={headless:true,...(process.platform==='win32'?{flags:{'do-not-de-elevate':true}}:{})};
    browser=await openBrowser('chrome',{browserExecutable:binary,chromeMode,chromiumOptions,logLevel:'error'});
    const shared={serveUrl,inputProps,puppeteerInstance:browser,chromeMode,chromiumOptions,logLevel:'error'};
    const composition=await selectComposition({...shared,id:'ProductDemo'});
    if(verb==='render'){
      check(path.extname(output).toLowerCase()==='.mp4','Use an .mp4 output for the H.264/AAC export');
      tempFile=path.join(path.dirname(output),'.product-'+randomUUID()+'.mp4');
      await renderMedia({...shared,composition,outputLocation:tempFile,codec:'h264',audioCodec:'aac',audioBitrate:'256k',pixelFormat:'yuv420p',crf:17,x264Preset:'fast',imageFormat:'jpeg',jpegQuality:94,concurrency,scale,overwrite:false});
      await publishFile(tempFile,output,opts.overwrite);tempFile=undefined;
      console.log(JSON.stringify({path:output,frames:total,fps:60,width:Math.round(1920*scale),height:Math.round(1080*scale),seconds:total/60},null,2));
    }else{
      storyDir=await fs.mkdtemp(path.join(path.dirname(output),'.product-story-'));const samples=story(film);
      for(let i=0;i<samples.length;i++){
        const filename='frame-'+String(i).padStart(3,'0')+'.png';samples[i].file=filename;
        await renderStill({...shared,composition,frame:samples[i].frame,scale,imageFormat:'png',output:path.join(storyDir,filename)});
      }
      const sheet=path.join(storyDir,'contact-sheet.jpg');
      const ffmpeg=opts.ffmpeg??'ffmpeg';await exec(ffmpeg,['-nostdin','-v','error','-framerate','1','-i',path.join(storyDir,'frame-%03d.png'),'-vf',`scale=480:-2,tile=2x${Math.ceil(samples.length/2)}:padding=4:color=0x11171a`,'-frames:v','1','-update','1','-q:v','2',sheet],{windowsHide:true});
      await fs.writeFile(path.join(storyDir,'storyboard.json'),JSON.stringify({fps:60,frames:total,contactSheet:'contact-sheet.jpg',samples},null,2)+'\n');
      await fs.rename(storyDir,output);retained=true;
      console.log(JSON.stringify({directory:output,storyboard:path.join(output,'storyboard.json'),contactSheet:path.join(output,'contact-sheet.jpg'),samples:samples.length},null,2));
    }
  }finally{
    if(browser)await browser.close({silent:true});
    if(tempFile)await fs.rm(tempFile,{force:true});
    if(storyDir&&!retained)await fs.rm(storyDir,{recursive:true,force:true});
    await fs.rm(work,{recursive:true,force:true,maxRetries:6,retryDelay:160});
  }
}
main().catch(e=>{console.error(e.message||e);process.exitCode=1;});
