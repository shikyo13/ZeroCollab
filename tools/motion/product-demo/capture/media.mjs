import {createHash} from 'node:crypto';
import {createReadStream} from 'node:fs';
import fs from 'node:fs/promises';
import path from 'node:path';
import {execFile} from 'node:child_process';
import {promisify} from 'node:util';

export const exec=promisify(execFile);
export const finite=n=>typeof n==='number'&&Number.isFinite(n);
export function check(condition,message){if(!condition)throw Error(message);}
export function rounded(n){return Math.round(n*1000000)/1000000;}
export function size(value){
  check(value&&[value.width,value.height].every(n=>Number.isInteger(n)&&n>0&&n<=16384),'viewport requires integer width and height between 1 and 16384');
  return {width:value.width,height:value.height};
}
export function geometry(point,rect,{width,height}){
  const got={};
  if(rect!==undefined){
    check(Array.isArray(rect)&&rect.length===4&&rect.every(finite)&&rect[2]>0&&rect[3]>0,'rect must be [x,y,width,height] with positive size');
    got.rect=rect.map(rounded);
    got.normalizedRect=rect.map((n,i)=>rounded(n/(i%2?height:width)));
    point??=[rect[0]+rect[2]/2,rect[1]+rect[3]/2];
  }
  if(point!==undefined){
    check(Array.isArray(point)&&point.length===2&&point.every(finite)&&point[0]>=0&&point[1]>=0&&point[0]<width&&point[1]<height,'point must be [x,y] inside the recorded viewport');
    got.point=point.map(rounded);
    got.normalizedPoint=[rounded(point[0]/width),rounded(point[1]/height)];
  }
  return got;
}
export function anchorRects(entries,viewport){
  check(!entries||(typeof entries==='object'&&!Array.isArray(entries)),'anchors must be named rectangles');
  return Object.fromEntries(Object.entries(entries??{}).map(([name,rect])=>{
    const {rect:r,normalizedRect}=geometry(undefined,rect,viewport);
    return [name,{rect:r,normalizedRect}];
  }));
}
export async function digest(file){
  const hash=createHash('sha256');
  for await(const bytes of createReadStream(file))hash.update(bytes);
  return hash.digest('hex');
}
export async function metadata(file,ffprobe){
  const {stdout}=await exec(ffprobe,['-v','error','-select_streams','v:0','-show_entries','stream=width,height:format=duration','-of','json',file],{windowsHide:true,timeout:60000});
  const value=JSON.parse(stdout);
  check(value.streams?.length, 'No video stream in '+file);
  return {...size(value.streams[0]),duration:Number(value.format?.duration)};
}
async function pngSize(file){
  const handle=await fs.open(file,'r');
  try{
    const buf=Buffer.alloc(24);const {bytesRead}=await handle.read(buf,0,24,0);
    if(bytesRead!==24||!buf.subarray(0,8).equals(Buffer.from('89504e470d0a1a0a','hex'))||buf.toString('ascii',12,16)!=='IHDR')return null;
    return size({width:buf.readUInt32BE(16),height:buf.readUInt32BE(20)});
  }finally{await handle.close();}
}
async function png(source,dest,ffmpeg,atMs){
  if(atMs==null&&await pngSize(source)){await fs.copyFile(source,dest);return;}
  const args=['-nostdin','-v','error','-i',source,...(atMs==null?[]:['-ss',(atMs/1000).toFixed(6)]),'-map','0:v:0','-frames:v','1','-update','1','-y',dest];
  await exec(ffmpeg,args,{windowsHide:true,timeout:120000});
  check(await pngSize(dest),'Unable to decode the requested image or clip time');
}
function sameSize(actual,wanted,label){
  check(actual?.width===wanted.width&&actual?.height===wanted.height,label+' must match viewport '+wanted.width+'x'+wanted.height+'; use the original aspect and pixel coordinates');
}
export async function captureMedia(request,base,out,tools){
  const viewport=size(request.viewport);
  const media=new Map();
  const shots=[];
  for(const item of request.shots){
    const {id,action}=item;
    const before='shots/'+id+'-before.png',after='shots/'+id+'-after.png';
    const receipt={id,before,after};
    const type=item.clip?'recording':'screenshots';
    if(type==='recording'){
      check(!item.before&&!item.after,'Choose clip or before/after images for '+id);
      const source=path.resolve(base,item.clip);
      let video=media.get(source);
      if(!video){
        const info=await metadata(source,tools.ffprobe);
        sameSize(info,viewport,'Source recording');
        const sha256=await digest(source),file='media/'+sha256.slice(0,20)+path.extname(source).toLowerCase();
        await fs.mkdir(path.join(out,'media'),{recursive:true});await fs.copyFile(source,path.join(out,file));
        video={file,sha256,durationMs:rounded(info.duration*1000)};media.set(source,video);
      }
      check([item.beforeMs,item.afterMs].every(t=>finite(t)&&t>=0&&t<video.durationMs)&&item.afterMs>item.beforeMs,'beforeMs and afterMs must be increasing decoded times within '+id);
      if(item.actionMs!==undefined)check(finite(item.actionMs)&&item.beforeMs<=item.actionMs&&item.actionMs<=item.afterMs,'actionMs must lie between beforeMs and afterMs');
      await png(source,path.join(out,before),tools.ffmpeg,item.beforeMs);await png(source,path.join(out,after),tools.ffmpeg,item.afterMs);
      receipt.recording={...video,beforeMs:item.beforeMs,afterMs:item.afterMs,...(item.actionMs===undefined?{}:{actionMs:item.actionMs})};
    }else{
      check(typeof item.before==='string'&&typeof item.after==='string','Each media shot needs before and after image paths or a clip');
      await png(path.resolve(base,item.before),path.join(out,before),tools.ffmpeg);
      await png(path.resolve(base,item.after),path.join(out,after),tools.ffmpeg);
    }
    for(const file of [before,after])sameSize(await pngSize(path.join(out,file)),viewport,file);
    receipt.action={kind:action?.kind||'change',...geometry(action?.point,action?.rect,viewport),provenance:'author-supplied'};
    receipt.anchors={before:anchorRects(item.anchors?.before,viewport),after:anchorRects(item.anchors?.after,viewport)};
    receipt.result={kind:'supplied-media',...(typeof item.result==='string'?{description:item.result}:{})};
    shots.push(receipt);
  }
  return {viewport,shots};
}
