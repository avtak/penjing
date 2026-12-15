// Shared pieces of the launch video: colours, the window's fonts and icons, motion helpers, the window card with
// its camera and the drawn cursor. The recordings and data.ts come from tools/video.py (export for Remotion).
import React from 'react';
import {loadFont} from '@remotion/fonts';
import {AbsoluteFill, Easing, OffthreadVideo, Sequence, interpolate, spring, staticFile, useCurrentFrame, useVideoConfig} from 'remotion';
import {DATA} from './data';

export const FPS = 30;
export const W = 1920;
export const H = 1080;
export const C = {bg: '#f2f6f4', ink: '#1f2b26', muted: '#5b6a63', green: '#1a8553', soft: '#dbeee4', line: '#dee6e2',
  white: '#ffffff', red: '#b03428', redSoft: '#fae8e4'};
export const FONT = {body: 'PenjingInter', medium: 'PenjingInterMedium', display: 'PenjingGeist', mono: 'PenjingMono',
  icon: 'PenjingIcons'};

// The window's own fonts, unpacked from the vendored CUI sources by video.py.
export const fontsReady = Promise.all([
  loadFont({family: FONT.body, url: staticFile('fonts/inter_regular.ttf')}),
  loadFont({family: FONT.medium, url: staticFile('fonts/inter_medium.ttf')}),
  loadFont({family: FONT.display, url: staticFile('fonts/geist_medium.ttf')}),
  loadFont({family: FONT.mono, url: staticFile('fonts/geist_mono.ttf')}),
  loadFont({family: FONT.icon, url: staticFile('fonts/lucide.ttf')}),
]);

export const sec = (s: number) => Math.round(s * FPS);
export const clamp = (x: number, a = 0, b = 1) => Math.max(a, Math.min(b, x));
export const prog = (t: number, a: number, b: number) => (b > a ? clamp((t - a) / (b - a)) : t >= b ? 1 : 0);
export const inOut = Easing.inOut(Easing.cubic);
export const outCubic = Easing.out(Easing.cubic);
export const lerp = (a: number, b: number, x: number) => a + (b - a) * x;

/** keys [[t, ...values]] -> the values at t, eased in and out from one key to the next. */
export const keyed = (keys: number[][], t: number): number[] => {
  if (t <= keys[0][0]) return keys[0].slice(1);
  for (let i = 0; i < keys.length - 1; i++) {
    const [k0, k1] = [keys[i], keys[i + 1]];
    if (t <= k1[0]) {
      const e = inOut(prog(t, k0[0], k1[0]));
      return k0.slice(1).map((v, j) => lerp(v, k1[j + 1], e));
    }
  }
  return keys[keys.length - 1].slice(1);
};

export const Icon: React.FC<{name: string; size: number; color?: string; style?: React.CSSProperties}> = ({name, size, color, style}) => (
  <span style={{fontFamily: FONT.icon, fontSize: size, lineHeight: 1, color: color ?? C.green, ...style}}>{DATA.icons[name as keyof typeof DATA.icons]}</span>
);

export const Background: React.FC<{children?: React.ReactNode}> = ({children}) => (
  <AbsoluteFill style={{background: [
    'radial-gradient(950px circle at 1700px 40px, rgba(165,226,204,0.55), rgba(165,226,204,0) 70%)',
    'radial-gradient(900px circle at 120px 1080px, rgba(220,212,246,0.5), rgba(220,212,246,0) 70%)',
    'radial-gradient(760px circle at 1820px 1080px, rgba(250,218,206,0.45), rgba(250,218,206,0) 70%)',
    'radial-gradient(700px circle at 700px -60px, rgba(206,236,222,0.35), rgba(206,236,222,0) 70%)', C.bg].join(', ')}}>
    {children}
  </AbsoluteFill>
);

/** A pop that settles: 0 before `at` seconds, 1 after, with a small overshoot. */
export const usePop = (at: number, damping = 13) => {
  const frame = useCurrentFrame();
  return spring({frame: frame - sec(at), fps: FPS, config: {damping, stiffness: 170, mass: 0.7}});
};

/** Words that rise in one after another; `green` words are in the app's green. */
export const Header: React.FC<{words: string[]; y: number; size?: number; at?: number; green?: string[]}> = ({words, y, size = 84, at = 0, green = []}) => {
  const frame = useCurrentFrame();
  return (
    <div style={{position: 'absolute', top: y, left: 0, width: W, display: 'flex', justifyContent: 'center', gap: size * 0.26,
      fontFamily: FONT.display, fontSize: size, color: C.ink, letterSpacing: -1}}>
      {words.map((w, i) => {
        const p = spring({frame: frame - sec(at + 0.07 * i), fps: FPS, config: {damping: 14, mass: 0.6}});
        return <span key={i} style={{display: 'inline-block', color: green.includes(w) ? C.green : C.ink, opacity: clamp(p * 1.5),
          translate: `0px ${(1 - p) * 55}px`}}>{w}</span>;
      })}
    </div>
  );
};

/** A green label pill with an icon, rising in at `from` and gone at `to` (seconds, local). */
export const Chip: React.FC<{text: string; icon: string; from: number; to: number; y?: number}> = ({text, icon, from, to, y = 1000}) => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  if (t < from || t >= to) return null;
  const p = spring({frame: frame - sec(from), fps: FPS, config: {damping: 13, mass: 0.6}});
  const out = prog(t, to - 0.18, to);
  return (
    <div style={{position: 'absolute', left: 0, width: W, top: y - 35, display: 'flex', justifyContent: 'center',
      opacity: clamp(p * 1.5) * (1 - out), translate: `0px ${(1 - p) * 40}px`}}>
      <div style={{display: 'flex', alignItems: 'center', gap: 16, background: C.green, color: C.white, borderRadius: 40,
        padding: '14px 32px 14px 26px', fontFamily: FONT.medium, fontSize: 38, boxShadow: '0 10px 30px rgba(18,40,30,0.18)'}}>
        <Icon name={icon} size={36} color={C.white} />
        <span>{text}</span>
      </div>
    </div>
  );
};

export const Cursor: React.FC<{x: number; y: number; press?: number}> = ({x, y, press = 0}) => (
  <svg width={70} height={92} viewBox="-6 -6 70 92" style={{position: 'absolute', left: x - 6, top: y - 6,
    scale: String(1 - 0.14 * press), transformOrigin: '6px 6px', overflow: 'visible',
    filter: 'drop-shadow(0 6px 8px rgba(0,0,0,0.22))'}}>
    <path d="M0 0 L0 54 L14.25 41.25 L23.25 61.5 L33 57 L24 37.5 L42 37.5 Z" fill="#fff" stroke={C.ink} strokeWidth={3}
      strokeLinejoin="round" />
  </svg>
);

/** A click ripple: a green ring that grows and fades, p from 0 to 1. */
export const Ripple: React.FC<{x: number; y: number; p: number}> = ({x, y, p}) => {
  if (p < 0 || p >= 1) return null;
  const r = 14 + 80 * outCubic(p);
  return (
    <svg width={260} height={260} style={{position: 'absolute', left: x - 130, top: y - 130, overflow: 'visible'}}>
      <circle cx={130} cy={130} r={r} fill={C.green} fillOpacity={0.2 * (1 - p)} stroke={C.green}
        strokeOpacity={0.9 * (1 - p)} strokeWidth={6 * (1 - p) + 1.5} />
    </svg>
  );
};

export const Card: React.FC<{style?: React.CSSProperties; children?: React.ReactNode; radius?: number}> = ({style, children, radius = 28}) => (
  <div style={{position: 'absolute', background: 'rgba(255,255,255,0.94)', border: `1.5px solid ${C.line}`,
    borderRadius: radius, boxShadow: '0 18px 46px rgba(18,40,30,0.13), 0 2px 6px rgba(18,40,30,0.06)', ...style}}>
    {children}
  </div>
);

export const Badge: React.FC<{icon: string; r?: number; size?: number; slash?: boolean; style?: React.CSSProperties}> = ({icon, r = 40, size = 44, slash, style}) => (
  <div style={{width: 2 * r, height: 2 * r, borderRadius: r, background: C.soft, display: 'flex', alignItems: 'center',
    justifyContent: 'center', position: 'relative', flexShrink: 0, ...style}}>
    <Icon name={icon} size={size} />
    {slash ? <div style={{position: 'absolute', width: 2 * r * 0.9, height: 5, background: C.green, borderRadius: 3,
      rotate: '-45deg'}} /> : null}
  </div>
);

// ---- a recorded take through the window ------------------------------------------------------------------------------

type Clicks = Record<string, number[]>;
export type TakeData = {file: string; sw: number; sh: number; inset: number; clicks: Clicks};
export type Seg = [number, number, number];          // source from, source to (seconds), speed
export type ChipSpec = [number, number, string, string];

export class Timeline {
  segs: Seg[];
  outAt: number[] = [];
  length = 0;
  constructor(segs: Seg[]) {
    this.segs = segs;
    for (const [a, b, sp] of segs) {
      this.outAt.push(this.length);
      this.length += (b - a) / sp;
    }
  }
  toOut(s: number) {
    for (let i = 0; i < this.segs.length; i++) {
      const [a, b, sp] = this.segs[i];
      if (s <= b) return this.outAt[i] + Math.max(0, s - a) / sp;
    }
    return this.length;
  }
}

/** The window as a floating card: speed-ramped segments of one take, a camera that never cuts the sidebar's text
 * (the left edge shows the whole sidebar whenever the card is wider than the frame), the drawn cursor that glides to
 * each logged click, ripples, a small push on every click, and green label pills. */
export const Take: React.FC<{take: TakeData; segs: Seg[]; order: string[]; cam: (T: Record<string, number>, tl: Timeline) => number[][];
  chips: (T: Record<string, number>, tl: Timeline) => ChipSpec[]; tiltIn?: boolean}> = ({take, segs, order, cam, chips, tiltIn}) => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  const tl = new Timeline(segs);
  const WW = take.sw - 2 * take.inset;
  const WH = take.sh - 2 * take.inset;
  const clicks = order.map((k) => ({k, t: tl.toOut(take.clicks[k][0]), x: take.clicks[k][1] - take.inset, y: take.clicks[k][2] - take.inset}));
  const T: Record<string, number> = Object.fromEntries(clicks.map((c) => [c.k, c.t]));
  let [z, fy] = keyed(cam(T, tl), t);
  for (const c of clicks) {
    if (t - c.t >= 0 && t - c.t < 0.32) z *= 1 + 0.03 * Math.sin((Math.PI * (t - c.t)) / 0.32);
  }
  const fx = Math.min(WW / 2, W / 2 / z);
  fy = WH * z <= H ? WH / 2 : clamp(fy, H / 2 / z, WH - H / 2 / z);
  const sx = (x: number) => W / 2 + (x - fx) * z;
  const sy = (y: number) => H / 2 + (y - fy) * z;
  // The cursor: from below the window to each click in turn.
  let px = WW * 0.62, py = WH + 60, prev = -1, cx = px, cy = py, press = 0;
  let done = false;
  for (const c of clicks) {
    const start = Math.max(prev + 0.15, c.t - 0.55);
    if (t < c.t) {
      const e = inOut(prog(t, start, c.t - 0.04));
      cx = lerp(px, c.x, e); cy = lerp(py, c.y, e); done = true;
      break;
    }
    if (t < c.t + 0.16) {
      cx = c.x; cy = c.y; press = 1 - prog(t, c.t, c.t + 0.16); done = true;
      break;
    }
    px = c.x; py = c.y; prev = c.t;
  }
  if (!done) { cx = px; cy = py; }
  const tilt = tiltIn ? 1 - spring({frame, fps: FPS, config: {damping: 20, mass: 0.9}}) : 0;
  return (
    <Background>
      <AbsoluteFill style={{perspective: 2000}}>
        <div style={{position: 'absolute', left: sx(0), top: sy(0), width: WW, height: WH, transformOrigin: '0 0',
          scale: String(z), rotate: `y ${-16 * tilt}deg`, translate: `${180 * tilt}px 0px`, opacity: 1 - 0.6 * tilt,
          borderRadius: 22, boxShadow: '0 30px 70px rgba(18,40,30,0.22), 0 4px 12px rgba(18,40,30,0.08)'}}>
          {/* The clip is on an element that is not turned, so it holds in 3D: the window's corners never show. */}
          <div style={{position: 'absolute', inset: 0, overflow: 'hidden', borderRadius: 22, clipPath: 'inset(0 round 22px)'}}>
          {segs.map(([a, b, sp], i) => (
            <Sequence key={i} from={sec(tl.outAt[i])} durationInFrames={Math.max(1, sec((b - a) / sp) + (i === segs.length - 1 ? sec(2) : 0))} layout="none">
              <OffthreadVideo src={staticFile(take.file)} trimBefore={Math.max(0, sec(a))} playbackRate={sp} muted
                style={{position: 'absolute', left: -take.inset, top: -take.inset, width: take.sw, height: take.sh}} />
            </Sequence>
          ))}
          </div>
        </div>
      </AbsoluteFill>
      {clicks.map((c) => <Ripple key={c.k} x={sx(c.x)} y={sy(c.y)} p={(t - c.t) / 0.5} />)}
      <Cursor x={sx(cx)} y={sy(cy)} press={press} />
      {chips(T, tl).map(([a, b, text, icon], i) => <Chip key={i} from={a} to={b} text={text} icon={icon} />)}
    </Background>
  );
};

/** The welcome's bonsai, growing (the app's own animation, recorded at CUI_SCALE 2). */
export const Bonsai: React.FC<{size: number; rate?: number}> = ({size, rate = 1.25}) => (
  <div style={{width: size, height: size * 632 / 600, borderRadius: size * 0.067, overflow: 'hidden',
    boxShadow: '0 24px 60px rgba(18,40,30,0.18)'}}>
    <OffthreadVideo src={staticFile('bonsai.mp4')} trimBefore={sec(DATA.bonsaiStart)} playbackRate={rate} muted
      style={{width: size, height: size * 632 / 600}} />
  </div>
);
