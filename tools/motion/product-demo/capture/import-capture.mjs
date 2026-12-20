#!/usr/bin/env node
import fs from 'node:fs/promises';
import path from 'node:path';
import {createHash,randomUUID} from 'node:crypto';
import {check,digest,finite,rounded,size} from './media.mjs';

const help='node capture/import-capture.mjs --receipt capture.json --product "Product name" [--project directory] [--manifest demo.json] [--logo logo.svg] [--headline text] [--closing text] [--accent "#439674"] [--background "#10151a"] [--ink "#f1f3f4"] [--overwrite]';
const relative=(root,file)=>{const rel=path.relative(root,file);return rel!==''&&rel!=='..'&&!rel.startsWith('..'+path.sep)&&!path.isAbsolute(rel);};
const clamp=n=>Math.min(1,Math.max(0,n));
function clipped(rect){
  if(!rect)return;
  check(Array.isArray(rect)&&rect.length===4&&rect.every(finite),'Malformed normalized rectangle in receipt');
  const [x,y,w,h]=rect,left=clamp(x),top=clamp(y),right=clamp(x+w),bottom=clamp(y+h);
  check(right>left&&bottom>top,'Receipt rectangle does not intersect the viewport');
  return [left,top,rounded(right-left),rounded(bottom-top)];
}
function rectFor(action,viewport){
  if(action?.normalizedRect)return clipped(action.normalizedRect);
  if(!action?.normalizedPoint)return;
  const [x,y]=action.normalizedPoint;return clipped([x-3/viewport.width,y-3/viewport.height,6/viewport.width,6/viewport.height]);
}
function distinctLayers(anchors){
  const selected=[];
  for(const [label,data] of Object.entries(anchors??{})){
    const r=clipped(data.normalizedRect);if(!r)continue;
    if(selected.some(({rect:[x,y,w,h]})=>Math.max(0,Math.min(x+w,r[0]+r[2])-Math.max(x,r[0]))*Math.max(0,Math.min(y+h,r[1]+r[3])-Math.max(y,r[1]))>.02*Math.min(w*h,r[2]*r[3])))continue;
    selected.push({rect:r,label:label.slice(0,38)});if(selected.length===5)break;
  }
  return selected;
}
const bounded=(value,max,label)=>{check(typeof value==='string'&&value.trim().length>0&&value.trim().length<=max,label+' must be 1–'+max+' characters');return value.trim();};
async function run(){
  const args=process.argv.slice(2);if(args.includes('--help')){console.log(help);return;}
  const opts={};for(let i=0;i<args.length;i++){const key=args[i];if(key==='--overwrite'){opts.overwrite=true;continue;}
    check(['--receipt','--product','--project','--manifest','--logo','--headline','--closing','--accent','--background','--ink'].includes(key)&&args[i+1],help);opts[key.slice(2)]=args[++i];}
  check(opts.receipt&&opts.product,help);
  const product=bounded(opts.product,70,'product'),receiptPath=await fs.realpath(opts.receipt),receiptRoot=path.dirname(receiptPath);
  const receiptBytes=await fs.readFile(receiptPath),receipt=JSON.parse(receiptBytes.toString().replace(/^\uFEFF/,''));
  check(receipt.version===1&&Array.isArray(receipt.shots)&&receipt.shots.length>0,'Need a v1 capture receipt with at least one shot');
  const viewport=size(receipt.viewport);
  const project=path.resolve(opts.project??'.'),manifest=path.resolve(project,opts.manifest??'demo.json');
  check(relative(project,manifest)&&path.extname(manifest)==='.json','Choose a film manifest .json within the project');
  let placeholder=false;try{const prior=JSON.parse(await fs.readFile(manifest,'utf8'));placeholder=prior.product===''&&Array.isArray(prior.shots)&&!prior.shots.length;check(opts.overwrite||placeholder,'Existing film is preserved. Use a new --manifest filename or --overwrite.');}catch(e){if(e.code!=='ENOENT')throw e;}
  const slug=product.toLowerCase().normalize('NFKD').replace(/[^a-z0-9]+/g,'-').replace(/^-+|-+$/g,'').slice(0,46)||'product';
  let logoSha='',logoExt='';if(opts.logo){logoExt=path.extname(opts.logo).toLowerCase();check(['.png','.svg','.jpg','.jpeg','.webp'].includes(logoExt),'Use the supplied actual logo image (PNG, SVG, JPEG or WebP).');logoSha=await digest(opts.logo);}
  const code=createHash('sha256').update(receiptBytes).update(logoSha).digest('hex').slice(0,12);
  const prefix='product/'+slug+'-'+code,assetRoot=path.join(project,'public','product'),dest=path.join(project,'public',prefix);
  await fs.mkdir(assetRoot,{recursive:true});const stage=await fs.mkdtemp(path.join(assetRoot,'.import-'));
  const files=new Map();
  const copy=async(file,sha)=>{
    check(typeof file==='string'&&!path.isAbsolute(file)&&!file.includes('\\')&&!file.split('/').includes('..')&&file.split('/').every(Boolean),'Receipt has an invalid relative media path');
    const local=await fs.realpath(path.join(receiptRoot,file));check(relative(receiptRoot,local),'Receipt media escapes its directory');
    check(typeof sha==='string'&&await digest(local)===sha,'Receipt media no longer matches its recorded hash: '+file);
    if(!files.has(file)){const out=path.join(stage,file);await fs.mkdir(path.dirname(out),{recursive:true});await fs.copyFile(local,out);files.set(file,sha);}
    return prefix+'/'+file;
  };
  const shotlist=[];
  const proof=(shot)=>('capture.json#'+shot.id+' · '+(shot.action?.provenance??'supplied')+' · '+(shot.result?.visibleText??shot.result?.description??'Before and after frames')+' · '+shot.hashes.before.slice(0,12)+' → '+shot.hashes.after.slice(0,12)).slice(0,600);
  try{
    for(let i=0;i<receipt.shots.length;i++){
      const source=receipt.shots[i];check(/^[a-z0-9][a-z0-9-]{0,63}$/.test(source.id),'Invalid receipt shot id');
      const before=await copy(source.before,source.hashes?.before),after=await copy(source.after,source.hashes?.after);
      const ref=proof(source),target=rectFor(source.action,viewport),baseId=(i+1)+'-'+source.id.slice(0,40);
      if(i===0)shotlist.push({id:'establish',kind:'establish',frames:150,before,proof:ref});
      let beforeMedia=before,frames=240,actionAt=110,clipProps={};
      if(source.recording){
        const r=source.recording;beforeMedia=await copy(r.file,r.sha256);frames=Math.max(24,Math.min(3600,Math.round((r.afterMs-r.beforeMs)*.06)));
        clipProps={startFrame:Math.round(r.beforeMs*.06)};
        actionAt=Math.max(1,Math.min(frames-1,r.actionMs==null?Math.round(frames*.48):Math.round((r.actionMs-r.beforeMs)*.06)));
      }
      const pointer=source.action?.pointer?.[0]?.point;
      const pointerFrom=pointer?[clamp(pointer[0]/viewport.width),clamp(pointer[1]/viewport.height)]:undefined;
      if(target)shotlist.push({id:'act-'+baseId,kind:'interaction',frames,before:beforeMedia,...(source.recording?{}:{after}),...clipProps,target,actionAt,...(pointerFrom?{pointerFrom}:{}),proof:ref});
      else if(source.recording)shotlist.push({id:'take-'+baseId,kind:'detail',frames,before:beforeMedia,...clipProps,proof:ref});
      else shotlist.push({id:'result-'+baseId,kind:'detail',frames:165,before:after,proof:ref});
      if(i===receipt.shots.length-1){
        const layers=distinctLayers(source.anchors?.after);
        if(layers.length>=2)shotlist.push({id:'workspace',kind:'layers',frames:210,before:after,layers,proof:ref});
        if(source.result?.normalizedRect)shotlist.push({id:'evidence',kind:'detail',frames:150,before:after,target:clipped(source.result.normalizedRect),proof:ref});
        shotlist.push({id:'close',kind:'close',frames:150,before:after,proof:ref});
      }
    }
    check(shotlist.length<=36,'A film allows 36 shots. Split this receipt into smaller films.');
    const colors={accent:opts.accent??'#61cedd',background:opts.background??'#10151a',ink:opts.ink??'#f1f3f4'};
    for(const [name,value] of Object.entries(colors))check(/^#[a-f\d]{6}$/i.test(value),name+' must be a six-digit hex color');
    const film={product,headline:bounded(opts.headline??product,100,'headline'),closing:bounded(opts.closing??product,100,'closing'),...colors,viewport:[viewport.width,viewport.height],shots:shotlist};
    if(opts.logo){await fs.copyFile(opts.logo,path.join(stage,'logo'+logoExt));files.set('logo'+logoExt,logoSha);film.logo=prefix+'/logo'+logoExt;}
    await fs.writeFile(path.join(stage,'capture.json'),receiptBytes);files.set('capture.json',createHash('sha256').update(receiptBytes).digest('hex'));
    try{await fs.rename(stage,dest);}catch(e){if(!['ENOTEMPTY','EEXIST','EPERM'].includes(e.code))throw e;for(const [f,sha] of files)check(await digest(path.join(dest,f))===sha,'Existing bundle differs: '+f);}
    await fs.mkdir(path.dirname(manifest),{recursive:true});const temp=manifest+'.'+randomUUID()+'.partial';
    try{await fs.writeFile(temp,JSON.stringify(film,null,2)+'\n');if(opts.overwrite||placeholder)await fs.rename(temp,manifest);else await fs.link(temp,manifest);}finally{await fs.rm(temp,{force:true});}
    console.log(JSON.stringify({manifest,receipt:path.join(dest,'capture.json'),shots:shotlist.length},null,2));
  }finally{await fs.rm(stage,{recursive:true,force:true});}
}
run().catch(e=>{console.error(e.message);process.exitCode=1;});
