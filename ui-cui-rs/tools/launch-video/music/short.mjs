// The short film's music, calculated like the tour's: no samples, no libraries, no model.
//   node short.mjs a|b OUT.wav      a: electronic, a clear beat; b: playful, guitar, marimba and snaps.  48 kHz, stereo, 16 bit
// 120 beats a minute: a bar is 2 s and starts in the middle of a change of scene (src/index.tsx, Short).
import {writeFileSync} from 'node:fs';
const [style, file] = process.argv.slice(2);
const SR = 48000, LEN = 30.64, N = Math.round(SR * LEN), BEAT = 0.5, BAR = 2, T0 = 0.32, TAU = 2 * Math.PI;
const bus = () => [new Float32Array(N), new Float32Array(N)];
const dry = bus(), wet = bus(), duck = bus();                       // duck: what makes room for the kick
const hz = (m) => 440 * 2 ** ((m - 69) / 12);
let seed = 11; const rnd = () => ((seed = (seed * 16807) % 2147483647) / 2147483647) * 2 - 1;
const put = (to, at, dur, pan, send, f) => {
  const a = Math.round(at * SR), n = Math.min(Math.round(dur * SR), N - a), l = Math.cos((pan + 1) * Math.PI / 4), r = Math.sin((pan + 1) * Math.PI / 4);
  for (let i = Math.max(0, -a); i < n; i++) { const s = f(i / SR, i); to[0][a + i] += s * l; to[1][a + i] += s * r; wet[0][a + i] += s * l * send; wet[1][a + i] += s * r * send; }
};
const rise = (t, a) => (t < a ? 0.5 - 0.5 * Math.cos(Math.PI * t / a) : 1), fall = (t, d, r) => (t > d - r ? Math.max(0, (d - t) / r) : 1);
const at = (bar, beat = 0) => T0 + bar * BAR + beat * BEAT;

// ---- drums
const kicks = [];
const kick = (t0, v = 1) => { kicks.push([t0, v]); put(dry, t0, 0.34, 0, 0.01, (t) => 0.62 * v * rise(t, 0.0015) * Math.exp(-9 * t) * Math.sin(TAU * (46 * t + 3.1 * (1 - Math.exp(-34 * t)))) + 0.05 * v * rnd() * Math.exp(-400 * t)); };
const clap = (t0, v = 1) => { let lo = 0, hi = 0; put(dry, t0, 0.24, 0.05, 0.3, (t) => { const x = rnd(); lo += 0.32 * (x - lo); hi += 0.10 * (lo - hi);
  const burst = t < 0.03 ? Math.exp(-190 * (t % 0.010)) : Math.exp(-20 * (t - 0.03)); return 0.34 * v * (lo - hi) * burst; }); };
const hat = (t0, v = 1, open = false, pan = 0.25) => { let a = 0, b = 0; put(dry, t0, open ? 0.2 : 0.06, pan, 0.06, (t) => { const x = rnd(); a += 0.62 * (x - a); const h = x - a; b += 0.5 * (h - b); return 0.11 * v * (h - 0.4 * b) * Math.exp(-(open ? 17 : 75) * t); }); };
const snap = (t0, v = 1) => { let a = 0, b = 0; put(dry, t0, 0.16, -0.1, 0.4, (t) => { const x = rnd(); a += 0.5 * (x - a); b += 0.2 * (a - b); return v * (0.30 * (a - b) * Math.exp(-52 * t) + 0.10 * Math.sin(TAU * 1750 * t) * Math.exp(-85 * t)) * rise(t, 0.001); }); };
const shaker = (t0, v = 1) => { let a = 0; put(dry, t0, 0.09, 0.4, 0.05, (t) => { const x = rnd(); a += 0.45 * (x - a); return 0.085 * v * (x - a) * rise(t, 0.02) * Math.exp(-48 * t); }); };
const tick = (t0, m, v = 1, pan = 0) => { const f = hz(m); put(dry, t0, 0.2, pan, 0.35, (t) => 0.2 * v * rise(t, 0.001) * Math.exp(-38 * t) * (Math.sin(TAU * f * t) + 0.3 * Math.sin(TAU * 2.76 * f * t))); };
const sweep = (t0, dur, v = 1) => { let a = 0, b = 0; put(dry, t0, dur, 0, 0.3, (t) => { const p = t / dur, k = 0.03 + 0.45 * p * p, x = rnd(); a += k * (x - a); b += 0.4 * k * (a - b); return 0.22 * v * (a - b) * p * p * fall(t, dur, 0.02); }); };
const boom = (t0, v = 1) => { let a = 0; put(dry, t0, 1.6, 0, 0.5, (t) => { a += 0.12 * (rnd() - a); return v * (0.36 * Math.sin(TAU * (41 * t + 1.6 * (1 - Math.exp(-14 * t)))) * Math.exp(-2.6 * t) + 0.22 * a * Math.exp(-4 * t)) * rise(t, 0.002); }); };

// ---- tones
// A synth pluck: a saw whose upper partials close quickly.
const pluck = (t0, m, v = 1, pan = 0, bright = 1, dur = 0.42) => { const f = hz(m), K = Math.min(14, Math.floor(9000 / f));
  put(duck, t0, dur, pan, 0.34, (t) => { let s = 0; for (let k = 1; k <= K; k++) s += Math.sin(TAU * f * k * t + k) / k * Math.exp(-t * (4.5 + 3.2 * k / bright)); return 0.12 * v * s * rise(t, 0.003) * fall(t, dur, 0.06); }); };
const pad = (t0, dur, notes, v = 1) => notes.forEach((m, j) => [-1, 1].forEach((side) => { const f = hz(m) * (1 + side * 0.0035), ph = j * 2.1 + side;
  put(duck, t0 - 0.05, dur + 0.15, side * 0.75, 0.4, (t) => { let s = 0; for (let k = 1; k <= 6; k++) s += Math.sin(TAU * f * k * t + ph * k) / (k * (1 + 0.22 * k)); return 0.032 * v * s * rise(t, 0.08) * fall(t, dur + 0.15, 0.14); }); }));
const synthBass = (t0, m, dur, v = 1) => { const f = hz(m); put(duck, t0, dur, 0, 0, (t) => { let s = 0; for (let k = 1; k <= 7; k++) s += Math.sin(TAU * f * k * t) / k * Math.exp(-t * 1.6 * (k - 1)); return 0.21 * v * s * rise(t, 0.006) * fall(t, dur, 0.03); }); };
const bell = (t0, m, v = 1, pan = 0) => { const f = hz(m); put(dry, t0, 1.3, pan, 0.5, (t) => 0.12 * v * rise(t, 0.003) * fall(t, 1.3, 0.3) * (Math.sin(TAU * f * t + 1.1 * Math.exp(-7 * t) * Math.sin(TAU * 2 * f * t)) * Math.exp(-3.2 * t) + 0.2 * Math.sin(TAU * 4 * f * t) * Math.exp(-11 * t))); };
// A plucked string (Karplus and Strong): noise going round in a loop, losing its edge.
const string = (t0, m, v = 1, pan = 0, dur = 1.1, damp = 0.5, loss = 0.9965) => { const P = SR / hz(m), n = Math.floor(P - 0.5), fr = P - 0.5 - n, b = new Float32Array(n); let p = 0;
  for (let i = 0; i < n; i++) { p += 0.55 * (rnd() - p); b[i] = p; } let i = 0, last = 0, ap = 0;
  put(dry, t0, dur, pan, 0.2, (t) => { const x = b[i], y = loss * ((1 - damp) * x + damp * last); last = x; const o = y * (1 - fr) + ap * fr; ap = y; b[i] = o; i = (i + 1) % n; return 0.5 * v * x * fall(t, dur, 0.12); }); };
const strum = (t0, notes, v = 1, down = true, dur = 0.5) => (down ? notes : [...notes].reverse()).forEach((m, j) => string(t0 + 0.011 * j, m, v * (0.42 - 0.03 * j), -0.35, dur));
const marimba = (t0, m, v = 1, pan = 0.3) => { const f = hz(m); put(dry, t0, 0.7, pan, 0.3, (t) => 0.23 * v * rise(t, 0.002) * fall(t, 0.7, 0.1) * (Math.sin(TAU * f * t) * Math.exp(-7 * t) + 0.32 * Math.sin(TAU * 3.93 * f * t) * Math.exp(-24 * t) + 0.08 * Math.sin(TAU * 9.6 * f * t) * Math.exp(-60 * t))); };
const upright = (t0, m, dur, v = 1) => { const f = hz(m); put(dry, t0, dur, 0, 0.03, (t) => 0.34 * v * rise(t, 0.008) * fall(t, dur, 0.06) * Math.exp(-2.3 * t) * (Math.sin(TAU * f * t) + 0.45 * Math.sin(TAU * 2 * f * t) * Math.exp(-3 * t) + 0.18 * Math.sin(TAU * 3 * f * t) * Math.exp(-6 * t))); };
const whistle = (t0, m, dur, v = 1, from = m) => { let ph = 0, n = 0; put(dry, t0, dur, 0.1, 0.45, (t) => { const vib = 0.10 * Math.sin(TAU * 5.4 * t) * Math.min(1, t / 0.25), f = hz(from + (m - from) * Math.min(1, t / 0.07) + vib); ph += TAU * f / SR; n += 0.2 * (rnd() - n);
  return 0.10 * v * rise(t, 0.035) * fall(t, dur, 0.07) * (Math.sin(ph) + 0.06 * Math.sin(2 * ph) + 0.10 * n); }); };

// ---- what happens on screen (seconds in the film; the scenes run at 1.25 of the tour's speed)
const CLICK = 5.9 / 1.25, COMMANDS = Array.from({length: 7}, (_, i) => (0.32 + 0.3125 * (i + 1)) / 1.25);
// Bars: commands 0 1 | one button 2 | updates 3..6 | apps 7 8 | cleanup 9 10 | looks 11 12 | end 13 14
if (style === 'a') {
  // F G Am C: bass note, chord, arpeggio
  const CH = [[41, [57, 60, 65, 69]], [43, [59, 62, 67, 71]], [45, [57, 60, 64, 69]], [36, [55, 60, 64, 67]]];
  const ARP = [0, 2, 1, 3, 2, 1, 3, 2, 0, 2, 3, 1, 2, 3, 1, 3], ACC = [1, .45, .7, .9, .5, .75, .95, .5, .8, .45, .9, .6, .75, .95, .55, .8];
  const HOOK = [[[0, 81], [.75, 79], [1.5, 77], [2.5, 79]], [[0, 83], [.75, 81], [1.5, 79], [3, 74]], [[0, 84], [.75, 83], [1.5, 81], [2.5, 76]], [[0, 79], [1.5, 76], [2.5, 79], [3.25, 81]]];
  COMMANDS.forEach((t, i) => { tick(t, 74 + [0, 3, 5, 7, 10, 12, 15][i], 0.9, -0.5 + 0.16 * i); });
  for (let b = 0; b < 15; b++) { const [r, c] = CH[b % 4], main = b >= 3 && b < 13, thin = b === 9;
    if (b < 2) { pad(at(b), BAR, c, 0.5 + 0.3 * b); for (let i = 0; i < 16; i++) pluck(at(b, i / 4), c[ARP[i]] + 12, (0.25 + 0.03 * i * (b + 1)) * ACC[i], i % 2 ? 0.4 : -0.4, 0.35 + 0.05 * i * (b + 1)); if (b) for (let i = 0; i < 8; i++) hat(at(b, i / 2), 0.25 + 0.06 * i); }
    if (main) { pad(at(b), BAR, c, 0.95);
      for (let i = 0; i < 16; i++) pluck(at(b, i / 4), c[ARP[i]] + 12, 0.62 * ACC[i], i % 2 ? 0.45 : -0.45, 1.1);
      [0, .75, 1.5, 2.25, 3, 3.5].forEach((q, i) => synthBass(at(b, q), r + (i === 3 ? 12 : 0), 0.3, thin ? 0.6 : 0.95));
      if (!thin) for (let q = 0; q < 4; q++) kick(at(b, q)); clap(at(b, 1), 0.9); clap(at(b, 3), 0.9);
      for (let i = 0; i < 8; i++) hat(at(b, i / 2), i % 2 ? 0.95 : 0.4, i % 2 === 1 && !thin);
      if (b >= 5 && !thin) HOOK[b % 4].forEach(([q, m]) => bell(at(b, q), m, 0.85, 0.15)); }
    if (b >= 13) { pad(at(b), BAR + (b === 14 ? 0.3 : 0), b === 14 ? CH[3][1] : c, 0.85); if (b === 13) { for (let q = 0; q < 4; q++) kick(at(b, q), 0.8); clap(at(b, 1), 0.7); clap(at(b, 3), 0.7); HOOK[1].forEach(([q, m]) => bell(at(b, q), m, 0.8)); }
      for (let i = 0; i < (b === 14 ? 6 : 16); i++) pluck(at(b, i / 4), (b === 14 ? CH[3][1] : c)[ARP[i]] + 12, 0.5 * ACC[i] * (b === 14 ? 1 - i / 8 : 1), i % 2 ? 0.4 : -0.4, 0.8); } }
  sweep(at(1), 2.3, 1); tick(CLICK, 86, 1.2); boom(CLICK, 0.9);                                    // it draws breath, and the button is pressed
  [65, 69, 72, 77].forEach((m, i) => bell(CLICK + 0.03 * i, m + 12, 0.7, -0.3 + 0.2 * i));
  for (const q of [1.5, 2, 2.5, 3, 3.25, 3.5, 3.75]) clap(at(2, q), 0.35 + 0.12 * q); sweep(at(2, 1.5), 1.25, 0.8);
  boom(at(3), 0.8); sweep(at(10, 2), 1, 0.7); boom(at(11), 0.7); boom(at(14), 0.6); [60, 64, 67, 72, 76, 84].forEach((m, i) => bell(at(14) + 0.045 * i, m, 0.8, -0.4 + 0.16 * i));
} else {
  // C Am F G: bass, strum, a small marimba answer
  const CH = [[36, [60, 64, 67, 72], [79, 76, 72, 76]], [33, [57, 64, 69, 72], [76, 72, 69, 72]], [41, [60, 65, 69, 72], [77, 72, 69, 72]], [43, [59, 62, 67, 74], [79, 74, 71, 74]]];
  const TUNE = [[[0, 76, .45], [.5, 79, .45], [1, 84, .9], [2.5, 81, .4], [3, 79, .8]], [[0, 76, .45], [.5, 79, .4], [1, 81, 1.2], [3, 76, .7]], [[0, 77, .45], [.5, 81, .45], [1, 84, .9], [2.5, 86, .4], [3, 84, .8]], [[0, 83, .7], [1, 79, .7], [2, 81, .4], [2.5, 83, 1.2]]];
  const swing = 0.03;
  COMMANDS.forEach((t, i) => marimba(t, [67, 69, 72, 74, 76, 79, 81][i], 0.95, -0.5 + 0.16 * i));
  for (let b = 0; b < 15; b++) { const [r, c, a] = CH[b % 4], main = b >= 3 && b < 13, calm = b === 9;
    if (b < 2) { [1, 3].forEach((q) => snap(at(b, q), 0.75)); upright(at(b), r + 12, 0.9, 0.7); upright(at(b, 2), r + 19, 0.7, 0.5); if (b) [0, 1.5, 2.5, 3.5].forEach((q, i) => strum(at(b, q), c, 0.7, i % 2 === 0, 0.28)); }
    if (main) { [[0, 1], [1, .6], [1.5, .8], [2.5, .85], [3, .7], [3.5, .75]].forEach(([q, v], i) => strum(at(b, q) + (q % 1 ? swing : 0), c, v * (calm ? 0.6 : 1), q % 1 === 0, 0.34));
      upright(at(b), r + 12, 0.55); upright(at(b, 1.5) + swing, r + 12, 0.4, 0.7); upright(at(b, 2), r + 19, 0.5, 0.9); upright(at(b, 3.5) + swing, r + 16, 0.3, 0.6);
      snap(at(b, 1)); snap(at(b, 3)); if (!calm) { kick(at(b), 0.6); kick(at(b, 2), 0.6); kick(at(b, 2.5) + swing, 0.35); }
      for (let i = 0; i < 8; i++) shaker(at(b, i / 2) + (i % 2 ? swing : 0), i % 2 ? 1 : 0.55);
      a.forEach((m, i) => marimba(at(b, [0.5, 1.5, 2.5, 3.5][i]) + swing, m, 0.55));
      if (b >= 5 && !calm) TUNE[b % 4].forEach(([q, m, d], i, all) => whistle(at(b, q) + (q % 1 ? swing : 0), m, d, 0.95, i ? all[i - 1][1] : m - 2)); }
    if (b === 13) { [[0, 1], [1.5, .8], [2.5, .8], [3.5, .7]].forEach(([q, v], i) => strum(at(b, q), c, v, i % 2 === 0, 0.4)); upright(at(b), r + 12, 0.8); upright(at(b, 2), r + 19, 0.7); snap(at(b, 1)); snap(at(b, 3)); TUNE[2].forEach(([q, m, d]) => whistle(at(b, q), m, d, 0.85)); } }
  tick(CLICK, 86, 1.1); [60, 64, 67, 72, 76].forEach((m, i) => { string(CLICK + 0.02 * i, m, 0.4, -0.2, 1.2); marimba(CLICK + 0.03 * i, m + 12, 0.6); });
  [2.5, 3, 3.5].forEach((q) => snap(at(2, q), 0.8)); [79, 81, 83].forEach((m, i) => marimba(at(2, 2.5 + 0.5 * i), m - 12, 0.8));
  strum(at(14), [48, 55, 60, 64, 67, 72], 1.2, true, 2.2); upright(at(14), 36, 1.8, 1); marimba(at(14, 0.5), 79, 0.6); marimba(at(14, 1), 84, 0.7); snap(at(14, 1.5), 0.8);
}

// The kick pushes the ducked tones down for a moment; a small room; a soft limit; a short end.
const gain = new Float32Array(N).fill(1);
if (style === 'a') for (const [t0, v] of kicks) { const a = Math.round(t0 * SR); for (let i = 0; i < 0.36 * SR && a + i < N; i++) gain[a + i] = Math.min(gain[a + i], 1 - 0.72 * v * Math.max(0, 1 - i / (0.36 * SR)) ** 1.6); }
const D = [1187, 1423, 1723, 2017, 2381, 2749, 3121, 3491], buf = D.map((d) => new Float32Array(d)), ix = D.map(() => 0), lp = D.map(() => 0), out = bus();
for (let i = 0; i < N; i++) { const o = D.map((_, k) => buf[k][ix[k]]); let l = 0, r = 0; for (let k = 0; k < 8; k++) lp[k] += 0.42 * (o[k] - lp[k]);
  const mean = lp.reduce((x, y) => x + y, 0) / 4;
  for (let k = 0; k < 8; k++) { buf[k][ix[k]] = wet[k % 2][i] * 0.45 + 0.74 * (lp[k] - mean); ix[k] = (ix[k] + 1) % D[k]; if (k % 2) r += o[k]; else l += o[k]; }
  const f = Math.min(1, (N - i) / (SR * 0.5)); out[0][i] = (dry[0][i] + duck[0][i] * gain[i] + 0.32 * l) * f; out[1][i] = (dry[1][i] + duck[1][i] * gain[i] + 0.32 * r) * f; }
let peak = 0, sum = 0; for (const c of out) for (const x of c) { peak = Math.max(peak, Math.abs(x)); sum += x * x; }
const drive = 0.2 / Math.sqrt(sum / (2 * N)), pcm = Buffer.alloc(44 + N * 4); pcm.write('RIFF', 0); pcm.writeUInt32LE(36 + N * 4, 4); pcm.write('WAVEfmt ', 8); pcm.writeUInt32LE(16, 16); pcm.writeUInt16LE(1, 20);
pcm.writeUInt16LE(2, 22); pcm.writeUInt32LE(SR, 24); pcm.writeUInt32LE(SR * 4, 28); pcm.writeUInt16LE(4, 32); pcm.writeUInt16LE(16, 34); pcm.write('data', 36); pcm.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) for (let c = 0; c < 2; c++) pcm.writeInt16LE(Math.round(0.89 * Math.tanh(out[c][i] * drive) * 32767), 44 + i * 4 + c * 2);
writeFileSync(file, pcm); console.log(`${style}: ${LEN} s, peak ${peak.toFixed(2)}, drive ${drive.toFixed(2)}`);
