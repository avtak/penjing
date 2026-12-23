// The tour's scenes. Words on screen are facts from the README or measured for this video; the window shows the fake engine's data.
import React from 'react';
import {Img, staticFile} from 'remotion';
import {Bonsai, FONT, H, Icon, K, Lift, Paper, Pointer, Say, Tile, W, Win, ease, lerp, prog, soft, useT} from './kit';

const card: React.CSSProperties = {position: 'absolute', background: 'rgba(255,255,255,0.96)', borderRadius: 34,
  boxShadow: '0 22px 60px rgba(18,40,30,0.12), 0 2px 8px rgba(18,40,30,0.05)'};

// What keeps a Linux laptop up to date without Penjing: each a real command. x and y: its middle; then the tilt.
export const CMDS: [string, number, number, number][] = [['sudo dnf upgrade', 420, 420, -2], ['flatpak update', 1010, 390, 1.5], ['sudo snap refresh', 1530, 450, -1],
  ['npm update -g', 330, 620, 2], ['uv tool upgrade --all', 940, 610, -1.5], ['pipx upgrade-all', 1550, 670, 1.5], ['fwupdmgr update', 640, 830, -1], ['cargo install-update -a', 1300, 850, 1]];
export const Cmd: React.FC<{children: string; x: number; y: number; tilt?: number; o?: number; z?: number; typed?: number}> = ({children, x, y, tilt = 0, o = 1, z = 1, typed = 1}) => (
  <div style={{position: 'absolute', left: x, top: y, translate: '-50% -50%', rotate: `${tilt}deg`, scale: String(z), opacity: o, background: '#17231e', borderRadius: 24, padding: '26px 38px',
    fontFamily: FONT.mono, fontSize: 40, color: '#dfeae5', whiteSpace: 'pre', boxShadow: '0 22px 50px rgba(18,40,30,0.22)'}}>
    <span style={{color: '#6ed796'}}>$ </span>{children.slice(0, Math.round(children.length * typed))}<span style={{opacity: 0}}>{children.slice(Math.round(children.length * typed))}</span></div>
);
// The first picture is what a silent, small preview shows: the words and the first command are there from frame 0.
export const Hook: React.FC = () => {
  const t = useT();
  const g = ease(t, 3.7, 4.9), press = ease(t, 5.75, 5.95) * (1 - ease(t, 5.95, 6.3)), ring = prog(t, 5.9, 6.7);
  return (
    <Paper a={K.coral} b={K.amber}>
      <Say lines={['Eight commands to stay up to date.']} x={0} width={W} center y={120} size={104} at={-2} out={3.7} dot={K.coral} />
      <Say lines={['Or one button.']} x={0} width={W} center y={190} size={136} at={4.5} dot={K.green} />
      {CMDS.map(([c, x, y, r], i) => {
        const at = i === 0 ? -1 : 0.3 + 0.3125 * i, e = ease(t, at, at + 0.35), k = ease(t, 3.7 + 0.05 * i, 4.7 + 0.05 * i);
        return <Cmd key={c} x={lerp(x, W / 2, k)} y={lerp(y, 610, k)} tilt={lerp(r, 0, k)} z={lerp(lerp(0.94, 1, e), 0.25, k)} o={e * (1 - prog(k, 0.75, 1))} typed={i === 0 ? 1 : prog(t, at, at + 0.4)}>{c}</Cmd>;
      })}
      <div style={{position: 'absolute', left: W / 2, top: 610, translate: '-50% -50%', scale: String(lerp(0.6, 1, g) * (1 - 0.05 * press)), opacity: prog(g, 0.55, 0.9), background: K.green, borderRadius: 48,
        padding: '46px 84px', display: 'flex', alignItems: 'center', gap: 34, boxShadow: `0 30px 70px ${soft(K.green, 0.35)}, 0 0 0 ${60 * ring}px ${soft(K.mint, 0.4 * (1 - ring))}`}}>
        <Icon name="DOWNLOAD" size={84} color="#fff" /><span style={{fontFamily: FONT.display, fontSize: 92, letterSpacing: -2, color: '#fff'}}>Update all</span></div>
      <Pointer x={lerp(1500, 1130, ease(t, 4.8, 5.7))} y={lerp(1120, 650, ease(t, 4.8, 5.7))} o={ease(t, 4.8, 5.1)} />
    </Paper>
  );
};

export const Opening: React.FC = () => {
  const t = useT();
  const n = Math.ceil(7 * prog(t, 0.9, 1.9));
  return (
    <Paper a={K.mint} b={K.violet}>
      <div style={{position: 'absolute', left: 290, top: 275, opacity: ease(t, 0, 0.5)}}><Bonsai size={500} rate={1.1} /></div>
      <div style={{position: 'absolute', left: 880, top: 372, fontFamily: FONT.display, fontSize: 190, letterSpacing: -5, color: K.ink}}>{'Penjing'.slice(0, n)}</div>
      <Say lines={['Your Linux laptop, looked after.']} x={890} y={630} size={58} at={2.2} />
    </Paper>
  );
};

export const Updates: React.FC = () => {
  const t = useT();
  const F = {x: 700, y: 90, w: 1150, h: 900};
  const m = ease(t, 2.2, 3.5);
  return (
    <Paper a={K.mint} b={K.blue}>
      <Say lines={['See what', 'is waiting.']} x={100} y={400} at={0.3} out={2.3} small="With both versions." />
      <Say lines={['Then one', 'click.']} x={100} y={400} at={2.9} out={4.7} />
      <Say lines={['It asks', 'first.']} x={100} y={400} at={5.3} out={7.2} />
      <Say lines={['All up', 'to date.']} x={100} y={400} at={7.8} />
      <Win {...F} shots={[['updates', 0], ['ask', 5.05, 0, 16], ['running', 6.9, 0.5, 24], ['updates-done', 7.7, 0.5]]} veil={ease(t, 1.9, 2.6) * (1 - ease(t, 4.5, 5.05))} cam={[[0, 0.73, 1380, 620], [1.9, 0.73, 1380, 620], [3.4, 1.1, 1717, 430], [4.0, 1.1, 1717, 430], [5.3, 0.73, 1380, 700], [6.9, 0.73, 1380, 700], [8.0, 0.73, 1380, 620]]}>
        {(at) => {
          const [bx, by] = at(1994, 166);
          return <>
            <div style={{position: 'absolute', left: bx - 165, top: by - 52, width: 330, height: 104, borderRadius: 30, boxShadow: `0 0 0 ${10 * ease(t, 3.5, 4.0) * (1 - ease(t, 4.0, 4.4))}px ${soft(K.mint, 0.38)}`}} />
            <Pointer x={lerp(F.w * 0.4, bx + 30, m)} y={lerp(F.h + 40, by + 16, m)} o={1 - ease(t, 4.1, 4.6)} />
          </>;
        }}
      </Win>
    </Paper>
  );
};

// The kinds and their numbers: penjing get --json, counted for 0.3.14 (113 apps).
export const APPS_KINDS: [string, number, string, string][] = [['Developer tools', 23, 'CODE', K.mint], ['AI assistants', 17, 'SPARKLES', K.violet], ['Media', 16, 'IMAGE', K.coral],
  ['Browsers', 11, 'GLOBE', K.blue], ['Documents', 10, 'FILE_TEXT', K.amber], ['Games', 8, 'PLAY', K.red]];
export const GetApps: React.FC = () => {
  const t = useT();
  return (
    <Paper a={K.blue} b={K.violet}>
      <Say lines={['113 apps,', 'from their', 'makers.']} x={100} y={170} size={100} at={0.2} dot={K.blue} />
      {APPS_KINDS.map(([n, c, ic, col], i) => {
        const e = ease(t, 1.5 + 0.3125 * i, 2.1 + 0.3125 * i);
        return <div key={n} style={{position: 'absolute', left: 100 + (i % 2) * 330, top: 590 + Math.floor(i / 2) * 118, display: 'flex', alignItems: 'center', gap: 16, opacity: e, translate: `0px ${(1 - e) * 22}px`}}>
          <Tile icon={ic} color={col} size={72} /><div style={{fontFamily: FONT.medium, fontSize: 28, lineHeight: 1.2, color: K.ink}}>{n}<div style={{color: K.muted}}>{c}</div></div></div>;
      })}
      <Win x={790} y={90} w={1060} h={900} shots={[['get', 0]]} cam={[[0, 0.69, 1376, 655], [2.4, 0.69, 1376, 655], [4.6, 0.69, 1376, 860]]}>
        {(at) => { const [bx, by] = at(1948, 808), m = ease(t, 4.7, 6.2);
          return <Pointer x={lerp(700, bx + 14, m)} y={lerp(960, by + 10, m)} o={ease(t, 4.7, 5.0)} />; }}
      </Win>
    </Paper>
  );
};

const KINDS: [string, string, string, string, string][] = [['Safe', 'Comes back by itself.', '1.1 GB', K.mint, 'CIRCLE_CHECK'],
  ['Look first', 'It may hold something you want.', '6.4 GB', K.amber, 'SEARCH'], ["Can't undo", 'Gone for good. Never ticked for you.', '2.5 GB', K.coral, 'TRIANGLE_ALERT']];
/** `kinds`: only the three kinds, for the short film. */
export const Cleanup: React.FC<{kinds?: boolean}> = ({kinds}) => {
  const t = useT();
  const o = kinds ? 0 : ease(t, 4.6, 5.4);
  return (
    <Paper a={K.amber} b={K.mint}>
      <Say lines={['Clean up without fear.']} x={0} width={W} center y={130} size={112} at={0.1} out={kinds ? 99 : 4.4} dot={K.amber} />
      {KINDS.map(([n, d, s, c, ic], i) => {
        const e = ease(t, 0.8 + 0.625 * i, 1.6 + 0.625 * i);
        return <div key={n} style={{...card, left: 130 + i * 565, top: 360, width: 530, height: 490, opacity: e * (1 - o), translate: `0px ${(1 - e) * 40}px`, overflow: 'hidden'}}>
          <div style={{height: 16, background: c}} />
          <div style={{padding: '44px 46px'}}><Tile icon={ic} color={c} size={96} />
            <div style={{fontFamily: FONT.display, fontSize: 66, color: K.ink, marginTop: 30}}>{n}</div>
            <div style={{fontFamily: FONT.medium, fontSize: 34, lineHeight: 1.3, color: K.muted, marginTop: 10, height: 92}}>{d}</div>
            <div style={{fontFamily: FONT.display, fontSize: 48, color: c === K.mint ? K.green : c === K.amber ? '#9a6210' : K.red, marginTop: 12}}>{s}</div></div></div>;
      })}
      <div style={{position: 'absolute', inset: 0, opacity: o}}>
        <Win x={70} y={90} w={1150} h={900} shots={[['cleanup', 0], ['cleanup-open', 5.6, 0.5]]} cam={[[0, 0.73, 1380, 620], [6.4, 0.73, 1380, 620]]} />
        {t > 6.6 ? <Lift shot="cleanup-open" box={[790, 702, 800, 232]} from={[70 + 575 - 590 * 0.73, 90 + 450 + 82 * 0.73, 0.73]} to={[105, 440, 1.35]} p={ease(t, 6.6, 7.9)} /> : null}
      </div>
      {kinds ? null : <Say lines={['What you', 'lose. How to', 'get it back.']} x={1300} width={600} y={370} size={84} at={6.1} dot={K.amber} small="In every row, before you clean." />}
    </Paper>
  );
};

export const Back: React.FC = () => {
  const t = useT();
  const o = ease(t, 4.35, 5.0);
  return (
    <Paper a={K.coral} b={K.blue}>
      <Say lines={['An update', 'went wrong?']} x={100} y={400} size={96} at={0.1} out={1.75} dot={K.coral} />
      <Say lines={['Go back.']} x={100} y={400} size={124} width={600} at={2.25} out={4.1} small="For AppImages and other apps outside your package manager." />
      <div style={{position: 'absolute', inset: 0, opacity: 1 - o}}>
        <Win x={760} y={90} w={1090} h={900} shots={[['back', 0], ['back-ask', 2.3, 0, 16]]} veil={ease(t, 0.6, 1.2) * (1 - ease(t, 2.2, 2.6))} cam={[[0, 0.72, 1380, 895], [0.5, 0.72, 1380, 895], [1.7, 0.95, 1610, 1046], [2.3, 0.95, 1610, 1046], [3.3, 0.86, 1120, 760]]}>
          {(at) => { const [bx, by] = at(1816, 1420), m = ease(t, 0.7, 1.9);
            return <Pointer x={lerp(300, bx + 14, m)} y={lerp(960, by + 10, m)} o={1 - ease(t, 2.35, 2.6)} />; }}
        </Win>
      </div>
      <Say lines={['And History', 'tells it all.']} x={100} y={400} size={96} at={4.9} dot={K.blue} small="In plain words. Day by day." />
      <div style={{position: 'absolute', left: 860, top: 70, width: 900, height: 940, borderRadius: 34, overflow: 'hidden', opacity: o, translate: `0px ${(1 - o) * 40}px`, background: '#fff', boxShadow: '0 30px 80px rgba(18,40,30,0.18)'}}>
        <Img src={staticFile('tour/history.png')} style={{position: 'absolute', width: 2240, height: 1520, transformOrigin: '0 0', transform: 'scale(0.806) translate(-562px, -174px)'}} /></div>
    </Paper>
  );
};

export const Agent: React.FC = () => {
  const t = useT();
  const msg = (at: number, right: boolean, y: number, node: React.ReactNode, bg: string, fg: string) => {
    const e = ease(t, at, at + 0.6);
    return <div style={{position: 'absolute', top: y, [right ? 'right' : 'left']: 110, opacity: e, translate: `0px ${(1 - e) * 24}px`, background: bg, color: fg, borderRadius: 34, padding: '26px 38px',
      fontFamily: FONT.medium, fontSize: 44, lineHeight: 1.3, boxShadow: '0 14px 40px rgba(40,25,90,0.10)'}}>{node}</div>;
  };
  const tool = (n: string, c: string) => <div style={{fontFamily: FONT.mono, fontSize: 28, color: c, marginBottom: 8}}>penjing · {n}</div>;
  return (
    <Paper a={K.violet} b={K.mint}>
      <Say lines={['Your AI agent', 'can help.']} x={110} y={380} size={100} at={0.1} out={3.7} dot={K.violet} small="Through Penjing's MCP server." />
      <Say lines={['You keep', 'the keys.']} x={110} y={380} size={100} at={4.2} dot={K.violet} small="What cannot be undone stays yours." />
      <div style={{position: 'absolute', left: 820, top: 0, width: 1100, height: H}}>
        {msg(0.8, true, 170, 'What can I clean up?', K.green, '#fff')}
        {msg(1.7, false, 310, <>{tool('list_cleanup', K.green)}1.1 GB is safe to clean.</>, '#fff', K.ink)}
        {msg(3.3, true, 520, 'Empty the Trash too.', K.green, '#fff')}
        {msg(4.1, false, 660, <>{tool('clean · refused', K.red)}The Trash is yours to clean.</>, '#fdeeea', K.red)}
      </div>
    </Paper>
  );
};

const FAN = ['violet', 'blue', 'amber', 'coral', 'rose'];
export const Looks: React.FC = () => {
  const t = useT();
  const d = ease(t, 2.5, 3.5);
  return (
    <Paper a={K.violet} b={K.coral}>
      <Say lines={['Your colour.']} x={0} width={W} center y={90} size={112} at={0.2} out={2.3} dot={K.violet} />
      {FAN.map((c, i) => {
        const e = ease(t, 0.35 + 0.16 * i, 1.35 + 0.16 * i), k = i - 2;
        return <div key={c} style={{position: 'absolute', left: W / 2 - 430 + k * 235 * e, top: 310 + Math.abs(k) * 26 + (1 - e) * 200, width: 860, height: 584, borderRadius: 26, overflow: 'hidden', opacity: Math.min(1, e * 3) * (1 - d), rotate: `${k * 4 * e}deg`,
          zIndex: 5 - Math.abs(k), boxShadow: '0 26px 60px rgba(18,20,40,0.22)'}}><Img src={staticFile(`tour/updates-${c}.png`)} style={{width: 860}} /></div>;
      })}
      <div style={{position: 'absolute', inset: 0, opacity: d, background: 'radial-gradient(1100px circle at 1500px 120px, #17523a, #17523a00 72%), radial-gradient(1000px circle at 200px 1040px, #2b2160, #2b216000 72%), #0a110e', zIndex: 10}}>
        <div style={{position: 'absolute', left: 0, width: W, top: 90, textAlign: 'center', fontFamily: FONT.display, fontSize: 112, letterSpacing: -2, color: '#eef6f2', opacity: ease(t, 2.9, 3.6)}}>And dark<span style={{color: K.mint}}>.</span></div>
        {(['storage-dark', 'cleanup-dark', 'updates-dark'] as const).map((n, i) => {
          const k = [-1, 1, 0][i], e = ease(t, 2.8 + 0.12 * i, 3.9 + 0.12 * i);
          return <Img key={n} src={staticFile(`tour/${n}.png`)} style={{position: 'absolute', left: W / 2 - 520 + k * 400 * e, top: 300 + Math.abs(k) * 50, width: 1040, borderRadius: 30, rotate: `${k * 5 * e}deg`, opacity: Math.min(1, e * 3), scale: k ? '0.9' : '1',
            boxShadow: '0 30px 90px rgba(0,0,0,0.6)'}} />;
        })}
      </div>
    </Paper>
  );
};

export const End: React.FC = () => {
  const t = useT();
  return (
    <Paper a={K.mint} b={K.coral}>
      <div style={{position: 'absolute', left: 290, top: 275, opacity: ease(t, 0, 0.6)}}><Bonsai size={500} rate={1.1} /></div>
      <Say lines={['Penjing']} x={880} y={330} size={180} at={0.5} />
      <Say lines={['github.com/avtak/penjing']} x={890} y={570} size={62} at={1.0} />
      <div style={{position: 'absolute', left: 892, top: 675, fontFamily: FONT.medium, fontSize: 42, lineHeight: 1.45, color: K.muted, opacity: ease(t, 1.5, 2.2)}}>Free and open source.<br />Fedora, Ubuntu, Debian, openSUSE, Arch.</div>
    </Paper>
  );
};
