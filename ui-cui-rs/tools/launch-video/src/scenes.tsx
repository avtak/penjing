// The scenes of the launch video. Every fact on screen is the README's measurement or the app's own wording; every
// value is the fake engine's demo data (the same the window shows).
import React from 'react';
import {AbsoluteFill, Sequence, interpolate, spring, useCurrentFrame} from 'remotion';
import {Background, Badge, Bonsai, C, Card, Chip, Cursor, FONT, FPS, H, Header, Icon, Ripple, Take, W, clamp, inOut, lerp,
  outCubic, prog, sec, usePop} from './lib';
import {DATA} from './data';

// ---- A: the bonsai grows, "Penjing" types in, the line slides up -----------------------------------------------------
export const Opening: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  const p = usePop(0, 15);
  const title = 'Penjing';
  const n = Math.ceil(title.length * prog(t, 0.45, 1.1));
  const caret = t < 1.6 && (Math.floor(t * 4) % 2 === 0 || t < 1.1);
  const q = outCubic(prog(t, 1.15, 1.6));
  return (
    <Background>
      <div style={{position: 'absolute', left: 300, top: 540 - 253, scale: String(0.6 + 0.4 * p), opacity: clamp(p * 1.4)}}>
        <Bonsai size={480} />
      </div>
      <div style={{position: 'absolute', left: 860, top: 380, fontFamily: FONT.display, fontSize: 184, color: C.ink,
        letterSpacing: -4, display: 'flex', alignItems: 'center'}}>
        <span>{title.slice(0, n)}</span>
        {caret ? <span style={{width: 10, height: 150, background: C.green, marginLeft: 16}} /> : null}
      </div>
      <div style={{position: 'absolute', left: 866, top: 625, fontFamily: FONT.medium, fontSize: 58, color: C.muted,
        opacity: q, translate: `0px ${(1 - q) * 40}px`}}>Your Linux laptop, looked after.</div>
    </Background>
  );
};

// ---- B: kinetic words, then the cursor clicks "One click." -----------------------------------------------------------
export const B_CLICK = 3.0;
export const B_CLICK_AT = {x: 1490, y: 588};
const Beat: React.FC<{text: string; from: number; to: number | null; last?: boolean}> = ({text, from, to}) => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  if (t < from || (to !== null && t >= to)) return null;
  const p = spring({frame: frame - sec(from), fps: FPS, config: {damping: 11, mass: 0.6, stiffness: 180}});
  const q = to !== null ? prog(t, to - 0.2, to) : 0;
  const u = outCubic(prog(t, from + 0.15, from + 0.55)) * (1 - q);
  return (
    <AbsoluteFill style={{alignItems: 'center', justifyContent: 'center'}}>
      <div style={{position: 'relative', fontFamily: FONT.display, fontSize: 196, color: C.green, letterSpacing: -5,
        opacity: clamp(p * 1.8) * (1 - q), translate: `0px ${(1 - p) * 110 - 90 * q * q * q}px`, scale: String(0.9 + 0.1 * p)}}>
        {text}
        <div style={{position: 'absolute', left: 10, bottom: -10, height: 13, borderRadius: 7, background: C.green,
          width: `calc(${u * 100}% - 20px)`}} />
      </div>
    </AbsoluteFill>
  );
};
export const Kinetic: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  const e = inOut(prog(t, 2.35, B_CLICK - 0.04));
  const press = t >= B_CLICK ? 1 - prog(t, B_CLICK, B_CLICK + 0.16) : 0;
  return (
    <Background>
      <Beat text="Every update." from={0} to={1.05} />
      <Beat text="Every source." from={1.05} to={2.1} />
      <Beat text="One click." from={2.1} to={null} />
      {t >= 2.35 ? <>
        <Ripple x={B_CLICK_AT.x} y={B_CLICK_AT.y} p={(t - B_CLICK) / 0.5} />
        <Cursor x={lerp(W - 260, B_CLICK_AT.x, e)} y={lerp(H + 40, B_CLICK_AT.y, e)} press={press} />
      </> : null}
    </Background>
  );
};

// ---- C: the montage: one take through the app ------------------------------------------------------------------------
const M = DATA.takes.montage;
export const montageSegs: [number, number, number][] = (() => {
  const c = (k: string) => M.clicks[k as keyof typeof M.clicks][0];
  return [[c('updateall') - 1.3, c('confirm') - 0.05, 1], [c('closelog') + 0.5, c('cleanup') - 1.3, 3],
    [c('cleanup') - 1.3, c('more') + 1.9, 1], [c('more') + 1.9, c('apps') + 0.3, 1.6],
    [c('apps') + 0.3, c('uninstall') + 2.3, 1], [c('uninstall') + 2.3, c('health') + 0.2, 1.6],
    [c('health') + 0.2, c('health') + 2.2, 1]];
})();
export const Montage: React.FC = () => (
  <Take take={M} segs={montageSegs}
    order={['updateall', 'confirm', 'cleanup', 'more', 'apps', 'uninstall', 'cancel', 'health']}
    cam={(T) => [[0, 1.0, 508], [T.cleanup + 0.1, 1.0, 508], [T.more - 0.1, 1.3, 560], [T.apps + 0.05, 1.3, 560],
      [T.apps + 0.5, 1.22, 470], [T.uninstall + 0.4, 1.22, 470], [T.uninstall + 0.9, 1.18, 508], [T.cancel, 1.18, 508],
      [T.health + 0.1, 1.0, 508], [T.health + 0.6, 1.14, 520]]}
    chips={(T, tl) => [[T.updateall - 1.0, T.confirm + 0.2, 'Update all', 'DOWNLOAD'],
      [T.confirm + 0.25, tl.outAt[2] - 0.05, 'Every source, one run', 'REFRESH_CW'],
      [tl.outAt[2], T.cleanup - 0.05, 'Done. Everything is up to date.', 'CIRCLE_CHECK'],
      [T.cleanup + 0.15, T.more + 0.1, 'Safe items come ticked', 'SPARKLES'],
      [T.more + 0.15, T.apps - 0.05, 'What you lose. How to get it back.', 'INFO'],
      [T.apps + 0.15, T.uninstall + 0.1, 'Your apps, with their own icons', 'PACKAGE'],
      [T.uninstall + 0.15, T.cancel + 0.1, 'Uninstall shows what goes first', 'TRASH_2'],
      [T.health + 0.15, tl.length + 5, 'Health: checks that only read', 'ACTIVITY']]} />
);

// ---- P: Preferences, quickly through -----------------------------------------------------------------------------------
const P = DATA.takes.prefs;
export const prefsSegs: [number, number, number][] = (() => {
  const c = (k: string) => P.clicks[k as keyof typeof P.clicks][0];
  return [[c('gear') - 0.8, c('remind') + 0.5, 1.6], [c('remind') + 0.5, c('sources') - 0.2, 2.6],
    [c('sources') - 0.2, c('about') + 1.0, 1.6]];
})();
export const Prefs: React.FC = () => (
  <Take take={P} segs={prefsSegs} tiltIn
    order={['gear', 'violet', 'green', 'dark', 'light', 'remind', 'sources', 'uvoff', 'history', 'about']}
    cam={(T) => [[0, 1.0, 508], [T.gear + 0.2, 1.12, 508]]}
    chips={(T, tl) => [[T.gear - 0.3, T.remind + 0.3, 'Your rules. Many options.', 'SLIDERS_HORIZONTAL'],
      [T.remind + 0.35, T.sources - 0.05, 'Reminders, the top bar, and more', 'BELL'],
      [T.sources + 0.1, T.history - 0.05, 'Every source: on or off', 'LAYERS'],
      [T.history + 0.1, tl.length + 5, 'Every change goes to History', 'HISTORY']]} />
);

// ---- T: Penjing is also a command ------------------------------------------------------------------------------------------
// What `penjing check` and `penjing clean --dry-run` print (the engine's own text rules), filled with the demo data.
type TLine = {kind: string; text: string; at: number; end: number};
export const termLines: {lines: TLine[]; typed: number} = (() => {
  let t = 0.7;
  const lines: TLine[] = [];
  for (const [kind, text] of DATA.terminal as unknown as [string, string][]) {
    if (kind === 'cmd') {
      t += 0.35;
      lines.push({kind, text, at: t, end: t + 0.045 * text.length});
      t += 0.045 * text.length + 0.25;
    } else {
      lines.push({kind, text, at: t, end: t});
      t += kind === 'head' ? 0.05 : 0.03 * Math.max(1, Math.ceil(text.length / 104));
    }
  }
  return {lines, typed: t};
})();
export const Terminal: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  const p = spring({frame: frame - sec(0.1), fps: FPS, config: {damping: 18, mass: 0.9}});
  const shown = termLines.lines.filter((l) => t >= l.at);
  // It fills from the top, like a terminal; once the output is longer than the card, the newest lines stay in view.
  const rows = shown.reduce((n, l) => n + Math.max(1, Math.ceil((l.text.length + 2) / 104)), 0);
  return (
    <Background>
      <Header words={['Also', 'a', 'command.']} y={70} green={['command.']} />
      <AbsoluteFill style={{perspective: 1800}}>
        <div style={{position: 'absolute', left: (W - 1560) / 2, top: 185, width: 1560, height: 800, borderRadius: 26,
          background: '#16211c', overflow: 'hidden', boxShadow: '0 34px 80px rgba(18,40,30,0.32)', transformOrigin: '50% 0%',
          rotate: `x ${(1 - p) * 26}deg`, opacity: clamp(p * 1.3), translate: `0px ${(1 - p) * 60}px`}}>
          <div style={{height: 64, background: '#1f2b26', display: 'flex', alignItems: 'center', padding: '0 30px', gap: 14}}>
            {['#eb645a', '#f0be50', '#5ac878'].map((c) => <div key={c} style={{width: 20, height: 20, borderRadius: 10, background: c}} />)}
            <div style={{flex: 1, textAlign: 'center', fontFamily: FONT.medium, fontSize: 26, color: '#aabeb4', marginRight: 100}}>Terminal</div>
          </div>
          <div style={{position: 'absolute', top: 84, left: 40, right: 40, bottom: 24, display: 'flex', flexDirection: 'column',
            justifyContent: rows > 20 ? 'flex-end' : 'flex-start', overflow: 'hidden', fontFamily: FONT.mono, fontSize: 23, lineHeight: '33px',
            color: '#c8d6cf', whiteSpace: 'pre-wrap', wordBreak: 'break-all'}}>
            {shown.map((l, i) => {
              if (l.kind === 'cmd') {
                const n = Math.round(l.text.length * prog(t, l.at, l.end));
                const blink = t < l.end + 0.2 && Math.floor(t * 5) % 2 === 0;
                return <div key={i}><span style={{color: '#6ed796'}}>$ </span><span style={{color: '#f5faf7'}}>{l.text.slice(0, n)}</span>
                  {blink ? <span style={{background: '#6ed796'}}> </span> : null}</div>;
              }
              if (l.kind === 'gap') return <div key={i}>{' '}</div>;
              return <div key={i} style={l.kind === 'head' ? {color: '#f5faf7', fontWeight: 700} : undefined}>{l.text || ' '}</div>;
            })}
          </div>
        </div>
      </AbsoluteFill>
      <Chip text="The window runs these same commands" icon="TERMINAL" from={2.2} to={99} y={1040} />
    </Background>
  );
};

// ---- D: light, with counting numbers (the README's measurements, in its meaning) ----------------------------------------
const STATS = [
  {icon: 'PACKAGE', label: 'Installed', value: 5.4, digits: 1, unit: ' MB', note: 'command, window, plugins and data'},
  {icon: 'ACTIVITY', label: 'Memory', value: 15, digits: 0, unit: ' MB', note: 'window open, software drawing'},
  {icon: 'CPU', label: 'CPU when idle', value: 0, digits: 0, unit: '%', note: 'it draws only when something changes'},
  {icon: 'ZAP', label: 'Opens in', value: 150, digits: 0, unit: ' ms', note: 'to the first frame on screen'},
  {icon: 'GLOBE', label: '', value: 0, digits: 0, unit: '', note: ''},
];
const STAT_POS = [[110, 250], [690, 250], [1270, 250], [400, 630], [980, 630]];
export const Light: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  return (
    <Background>
      <Header words={['Light', 'by', 'design']} y={95} green={['Light']} at={0.2} />
      {STATS.map((s, i) => {
        const a = 0.55 + 0.9 * i;
        const p = spring({frame: frame - sec(a), fps: FPS, config: {damping: 14, mass: 0.7}});
        if (t < a) return null;
        const k = outCubic(prog(t, a + 0.1, a + 0.95));
        const shown = s.value === 0 ? '0' : (s.value * k).toFixed(s.digits);   // 0% shows as it is, never counted
        return (
          <Card key={i} style={{left: STAT_POS[i][0], top: STAT_POS[i][1], width: 540, height: 330, opacity: clamp(p * 1.5),
            translate: `0px ${(1 - p) * 70}px`, scale: String(0.94 + 0.06 * p)}}>
            <div style={{position: 'absolute', left: 30, top: 30, display: 'flex', alignItems: 'center', gap: 20}}>
              <Badge icon={s.icon} slash={!s.label} />
              <span style={{fontFamily: FONT.medium, fontSize: 36, color: C.muted}}>{s.label}</span>
            </div>
            {s.label ? <>
              <div style={{position: 'absolute', left: 40, top: 130, fontFamily: FONT.display, fontSize: 120, color: C.ink, letterSpacing: -3}}>
                {shown}{s.unit}</div>
              <div style={{position: 'absolute', left: 42, top: 268, fontFamily: FONT.body, fontSize: 25, color: C.muted,
                whiteSpace: 'nowrap'}}>{s.note}</div>
            </> : <div style={{position: 'absolute', left: 40, top: 140, fontFamily: FONT.display, fontSize: 50, color: C.ink, lineHeight: '68px',
              whiteSpace: 'nowrap'}}>
              No Electron.<br />No browser engine.</div>}
          </Card>
        );
      })}
    </Background>
  );
};

// ---- K: what is different, next to a software centre (the README's figures, same laptop, 19.11.2026) --------------
const ROWS = [
  {label: 'Installed size', bars: [{who: 'GNOME Software', v: 13.5, digits: 1, unit: ' MB'}, {who: 'Penjing', v: 5.4, digits: 1, unit: ' MB'}]},
  {label: "Libraries in ldd's list", bars: [{who: 'GNOME Software', v: 137, digits: 0, unit: ''}, {who: 'Penjing (the window)', v: 8, digits: 0, unit: ''}]},
];
export const Different: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  return (
    <Background>
      <Header words={["What's", 'different']} y={95} green={['different']} at={0.1} />
      {ROWS.map((r, ri) => {
        const p = outCubic(prog(t, 0.4 + 0.9 * ri, 0.8 + 0.9 * ri));
        const top = Math.max(...r.bars.map((b) => b.v));
        return (
          <div key={ri} style={{position: 'absolute', left: 250, top: 270 + ri * 300, opacity: p}}>
            <div style={{fontFamily: FONT.medium, fontSize: 38, color: C.muted, marginBottom: 22}}>{r.label}</div>
            {r.bars.map((b, j) => {
              const k = outCubic(prog(t, 0.55 + 0.9 * ri + 0.12 * j, 1.35 + 0.9 * ri + 0.12 * j));
              const mine = b.who.startsWith('Penjing');
              return (
                <div key={j} style={{display: 'flex', alignItems: 'center', height: 90}}>
                  <div style={{width: 480, fontFamily: FONT.display, fontSize: 40, color: mine ? C.ink : C.muted}}>{b.who}</div>
                  <div style={{height: 48, borderRadius: 24, width: Math.max(48, 960 * (b.v / top) * k), background: mine ? C.green : '#c4cfc9'}} />
                  <div style={{marginLeft: 22, fontFamily: FONT.display, fontSize: 44, color: C.ink}}>{(b.v * k).toFixed(b.digits)}{b.unit}</div>
                </div>
              );
            })}
          </div>
        );
      })}
      <div style={{position: 'absolute', top: 960, width: W, textAlign: 'center', fontFamily: FONT.body, fontSize: 30, color: C.muted,
        opacity: prog(t, 2.6, 3.0)}}>Same Fedora 45 laptop, 19.11.2026. Penjing works next to these tools, not instead of them.</div>
    </Background>
  );
};

// ---- L: how it updates, in three lines (a mask reveal from the left) ----------------------------------------------------
const L_LINES = [['LIST_CHECKS', 'Lists first, updates after.'], ['SHIELD', 'Refuses an update that would remove a package.'],
  ['REFRESH_CW', 'Looks again afterwards.']];
export const HowItUpdates: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  return (
    <Background>
      {L_LINES.map(([icon, text], i) => {
        const a = 0.25 + 0.7 * i;
        const p = spring({frame: frame - sec(a), fps: FPS, config: {damping: 12, mass: 0.6}});
        const reveal = outCubic(prog(t, a, a + 0.5));
        return (
          <div key={i} style={{position: 'absolute', left: 200, top: 270 + i * 200, display: 'flex', alignItems: 'center', gap: 44}}>
            <Badge icon={icon} r={50} size={54} style={{scale: String(0.6 + 0.4 * p), opacity: clamp(p * 2)}} />
            <div style={{fontFamily: FONT.display, fontSize: 64, color: C.ink, clipPath: `inset(0 ${(1 - reveal) * 100}% 0 0)`}}>{text}</div>
          </div>
        );
      })}
    </Background>
  );
};

// ---- E: what keeps it safe ---------------------------------------------------------------------------------------------------------
const TRUST = [['EYE', 'Shows first. Changes after.'], ['TRASH_2', 'Your files go to the Trash.'],
  ['LOCK', "Root only through your system's password dialog."], ['CODE', 'Open source · GPL-3.0']];
export const Careful: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  return (
    <Background>
      <Header words={['Careful', 'by', 'design']} y={105} green={['Careful']} at={0.15} />
      {TRUST.map(([icon, text], i) => {
        const a = 0.4 + 0.7 * i;
        if (t < a) return null;
        const p = spring({frame: frame - sec(a), fps: FPS, config: {damping: 14, mass: 0.7}});
        return (
          <Card key={i} style={{left: i % 2 ? 980 : 120, top: i < 2 ? 290 : 560, width: 820, height: 220, display: 'flex',
            alignItems: 'center', gap: 34, padding: '0 40px', boxSizing: 'border-box', opacity: clamp(p * 1.5),
            translate: `0px ${(1 - p) * 70}px`, scale: String(0.94 + 0.06 * p)}}>
            <Badge icon={icon} r={48} size={50} />
            <div style={{fontFamily: FONT.display, fontSize: 44, color: C.ink, lineHeight: '58px'}}>{text}</div>
          </Card>
        );
      })}
    </Background>
  );
};

// ---- F: the agent, through Penjing's MCP server. Real tool names; the refusal is the engine's own sentence --------------
type Msg = {at: number; side: 'user' | 'agent' | 'tool'; text: string; tool?: string; refused?: boolean};
const REFUSAL = "trash is the user's to clean, in Penjing's Cleanup (it cannot be undone, or it is never ticked by default)";
const CHAT: Msg[] = [
  {at: 0.7, side: 'user', text: "What's waiting on this laptop?"},
  {at: 1.3, side: 'tool', tool: 'check_updates', text: '3 updates: Firefox, mesa-dri-drivers, Calculator'},
  {at: 1.75, side: 'tool', tool: 'list_cleanup', text: 'About 1.1 GB is safe to clean'},
  {at: 2.2, side: 'tool', tool: 'health_checks', text: '1 to look at: a service failed'},
  {at: 2.75, side: 'agent', text: '3 updates, 1.1 GB to clean, and one service to look at.'},
  {at: 3.6, side: 'user', text: 'Empty the Trash too.'},
  {at: 4.2, side: 'tool', tool: 'clean', refused: true, text: REFUSAL},
  {at: 5.0, side: 'agent', text: "That one is yours to do, in Penjing's window."},
];
const Message: React.FC<{m: Msg}> = ({m}) => {
  const frame = useCurrentFrame();
  const p = spring({frame: frame - sec(m.at), fps: FPS, config: {damping: 15, mass: 0.6}});
  const grow = clamp(p * 1.15);
  const bubble = (bg: string, fg: string, size: number): React.CSSProperties => ({background: bg, color: fg, borderRadius: 24,
    padding: '16px 24px', fontFamily: FONT.medium, fontSize: size, lineHeight: 1.35, maxWidth: 860});
  return (
    <div style={{maxHeight: 260 * grow, overflow: 'hidden', opacity: clamp(p * 1.4), flexShrink: 0}}>
      <div style={{display: 'flex', justifyContent: m.side === 'user' ? 'flex-end' : 'flex-start', gap: 20, padding: '10px 36px',
        translate: `0px ${(1 - p) * 18}px`}}>
        {m.side !== 'user' ? <div style={{width: 60, height: 60, borderRadius: 30, background: '#e2e8e5', display: 'flex',
          alignItems: 'center', justifyContent: 'center', flexShrink: 0}}><Icon name="SPARKLES" size={30} color={C.muted} /></div> : null}
        {m.side === 'tool' ? (
          <div>
            <div style={{fontFamily: FONT.mono, fontSize: 25, color: m.refused ? C.red : C.green, marginBottom: 8}}>
              penjing · {m.tool}{m.refused ? '  (refused)' : ''}</div>
            <div style={bubble(m.refused ? C.redSoft : '#ecf5f0', m.refused ? C.red : C.ink, 30)}>{m.text}</div>
          </div>
        ) : <div style={bubble(m.side === 'user' ? C.green : '#eef3f0', m.side === 'user' ? C.white : C.ink, 34)}>{m.text}</div>}
      </div>
    </div>
  );
};
const Chat: React.FC<{words: string[]; green: string[]; msgs: Msg[]; footer: string; footerAt: number}> = ({words, green, msgs, footer, footerAt}) => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  const p = spring({frame: frame - sec(0.3), fps: FPS, config: {damping: 16}});
  return (
    <Background>
      <Header words={words} y={70} size={78} green={green} at={0.1} />
      <Card radius={32} style={{left: (W - 1240) / 2, top: 205, width: 1240, height: 700, overflow: 'hidden', opacity: clamp(p * 1.4),
        translate: `0px ${(1 - p) * 50}px`}}>
        <div style={{position: 'absolute', inset: '24px 0 24px 0', display: 'flex', flexDirection: 'column', justifyContent: 'flex-end'}}>
          {msgs.filter((m) => t >= m.at).map((m, i) => <Message key={i} m={m} />)}
        </div>
      </Card>
      <div style={{position: 'absolute', top: 950, width: W, textAlign: 'center', fontFamily: FONT.medium, fontSize: 36, color: C.muted,
        opacity: outCubic(prog(t, footerAt, footerAt + 0.4))}}>{footer}</div>
    </Background>
  );
};
export const Agent: React.FC = () => (
  <Chat words={['Your', 'AI', 'agent', 'can', 'use', 'it.', 'Safely.']} green={['Safely.']} msgs={CHAT} footerAt={5.6}
    footer="Changes ask you first. What can't be undone stays with you." />
);

// ---- S: the agent suggests an app; it waits in Apps until you install or dismiss it -----------------------------------------
// The tool's answer is the fake engine's `suggest` reply (the same suggestion the window lists).
const SUGGESTION = DATA.suggestion;
const SUGGEST_CHAT: Msg[] = [
  {at: 0.7, side: 'user', text: `Can you suggest ${SUGGESTION.name}? ${SUGGESTION.link.replace('https://', '')}`},
  {at: 1.5, side: 'tool', tool: 'suggest_app',
    text: `${SUGGESTION.name} is on your suggestions list: ${SUGGESTION.source}, published by ${SUGGESTION.owner}. Nothing is installed.`},
  {at: 2.5, side: 'agent', text: "It's waiting for you in Penjing's Apps."},
];
export const SuggestChat: React.FC = () => (
  <Chat words={['Your', 'agent', 'suggests.', 'You', 'decide.']} green={['decide.']} msgs={SUGGEST_CHAT} footerAt={3.0}
    footer="An agent can suggest an app by its link. Installing is yours." />
);
const SG = DATA.takes.suggest;
export const suggestSegs: [number, number, number][] = (() => {
  const c = (k: string) => SG.clicks[k as keyof typeof SG.clicks][0];
  return [[c('install') - 2.0, c('yes') - 0.05, 1], [c('closelog') + 0.5, c('closelog') + 3.0, 1.5]];
})();
export const SuggestTake: React.FC = () => (
  <Take take={SG} segs={suggestSegs} tiltIn order={['install', 'yes']}
    cam={(T) => [[0, 1.0, 508], [T.install - 0.6, 1.18, 330], [T.install + 0.3, 1.0, 508]]}
    chips={(T, tl) => [[0.3, T.install - 0.05, 'Suggested by your agent', 'SPARKLES'],
      [T.install + 0.1, T.yes - 0.05, 'Install asks first', 'CIRCLE_HELP'],
      [T.yes + 0.2, tl.length + 5, 'Installed. Penjing keeps it updated.', 'CIRCLE_CHECK']]} />
);

// ---- G: the end card: the bonsai grows again -----------------------------------------------------------------------------------
export const End: React.FC = () => {
  const frame = useCurrentFrame();
  const t = frame / FPS;
  const p = spring({frame: frame - sec(0.1), fps: FPS, config: {damping: 15}});
  const rows: [string, React.CSSProperties][] = [
    ['Penjing', {fontFamily: FONT.display, fontSize: 176, color: C.ink, letterSpacing: -4}],
    ['github.com/avtak/penjing', {fontFamily: FONT.medium, fontSize: 60, color: C.green, marginTop: 10}],
    ['Free and open source · GPL-3.0', {fontFamily: FONT.body, fontSize: 40, color: C.muted, marginTop: 18}],
  ];
  return (
    <Background>
      <div style={{position: 'absolute', left: 320, top: 540 - 237, scale: String(0.7 + 0.3 * p), opacity: clamp(p * 1.4)}}>
        <Bonsai size={450} rate={1.6} />
      </div>
      <div style={{position: 'absolute', left: 860, top: 330}}>
        {rows.map(([text, style], i) => {
          const q = outCubic(prog(t, 0.45 + 0.15 * i, 0.85 + 0.15 * i));
          return <div key={i} style={{...style, opacity: q, translate: `${(1 - q) * 50}px 0px`, display: 'flex', alignItems: 'baseline'}}>
            {text}{i === 0 ? <span style={{fontSize: 80, color: C.green, marginLeft: 18, letterSpacing: -1}}>{DATA.version}</span> : null}</div>;
        })}
      </div>
    </Background>
  );
};
