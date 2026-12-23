// The tour: scenes in order, the old one gone before the next one comes, a leaf across each change.
import React from 'react';
import {AbsoluteFill, Composition, Still, registerRoot, useCurrentFrame} from 'remotion';
import {TransitionSeries, linearTiming} from '@remotion/transitions';
import type {TransitionPresentation, TransitionPresentationComponentProps} from '@remotion/transitions';
import {FPS, H, K, Leaf, Speed, W, ease, sec, useFonts} from './kit';
import {Agent, Back, Cleanup, End, GetApps, Hook, Looks, Opening, Updates} from './scenes';
import {POSTS} from './post';

// On the music's grid (music/beat.mjs): 96 beats a minute, a bar is 2.5 s, and the middle of every change is the first beat of a bar.
const X = 0.8, BAR = 2.5;
type Part = [string, React.FC, number, string];       // a scene, its bars, and the colour of the leaf that brings it
const TOUR: Part[] = [['Hook', Hook, 3, ''], ['Opening', Opening, 2, K.green], ['Updates', Updates, 4, K.mint], ['GetApps', GetApps, 3, K.blue],
  ['Cleanup', Cleanup, 4, K.amber], ['Back', Back, 3, K.coral], ['Agent', Agent, 3, K.violet], ['Looks', Looks, 2, K.coral], ['End', End, 2, K.green]];
// For a post: half a minute. At 1.25 of the speed the beat is 120 and a bar 2 s (music/beat.mjs).
const Kinds: React.FC = () => <Cleanup kinds />;
const SHORT: Part[] = [['Hook', Hook, 3, ''], ['Updates', Updates, 4, K.mint], ['GetApps', GetApps, 2, K.blue], ['Cleanup', Kinds, 2, K.amber], ['Looks', Looks, 2, K.coral], ['End', End, 2, K.green]];
const frames = (bars: number, speed: number) => sec((bars * BAR + X) / speed);
const length = (parts: Part[], speed: number) => parts.reduce((n, p) => n + frames(p[2], speed), 0) - (parts.length - 1) * sec(X / speed);
// The old scene fades out first, then the new one fades in: two texts never lie on each other.
const Turn: React.FC<TransitionPresentationComponentProps<Record<string, never>>> = ({children, presentationDirection, presentationProgress: p}) => (
  <AbsoluteFill style={{opacity: presentationDirection === 'exiting' ? 1 - Math.min(1, p / 0.5) : Math.max(0, (p - 0.45) / 0.55)}}>{children}</AbsoluteFill>
);
const turn = (): TransitionPresentation<Record<string, never>> => ({component: Turn, props: {}});
const Leaves: React.FC<{parts: Part[]; speed: number}> = ({parts, speed}) => {
  const t = useCurrentFrame() / FPS * speed;
  let at = 0;
  return <>{parts.slice(1).map(([n, , , c], i) => {
    at += parts[i][2] * BAR;
    const last = i === parts.length - 2, a = at - 0.5, b = a + (last ? 2.6 : 1.9);
    return t > a && t < b ? <Leaf key={n} p={ease(t, a, b)} color={c} home={last ? [560, 430] : undefined} /> : null;
  })}</>;
};
const film = (parts: Part[], speed: number): React.FC => () => {
  useFonts();
  return <Speed.Provider value={speed}><AbsoluteFill style={{background: '#fbfdfc'}}><TransitionSeries>
    {parts.flatMap(([n, S, bars], i) => [<TransitionSeries.Sequence key={n} name={n} durationInFrames={frames(bars, speed)}><S /></TransitionSeries.Sequence>,
      ...(i + 1 < parts.length ? [<TransitionSeries.Transition key={n + 't'} presentation={turn()} timing={linearTiming({durationInFrames: sec(X / speed)})} />] : [])])}
  </TransitionSeries><Leaves parts={parts} speed={speed} /></AbsoluteFill></Speed.Provider>;
};
const Tour = film(TOUR, 1), Short = film(SHORT, 1.25);
registerRoot(() => <>
  <Composition id="Tour" component={Tour} durationInFrames={length(TOUR, 1)} fps={FPS} width={W} height={H} />
  <Composition id="Short" component={Short} durationInFrames={length(SHORT, 1.25)} fps={FPS} width={W} height={H} />
  {POSTS.map(([id, P]) => <Still key={id} id={id} component={P} width={1600} height={900} />)}
</>);
