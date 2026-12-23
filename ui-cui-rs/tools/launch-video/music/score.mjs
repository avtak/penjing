// The tour's music, calculated: no samples, no libraries, no model. node score.mjs OUT.wav  (48 kHz, stereo, 16 bit)
// 96 beats a minute; a bar is 2.5 s and starts in the middle of a change of scene (tour/index.tsx). Key: F major.
import {writeFileSync} from 'node:fs';
const SR = 48000, LEN = 65.8, N = Math.round(SR * LEN), BEAT = 0.625, BAR = 2.5, T0 = 0.4, TAU = 2 * Math.PI;
const dry = [new Float32Array(N), new Float32Array(N)], wet = [new Float32Array(N), new Float32Array(N)];
const hz = (m) => 440 * 2 ** ((m - 69) / 12);
let seed = 7; const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;   // the same noise every time
const put = (at, dur, pan, send, f) => {                       // f(seconds) -> sample; pan -1..1; send: share to the room
  const a = Math.round(at * SR), n = Math.min(Math.round(dur * SR), N - a), l = Math.cos((pan + 1) * Math.PI / 4), r = Math.sin((pan + 1) * Math.PI / 4);
  for (let i = Math.max(0, -a); i < n; i++) { const s = f(i / SR); dry[0][a + i] += s * l; dry[1][a + i] += s * r; wet[0][a + i] += s * l * send; wet[1][a + i] += s * r * send; }
};
const rise = (t, a) => (t < a ? 0.5 - 0.5 * Math.cos(Math.PI * t / a) : 1), fall = (t, d, r) => (t > d - r ? Math.max(0, (d - t) / r) : 1);

// Felt piano: a few partials, the high ones die first; a soft hammer.
const piano = (at, m, v = 0.5, dur = 3.2, pan = (m - 66) / 40) => { const f = hz(m);
  put(at, dur, pan, 0.4, (t) => { let s = 0;
    for (let k = 1; k <= 6; k++) s += Math.sin(TAU * f * k * Math.sqrt(1 + 0.00035 * k * k) * t) * Math.exp(-t * (0.9 + 0.75 * k) * (f / 350) ** 0.4) * [0, 1, 0.42, 0.2, 0.09, 0.05, 0.02][k] * v ** (0.25 * (k - 1));
    return 0.21 * v * s * rise(t, 0.007) * fall(t, dur, 0.4); }); };
// Kalimba: a round tone with a short bright start.
const kalimba = (at, m, v = 0.5, pan = 0) => { const f = hz(m);
  put(at, 1.5, pan, 0.45, (t) => 0.15 * v * rise(t, 0.004) * fall(t, 1.5, 0.3) * (Math.sin(TAU * f * t) * Math.exp(-3.4 * t) + 0.28 * Math.sin(TAU * f * 2 * t) * Math.exp(-6 * t) + 0.10 * Math.sin(TAU * f * 5.4 * t) * Math.exp(-24 * t))); };
// Pad: slow, warm, slightly detuned; it breathes in and out over the bar line.
const pad = (at, dur, notes, v = 0.5) => notes.forEach((m, j) => [-1, 1].forEach((side) => { const f = hz(m) * (1 + side * 0.0016), ph = j * 1.7 + side;
  put(at - 0.35, dur + 0.9, side * 0.7, 0.55, (t) => 0.026 * v * rise(t, 0.8) * fall(t, dur + 0.9, 0.9) * (1 + 0.12 * Math.sin(TAU * 0.23 * t + ph)) *
    (Math.sin(TAU * f * t + ph) + 0.34 * Math.sin(TAU * 2 * f * t + ph * 2) + 0.13 * Math.sin(TAU * 3 * f * t))); }));
const bass = (at, m, dur, v = 0.5) => { const f = hz(m); put(at, dur, 0, 0.04, (t) => 0.15 * v * rise(t, 0.04) * fall(t, dur, 0.12) * Math.exp(-0.7 * t) * (Math.sin(TAU * f * t) + 0.22 * Math.sin(TAU * 2 * f * t))); };
const kick = (at, v = 0.5) => put(at, 0.3, 0, 0.03, (t) => 0.17 * v * rise(t, 0.008) * Math.exp(-13 * t) * Math.sin(TAU * (50 * t + 2.2 * (1 - Math.exp(-28 * t)))));
const shaker = (at, v = 0.5, pan = 0.25) => { let a = 0, b = 0; put(at, 0.12, pan, 0.15, (t) => { const x = rnd(); a += 0.55 * (x - a); b += 0.22 * (a - b); return 0.055 * v * (a - b) * rise(t, 0.022) * Math.exp(-42 * t) * 2; }); };
const wood = (at, m = 79, v = 0.5, pan = 0) => { const f = hz(m); put(at, 0.25, pan, 0.4, (t) => 0.16 * v * rise(t, 0.002) * Math.exp(-30 * t) * (Math.sin(TAU * f * t) + 0.3 * Math.sin(TAU * 2.7 * f * t) * Math.exp(-40 * t))); };
const paper = (at, pan) => { let a = 0, b = 0, c = 0, d = 0; put(at, 0.42, pan, 0.25, (t) => { const x = rnd(); a += 0.16 * (x - a); c += 0.16 * (a - c); d += 0.16 * (c - d); b += 0.05 * (d - b); return 0.11 * (d - b) * Math.sin(Math.PI * Math.min(1, t / 0.42)) ** 2; }); };

// F  C/E  Dm  Bb : bass note, pad, kalimba pattern
const CH = [[41, [60, 64, 65, 69]], [40, [60, 62, 67, 72]], [38, [60, 62, 65, 69]], [34, [58, 62, 65, 69]]];
const PAT = [[77, 81, 84, 81, 79, 84, 81, 77], [76, 79, 84, 79, 74, 79, 76, 72], [77, 81, 86, 81, 77, 84, 81, 77], [74, 77, 82, 77, 74, 81, 77, 74]];
// The tune, two bars a phrase: [beat, note, loudness]. The second phrase answers the first.
const TUNE = [[[0, 72, .6], [1, 77, .6], [1.5, 79, .5], [2.5, 81, .65]], [[0, 79, .55], [1.5, 76, .45], [2.5, 72, .5]],
  [[0, 74, .6], [1, 77, .55], [1.5, 79, .5], [2.5, 84, .65]], [[0, 81, .55], [1.5, 79, .5], [2.5, 77, .55]]];
// Bars: hook 0..2 | name 3 4 | updates 5..8 | apps 9..11 | cleanup 12..15 | back, history 16..18 | agent 19..21 | looks 22 23 | end 24 25
const L = (b) => b < 1 ? {pad: .35, kal: .3} : b < 2 ? {pad: .5, kal: .45, beat: .45} : b < 3 ? {pad: .8, kal: .5, bass: .8, beat: .7} : b < 5 ? {pad: .6, bass: .4}
  : b < 9 ? {pad: .7, kal: .45, bass: .7, beat: b < 6 ? .45 : .6} : b < 12 ? {pad: 1, kal: .5, bass: .9, beat: .75, tune: .8} : b < 16 ? {pad: .8, bass: .7, beat: b < 14 ? 0 : .5, kal: b < 14 ? 0 : .4}
  : b < 19 ? {pad: 1, kal: .5, bass: .9, beat: .75, tune: .75} : b < 21 ? {pad: .7, bass: .6, kal: .4, beat: .4} : b < 22 ? {pad: .55} : b < 24 ? {pad: 1, kal: .5, bass: .9, beat: .75, tune: .85} : {pad: .7, tune: .85};
for (let b = 0; b < 25; b++) { const at = T0 + b * BAR, c = b >= 24 ? 0 : b % 4, l = L(b);
  if (l.pad) pad(at, BAR, CH[c][1], l.pad);
  if (l.bass) { bass(at, CH[c][0], 1.5, l.bass); bass(at + 2.5 * BEAT, CH[c][0] + 12, 0.8, l.bass * 0.55); }
  if (l.kal) PAT[c].forEach((m, i) => kalimba(at + i * BEAT / 2 + (i % 2 ? 0.02 : 0), m - 12, l.kal * [1, .5, .75, .5, .85, .5, .7, .5][i], i % 2 ? 0.45 : -0.45));
  if (l.beat) { kick(at, l.beat); kick(at + 2.5 * BEAT, l.beat * 0.6); for (let i = 0; i < 8; i++) shaker(at + i * BEAT / 2 + (i % 2 ? 0.02 : 0), l.beat * (i % 2 ? 0.9 : 0.5)); wood(at + 2 * BEAT, 74, l.beat * 0.4, -0.3); }
  if (l.tune) TUNE[c].forEach(([q, m, v]) => piano(at + q * BEAT, m, v * l.tune)); }
// The bonsai grows, a note for each branch, then the name.
[[0, 53, .5], [.5, 60, .4], [1, 65, .45], [1.5, 69, .45], [2, 72, .5], [3, 77, .55], [4, 81, .45], [5.5, 79, .4], [6.5, 72, .4]].forEach(([q, m, v]) => piano(T0 + 3 * BAR + q * BEAT, m, v, 3.6));
// What happens on screen, at the time it happens (seconds in the video; a scene starts at its first bar x 2.5).
for (let i = 1; i < 8; i++) wood(0.32 + 0.3125 * i, 76 + (i * 5) % 7, 0.42, -0.5 + 0.14 * i);                   // a command each
[0, 1, 2, 3].forEach((i) => paper(3.75 + 0.14 * i, -0.6 + 0.4 * i));                                         // they fall into one
wood(5.85, 84, 0.9, 0.1); [65, 69, 72, 77].forEach((m, i) => piano(5.92 + 0.05 * i, m, 0.5));                  // one button
wood(16.02, 84, 0.9, 0.2); [65, 69, 72, 77].forEach((m, i) => piano(20.4 + 0.05 * i, m, 0.5));                 // the click; "All up to date."
[[77, 31.025], [74, 31.65], [70, 32.275]].forEach(([m, at]) => { piano(at, m, 0.6); kalimba(at, m, 0.5); });   // Safe, Look first, Can't undo
wood(42.2, 80, 0.8, 0.3); [77, 74, 70, 65].forEach((m, i) => kalimba(42.3 + 0.12 * i, m, 0.5));                // Go back: down the steps
piano(51.7, 38, 0.6, 4); piano(51.7, 50, 0.45, 4);                                                           // refused: one low note
[65, 69, 72, 77, 81].forEach((m, i) => kalimba(55.5 + 0.16 * i, m, 0.55, -0.5 + 0.25 * i));                    // five colours
[41, 53, 60, 65, 69, 72].forEach((m, i) => piano(T0 + 25 * BAR + 0.06 * i, m, 0.5, 2.9));                      // home

// A room: eight delay lines that feed each other, the highs damped. Then a soft limiter and a fade at the end.
const D = [1423, 1723, 2017, 2381, 2749, 3121, 3491, 3889], buf = D.map((d) => new Float32Array(d)), ix = D.map(() => 0), lp = D.map(() => 0);
const out = [new Float32Array(N), new Float32Array(N)];
for (let i = 0; i < N; i++) { const o = D.map((_, k) => buf[k][ix[k]]); let l = 0, r = 0;
  for (let k = 0; k < 8; k++) lp[k] += 0.34 * (o[k] - lp[k]);
  const mean = lp.reduce((a, b) => a + b, 0) / 4;
  for (let k = 0; k < 8; k++) { buf[k][ix[k]] = wet[k % 2][i] * 0.5 + 0.83 * (lp[k] - mean); ix[k] = (ix[k] + 1) % D[k]; if (k % 2) r += o[k]; else l += o[k]; }
  const f = Math.min(1, (N - i) / (SR * 1.2)); out[0][i] = (dry[0][i] + 0.42 * l) * f; out[1][i] = (dry[1][i] + 0.42 * r) * f; }
let peak = 0; for (const c of out) for (const x of c) peak = Math.max(peak, Math.abs(x));
const g = 0.8 / peak, pcm = Buffer.alloc(44 + N * 4); pcm.write('RIFF', 0); pcm.writeUInt32LE(36 + N * 4, 4); pcm.write('WAVEfmt ', 8); pcm.writeUInt32LE(16, 16); pcm.writeUInt16LE(1, 20);
pcm.writeUInt16LE(2, 22); pcm.writeUInt32LE(SR, 24); pcm.writeUInt32LE(SR * 4, 28); pcm.writeUInt16LE(4, 32); pcm.writeUInt16LE(16, 34); pcm.write('data', 36); pcm.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) for (let c = 0; c < 2; c++) pcm.writeInt16LE(Math.round(out[c][i] * g * 32767), 44 + i * 4 + c * 2);
writeFileSync(process.argv[2], pcm); console.log(`${LEN} s, peak before gain ${peak.toFixed(2)}`);
