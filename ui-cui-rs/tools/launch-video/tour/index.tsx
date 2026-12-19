// The 0.3.5 tour: scenes in order, the old one gone before the next one comes, a leaf across each change. Draft: the window is still pictures here.
import React, {useEffect, useState} from 'react';
import {AbsoluteFill, Composition, registerRoot, useDelayRender} from 'remotion';
import {TransitionSeries, linearTiming} from '@remotion/transitions';
import type {TransitionPresentation, TransitionPresentationComponentProps} from '@remotion/transitions';
import {useCurrentFrame} from 'remotion';
import {FPS, H, W, fontsReady, sec} from '../src/lib';
import {K, Leaf, ease} from './kit';
import {Agent, Cleanup, End, Light, Opening, Sources, Storage, Terminal, Updates, Wall} from './scenes';

// On the music's grid: 96 beats a minute, a bar is 2.5 s, and the middle of every change is the first beat of a bar.
const X = 0.8, BAR = 2.5;
export const SCENES: [string, React.FC, number][] = ([['Opening', Opening, 2], ['Sources', Sources, 2], ['Updates', Updates, 4], ['Storage', Storage, 5],
  ['Cleanup', Cleanup, 4], ['Wall', Wall, 3], ['Terminal', Terminal, 2], ['Agent', Agent, 4], ['Light', Light, 2], ['End', End, 2]] as [string, React.FC, number][])
  .map(([n, S, bars], i) => [n, S, bars * BAR + X]);
// The old scene fades out first, then the new one fades in: two texts never lie on each other.
const Turn: React.FC<TransitionPresentationComponentProps<Record<string, never>>> = ({children, presentationDirection, presentationProgress: p}) => (
  <AbsoluteFill style={{opacity: presentationDirection === 'exiting' ? 1 - Math.min(1, p / 0.5) : Math.max(0, (p - 0.45) / 0.55)}}>{children}</AbsoluteFill>
);
const turn = (): TransitionPresentation<Record<string, never>> => ({component: Turn, props: {}});
const COLORS = [K.blue, K.mint, K.violet, K.amber, K.coral, K.green, K.violet, K.amber, K.green];      // the next chapter's
const Leaves: React.FC = () => {
  const t = useCurrentFrame() / FPS;
  let at = 0;
  return <>{COLORS.map((c, i) => {
    at += SCENES[i][2] - X;
    const last = i === COLORS.length - 1, a = at - 0.5, b = a + (last ? 2.6 : 1.9);
    return t > a && t < b ? <Leaf key={i} p={ease(t, a, b)} color={c} home={last ? [560, 430] : undefined} /> : null;
  })}</>;
};
const Tour: React.FC = () => {
  const {delayRender, continueRender, cancelRender} = useDelayRender();
  const [h] = useState(() => delayRender('fonts'));
  useEffect(() => { fontsReady.then(() => continueRender(h)).catch((e) => cancelRender(e)); }, [h, continueRender, cancelRender]);
  return <AbsoluteFill style={{background: '#fbfdfc'}}><TransitionSeries>
    {SCENES.flatMap(([n, S, d], i) => [<TransitionSeries.Sequence key={n} name={n} durationInFrames={sec(d)}><S /></TransitionSeries.Sequence>,
      ...(i + 1 < SCENES.length ? [<TransitionSeries.Transition key={n + 't'} presentation={turn()} timing={linearTiming({durationInFrames: sec(X)})} />] : [])])}
  </TransitionSeries><Leaves /></AbsoluteFill>;
};
const total = SCENES.reduce((n, s) => n + sec(s[2]), 0) - (SCENES.length - 1) * sec(X);
registerRoot(() => <Composition id="Tour" component={Tour} durationInFrames={total} fps={FPS} width={W} height={H} />);
