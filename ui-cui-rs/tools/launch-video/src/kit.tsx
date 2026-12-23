// The tour: colours, calm motion, the window in a frame of its own with a camera that only glides.
import React, {createContext, useContext, useEffect, useState} from 'react';
import {loadFont} from '@remotion/fonts';
import {AbsoluteFill, Easing, Img, OffthreadVideo, staticFile, useCurrentFrame, useDelayRender} from 'remotion';
import {DATA} from './data';

export const FPS = 30, W = 1920, H = 1080;
export const FONT = {body: 'PenjingInter', medium: 'PenjingInterMedium', display: 'PenjingGeist', mono: 'PenjingMono', icon: 'PenjingIcons'};
// The window's own fonts, unpacked from the vendored CUI sources by video.py.
export const fontsReady = Promise.all([
  loadFont({family: FONT.body, url: staticFile('fonts/inter_regular.ttf')}),
  loadFont({family: FONT.medium, url: staticFile('fonts/inter_medium.ttf')}),
  loadFont({family: FONT.display, url: staticFile('fonts/geist_medium.ttf')}),
  loadFont({family: FONT.mono, url: staticFile('fonts/geist_mono.ttf')}),
  loadFont({family: FONT.icon, url: staticFile('fonts/lucide.ttf')}),
]);

/** Nothing is drawn into a frame before the fonts are there. */
export const useFonts = () => {
  const {delayRender, continueRender, cancelRender} = useDelayRender();
  const [h] = useState(() => delayRender('fonts'));
  useEffect(() => { fontsReady.then(() => continueRender(h)).catch((e) => cancelRender(e)); }, [h, continueRender, cancelRender]);
};

export const sec = (s: number) => Math.round(s * FPS);
export const clamp = (x: number, a = 0, b = 1) => Math.max(a, Math.min(b, x));
export const prog = (t: number, a: number, b: number) => (b > a ? clamp((t - a) / (b - a)) : t >= b ? 1 : 0);
export const lerp = (a: number, b: number, x: number) => a + (b - a) * x;

export const K = {ink: '#1f2b26', muted: '#5b6a63', white: '#ffffff', green: '#1a8553', mint: '#2fb58c', blue: '#5b9df5',
  violet: '#a78bfa', amber: '#eaa23b', coral: '#e2664a', red: '#b03428'};
export const soft = (hex: string, a: number) => hex + Math.round(a * 255).toString(16).padStart(2, '0');
const glide = Easing.bezier(0.45, 0, 0.15, 1);                 // starts slowly, lands slowly, never overshoots
export const ease = (t: number, a: number, b: number) => glide(prog(t, a, b));
// The short film shows the same scenes faster.
export const Speed = createContext(1);
export const useT = () => useCurrentFrame() / FPS * useContext(Speed);
export const path = (keys: number[][], t: number) => {
  if (t <= keys[0][0]) return keys[0].slice(1);
  for (let i = 0; i + 1 < keys.length; i++) if (t <= keys[i + 1][0]) {
    const e = ease(t, keys[i][0], keys[i + 1][0]);
    return keys[i].slice(1).map((v, j) => lerp(v, keys[i + 1][j + 1], e));
  }
  return keys[keys.length - 1].slice(1);
};

/** White paper with one slow, soft pool of the chapter's colours. */
export const Paper: React.FC<{a: string; b?: string; children?: React.ReactNode}> = ({a, b = a, children}) => {
  const t = useT();
  return (
    <AbsoluteFill style={{background: [
      `radial-gradient(1000px circle at ${1650 - 14 * t}px ${60 + 8 * t}px, ${soft(a, 0.46)}, ${soft(a, 0)} 72%)`,
      `radial-gradient(900px circle at ${140 + 14 * t}px ${1060 - 8 * t}px, ${soft(b, 0.36)}, ${soft(b, 0)} 72%)`, '#fbfdfc'].join(', ')}}>
      {children}
    </AbsoluteFill>
  );
};

/** Big words that fade up a little, in place, and stay. `dot` colours the last full stop. */
export const Say: React.FC<{lines: string[]; x: number; y: number; size?: number; at?: number; out?: number; dot?: string; small?: string;
  center?: boolean; width?: number}> = ({lines, x, y, size = 92, at = 0, out = 1e9, dot = K.green, small, center, width = 1700}) => {
  const t = useT();
  if (t < at || t > out + 0.5) return null;
  const gone = ease(t, out, out + 0.5);
  return (
    <div style={{position: 'absolute', left: x, top: y, width, textAlign: center ? 'center' : 'left', opacity: 1 - gone, fontFamily: FONT.display,
      fontSize: size, lineHeight: 1.12, letterSpacing: -size * 0.02, color: K.ink}}>
      {lines.map((l, i) => {
        const e = ease(t, at + 0.22 * i, at + 0.22 * i + 0.7);
        const end = /[.?]$/.test(l) && i === lines.length - 1;
        return <div key={i} style={{opacity: e, translate: `0px ${(1 - e) * 26}px`}}>{end ? l.slice(0, -1) : l}
          {end ? <span style={{color: dot}}>{l.slice(-1)}</span> : null}</div>;
      })}
      {small ? <div style={{fontFamily: FONT.medium, fontSize: 38, lineHeight: 1.35, letterSpacing: 0, color: K.muted, marginTop: 24,
        opacity: ease(t, at + 0.6, at + 1.3)}}>{small}</div> : null}
    </div>
  );
};

/** The window in a round frame. cam: [time, zoom, x, y], x and y in the window's pixels (2240x1520) at the frame's centre.
 * shots: [picture, from, fade in s, frames]: pictures of the recording, each laid over the one before; with frames, a
 * moving piece of it (picture-00, picture-01 ...) that plays from `from` and stays on its last one. veil hides text that
 * the left edge would cut in a close view. */
export type Shot = [string, number, number?, number?];
const pic = ([s, from, , n]: Shot, t: number) => staticFile(`tour/${n ? `${s}-${String(clamp(Math.floor((t - from) * FPS + 0.01), 0, n - 1)).padStart(2, '0')}` : s}.png`);
export const Win: React.FC<{x: number; y: number; w: number; h: number; cam: number[][]; shots: Shot[]; veil?: number;
  children?: (at: (x: number, y: number) => [number, number], z: number) => React.ReactNode}> = ({x, y, w, h, cam, shots, veil = 0, children}) => {
  const t = useT();
  const [z, cx, cy] = path(cam, t);
  const at = (px: number, py: number): [number, number] => [w / 2 + (px - cx) * z, h / 2 + (py - cy) * z];
  const [ox, oy] = at(0, 0);
  return (
    <div style={{position: 'absolute', left: x, top: y, width: w, height: h, borderRadius: 34, overflow: 'hidden', background: '#e9f3ee',
      boxShadow: '0 30px 80px rgba(18,40,30,0.18), 0 3px 10px rgba(18,40,30,0.06)'}}>
      {shots.map((s, i) => (i > 0 && t < s[1]) || (shots[i + 1] && t > shots[i + 1][1] + (shots[i + 1][2] ?? 0.6) + 0.1) ? null : (
        <Img key={i} src={pic(s, t)} style={{position: 'absolute', left: 0, top: 0, width: 2240, height: 1520, transformOrigin: '0 0',
          transform: `translate(${ox}px, ${oy}px) scale(${z})`, opacity: i === 0 ? 1 : ease(t, s[1], s[1] + (s[2] ?? 0.6)), borderRadius: 62}} />
      ))}
      {veil > 0 ? <div style={{position: 'absolute', inset: 0, opacity: veil, background: 'linear-gradient(to right, #e6f1ec 0, #e6f1ec 40px, #e6f1ec00 210px)'}} /> : null}
      {children ? children(at, z) : null}
    </div>
  );
};

/** One leaf of the bonsai, drifting across a change of scene in the next chapter's colour. p runs from 0 to 1. */
export const Leaf: React.FC<{p: number; color: string; home?: [number, number]}> = ({p, color, home}) => {
  const x = lerp(-80, home ? home[0] : W + 80, p), y = (home ? lerp(260, home[1], p) : 430 + 150 * p) + 90 * Math.sin(p * Math.PI * 1.6) * (home ? 1 - p : 1);
  return (
    <svg width={120} height={120} viewBox="0 0 100 100" style={{position: 'absolute', left: x - 60, top: y - 60, overflow: 'visible', scale: String(home ? 1 - 0.55 * p : 1),
      opacity: home ? 1 - prog(p, 0.9, 1) : 1, rotate: `${-25 + 70 * p}deg`, filter: 'drop-shadow(0 12px 14px rgba(18,40,30,0.18))'}}>
      <path d="M8 62 C18 22 58 8 94 14 C92 52 66 84 26 80 C20 79 12 74 8 62 Z" fill={color} />
      <path d="M2 88 C22 66 48 44 78 28" stroke="#ffffff" strokeOpacity={0.75} strokeWidth={4} fill="none" strokeLinecap="round" />
    </svg>
  );
};

/** A piece of the window's picture lifted out, larger, so it can be read. box: x, y, width, height in the still. */
export const Lift: React.FC<{shot: string; box: [number, number, number, number]; from: [number, number, number]; to: [number, number, number]; p: number}> = ({shot, box, from, to, p}) => {
  const [x, y, z] = from.map((v, i) => lerp(v, to[i], p));
  return <div style={{position: 'absolute', left: x, top: y, width: box[2] * z, height: box[3] * z, borderRadius: 26, overflow: 'hidden', opacity: Math.min(1, p * 5),
    boxShadow: `0 ${30 * p}px ${80 * p}px rgba(18,40,30,0.28)`, background: '#fff'}}>
    <Img src={staticFile(`tour/${shot}.png`)} style={{position: 'absolute', width: 2240, height: 1520, transformOrigin: '0 0', transform: `scale(${z}) translate(${-box[0]}px, ${-box[1]}px)`}} /></div>;
};

export const Pointer: React.FC<{x: number; y: number; o?: number}> = ({x, y, o = 1}) => (
  <svg width={60} height={80} viewBox="-6 -6 70 92" style={{position: 'absolute', left: x - 5, top: y - 5, opacity: o,
    filter: 'drop-shadow(0 5px 7px rgba(0,0,0,0.2))'}}>
    <path d="M0 0 L0 54 L14.25 41.25 L23.25 61.5 L33 57 L24 37.5 L42 37.5 Z" fill="#fff" stroke={K.ink} strokeWidth={3} strokeLinejoin="round" />
  </svg>
);

export const Icon: React.FC<{name: string; size: number; color?: string}> = ({name, size, color}) => (
  <span style={{fontFamily: FONT.icon, fontSize: size, lineHeight: 1, color: color ?? K.green}}>{DATA.icons[name as keyof typeof DATA.icons]}</span>
);
export const Tile: React.FC<{icon: string; color: string; size?: number}> = ({icon, color, size = 84}) => (
  <div style={{width: size, height: size, borderRadius: size * 0.27, background: soft(color, 0.2), display: 'flex', alignItems: 'center', justifyContent: 'center',
    flexShrink: 0}}><Icon name={icon} size={size * 0.52} color={color} /></div>
);

/** The welcome's bonsai, growing (the app's own animation, recorded at CUI_SCALE 2). */
export const Bonsai: React.FC<{size: number; rate?: number}> = ({size, rate = 1.1}) => {
  const speed = useContext(Speed);
  return <div style={{width: size, height: size * 632 / 600, borderRadius: size * 0.067, overflow: 'hidden', boxShadow: '0 24px 60px rgba(18,40,30,0.18)'}}>
    <OffthreadVideo src={staticFile('bonsai.mp4')} trimBefore={sec(DATA.bonsaiStart)} playbackRate={rate * speed} muted style={{width: size, height: size * 632 / 600}} />
  </div>;
};
