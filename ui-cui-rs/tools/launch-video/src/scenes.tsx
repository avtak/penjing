// The 0.3.5 tour's scenes. Words on screen are facts from the README or measured for this video; the window shows the fake engine's data.
import React from 'react';
import {Img, staticFile} from 'remotion';
import {Bonsai, FONT, H, K, Lift, Paper, Pointer, Say, Tile, W, Win, ease, lerp, path, prog, soft, useT} from './kit';

const card: React.CSSProperties = {position: 'absolute', background: 'rgba(255,255,255,0.96)', borderRadius: 34,
  boxShadow: '0 22px 60px rgba(18,40,30,0.12), 0 2px 8px rgba(18,40,30,0.05)'};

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

const SRC: [string, string, string][] = [['System packages', 'PACKAGE', K.green], ['Flatpak', 'LAYERS', K.blue], ['Snap', 'BOX', K.coral],
  ['uv and pipx', 'CODE', K.amber], ['npm', 'CODE', K.red], ['cargo', 'BOX', K.violet], ['Apps from GitHub', 'DOWNLOAD', K.ink], ['Firmware', 'CPU', K.mint]];
export const Sources: React.FC = () => {
  const t = useT();
  const g = ease(t, 2.0, 3.3);                                       // scattered, then one list in two columns
  const loose = [[210, 190], [1430, 210], [620, 760], [1370, 780], [130, 560], [1000, 850], [800, 100], [1500, 610]];
  return (
    <Paper a={K.blue} b={K.amber}>
      <Say lines={['Every source.']} x={0} width={W} center y={455} size={150} at={0.1} out={1.7} dot={K.blue} />
      <div style={{...card, left: 640, top: 150, width: 1190, height: 780, opacity: ease(t, 2.3, 3.2)}} />
      <Say lines={['One list.']} x={110} y={455} size={116} at={2.5} dot={K.green} />
      {SRC.map(([name, icon, c], i) => {
        const a = ease(t, 0.5 + 0.12 * i, 1.4 + 0.12 * i);
        const x = lerp(loose[i][0], 700 + (i % 2) * 590, g), y = lerp(loose[i][1] + 6 * Math.sin(t * 0.9 + i), 208 + Math.floor(i / 2) * 176, g);
        return <div key={name} style={{position: 'absolute', left: x, top: y, display: 'flex', alignItems: 'center', gap: 26, opacity: a}}>
          <Tile icon={icon} color={c} size={108} /><span style={{fontFamily: FONT.medium, fontSize: 42, color: K.ink, whiteSpace: 'nowrap'}}>{name}</span></div>;
      })}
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

// The numbers and the bar's pixels are the recording's (tour/storage.png): check them when it is taken again.
const BAR: [string, string, number, number, string][] = [['App caches', K.mint, 664, 688, '9.1 GB'], ['App data', K.blue, 692, 746, '19.8 GB'],
  ['Files and system', K.violet, 750, 1076, '110.3 GB'], ['Free', '#c8d5d3', 1080, 2088, '335.3 GB']];
export const Storage: React.FC = () => {
  const t = useT();
  // A big bar on paper becomes the bar in the window: the drawn one lies exactly on the window's own.
  const cam = [[0, 0.79, 1376, 655], [6.9, 0.79, 1376, 655], [8.3, 0.79, 1376, 890]];
  const [z, cx, cy] = path(cam, t);
  const by = lerp(H / 2, H / 2 + (325 - cy) * z, ease(t, 2.9, 4.0));
  const px = (x: number) => W / 2 + (x - cx) * z;
  const th = lerp(130, 26 * 0.79, ease(t, 2.9, 4.0)), vis = 1 - ease(t, 4.1, 4.4);
  const fan = (i: number) => ease(t, 8.7 + 0.16 * i, 10.0 + 0.16 * i);
  const back = ease(t, 8.5, 9.6);
  return (
    <Paper a={K.violet} b={K.blue}>
      <div style={{position: 'absolute', inset: 0, opacity: ease(t, 3.4, 4.2) * (1 - back)}}>
        <Win x={(W - 1240) / 2} y={60} w={1240} h={960} shots={[['storage', 0], ['storage-open', 6.6, 0.5]]} cam={cam} />
      </div>
      {vis > 0 ? BAR.map(([n, c, a, b, v], i) => {
        const g = ease(t, 0.9 + 0.35 * i, 1.9 + 0.35 * i);
        const wide = [[0, 0.12], [0.125, 0.22], [0.225, 0.5], [0.505, 1]][i].map((f) => 150 + 1620 * f);   // readable first, true widths after
        const e = ease(t, 2.9, 4.0), l = lerp(wide[0], px(a), e), r = lerp(wide[1], px(b), e);
        return <React.Fragment key={n}>
          <div style={{position: 'absolute', left: l, top: by - th / 2, width: (r - l) * g, height: th, borderRadius: Math.min(th / 2, 40), background: c, opacity: vis}} />
          <div style={{position: 'absolute', left: wide[0], top: H / 2 + 95, opacity: g * (1 - ease(t, 2.7, 3.2)), fontFamily: FONT.medium, fontSize: 34, color: K.ink, whiteSpace: 'nowrap'}}>
            {n}<div style={{color: K.muted, fontSize: 32}}>{v}</div></div>
        </React.Fragment>;
      }) : null}
      <Say lines={['Where did the space go?']} x={0} width={W} center y={250} size={112} at={0.1} out={2.7} dot={K.violet} />
      <Say lines={['Old screenshots, as pictures.']} x={0} width={W} center y={120} size={92} at={9.3} dot={K.violet} small="You look. You choose. They go to the Trash." />
      {[0, 1, 2, 3].map((i) => {
        const f = fan(i);
        if (f <= 0) return null;
        const sx = 664 + 356 * i, sy = 1217;                      // the pictures' places in the still
        const x = lerp(W / 2 + (sx - 1376) * 0.79, 130 + i * 425, f), y = lerp(540 + (sy - 890) * 0.79, 470 + [10, -14, 14, -6][i], f);
        const w = lerp(262, 385, f), h = w * 200 / 332;
        return <div key={i} style={{position: 'absolute', left: x, top: y, padding: 14 * f, paddingBottom: 66 * f, background: '#fff', borderRadius: 22, rotate: `${[-3, 2, -1.5, 3][i] * f}deg`,
          boxShadow: `0 ${24 * f}px ${60 * f}px rgba(30,20,60,0.2)`, opacity: Math.min(1, f * 4)}}>
          <div style={{width: w, height: h, borderRadius: 12, overflow: 'hidden', position: 'relative'}}>
            <Img src={staticFile('tour/storage-open.png')} style={{position: 'absolute', transformOrigin: '0 0', width: 2240, height: 1520, transform: `scale(${w / 332}) translate(${-sx}px, ${-sy}px)`}} /></div>
          <div style={{position: 'absolute', left: 26, bottom: 14, fontFamily: FONT.medium, fontSize: 30, color: K.muted, opacity: ease(f, 0.6, 1)}}>{['01.07.2026', '30.06.2026', '29.06.2026', '28.06.2026'][i]}</div>
        </div>;
      })}
    </Paper>
  );
};

const KINDS: [string, string, string, string, string][] = [['Safe', 'Comes back by itself.', '1.1 GB', K.mint, 'CIRCLE_CHECK'],
  ['Look first', 'It may hold something you want.', '6.4 GB', K.amber, 'SEARCH'], ["Can't undo", 'Gone for good. Never ticked for you.', '2.5 GB', K.coral, 'TRIANGLE_ALERT']];
export const Cleanup: React.FC = () => {
  const t = useT();
  const o = ease(t, 4.6, 5.4);
  return (
    <Paper a={K.amber} b={K.mint}>
      <Say lines={['Clean up without fear.']} x={0} width={W} center y={130} size={112} at={0.1} out={4.4} dot={K.amber} />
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
      <Say lines={['What you', 'lose. How to', 'get it back.']} x={1300} width={600} y={370} size={84} at={6.1} dot={K.amber} small="In every row, before you clean." />
    </Paper>
  );
};

const WALL: [string, string, string, string][] = [['apps', 'Apps', 'PACKAGE', K.blue], ['memory', 'Memory', 'ACTIVITY', K.mint], ['startup', 'Startup', 'ROCKET', K.coral],
  ['projects', 'Projects', 'LINK', K.violet], ['battery', 'Battery', 'BATTERY', K.amber], ['health', 'Health', 'HEART', K.red]];
export const Wall: React.FC = () => {
  const t = useT();
  const z = lerp(1.06, 1, ease(t, 0, 6));
  return (
    <Paper a={K.coral} b={K.blue}>
      <div style={{position: 'absolute', inset: 0, scale: String(z)}}>
        {WALL.map(([s, n, ic, c], i) => {
          const e = ease(t, 0.9 + 0.28 * i, 1.8 + 0.28 * i);
          return <div key={s} style={{...card, left: 110 + (i % 3) * 580, top: 235 + Math.floor(i / 3) * 400, width: 540, height: 370, overflow: 'hidden', opacity: e, translate: `0px ${(1 - e) * 30}px`}}>
            <div style={{height: 96, display: 'flex', alignItems: 'center', gap: 20, padding: '0 24px', background: soft(c, 0.12)}}><Tile icon={ic} color={c} size={60} />
              <span style={{fontFamily: FONT.display, fontSize: 44, color: K.ink}}>{n}</span></div>
            <div style={{position: 'absolute', top: 96, left: 0, width: 540, height: 274, overflow: 'hidden'}}>
              <Img src={staticFile(`tour/${s}.png`)} style={{position: 'absolute', width: 2240, height: 1520, transformOrigin: '0 0', transform: 'scale(0.352) translate(-609px, -262px)'}} /></div></div>;
        })}
      </div>
      <Say lines={['And the rest of your laptop.']} x={0} width={W} center y={75} size={92} at={0.1} dot={K.coral} />
    </Paper>
  );
};

export const Terminal: React.FC = () => {
  const t = useT();
  const cmd = 'penjing check';
  const rows: [string, string, string][] = [['Firefox', '145.0.1', '146.0'], ['mesa-dri-drivers', '25.2.6', '25.2.7'], ['Calculator', '48.1', '48.2']];
  return (
    <Paper a={K.mint} b={K.violet}>
      <Say lines={['Also one command.']} x={0} width={W} center y={110} size={104} at={0.1} dot={K.green} />
      <div style={{...card, left: 260, top: 320, width: 1400, height: 560, background: '#17231e', opacity: ease(t, 0.4, 1.2), fontFamily: FONT.mono, fontSize: 50, color: '#dfeae5', padding: '58px 70px', boxSizing: 'border-box'}}>
        <div><span style={{color: '#6ed796'}}>$ </span>{cmd.slice(0, Math.round(cmd.length * prog(t, 1.2, 2.1)))}</div>
        <div style={{marginTop: 48}}>{rows.map(([n, a, b], i) => <div key={n} style={{display: 'flex', height: 92, opacity: ease(t, 2.4 + 0.25 * i, 2.9 + 0.25 * i)}}>
          <span style={{width: 620}}>{n}</span><span style={{width: 270, color: '#8fa39a'}}>{a}</span><span style={{width: 90, color: '#8fa39a'}}>→</span><span style={{color: '#6ed796'}}>{b}</span></div>)}</div>
      </div>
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
      <Say lines={['Your AI agent', 'can help.']} x={110} y={380} size={100} at={0.1} out={4.9} dot={K.violet} small="Through Penjing's MCP server." />
      <Say lines={['You keep', 'the keys.']} x={110} y={380} size={100} at={5.4} dot={K.violet} small="What cannot be undone stays yours." />
      <div style={{position: 'absolute', left: 820, top: 0, width: 1100, height: H}}>
        {msg(1.0, true, 150, 'What can I clean up?', K.green, '#fff')}
        {msg(2.2, false, 290, <>{tool('list_cleanup', K.green)}1.1 GB is safe to clean.</>, '#fff', K.ink)}
        {msg(4.4, true, 500, 'Empty the Trash too.', K.green, '#fff')}
        {msg(5.2, false, 640, <>{tool('clean · refused', K.red)}The Trash is yours to clean.</>, '#fdeeea', K.red)}
      </div>
    </Paper>
  );
};

const FACTS: [string, string, string, string][] = [['3 MB', 'to download', 'DOWNLOAD', K.blue], ['0.2 s', 'to open', 'ZAP', K.amber], ['0', 'browser engines inside', 'CIRCLE_CHECK', K.mint]];
export const Light: React.FC = () => {
  const t = useT();
  return (
    <Paper a={K.amber} b={K.mint}>
      <Say lines={['Small, like a bonsai.']} x={0} width={W} center y={130} size={112} at={0.1} dot={K.amber} />
      {FACTS.map(([v, d, ic, c], i) => {
        const e = ease(t, 0.8 + 0.625 * i, 1.6 + 0.625 * i);
        return <div key={d} style={{position: 'absolute', left: 130 + i * 565, top: 400, width: 530, textAlign: 'center', opacity: e, translate: `0px ${(1 - e) * 30}px`}}>
          <div style={{display: 'flex', justifyContent: 'center'}}><Tile icon={ic} color={c} size={120} /></div>
          <div style={{fontFamily: FONT.display, fontSize: 150, letterSpacing: -4, color: K.ink, marginTop: 24}}>{v}</div>
          <div style={{fontFamily: FONT.medium, fontSize: 42, color: K.muted}}>{d}</div></div>;
      })}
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
      <div style={{position: 'absolute', left: 892, top: 675, fontFamily: FONT.medium, fontSize: 42, color: K.muted, opacity: ease(t, 1.5, 2.2)}}>Free and open source. For Linux.</div>
    </Paper>
  );
};
