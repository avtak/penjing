// The films' music, calculated: no samples, no libraries, no model.    node beat.mjs tour|short OUT.wav    48 kHz, stereo, 16 bit
// A bar starts in the middle of a change of scene (src/index.tsx): 2.5 s in the tour (96 beats a minute), 2 s in the short film (120).
import {writeFileSync} from 'node:fs';
const [film, file] = process.argv.slice(2), SPEED = film === 'short' ? 1.25 : 1;
// What each bar is: i the commands pile up, b the button, m the beat, t the beat with the tune, q quieter, l the last but one, e the end.
//             hook|updates|apps|clean|looks|end          hook|name|updates|apps|cleanup|back|agent|looks|end
const PLAN = film === 'short' ? 'iib' + 'mmtt' + 'tt' + 'qt' + 'tt' + 'le' : 'iib' + 'mm' + 'mmtt' + 'ttt' + 'qqmm' + 'ttt' + 'mmq' + 'tt' + 'le';
const SR = 48000, BEAT = 0.625 / SPEED, BAR = 4 * BEAT, T0 = 0.4 / SPEED, LEN = PLAN.length * BAR + 2 * T0, N = Math.round(SR * LEN), TAU = 2 * Math.PI;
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

// ---- the piece. F G Am C: bass note, chord, arpeggio
const CH = [[41, [57, 60, 65, 69]], [43, [59, 62, 67, 71]], [45, [57, 60, 64, 69]], [36, [55, 60, 64, 67]]];
const ARP = [0, 2, 1, 3, 2, 1, 3, 2, 0, 2, 3, 1, 2, 3, 1, 3], ACC = [1, .45, .7, .9, .5, .75, .95, .5, .8, .45, .9, .6, .75, .95, .55, .8];
const HOOK = [[[0, 81], [.75, 79], [1.5, 77], [2.5, 79]], [[0, 83], [.75, 81], [1.5, 79], [3, 74]], [[0, 84], [.75, 83], [1.5, 81], [2.5, 76]], [[0, 79], [1.5, 76], [2.5, 79], [3.25, 81]]];
const HOME = CH[3][1], tune = (b, v) => HOOK[b % 4].forEach(([q, m]) => bell(at(b, q), m, v, 0.15));
[...PLAN].forEach((what, b) => { const [r, c] = CH[b % 4];
  const arp = (n, v, bright, notes = c) => { for (let i = 0; i < n; i++) pluck(at(b, i / 4), notes[ARP[i]] + 12, v(i) * ACC[i], i % 2 ? 0.45 : -0.45, bright(i)); };
  if (what === 'i') { pad(at(b), BAR, c, 0.5 + 0.3 * b); arp(16, (i) => 0.25 + 0.03 * i * (b + 1), (i) => 0.35 + 0.05 * i * (b + 1)); if (b) for (let i = 0; i < 8; i++) hat(at(b, i / 2), 0.25 + 0.06 * i); }
  if ('mtq'.includes(what)) { const q0 = what === 'q';
    pad(at(b), BAR, c, 0.95); arp(16, () => 0.62, () => 1.1);
    [0, .75, 1.5, 2.25, 3, 3.5].forEach((q, i) => synthBass(at(b, q), r + (i === 3 ? 12 : 0), 0.6 * BEAT, q0 ? 0.6 : 0.95));
    if (!q0) for (let q = 0; q < 4; q++) kick(at(b, q)); clap(at(b, 1), 0.9); clap(at(b, 3), 0.9);
    for (let i = 0; i < 8; i++) hat(at(b, i / 2), i % 2 ? 0.95 : 0.4, i % 2 === 1 && !q0);
    if (what === 't') tune(b, 0.85); }
  if (what === 'l') { pad(at(b), BAR, c, 0.85); for (let q = 0; q < 4; q++) kick(at(b, q), 0.8); clap(at(b, 1), 0.7); clap(at(b, 3), 0.7); HOOK[1].forEach(([q, m]) => bell(at(b, q), m, 0.8)); arp(16, () => 0.5, () => 0.8); }
  if (what === 'e') { pad(at(b), BAR + T0, HOME, 0.85); arp(6, (i) => 0.5 * (1 - i / 8), () => 0.8, HOME); boom(at(b), 0.6); [60, 64, 67, 72, 76, 84].forEach((m, i) => bell(at(b) + 0.045 * i, m, 0.8, -0.4 + 0.16 * i)); } });

// ---- what happens on screen, at the time it happens (seconds of the tour's clock)
const on = (s) => s / SPEED, CLICK = on(5.9);
for (let i = 1; i < 8; i++) tick(on(0.32 + 0.3125 * i), 74 + [0, 3, 5, 7, 10, 12, 15][i - 1], 0.9, -0.66 + 0.16 * i);                   // a command each
sweep(at(1), CLICK - at(1) - 0.1, 1); tick(CLICK, 86, 1.2); boom(CLICK, 0.9);                     // it draws breath, and the button is pressed
[65, 69, 72, 77].forEach((m, i) => bell(CLICK + 0.03 * i, m + 12, 0.7, -0.3 + 0.2 * i));
for (const q of [1.5, 2, 2.5, 3, 3.25, 3.5, 3.75]) clap(at(2, q), 0.35 + 0.12 * q); sweep(at(2, 1.5), 2.5 * BEAT, 0.8); boom(at(3), 0.8);
for (const b of film === 'short' ? [11] : [14, 22]) { sweep(at(b - 1, 2), 2 * BEAT, 0.7); boom(at(b), 0.7); }      // the colours, and out of the quiet
if (film !== 'short') { tick(16.02, 86, 1); [77, 74, 70].forEach((m, i) => bell(31.025 + 0.625 * i, m, 0.9, -0.3 + 0.3 * i));      // the click; Safe, Look first, Can't undo
  tick(42.2, 81, 1); [77, 74, 70, 65].forEach((m, i) => bell(42.3 + 0.12 * i, m, 0.7)); boom(51.7, 0.7); }                          // back, down the steps; refused

// The kick pushes the ducked tones down for a moment; a small room; a soft limit; a short end.
const gain = new Float32Array(N).fill(1);
for (const [t0, v] of kicks) { const a = Math.round(t0 * SR); for (let i = 0; i < 0.36 * SR && a + i < N; i++) gain[a + i] = Math.min(gain[a + i], 1 - 0.72 * v * Math.max(0, 1 - i / (0.36 * SR)) ** 1.6); }
const D = [1187, 1423, 1723, 2017, 2381, 2749, 3121, 3491], buf = D.map((d) => new Float32Array(d)), ix = D.map(() => 0), lp = D.map(() => 0), out = bus();
for (let i = 0; i < N; i++) { const o = D.map((_, k) => buf[k][ix[k]]); let l = 0, r = 0; for (let k = 0; k < 8; k++) lp[k] += 0.42 * (o[k] - lp[k]);
  const mean = lp.reduce((x, y) => x + y, 0) / 4;
  for (let k = 0; k < 8; k++) { buf[k][ix[k]] = wet[k % 2][i] * 0.45 + 0.74 * (lp[k] - mean); ix[k] = (ix[k] + 1) % D[k]; if (k % 2) r += o[k]; else l += o[k]; }
  const f = Math.min(1, (N - i) / (SR * 0.5)); out[0][i] = (dry[0][i] + duck[0][i] * gain[i] + 0.32 * l) * f; out[1][i] = (dry[1][i] + duck[1][i] * gain[i] + 0.32 * r) * f; }
let peak = 0, sum = 0; for (const c of out) for (const x of c) { peak = Math.max(peak, Math.abs(x)); sum += x * x; }
const drive = 0.2 / Math.sqrt(sum / (2 * N)), pcm = Buffer.alloc(44 + N * 4); pcm.write('RIFF', 0); pcm.writeUInt32LE(36 + N * 4, 4); pcm.write('WAVEfmt ', 8); pcm.writeUInt32LE(16, 16); pcm.writeUInt16LE(1, 20);
pcm.writeUInt16LE(2, 22); pcm.writeUInt32LE(SR, 24); pcm.writeUInt32LE(SR * 4, 28); pcm.writeUInt16LE(4, 32); pcm.writeUInt16LE(16, 34); pcm.write('data', 36); pcm.writeUInt32LE(N * 4, 40);
for (let i = 0; i < N; i++) for (let c = 0; c < 2; c++) pcm.writeInt16LE(Math.round(0.89 * Math.tanh(out[c][i] * drive) * 32767), 44 + i * 4 + c * 2);
writeFileSync(file, pcm); console.log(`${film}: ${LEN.toFixed(2)} s, peak ${peak.toFixed(2)}, drive ${drive.toFixed(2)}`);
