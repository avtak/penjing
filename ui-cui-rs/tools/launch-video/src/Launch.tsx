// The order of the scenes and how each hands over to the next.
import React, {useEffect, useState} from 'react';
import {AbsoluteFill, useDelayRender} from 'remotion';
import {TransitionSeries, linearTiming} from '@remotion/transitions';
import type {TransitionPresentation, TransitionPresentationComponentProps} from '@remotion/transitions';
import {slide} from '@remotion/transitions/slide';
import {wipe} from '@remotion/transitions/wipe';
import {clockWipe} from '@remotion/transitions/clock-wipe';
import {fade} from '@remotion/transitions/fade';
import {C, FPS, H, W, Timeline, fontsReady, inOut, sec} from './lib';
import {Agent, B_CLICK, B_CLICK_AT, Careful, Different, End, HowItUpdates, Kinetic, Light, Montage, Opening, Prefs,
  SuggestChat, SuggestTake, Terminal, montageSegs, prefsSegs, suggestSegs, termLines} from './scenes';

// A circle that opens from a point (the click on "One click.", the centre for the end card).
type CircleProps = {x: number; y: number};
const CircleWipe: React.FC<TransitionPresentationComponentProps<CircleProps>> = ({children, presentationDirection,
  presentationProgress, passedProps}) => {
  if (presentationDirection === 'exiting') return <AbsoluteFill>{children}</AbsoluteFill>;
  const r = 2300 * presentationProgress;
  return <AbsoluteFill style={{clipPath: `circle(${r}px at ${passedProps.x}px ${passedProps.y}px)`}}>{children}</AbsoluteFill>;
};
const circleWipe = (p: CircleProps): TransitionPresentation<CircleProps> => ({component: CircleWipe, props: p});

// Zoom-through: the old scene rushes at you and fades, the new one settles in from a little smaller.
const ZoomThrough: React.FC<TransitionPresentationComponentProps<Record<string, never>>> = ({children, presentationDirection,
  presentationProgress}) => {
  const p = presentationProgress;
  return presentationDirection === 'exiting'
    ? <AbsoluteFill style={{scale: String(1 + 0.9 * p)}}>{children}</AbsoluteFill>
    : <AbsoluteFill style={{scale: String(0.86 + 0.14 * p), opacity: p}}>{children}</AbsoluteFill>;
};
const zoomThrough = (): TransitionPresentation<Record<string, never>> => ({component: ZoomThrough, props: {}});

const t = (seconds: number) => linearTiming({durationInFrames: sec(seconds), easing: inOut});

// (seconds) The scenes.
const montageLen = new Timeline(montageSegs).length + 0.3;
const prefsLen = new Timeline(prefsSegs).length + 0.3;
const SCENES: {name: string; el: React.ReactNode; dur: number; next?: {p: TransitionPresentation<any>; s: number}}[] = [
  {name: 'Opening', el: <Opening />, dur: 3.35, next: {p: fade(), s: 0.3}},
  {name: 'Kinetic words', el: <Kinetic />, dur: B_CLICK + 0.6, next: {p: circleWipe(B_CLICK_AT), s: 0.6}},
  {name: 'Montage', el: <Montage />, dur: montageLen, next: {p: zoomThrough(), s: 0.5}},
  {name: 'Preferences', el: <Prefs />, dur: prefsLen, next: {p: slide({direction: 'from-right'}), s: 0.45}},
  {name: 'Terminal', el: <Terminal />, dur: termLines.typed + 1.3, next: {p: wipe({direction: 'from-bottom'}), s: 0.5}},
  {name: 'Light by design', el: <Light />, dur: 6.0, next: {p: clockWipe({width: W, height: H}), s: 0.6}},
  {name: "What's different", el: <Different />, dur: 4.4, next: {p: slide({direction: 'from-bottom'}), s: 0.45}},
  {name: 'How it updates', el: <HowItUpdates />, dur: 2.7, next: {p: fade(), s: 0.4}},
  {name: 'Careful by design', el: <Careful />, dur: 3.9, next: {p: slide({direction: 'from-right'}), s: 0.45}},
  {name: 'Agent', el: <Agent />, dur: 6.8, next: {p: slide({direction: 'from-right'}), s: 0.45}},
  {name: 'Agent suggests', el: <SuggestChat />, dur: 4.2, next: {p: zoomThrough(), s: 0.5}},
  {name: 'Suggested app', el: <SuggestTake />, dur: new Timeline(suggestSegs).length + 0.4, next: {p: circleWipe({x: W / 2, y: H / 2}), s: 0.55}},
  {name: 'End', el: <End />, dur: 3.8},
];
export const LAUNCH_FRAMES = SCENES.reduce((n, s) => n + sec(s.dur) - (s.next ? sec(s.next.s) : 0), 0);

export const Launch: React.FC = () => {
  const {delayRender, continueRender, cancelRender} = useDelayRender();
  const [handle] = useState(() => delayRender('the window\'s fonts'));
  useEffect(() => {
    fontsReady.then(() => continueRender(handle)).catch((e) => cancelRender(e));
  }, [handle, continueRender, cancelRender]);
  return (
    // The app's light background under everything: nothing behind a transition is ever black.
    <AbsoluteFill style={{background: C.bg}}>
    <TransitionSeries>
      {SCENES.flatMap((s, i) => [
        <TransitionSeries.Sequence key={`s${i}`} name={s.name} durationInFrames={sec(s.dur)}>{s.el}</TransitionSeries.Sequence>,
        ...(s.next ? [<TransitionSeries.Transition key={`t${i}`} presentation={s.next.p} timing={t(s.next.s)} />] : []),
      ])}
    </TransitionSeries>
    </AbsoluteFill>
  );
};
export {FPS};
