// Four pictures for a post, 1600x900: the tour's colours, words and window, standing still. The facts are the README's.
import React, {useEffect, useState} from 'react';
import {loadFont} from '@remotion/fonts';
import {AbsoluteFill, Img, OffthreadVideo, staticFile, useDelayRender} from 'remotion';
import {DATA} from './data';
import {FONT, Icon, K, Pointer, Tile, sec, soft, useFonts} from './kit';
import {APPS_KINDS, CMDS, Cmd} from './scenes';

const Page: React.FC<{a: string; b: string; dark?: boolean; children: React.ReactNode}> = ({a, b, dark, children}) => {
  useFonts();
  return (
    <AbsoluteFill style={{overflow: 'hidden', background: dark
      ? 'radial-gradient(1000px circle at 1350px 40px, #1b6246, #1b624600 72%), radial-gradient(900px circle at 120px 900px, #33267a, #33267a00 72%), #0a110e'
      : `radial-gradient(900px circle at 1420px 40px, ${soft(a, 0.5)}, ${soft(a, 0)} 72%), radial-gradient(820px circle at 90px 900px, ${soft(b, 0.4)}, ${soft(b, 0)} 72%), #fbfdfc`}}>{children}</AbsoluteFill>
  );
};
/** The tree, fully grown (the end of its recording). */
const Tree: React.FC<{size: number}> = ({size}) => (
  <div style={{width: size, height: size, borderRadius: size * 0.2, overflow: 'hidden', boxShadow: '0 10px 26px rgba(18,40,30,0.2)', flexShrink: 0}}>
    <OffthreadVideo src={staticFile('bonsai.mp4')} trimBefore={sec(DATA.bonsaiStart + 3.9)} muted style={{width: size, marginTop: -size * 0.03}} /></div>
);
const Mark: React.FC<{dark?: boolean; x?: number; y?: number}> = ({dark, x = 80, y = 64}) => (
  <div style={{position: 'absolute', left: x, top: y, display: 'flex', alignItems: 'center', gap: 20}}><Tree size={76} />
    <span style={{fontFamily: FONT.display, fontSize: 46, letterSpacing: -1, color: dark ? '#eef6f2' : K.ink}}>Penjing</span></div>
);
const Foot: React.FC<{dark?: boolean}> = ({dark}) => (
  <div style={{position: 'absolute', left: 80, bottom: 56, fontFamily: FONT.medium, fontSize: 28, color: dark ? '#a9bdb4' : K.muted}}>github.com/avtak/penjing</div>
);
const Big: React.FC<{lines: string[]; x: number; y: number; size: number; dot: string; dark?: boolean; small?: string; width?: number}> = ({lines, x, y, size, dot, dark, small, width = 900}) => (
  <div style={{position: 'absolute', left: x, top: y, width, fontFamily: FONT.display, fontSize: size, lineHeight: 1.06, letterSpacing: -size * 0.025, color: dark ? '#eef6f2' : K.ink}}>
    {lines.map((l, i) => <div key={l} style={{whiteSpace: 'nowrap'}}>{i === lines.length - 1 ? l.slice(0, -1) : l}{i === lines.length - 1 ? <span style={{color: dot}}>{l.slice(-1)}</span> : null}</div>)}
    {small ? <div style={{fontFamily: FONT.medium, fontSize: 32, lineHeight: 1.4, letterSpacing: 0, color: dark ? '#a9bdb4' : K.muted, marginTop: 26}}>{small}</div> : null}</div>
);
const Shot: React.FC<{name: string; x: number; y: number; w: number; tilt?: number; dark?: boolean; z?: number}> = ({name, x, y, w, tilt = 0, dark, z}) => (
  <div style={{position: 'absolute', left: x, top: y, width: w, height: w * 1520 / 2240, borderRadius: w * 0.028, overflow: 'hidden', rotate: `${tilt}deg`, zIndex: z,
    boxShadow: dark ? '0 40px 100px rgba(0,0,0,0.65)' : '0 40px 100px rgba(18,40,30,0.26), 0 4px 14px rgba(18,40,30,0.08)'}}><Img src={staticFile(`tour/${name}.png`)} style={{width: w}} /></div>
);
/** A part of the window's picture on a card of its own. box: x, y, width, height in the still. */
const Piece: React.FC<{shot: string; box: [number, number, number, number]; x: number; y: number; z: number; r?: number}> = ({shot, box, x, y, z, r = 26}) => (
  <div style={{position: 'absolute', left: x, top: y, width: box[2] * z, height: box[3] * z, borderRadius: r, overflow: 'hidden', background: '#fff', boxShadow: '0 30px 80px rgba(60,40,10,0.24)'}}>
    <Img src={staticFile(`tour/${shot}.png`)} style={{position: 'absolute', width: 2240, height: 1520, transformOrigin: '0 0', transform: `scale(${z}) translate(${-box[0]}px, ${-box[1]}px)`}} /></div>
);

const Commands: React.FC = () => (
  <Page a={K.mint} b={K.coral}>
    <Shot name="updates" x={862} y={120} w={1040} tilt={-2.5} />
    {CMDS.map(([c], i) => <Cmd key={c} x={[234, 566, 238, 556, 270, 634, 226, 590][i]} y={[466, 474, 548, 556, 630, 638, 712, 720][i]} tilt={[-1.5, 1, 1, -1.5, -1, 1, 1, -1][i]} z={0.62}>{c}</Cmd>)}
    <Mark />
    <div style={{position: 'absolute', left: 1010, top: 560, background: K.green, borderRadius: 38, padding: '34px 62px', display: 'flex', alignItems: 'center', gap: 26, boxShadow: `0 34px 80px ${soft(K.green, 0.45)}, 0 0 0 14px ${soft(K.mint, 0.25)}`}}>
      <Icon name="DOWNLOAD" size={64} color="#fff" /><span style={{fontFamily: FONT.display, fontSize: 72, letterSpacing: -1.5, color: '#fff'}}>Update all</span></div>
    <Pointer x={1392} y={652} />
    <Big lines={['Eight commands.', 'Or one button.']} x={78} y={180} size={94} dot={K.green} />
    <Foot />
  </Page>
);

// The same in Persian, from right to left. The window and its button stay as they are: Penjing speaks English.
const Persian: React.FC = () => {
  const {delayRender, continueRender, cancelRender} = useDelayRender();
  const [h] = useState(() => delayRender('Vazirmatn'));
  useEffect(() => { loadFont({family: 'Vazirmatn', url: staticFile('fonts/vazirmatn.ttf'), weight: '100 900'}).then(() => continueRender(h)).catch((e) => cancelRender(e)); }, [h, continueRender, cancelRender]);
  return (
    <Page a={K.coral} b={K.mint}>
      <Shot name="updates" x={-300} y={118} w={1040} tilt={2.5} />
      {CMDS.map(([c], i) => <Cmd key={c} x={1600 - [234, 566, 238, 556, 270, 634, 226, 590][i]} y={[476, 484, 558, 566, 640, 648, 722, 730][i]} tilt={-[-1.5, 1, 1, -1.5, -1, 1, 1, -1][i]} z={0.62}>{c}</Cmd>)}
      <div style={{position: 'absolute', left: 120, top: 560, background: K.green, borderRadius: 38, padding: '34px 62px', display: 'flex', alignItems: 'center', gap: 26, boxShadow: `0 34px 80px ${soft(K.green, 0.45)}, 0 0 0 14px ${soft(K.mint, 0.25)}`}}>
        <Icon name="DOWNLOAD" size={64} color="#fff" /><span style={{fontFamily: FONT.display, fontSize: 72, letterSpacing: -1.5, color: '#fff'}}>Update all</span></div>
      <Pointer x={502} y={652} />
      <div style={{position: 'absolute', right: 80, top: 60, display: 'flex', alignItems: 'center', gap: 20}}>
        <span style={{fontFamily: FONT.display, fontSize: 46, letterSpacing: -1, color: K.ink}}>Penjing</span><Tree size={76} /></div>
      <div dir="rtl" lang="fa" style={{position: 'absolute', right: 80, top: 152, width: 760, fontFamily: 'Vazirmatn', fontWeight: 700, fontSize: 104, lineHeight: 1.36, color: K.ink}}>
        <div>هشت دستور.</div><div>یا یک دکمه<span style={{color: K.green}}>.</span></div></div>
      <div style={{position: 'absolute', right: 80, bottom: 56, fontFamily: FONT.medium, fontSize: 28, color: K.muted}}>github.com/avtak/penjing</div>
    </Page>
  );
};

const KINDS: [string, string, string, string][] = [['Safe', '1.1 GB', K.mint, 'CIRCLE_CHECK'], ['Look first', '6.4 GB', K.amber, 'SEARCH'], ["Can't undo", '2.5 GB', K.coral, 'TRIANGLE_ALERT']];
const Clean: React.FC = () => (
  <Page a={K.amber} b={K.mint}>
    <Mark />
    <Big lines={['Clean up', 'without fear.']} x={78} y={196} size={104} dot={K.amber} small="It says what you lose, and how to get it back. Before you click." width={590} />
    <div style={{position: 'absolute', left: 80, top: 600, display: 'flex', gap: 14}}>
      {KINDS.map(([n, s, c, ic]) => <div key={n} style={{width: 182, borderRadius: 24, background: '#fff', padding: '20px 20px', boxSizing: 'border-box', borderTop: `8px solid ${c}`, boxShadow: '0 14px 34px rgba(60,40,10,0.12)'}}>
        <Icon name={ic} size={34} color={c} /><div style={{fontFamily: FONT.medium, fontSize: 26, color: K.ink, marginTop: 8}}>{n}</div>
        <div style={{fontFamily: FONT.display, fontSize: 32, color: K.muted}}>{s}</div></div>)}</div>
    <Shot name="cleanup-open" x={800} y={96} w={1080} />
    <Piece shot="cleanup-open" box={[790, 702, 800, 232]} x={730} y={440} z={1} />
    <Foot />
  </Page>
);

const Dark: React.FC = () => (
  <Page a={K.mint} b={K.violet} dark>
    <Mark dark />
    <Big lines={['Your Linux laptop,', 'looked after.']} x={78} y={180} size={92} dot={K.mint} dark />
    <Shot name="storage-dark" x={70} y={500} w={800} tilt={-6} dark z={1} />
    <Shot name="cleanup-dark" x={880} y={330} w={860} tilt={6} dark z={1} />
    <Shot name="updates-dark" x={390} y={430} w={920} dark z={2} />
    <div style={{position: 'absolute', right: 80, top: 84, fontFamily: FONT.medium, fontSize: 28, color: '#a9bdb4'}}>github.com/avtak/penjing</div>
  </Page>
);

const box: React.CSSProperties = {position: 'absolute', borderRadius: 34, background: 'rgba(255,255,255,0.94)', boxShadow: '0 16px 44px rgba(18,40,30,0.11)', overflow: 'hidden', boxSizing: 'border-box', padding: '30px 34px'};
const Head: React.FC<{children: React.ReactNode; size?: number; color?: string}> = ({children, size = 44, color = K.ink}) => <div style={{fontFamily: FONT.display, fontSize: size, lineHeight: 1.12, letterSpacing: -size * 0.02, color}}>{children}</div>;
const Note: React.FC<{children: React.ReactNode; color?: string}> = ({children, color = K.muted}) => <div style={{fontFamily: FONT.medium, fontSize: 25, lineHeight: 1.35, color, marginTop: 8}}>{children}</div>;
const COLOURS = ['#555b58', '#7c5cfa', '#1668f0', K.green, '#f0ad1e', '#c25a08', '#d23c3c', '#d42c86'];
const Bento: React.FC = () => (
  <Page a={K.violet} b={K.blue}>
    <div style={{...box, left: 60, top: 60, width: 480, height: 372, background: K.green}}><Tree size={112} />
      <div style={{marginTop: 26}}><Head size={74} color="#fff">Penjing</Head><Note color="#d8efe3">Updates, cleans and looks after your Linux laptop.</Note></div></div>
    <div style={{...box, left: 564, top: 60, width: 600, height: 372}}><Head size={40}>113 apps, from their makers</Head>
      <div style={{display: 'grid', gridTemplateColumns: '1fr 1fr', gap: '20px 14px', marginTop: 28}}>{APPS_KINDS.map(([n, c, ic, col]) => <div key={n} style={{display: 'flex', alignItems: 'center', gap: 14}}>
        <Tile icon={ic} color={col} size={58} /><div style={{fontFamily: FONT.medium, fontSize: 24, lineHeight: 1.2, color: K.ink}}>{n}<div style={{color: K.muted}}>{c}</div></div></div>)}</div></div>
    <div style={{...box, left: 1188, top: 60, width: 352, height: 174}}><Head size={64}>3 MB</Head><Note>to download</Note></div>
    <div style={{...box, left: 1188, top: 258, width: 352, height: 174}}><Head size={38}>Eight colours</Head>
      <div style={{display: 'flex', gap: 9, marginTop: 24}}>{COLOURS.map((c) => <div key={c} style={{width: 27, height: 27, borderRadius: 14, background: c}} />)}</div></div>
    <div style={{...box, left: 60, top: 456, width: 372, height: 384}}><Tile icon="UNDO_2" color={K.coral} size={84} /><div style={{marginTop: 26}}><Head size={48}>Go back</Head>
      <Note>Keeps the version before, for AppImages and apps outside your package manager.</Note></div></div>
    <div style={{...box, left: 456, top: 456, width: 520, height: 384, padding: 0}}>
      <Img src={staticFile('tour/history.png')} style={{position: 'absolute', width: 2240, height: 1520, transformOrigin: '0 0', transform: 'scale(0.5) translate(-566px, -520px)'}} />
      <div style={{position: 'absolute', left: 0, right: 0, bottom: 0, height: 170, background: 'linear-gradient(to top, #fff 55%, #ffffff00)'}} />
      <div style={{position: 'absolute', left: 34, bottom: 28}}><Head size={42}>History, in plain words</Head></div></div>
    <div style={{...box, left: 1000, top: 456, width: 540, height: 230, background: '#241c4d'}}><Head size={42} color="#fff">Your AI agent can help</Head><Note color="#c9c0f5">It can look, update and clean caches. It cannot install, uninstall or empty the Trash.</Note></div>
    <div style={{...box, left: 1000, top: 710, width: 540, height: 130, padding: '26px 34px'}}><Head size={32}>Free and open source</Head><Note>No account. No telemetry. GPL-3.0.</Note></div>
  </Page>
);
export const POSTS: [string, React.FC][] = [['post-1-one-button', Commands], ['post-2-cleanup', Clean], ['post-3-dark', Dark], ['post-4-all-in-one', Bento], ['post-1-farsi', Persian]];
