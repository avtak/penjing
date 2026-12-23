// The tour: scenes in order, the old one gone before the next one comes, a leaf across each change.
import React from 'react';
import {AbsoluteFill, Composition, Still, registerRoot, useCurrentFrame} from 'remotion';
import {TransitionSeries, linearTiming} from '@remotion/transitions';
import type {TransitionPresentation, TransitionPresentationComponentProps} from '@remotion/transitions';
import {FPS, H, K, Leaf, W, ease, sec, useFonts} from './kit';
import {Agent, Back, Cleanup, End, GetApps, Hook, Looks, Opening, Updates} from './scenes';
import {POSTS} from './post';

// On the music's grid: 96 beats a minute, a bar is 2.5 s, and the middle of every change is the first beat of a bar.
const X = 0.8, BAR = 2.5;
export const SCENES: [string, React.FC, number][] = ([['Hook', Hook, 3], ['Opening', Opening, 2], ['Updates', Updates, 4], ['GetApps', GetApps, 3],
  ['Cleanup', Cleanup, 4], ['Back', Back, 3], ['Agent', Agent, 3], ['Looks', Looks, 2], ['End', End, 2]] as [string, React.FC, number][])
  .map(([n, S, bars], i) => [n, S, bars * BAR + X]);
// The old scene fades out first, then the new one fades in: two texts never lie on each other.
const Turn: React.FC<TransitionPresentationComponentProps<Record<string, never>>> = ({children, presentationDirection, presentationProgress: p}) => (
  <AbsoluteFill style={{opacity: presentationDirection === 'exiting' ? 1 - Math.min(1, p / 0.5) : Math.max(0, (p - 0.45) / 0.55)}}>{children}</AbsoluteFill>
);
const turn = (): TransitionPresentation<Record<string, never>> => ({component: Turn, props: {}});
const COLORS = [K.green, K.mint, K.blue, K.amber, K.coral, K.violet, K.coral, K.green];      // the next chapter's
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
  useFonts();
  return <AbsoluteFill style={{background: '#fbfdfc'}}><TransitionSeries>
    {SCENES.flatMap(([n, S, d], i) => [<TransitionSeries.Sequence key={n} name={n} durationInFrames={sec(d)}><S /></TransitionSeries.Sequence>,
      ...(i + 1 < SCENES.length ? [<TransitionSeries.Transition key={n + 't'} presentation={turn()} timing={linearTiming({durationInFrames: sec(X)})} />] : [])])}
  </TransitionSeries><Leaves /></AbsoluteFill>;
};
const total = SCENES.reduce((n, s) => n + sec(s[2]), 0) - (SCENES.length - 1) * sec(X);
registerRoot(() => <>
  <Composition id="Tour" component={Tour} durationInFrames={total} fps={FPS} width={W} height={H} />
  {POSTS.map(([id, P]) => <Still key={id} id={id} component={P} width={1600} height={900} />)}
</>);
