#!/usr/bin/env python3
"""Penjing's launch video, the parts in Python. tools/video.sh records the window on a private X server (the fake
engine, a throwaway home) and then runs this:

    python3 ui-cui-rs/tools/video.py WORK_DIR OUT_DIR sections     the section clips (ffmpeg)
    python3 ui-cui-rs/tools/video.py WORK_DIR REMOTION_DIR remotion the launch video's inputs for Remotion

WORK_DIR holds the recordings (raw-*.mp4), the click logs (clicks-*.txt) and how late each recording started
(lag-*.txt). The launch video itself is tools/launch-video (Remotion). Needs Pillow and ffmpeg.
"""
import json
import os
import re
import subprocess
import sys
import zlib

from PIL import Image

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))     # ui-cui-rs
WORK, OUT = sys.argv[1], sys.argv[2]
ONLY = sys.argv[3] if len(sys.argv) > 3 else 'all'
TRIM = float(os.environ.get('TRIM', '0.5'))
W, H, FPS = 1920, 1080, 30


# ---- the window's fonts and icons, from the vendored CUI sources ------------------------------------------------------

def unpack_fonts():
    src = open(os.path.join(HERE, 'third_party/cui/src/cui_font_data.c')).read()
    paths = {}
    for name in ('inter_regular', 'inter_medium', 'geist_medium', 'geist_mono', 'lucide'):
        body = re.search(r'const unsigned char cui_font_%s\[\d+\] = \{(.*?)\};' % name, src, re.S).group(1)
        data = zlib.decompressobj(-15).decompress(bytes(int(n) for n in re.findall(r'\d+', body)))
        paths[name] = os.path.join(WORK, name + '.ttf')
        open(paths[name], 'wb').write(data)
    return paths


def icon_chars():
    src = open(os.path.join(HERE, 'third_party/cui/include/cui/cui_icons.h')).read()
    return {name: bytes(int(h, 16) for h in re.findall(r'\\x([0-9a-fA-F]{2})', esc)).decode('utf-8')
            for name, esc in re.findall(r'#define CUI_ICON_([A-Z0-9_]+)\s+"((?:\\x[0-9a-fA-F]{2})+)"', src)}


FONTS = unpack_fonts()
ICON = icon_chars()


# ---- reading recordings ----------------------------------------------------------------------------------------------

class Reader:
    """Frames of a recording, read in order (never all at once). skip_black starts at the first frame with content."""

    def __init__(self, path, w, h, skip_black=False):
        self.w, self.h, self.n = w, h, w * h * 3
        self.p = subprocess.Popen(['ffmpeg', '-loglevel', 'quiet', '-i', path, '-f', 'rawvideo', '-pix_fmt', 'rgb24',
                                   '-'], stdout=subprocess.PIPE, stderr=subprocess.DEVNULL)
        self.i, self.buf, self.img = -1, None, None
        if skip_black:
            while True:
                b = self._read()
                if b is None:
                    break
                im = Image.frombytes('RGB', (w, h), b)
                if max(hi for _, hi in im.getextrema()) > 60:
                    self.i, self.buf, self.img = 0, b, im
                    break

    def _read(self):
        b = self.p.stdout.read(self.n)
        return b if len(b) == self.n else None

    def get(self, i):
        while self.i < i:
            b = self._read()
            if b is None:
                break
            self.buf, self.img, self.i = b, None, self.i + 1
        if self.img is None and self.buf is not None:
            self.img = Image.frombytes('RGB', (self.w, self.h), self.buf)
        return self.img


def read_clicks(name):
    """The logged clicks, on the recording's clock (minus how late the recorder started, lag-NAME.txt)."""
    lag_file = os.path.join(WORK, f'lag-{name}.txt')
    lag = float(open(lag_file).read()) if os.path.exists(lag_file) else 0.0
    clicks = {}
    for line in open(os.path.join(WORK, f'clicks-{name}.txt')):
        t, x, y, label = line.split()
        clicks[label] = (float(t) - lag, float(x), float(y))
    return clicks


def fake_json(*args):
    """The fake engine's demo data (the same the window shows). It only prints; nothing on this computer is read."""
    env = dict(os.environ, HOME=os.path.join(WORK, 'fake-home'), PENJING_FAKE_ICONS='drawn')
    env.pop('PENJING_FAKE_STATE', None)
    out = subprocess.run([os.path.join(HERE, 'fake/penjing'), *args], capture_output=True, text=True, env=env,
                         check=True).stdout
    return json.loads(out)


def human(b):
    """The engine's sizes (care.rs `human`)."""
    v, i, u = float(b), 0, ['B', 'KB', 'MB', 'GB', 'TB']
    while v >= 1000 and i < len(u) - 1:
        v /= 1024
        i += 1
    return f'{b} B' if i == 0 else f'{v:.1f} {u[i]}'


def terminal_lines():
    """What `penjing check` and `penjing clean --dry-run` print, by the engine's own rules (main.rs print_result,
    care.rs), filled with the fake engine's demo data. Lines: (kind, text); kind is 'cmd', 'head' or 'out'."""
    lines = [('cmd', 'penjing check')]
    for p in fake_json('check', '--json')['plugins']:
        lines.append(('head', f"== {p['name']}"))
        ups = p['result']['updates']
        if not ups:
            lines.append(('out', 'Up to date.'))
        for r in ups:
            label = r['id'] if not r.get('name') or r['name'] == r['id'] else f"{r['name']} [{r['id']}]"
            lines.append(('out', f"  {label:<52} {r['installed']} -> {r['available']}"))
    lines.append(('gap', ''))
    lines.append(('cmd', 'penjing clean --dry-run'))
    items = fake_json('clean', '--dry-run', '--json')['items']
    lines.append(('out', f"{'ITEM':<18} {'SIZE':>10}  WHAT"))
    info = lambda i: i.get('info') is True
    for i in items:
        size = human(i['bytes']) if isinstance(i.get('bytes'), int) else '?'
        if info(i):
            mark = '  (information only; not cleaned)'
        elif i.get('permanent') is True:
            mark = "  (can't undo; only when named)"
        elif i.get('default') is False or i.get('cleaned_at') is not None:
            mark = '  (only when named)'
        elif i.get('root') is True:
            mark = '  (root)'
        else:
            mark = ''
        lines.append(('out', f"{i['id']:<18} {size:>10}  {i.get('detail', '')}{mark}"))
        if i.get('permanent') is True or i.get('default') is False:
            for label, key in (('Advice', 'advice'), ('From', 'from'), ('You lose', 'lose'), ('Get it back', 'back')):
                if i.get(key):
                    lines.append(('out', f"{'':<31}{label}: {i[key]}"))
    total = sum(i['bytes'] for i in items if not info(i) and isinstance(i.get('bytes'), int))
    ticked = sum(i['bytes'] for i in items if not info(i) and isinstance(i.get('bytes'), int)
                 and i.get('permanent') is not True and i.get('default') is not False and i.get('cleaned_at') is None)
    lines.append(('out', f'About {human(ticked)} goes without names; {human(total - ticked)} more only when named.'))
    lines.append(('out', 'Nothing changed. Clean what is not marked "only when named": penjing clean. Name items to '
                         'choose: penjing clean journal autoremove'))
    return lines


# ---- the section clips (the welcome tour's Watch buttons) -------------------------------------------------------------

def sections():
    font = FONTS['inter_medium']
    WX0, WY0 = 1344, 912
    CROP = 20                                    # the window's rounded corners sit outside this inset
    WW, WH = WX0 - 2 * CROP, WY0 - 2 * CROP
    WX, WY = (W - WW) // 2, 24 + CROP
    bg, ink, green = '0xf2f6f4', '0x1f2b26', '0x1a8553'
    xfade = 0.5

    def ff(*args):
        subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', *args], check=True)

    def duration(path):
        r = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', path],
                           capture_output=True, text=True, check=True)
        return float(r.stdout.strip())

    def ease(keys, var):
        e = f'{keys[0][1]}'
        for (t0, v0), (t1, v1) in zip(keys, keys[1:]):
            s = f'clip(({var}-{t0})/{t1 - t0},0,1)'
            e += f'+({v1 - v0})*(3*{s}*{s}-2*{s}*{s}*{s})'
        return e

    def zoompan(keys):
        # keys (t, zoom, x, y) in the recorded window's pixels; the view keeps the sidebar whole (left edge at 0)
        T = f'(on/{FPS})'
        z = ease([(t, z) for t, z, _, _ in keys], T)
        cx = ease([(t, x - CROP) for t, _, x, _ in keys], T)
        cy = ease([(t, y - CROP) for t, _, _, y in keys], T)
        x = f'min(max(({cx})-iw/zoom/2,0),iw-iw/zoom)'
        y = f'min(max(({cy})-ih/zoom/2,0),ih-ih/zoom)'
        return f"zoompan=z='{z}':x='{x}':y='{y}':d=1:s={WW}x{WH}:fps={FPS}"

    n = [0]

    def captions(caps):
        f = ''
        for a, b, text in caps:
            n[0] += 1
            path = os.path.join(WORK, f'caption-{n[0]}.txt')
            open(path, 'w', encoding='utf-8').write(text)
            alpha = f'clip((t-{a})/0.4,0,1)*clip(({b}-t)/0.4,0,1)'
            f += (f",drawtext=fontfile={font}:textfile={path}:fontsize=46:fontcolor={ink}"
                  f":x=(w-text_w)/2:y=990-text_h/2:alpha='{alpha}':enable='between(t,{a},{b})'")
        return f

    C = (672, 456)
    scenes = {
        'updates': (8, [(0, 1, *C), (1.5, 1, *C), (7.5, 1.12, 600, 260)], [(0.4, 7.4, 'Every update source, in one list.')]),
        'updateall': (13, [(0, 1, *C), (6, 1, *C), (10, 1.15, 580, 300), (13, 1.15, 580, 300)],
                      [(0.4, 4.6, 'One click. It shows what it will do first.'), (5.0, 8.8, 'Then it runs each update.'),
                       (9.2, 12.6, 'Done. Everything is up to date.')]),
        'cleanup': (9, [(0, 1, *C), (4.2, 1.35, 498, 380), (9, 1.35, 498, 380)],
                    [(0.4, 3.9, 'Safe items are ticked for you.'),
                     (4.8, 8.8, 'Each item says what you lose, and how to get it back.')]),
        'cleanup2': (7, [(0, 1, *C)], [(0.4, 6.6, 'Items that need a look stay unticked.')]),
        'cleanupconfirm': (6, [(0, 1, *C)], [(0.4, 5.4, 'Clean asks first. Nothing goes until you say yes.')]),
        'apps': (7, [(0, 1, *C), (2.5, 1.2, 560, 420)], [(0.4, 6.6, 'Your apps, with their own icons.')]),
        'appssearch': (5, [(0, 1, *C)], [(0.4, 4.6, 'Search by name.')]),
        'uninstall': (8, [(0, 1.15, 580, 456)], [(0.4, 7.6, 'Uninstall shows what goes with the app first.')]),
        'health': (8, [(0, 1, *C)], [(0.4, 7.6, 'Health checks only read. They change nothing.')]),
        'battery': (7, [(0, 1, *C)], [(0.4, 6.6, 'Battery: power mode and a charge limit.')]),
        'memory': (7, [(0, 1, *C)], [(0.4, 6.6, 'Memory: see what uses it. Stop asks first.')]),
    }
    comp = {}
    for name, (dur, zoom, caps) in scenes.items():
        comp[name] = os.path.join(WORK, f'comp-{name}.mp4')
        vf = (f'crop={WW}:{WH}:{CROP}:{CROP},' + zoompan(zoom) + f',pad={W}:{H}:{WX}:{WY}:color={bg}'
              + captions(caps) + f",drawbox=x=0:y=1070:w='{W}*min(t/{dur},1)':h=10:color={green}:t=fill"
              + ',format=yuv420p')
        ff('-ss', str(TRIM), '-i', os.path.join(WORK, f'raw-{name}.mp4'), '-t', str(dur), '-vf', vf, '-an',
           '-c:v', 'libx264', '-preset', 'medium', '-crf', '20', '-r', str(FPS), comp[name])

    def concat(files, dst):
        durs = [duration(f) for f in files]
        args, filt, prev, total = [], '', '[0:v]', durs[0]
        for f in files:
            args += ['-i', f]
        for i in range(1, len(files)):
            off = total - xfade
            lab = '[vout]' if i == len(files) - 1 else f'[x{i}]'
            filt += f'{prev}[{i}:v]xfade=transition=fade:duration={xfade}:offset={off:.3f}{lab};'
            prev, total = lab, off + durs[i]
        ff(*args, '-filter_complex', filt.rstrip(';'), '-map', '[vout]', '-an', '-c:v', 'libx264', '-preset',
           'medium', '-crf', '21', '-pix_fmt', 'yuv420p', '-r', str(FPS), '-movflags', '+faststart', dst)

    for sec, names in (('updates', ['updates', 'updateall']), ('cleanup', ['cleanup', 'cleanup2', 'cleanupconfirm']),
                       ('apps', ['apps', 'appssearch', 'uninstall']), ('health', ['health', 'battery', 'memory'])):
        concat([comp[n] for n in names], os.path.join(OUT, f'penjing-section-{sec}.mp4'))


def export_remotion(dst):
    """The Remotion project's inputs (tools/launch-video): the takes, the window's fonts, and src/data.ts with the
    logged clicks (on the recordings' clocks), the icons, the terminal output and where the bonsai starts."""
    import shutil
    pub = os.path.join(dst, 'public')
    os.makedirs(os.path.join(pub, 'fonts'), exist_ok=True)
    for name in ('montage', 'prefs', 'suggest', 'bonsai'):       # a keyframe every half second: light to read
        subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', '-i', os.path.join(WORK, f'raw-{name}.mp4'), '-an',
                        '-c:v', 'libx264', '-preset', 'fast', '-crf', '14', '-g', '15', '-pix_fmt', 'yuv420p',
                        os.path.join(pub, f'{name}.mp4')], check=True)
    for name, path in FONTS.items():
        shutil.copyfile(path, os.path.join(pub, 'fonts', f'{name}.ttf'))
    first = Reader(os.path.join(WORK, 'raw-bonsai.mp4'), 600, 632)
    n = 0
    while True:                                   # the first frame with the window on it
        im = first.get(n)
        if im is None or max(hi for _, hi in im.getextrema()) > 60:
            break
        n += 1
    first.p.kill()
    takes = {}
    for name, scale in (('montage', 1.4), ('prefs', 1.4), ('suggest', 1.4)):
        takes[name] = {'file': f'{name}.mp4', 'sw': round(1120 * scale), 'sh': round(760 * scale),
                       'inset': round(20 * scale / 1.2),
                       'clicks': {k: [round(v, 3) for v in xy] for k, xy in read_clicks(name).items()}}
    suggestion = fake_json('suggestions', '--json')['suggestions'][0]      # the one the window lists first
    data = {'takes': takes, 'icons': ICON, 'terminal': [list(l) for l in terminal_lines()], 'bonsaiStart': n / FPS,
            'suggestion': {k: suggestion[k] for k in ('name', 'link', 'source', 'owner')},
            'version': os.environ.get('VERSION', '0.3.0')}
    with open(os.path.join(dst, 'src', 'data.ts'), 'w', encoding='utf-8') as f:
        f.write('// Written by tools/video.py: the recordings\' click logs, the icons, the fake engine\'s terminal output.\n')
        f.write('export const DATA = ' + json.dumps(data, ensure_ascii=False, indent=1) + ' as const;\n')
    print(f'remotion inputs: {dst}')


if ONLY == 'remotion':
    export_remotion(OUT)
    sys.exit(0)
if ONLY in ('all', 'sections'):
    sections()
for f in sorted(os.listdir(OUT)):
    p = os.path.join(OUT, f)
    if os.path.isfile(p) and f.endswith(('.mp4', '.gif')):
        r = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', p],
                           capture_output=True, text=True)
        print(f'{p}  {os.path.getsize(p) / 1e6:.1f} MB  {float(r.stdout.strip() or 0):.1f} s')
