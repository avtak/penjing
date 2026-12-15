import React from 'react';
import {Composition} from 'remotion';
import {Launch, LAUNCH_FRAMES} from './Launch';
import {FPS, H, W} from './lib';

export const RemotionRoot: React.FC = () => (
  <Composition id="Launch" component={Launch} durationInFrames={LAUNCH_FRAMES} fps={FPS} width={W} height={H} />
);
