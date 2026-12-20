"""Rebuild the original 16-second launch cue from synthesis, with NumPy and FFmpeg.

The installed Motion tool uses the bundled FLAC. No samples or voice models are needed.
"""
from pathlib import Path
import subprocess

import numpy as np


RATE = 48000
DURATION = 16
BEAT = 0.5
RNG = np.random.default_rng(1738)
mix = np.zeros((RATE * DURATION, 2), dtype=float)


def add(start, length, sound, gain=1.0, pan=0.0):
    first = round(start * RATE)
    frames = min(round(length * RATE), len(mix) - first)
    if frames <= 0:
        return
    t = np.arange(frames) / RATE
    # Every voice ends cleanly, including a long tail clipped by the film's cut.
    fade = np.minimum(1, t / .004) * np.minimum(1, (frames / RATE - t) / .018)
    signal = sound(t) * fade * gain
    mix[first:first + frames, 0] += signal * np.sqrt((1-pan)/2)
    mix[first:first + frames, 1] += signal * np.sqrt((1+pan)/2)


def note(midi):
    return 440 * 2**((midi-69)/12)


def pad(t, f, detune):
    return (.68*np.sin(2*np.pi*f*t) + .22*np.sin(2*np.pi*f*detune*t)
            + .10*np.sin(4*np.pi*f*t)) * np.minimum(1, t/.38) * np.exp(-t*.65)


def bell(t, f):
    return (np.sin(2*np.pi*f*t + .95*np.exp(-t*8)*np.sin(2*np.pi*2.01*f*t))
            + .27*np.sin(2*np.pi*f*2.99*t)*np.exp(-t*4)) * np.exp(-t*3.8)


def kick(t):
    phase = 2*np.pi*(45*t + 105*.031*(1-np.exp(-t/.031)))
    return np.sin(phase)*np.exp(-t*9.3)


def hiss(t):
    raw = RNG.normal(0, .5, len(t)+1)
    return np.diff(raw)


def compose():
    # An open D minor ninth opens the object reveal. Lighter voicings enter as
    # the line drawing branches and the closing shot resolves back to the tonic.
    chords = [(50,57,60,64), (46,53,57,60), (53,60,64,67), (48,55,62,65),
              (50,57,60,64), (46,53,57,62), (53,60,64,67), (50,57,62,64)]
    for bar, chord in enumerate(chords):
        start = bar * 2
        for index, pitch in enumerate(chord):
            add(start, 2.4, lambda t,f=note(pitch),i=index: pad(t,f,1.0016+i*.0001),
                .086, (index-1.5)*.39)
        # A sparse electric-piano motif, doubled by a quarter-beat room reflection.
        for eighth, index in ((0,1),(3,2),(5,3),(7,2)):
            if bar == 7 and eighth > 3:
                break
            f = note(chord[index]+12)
            when = start + eighth*.25
            add(when, 1.12, lambda t,f=f: bell(t,f), .13 if eighth==0 else .083, -.3+index*.2)
            add(when+.1875, .7, lambda t,f=f: bell(t,f), .030, -.45)
        if bar in (0,2,3,4,5,6):
            for beat in ((0,2) if bar in (0,3) else (0,1.5,2,3.5)):
                add(start+beat*BEAT, .43, kick, .42)
            for eighth in (1,3,5,7):
                add(start+eighth*.25, .10, lambda t: hiss(t)*np.exp(-t*52), .031, .28)
        add(start, 1.35, lambda t,f=note(chord[0]-12): np.sin(2*np.pi*f*t)*np.exp(-t*2.3), .255)
    for end in (4,7,12.5):
        add(end-.34, .34, lambda t: hiss(t)*(t/.34)**3, .038, -.15)
        add(end, .22, lambda t: hiss(t)*np.exp(-t*24), .085, .18)
        add(end, .55, kick, .39)
    add(12.5, 2.1, lambda t: bell(t,note(81)) * np.exp(t*.7), .14, .2)
    tail=np.minimum(1, (DURATION-np.arange(len(mix))/RATE)/.6)
    mix[:] = np.tanh(mix*1.28) * tail[:,None]
    mix[:] *= .84 / np.max(np.abs(mix))


if __name__ == '__main__':
    compose()
    subprocess.run(['ffmpeg','-hide_banner','-loglevel','error','-y','-f','s16le',
                    '-ar',str(RATE),'-ac','2','-i','pipe:0','-c:a','flac','-compression_level','8',
                    str(Path(__file__).with_name('launch-score.flac'))],
                   input=np.round(mix*32767).astype('<i2').tobytes(), check=True)
