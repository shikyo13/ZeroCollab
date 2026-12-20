import React from 'react';
import {AbsoluteFill, Audio, Composition, Sequence, staticFile} from 'remotion';
import initial from '../demo.json';
import {ProductShot} from './ProductShot';
import type {Film, FilmProps} from './film';

export const FPS=60;
const defaultFilm=initial as unknown as Film;
const length=(film:Film)=>film.shots.length ? film.shots.reduce((sum,shot)=>sum+shot.frames,0) : 60;

function Timeline({film,score}:FilmProps){
  let from=0;
  const soundtrack=film.soundtrack??score;
  return <AbsoluteFill style={{backgroundColor:film.background}}>
    <style>{[400,600,800].map(weight=>`@font-face {font-family:"Demo Inter";src:url("${staticFile('fonts/inter-w'+weight+'.woff2')}") format("woff2");font-weight:${weight};font-display:block;}`).join('\n')}</style>
    {film.shots.length===0&&<AbsoluteFill style={{justifyContent:'center',alignItems:'center',color:'#eef2f4',font:'44px Arial'}}>
      Import a product capture to preview the film.
    </AbsoluteFill>}
    {film.shots.map(shot=>{
      const start=from;from+=shot.frames;
      return <Sequence key={shot.id} name={shot.id} from={start} durationInFrames={shot.frames}>
        <ProductShot film={film} shot={shot}/>
      </Sequence>;
    })}
    {soundtrack&&<Audio src={staticFile(soundtrack)}/>}
  </AbsoluteFill>;
}

export const Root:React.FC=()=> <Composition id="ProductDemo" component={Timeline}
  width={1920} height={1080} fps={FPS} durationInFrames={length(defaultFilm)}
  defaultProps={{film:defaultFilm} as FilmProps} calculateMetadata={({props})=>({durationInFrames:length(props.film)})}/>;
