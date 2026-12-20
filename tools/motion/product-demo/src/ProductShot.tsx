import React from 'react';
import {AbsoluteFill, Easing, Img, OffthreadVideo, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig} from 'remotion';
import type {Film, Point, Rect, Shot} from './film';

const ease = Easing.bezier(.22,.8,.23,1);
function step(frame: number, start: number, end: number) {
  return interpolate(frame, [start,end], [0,1], {easing:ease,extrapolateLeft:'clamp',extrapolateRight:'clamp'});
}
const between = (a: number, b: number, p: number) => a + (b-a)*p;
const center = (r: Rect): Point => [r[0]+r[2]/2,r[1]+r[3]/2];
const bound = (v:number,min:number,max:number) => Math.max(min,Math.min(v,max));
const full = {position:'absolute',inset:0,width:'100%',height:'100%'} as const;

function Media({path, shot}: {path:string;shot:Shot}) {
  return /\.(webm|mp4|m4v|mov)$/i.test(path)
    ? <OffthreadVideo src={staticFile(path)} muted playbackRate={shot.speed ?? 1} trimBefore={shot.startFrame ?? 0} style={full}/>
    : <Img src={staticFile(path)} style={full}/>;
}

function Cursor({at, press, size}: {at:Point;press:number;size:number}) {
  return <svg viewBox="0 0 30 41" width={size} height={size*41/30}
    style={{position:'absolute',left:at[0],top:at[1],transformOrigin:'2px 2px',
      transform:`scale(${1-.14*press})`,filter:'drop-shadow(0 2px 3px #0008)'}}>
    <path d="M2 2L27 23l-11 1 6 12-6 3-6-13-8 8z" fill="#fff" stroke="#12171a" strokeWidth="2.2" strokeLinejoin="round"/>
  </svg>;
}

export const ProductShot: React.FC<{film:Film; shot:Shot}> = ({film,shot}) => {
  const f=useCurrentFrame(), {fps,width,height}=useVideoConfig();
  const progress=f/Math.max(1,shot.frames-1);
  const opening=shot.kind==='establish', closing=shot.kind==='close', sculpt=shot.kind==='layers';
  const cue=shot.actionAt ?? Math.round(shot.frames*.52);
  const isPress=shot.kind==='interaction';
  const focus=shot.target;
  const target:Point=focus ? center(focus) : [.5,.5];
  const initial=step(f,0,Math.min(45,shot.frames*.25));
  const [vw,vh]=film.viewport;
  const label=shot.headline ?? (opening ? film.headline : closing ? film.closing : '');
  const side=opening || closing;
  const picture=side ? {x:width*.337,y:height*.10,w:width*.64,h:height*.80}
    : {x:width*.035,y:label?height*.16:height*.055,w:width*.93,h:label?height*.79:height*.89};
  const fit=Math.min(picture.w/vw,picture.h/vh);
  const zoom=focus && !side && !sculpt
    ? 1+(bound(Math.min(.78/focus[2],.78/focus[3]),1,1.95)-1)*step(f,0,Math.max(10,cue*.77)) : 1;
  const lift=sculpt ? step(progress,0,.35)*(1-step(progress,.67,1)) : 0;
  const s=fit*zoom*(1-.14*lift);
  // Panning is clamped to the actual media edges. A corner control stays in frame during a close-up.
  const panX=Math.max(0,(s-fit)*vw/2),panY=Math.max(0,(s-fit)*vh/2);
  const ox=picture.x+picture.w/2-vw*s/2+bound((.5-target[0])*vw*s,-panX,panX);
  const oy=picture.y+picture.h/2-vh*s/2+bound((.5-target[1])*vh*s,-panY,panY);
  const angle=opening ? -10*(1-initial) : sculpt ? -12*lift : 0;
  const press=isPress ? Math.max(0,1-Math.abs((f-cue)/5)) : 0;
  const pointerStart:Point=shot.pointerFrom ?? [bound(target[0]-.14,.04,.94),bound(target[1]+.17,.04,.94)];
  const drift=step(f,Math.max(0,cue-36),Math.max(1,cue-4));
  const pos:Point=[between(pointerStart[0],target[0],drift)*vw,
    (between(pointerStart[1],target[1],drift)-.025*Math.sin(Math.PI*drift))*vh];
  const beforeOrAfter=f >= cue && shot.after ? shot.after : shot.before;
  const titleIn=spring({frame:f,fps,config:{damping:24,stiffness:145,mass:.8},durationInFrames:Math.min(34,shot.frames)});
  const planes=shot.layers || [];
  return <AbsoluteFill style={{backgroundColor:film.background,color:film.ink,fontFamily:'Demo Inter, Arial, sans-serif',overflow:'hidden'}}>
    <div style={{position:'absolute',left:side?'34%':'5%',right:'3%',top:'9%',bottom:'8%',opacity:.16,
      filter:'blur(64px)',overflow:'hidden',pointerEvents:'none'}}><Media path={shot.before} shot={shot}/></div>
    <div style={{position:'absolute',inset:0,perspective:2400,
      clipPath:!side && !sculpt ? `inset(${picture.y}px ${width-picture.x-picture.w}px ${height-picture.y-picture.h}px ${picture.x}px)` : undefined}}>
      <div style={{position:'absolute',left:ox,top:oy,width:vw,height:vh,transformOrigin:'0 0',
        transform:`scale(${s})`,perspective:vw*2.5}}>
        <div style={{...full,transformStyle:'preserve-3d',transform:`rotateY(${angle}deg) rotateX(${sculpt ? 4*lift : 0}deg)`}}>
          <div style={{...full,boxShadow:'0 20px 54px #0006',overflow:'hidden'}}><Media path={beforeOrAfter} shot={shot}/></div>
          {sculpt && planes.map(({rect,label:planeLabel},index)=>{
            const [x,y,w,h]=rect, depth=(.03+.035*index)*vw;
            const local=lift; const direction=x+w/2 < .5 ? -1 : 1;
            return <React.Fragment key={index}>
              <div style={{position:'absolute',left:x*vw,top:y*vh,width:w*vw,height:h*vh,background:film.background,opacity:local}}/>
              <div style={{position:'absolute',left:x*vw,top:y*vh,width:w*vw,height:h*vh,
                transform:`translate3d(${direction*.042*vw*local}px,${(y+h/2-.5)*.07*vh*local}px,${depth*local}px)`,
                boxShadow:`0 ${10*local}px ${32*local}px rgba(0,0,0,${.48*local})`}}>
                <div style={{...full,overflow:'hidden'}}>
                  <div style={{position:'absolute',width:vw,height:vh,left:-x*vw,top:-y*vh}}>
                    <Media path={beforeOrAfter} shot={shot}/>
                  </div>
                </div>
                {planeLabel && <div style={{position:'absolute',...(y<.07?{top:0}:{bottom:'100%'}),left:0,padding:'4px 9px',
                  background:film.background,color:film.ink,fontSize:23/fit,opacity:step(local,.50,.85)}}>{planeLabel}</div>}
              </div>
            </React.Fragment>;
          })}
          {isPress && focus && <div style={{...full,opacity:step(f,0,Math.min(6,cue))}}>
            <Cursor at={pos} press={press} size={35/s}/>
          </div>}
        </div>
      </div>
    </div>
    {side ? <div style={{position:'absolute',left:'4.5%',width:'26.5%',top:'18%',bottom:'16%',
      display:'flex',flexDirection:'column',justifyContent:'center',gap:26}}>
      <div style={{display:'flex',gap:15,alignItems:'center',fontSize:29,fontWeight:600}}>
        {film.logo && <Img src={staticFile(film.logo)} style={{maxWidth:130,maxHeight:52,objectFit:'contain'}}/>}
        <span>{film.product}</span>
      </div>
      <div style={{fontWeight:800,fontSize:label.length>50?65:83,lineHeight:1.05,letterSpacing:'-.05em',
        textWrap:'balance',transform:`translateY(${(1-titleIn)*28}px)`,opacity:.5+.5*titleIn}}>{label}</div>
      <div style={{height:4,width:86*(.5+.5*titleIn),background:film.accent}}/>
    </div> : label && <div style={{position:'absolute',left:'4.4%',right:'4%',top:'4.4%',color:film.ink,
      fontWeight:600,fontSize:label.length>70?40:49,lineHeight:1.1,letterSpacing:'-.035em',opacity:.55+.45*titleIn}}>{label}</div>}
  </AbsoluteFill>;
};
