#!/usr/bin/env node
import fs from 'node:fs/promises';
import path from 'node:path';
import {captureMedia,check,digest} from './media.mjs';
import {captureFixture} from './fixture.mjs';

const help='node capture/capture.mjs --request request.json --out new-directory [--browser chromium] [--ffmpeg ffmpeg] [--ffprobe ffprobe]';
try{
  const args=process.argv.slice(2);
  if(args.includes('--help')){console.log(help);process.exit(0);}
  const opts={};
  for(let i=0;i<args.length;i+=2){check(['--request','--out','--browser','--ffmpeg','--ffprobe'].includes(args[i])&&args[i+1],help);opts[args[i].slice(2)]=args[i+1];}
  check(opts.request&&opts.out,help);const requestPath=path.resolve(opts.request),out=path.resolve(opts.out),base=path.dirname(requestPath);
  const request=JSON.parse((await fs.readFile(requestPath,'utf8')).replace(/^\uFEFF/,''));
  check(request.version===1&&Array.isArray(request.shots)&&request.shots.length>0,'Provide version 1 and at least one shot');
  const ids=new Set();for(const {id} of request.shots){
    check(typeof id==='string'&&/^[a-z0-9][a-z0-9-]{0,63}$/.test(id)&&!ids.has(id),'Use unique lower-case shot ids of up to 64 characters');ids.add(id);
  }
  const parent=path.dirname(out);await fs.mkdir(parent,{recursive:true});
  try{await fs.lstat(out);throw Error('Capture destination already exists. Use a new --out directory.');}catch(e){if(e.code!=='ENOENT')throw e;}
  const stage=await fs.mkdtemp(path.join(parent,'.product-capture-'));
  try{
    await fs.mkdir(path.join(stage,'shots'));
    const inputs=request.fixture?await captureFixture(request,base,stage,opts.browser):await captureMedia(request,base,stage,{ffmpeg:opts.ffmpeg||'ffmpeg',ffprobe:opts.ffprobe||'ffprobe'});
    for(const shot of inputs.shots){shot.hashes={before:await digest(path.join(stage,shot.before)),after:await digest(path.join(stage,shot.after))};shot.result.frameBytesChanged=shot.hashes.before!==shot.hashes.after;}
    const receipt={version:1,source:request.fixture?'isolated-local-browser':'supplied-media',...inputs};
    await fs.writeFile(path.join(stage,'capture.json'),JSON.stringify(receipt,null,2)+'\n');
    await fs.rename(stage,out);console.log(JSON.stringify({receipt:path.join(out,'capture.json'),shots:inputs.shots.map(s=>s.id)},null,2));
  }catch(e){await fs.rm(stage,{recursive:true,force:true});throw e;}
}catch(e){console.error(e.message);process.exitCode=1;}
