import fs from 'node:fs/promises';
const rate=32000;
const chord=[146.832,174.614,220,261.626,329.628];
const T=2*Math.PI;
function event(t,length,freq,level,pan,kind){return {t,length,freq,level,pan,kind};}
export async function makeScore(shots,destination){
  const seconds=shots.reduce((n,s)=>n+s.frames,0)/60;
  const count=Math.ceil(seconds*rate),events=[],left=new Float32Array(count),right=new Float32Array(count);
  let pos=0;
  for(let i=0;i<shots.length;i++){
    const shot=shots[i],start=pos/60,end=(pos+shot.frames)/60;
    events.push(event(start,.32,73.416,.115,0,'pulse'));
    if(i>0)events.push(event(Math.max(0,start-.18),.22,240,.037,-.3,'sweep'));
    for(let beat=start,j=0;beat<end-.08;beat+=.52,j++){
      if(j%2===0)events.push(event(beat,.64,chord[(i+j/2)%chord.length]*(j%4===0?1:2),.046,j%4?.35:-.25,'pluck'));
      if(j%4===0)events.push(event(beat,.43,73.416*(i%3===2?1.19:1),.07,0,'pulse'));
    }
    if(shot.kind==='interaction')events.push(event((pos+shot.actionAt)/60,.16,1150,.12,.07,'click'));
    if(shot.kind==='close')events.push(event(start+.14,1.3,293.665,.055,.15,'pluck'));
    pos+=shot.frames;
  }
  for(const {t,length,freq,level,pan,kind} of events){
    const offset=Math.round(t*rate),n=Math.min(count-offset,Math.ceil(length*rate));
    for(let i=0;i<n;i++){
      const u=i/rate,v=u/length,p=T*freq*u;
      let sample;
      if(kind==='click')sample=Math.sin(p*(1.8-.5*v))*Math.exp(-22*v)+.25*Math.sin(2.4*p)*Math.exp(-42*v);
      else if(kind==='pulse')sample=Math.sin(p+1.7*(1-Math.exp(-35*u)))*Math.exp(-5.7*v);
      else if(kind==='sweep')sample=Math.sin(p*(1+1.7*v))*Math.sin(Math.PI*v)**3;
      else sample=(Math.sin(p)+.20*Math.sin(p*2.002)+.09*Math.sin(p*3.008))*Math.exp(-4.6*v);
      const envelope=Math.min(1,u/(kind==='click'?.0009:.009),(1-v)*15);
      const a=sample*level*envelope;
      left[offset+i]+=a*(1-pan*.35);right[offset+i]+=a*(1+pan*.35);
    }
  }
  const out=Buffer.alloc(44+count*4);out.write('RIFF');out.writeUInt32LE(out.length-8,4);out.write('WAVEfmt ',8);out.writeUInt32LE(16,16);out.writeUInt16LE(1,20);out.writeUInt16LE(2,22);out.writeUInt32LE(rate,24);out.writeUInt32LE(rate*4,28);out.writeUInt16LE(4,32);out.writeUInt16LE(16,34);out.write('data',36);out.writeUInt32LE(count*4,40);
  for(let i=0;i<count;i++){
    const t=i/rate,fade=Math.min(1,t/.025,(seconds-t)/.6);
    const bed=(Math.sin(T*73.416*t+.16*Math.sin(t*.7))+.6*Math.sin(T*110*t+.22*Math.sin(.49*t)))*.026*(.74+.22*Math.cos(t*.62));
    out.writeInt16LE(Math.round(29818*Math.tanh((left[i]+bed)*4.80)*fade),44+i*4);
    out.writeInt16LE(Math.round(29818*Math.tanh((right[i]+bed)*4.80)*fade),46+i*4);
  }
  await fs.writeFile(destination,out);
}
