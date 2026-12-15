#!/usr/bin/env python3
"""Penjing's launch video, the composition. tools/video.sh records the window on a private X server (the fake engine,
a throwaway home) and then runs this:

    python3 ui-cui-rs/tools/video.py WORK_DIR OUT_DIR [all|launch|sections]

WORK_DIR holds the recordings (raw-*.mp4) and the click logs (clicks-*.txt). Everything shown is the real window or
drawn here in the window's own fonts, icons and colours; the numbers are the README's measurements ("Light by
design"). Needs Pillow, pycairo and ffmpeg. Frames are drawn one at a time and streamed to ffmpeg, so memory stays low.
"""
import json
import math
import os
import re
import subprocess
import sys
import zlib

import cairo
from PIL import Image, ImageDraw, ImageFilter, ImageFont

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))     # ui-cui-rs
WORK, OUT = sys.argv[1], sys.argv[2]
ONLY = sys.argv[3] if len(sys.argv) > 3 else 'all'
TRIM = float(os.environ.get('TRIM', '0.5'))
W, H, FPS = 1920, 1080, 30
BG, INK, MUTED, GREEN, WHITE = (242, 246, 244), (31, 43, 38), (91, 106, 99), (26, 133, 83), (255, 255, 255)
GREEN_SOFT, LINE = (219, 238, 228), (222, 230, 226)


def rgb(c, a=None):
    return tuple(v / 255 for v in c) if a is None else tuple(v / 255 for v in c) + (a,)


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
_fonts = {}


def F(name, size):
    if (name, size) not in _fonts:
        _fonts[name, size] = ImageFont.truetype(FONTS[name], size)
    return _fonts[name, size]


# ---- motion --------------------------------------------------------------------------------------------------------

def clamp(x, a=0.0, b=1.0):
    return a if x < a else b if x > b else x


def prog(t, a, b):
    return clamp((t - a) / (b - a)) if b > a else float(t >= b)


def out_cubic(x):
    return 1 - (1 - x) ** 3


def in_cubic(x):
    return x ** 3


def inout_cubic(x):
    return 4 * x ** 3 if x < 0.5 else 1 - (-2 * x + 2) ** 3 / 2


def out_back(x, s=1.7):
    x -= 1
    return x * x * ((s + 1) * x + s) + 1


def lerp(a, b, x):
    return a + (b - a) * x


def keyed(keys, t):
    """keys [(t, value...)] -> the values at t, eased (in and out) from one key to the next."""
    if t <= keys[0][0]:
        return keys[0][1:]
    for k0, k1 in zip(keys, keys[1:]):
        if t <= k1[0]:
            e = inout_cubic(prog(t, k0[0], k1[0]))
            return tuple(lerp(a, b, e) for a, b in zip(k0[1:], k1[1:]))
    return keys[-1][1:]


# ---- drawing helpers ------------------------------------------------------------------------------------------------

def cairo_rgba(w, h, draw):
    s = cairo.ImageSurface(cairo.FORMAT_ARGB32, w, h)
    draw(cairo.Context(s))
    s.flush()
    return Image.frombuffer('RGBA', (w, h), bytes(s.get_data()), 'raw', 'BGRa', s.get_stride(), 1)


def cairo_mask(w, h, draw):
    s = cairo.ImageSurface(cairo.FORMAT_A8, w, h)
    draw(cairo.Context(s))
    s.flush()
    return Image.frombuffer('L', (w, h), bytes(s.get_data()), 'raw', 'L', s.get_stride(), 1)


def rrect(c, x, y, w, h, r):
    r = min(r, w / 2, h / 2)
    c.new_sub_path()
    c.arc(x + w - r, y + r, r, -math.pi / 2, 0)
    c.arc(x + w - r, y + h - r, r, 0, math.pi / 2)
    c.arc(x + r, y + h - r, r, math.pi / 2, math.pi)
    c.arc(x + r, y + r, r, math.pi, 1.5 * math.pi)
    c.close_path()


def text_sprite(text, font, size, fill, stroke=0):
    f = F(font, size)
    asc, desc = f.getmetrics()
    w = int(f.getlength(text)) + 2 * stroke + 8
    im = Image.new('RGBA', (w, asc + desc + 2 * stroke + 8), fill + (0,))
    ImageDraw.Draw(im).text((4 + stroke, 4 + stroke + asc), text, font=f, fill=fill, anchor='ls',
                            stroke_width=stroke, stroke_fill=fill)
    return im


def put(frame, im, x, y, alpha=1.0, scale=1.0, anchor='lt'):
    """Paste an RGBA sprite onto the frame at (x, y) by its anchor (l/c/r and t/m/b), faded and scaled."""
    if im is None or alpha <= 0.004:
        return
    if abs(scale - 1) > 0.003:
        im = im.resize((max(1, round(im.width * scale)), max(1, round(im.height * scale))), Image.Resampling.BICUBIC)
    if alpha < 0.996:
        im = im.copy()
        im.putalpha(im.getchannel('A').point(lambda v: round(v * alpha)))
    ax = {'l': 0, 'c': 0.5, 'r': 1}[anchor[0]]
    ay = {'t': 0, 'm': 0.5, 'b': 1}[anchor[1]]
    frame.paste(im, (round(x - im.width * ax), round(y - im.height * ay)), im)


def make_background():
    def draw(c):
        c.set_source_rgb(*rgb(BG))
        c.paint()
        for cx, cy, r, col, a in ((1700, 40, 950, (165, 226, 204), 0.55), (120, 1080, 900, (220, 212, 246), 0.5),
                                  (1820, 1080, 760, (250, 218, 206), 0.45), (700, -60, 700, (206, 236, 222), 0.35)):
            g = cairo.RadialGradient(cx, cy, 0, cx, cy, r)
            g.add_color_stop_rgba(0, *rgb(col, a))
            g.add_color_stop_rgba(1, *rgb(col, 0))
            c.set_source(g)
            c.paint()
    return cairo_rgba(W, H, draw).convert('RGB')


BGIMG = make_background()


def frame_bg():
    return BGIMG.copy()


def shadow_under(frame, x, y, w, h, r, strength=0.22, blur=7):
    """A soft shadow under a rectangle, drawn at quarter size and blurred."""
    q = 4
    small = Image.new('L', (W // q, H // q), 0)
    ImageDraw.Draw(small).rounded_rectangle((x / q, (y + 14) / q, (x + w) / q, (y + h + 14) / q), radius=r / q,
                                            fill=round(255 * strength))
    small = small.filter(ImageFilter.GaussianBlur(blur))
    frame.paste((18, 40, 30), (0, 0, W, H), small.resize((W, H), Image.Resampling.BILINEAR))


def make_cursor():
    pts = [(0, 0), (0, 36), (9.5, 27.5), (15.5, 41), (22, 38), (16, 25), (28, 25)]
    s, pad = 1.5, 16

    def path(c, dx, dy):
        c.move_to(pad + dx, pad + dy)
        for x, y in pts[1:]:
            c.line_to(pad + dx + x * s, pad + dy + y * s)
        c.close_path()

    def draw(c):
        c.set_line_join(cairo.LINE_JOIN_ROUND)
        for i in range(4):
            path(c, 2, 5)
            c.set_source_rgba(0, 0, 0, 0.06)
            c.set_line_width(2 + 3 * i)
            c.stroke_preserve()
            c.fill()
        path(c, 0, 0)
        c.set_source_rgb(1, 1, 1)
        c.fill_preserve()
        c.set_source_rgb(*rgb(INK))
        c.set_line_width(2.4)
        c.stroke()
    return cairo_rgba(int(30 * s) + 2 * pad, int(43 * s) + 2 * pad, draw), pad


CURSOR, CURSOR_PAD = make_cursor()


def draw_cursor(frame, x, y, press=0.0):
    put(frame, CURSOR, x - CURSOR_PAD, y - CURSOR_PAD, scale=1 - 0.14 * press)


def draw_ripple(frame, x, y, p):
    if not 0 <= p < 1:
        return
    R, e = 110, out_cubic(p)

    def draw(c):
        c.arc(R, R, 14 + 80 * e, 0, 2 * math.pi)
        c.set_source_rgba(*rgb(GREEN, 0.20 * (1 - p)))
        c.fill_preserve()
        c.set_source_rgba(*rgb(GREEN, 0.9 * (1 - p)))
        c.set_line_width(6 * (1 - p) + 1.5)
        c.stroke()
    put(frame, cairo_rgba(2 * R, 2 * R, draw), x - R, y - R)


def chip(text, icon):
    """A green label pill with an icon: the captions of the montage."""
    f, fi = F('inter_medium', 38), F('lucide', 36)
    w, h = int(f.getlength(text)) + 112, 92

    def draw(c):
        rrect(c, 6, 14, w - 12, h - 20, (h - 20) / 2)
        c.set_source_rgba(0, 0, 0, 0.13)
        c.fill()
        rrect(c, 6, 6, w - 12, h - 22, (h - 22) / 2)
        c.set_source_rgb(*rgb(GREEN))
        c.fill()
    im = cairo_rgba(w, h, draw)
    d = ImageDraw.Draw(im)
    cy = 6 + (h - 22) / 2
    d.text((34, cy), ICON[icon], font=fi, fill=WHITE, anchor='lm')
    d.text((84, cy + 1), text, font=f, fill=WHITE, anchor='lm')
    return im


def card(w, h, radius=28):
    """A white card with a soft shadow, as an RGBA sprite (the shadow is inside the sprite's margin)."""
    m = 40
    sh = Image.new('L', (w + 2 * m, h + 2 * m), 0)
    ImageDraw.Draw(sh).rounded_rectangle((m, m + 10, m + w, m + h + 10), radius=radius, fill=48)
    sh = sh.filter(ImageFilter.GaussianBlur(16))
    im = Image.new('RGBA', (w + 2 * m, h + 2 * m), (18, 40, 30, 0))
    im.putalpha(sh)

    def draw(c):
        rrect(c, m + 0.5, m + 0.5, w - 1, h - 1, radius)
        c.set_source_rgba(1, 1, 1, 0.94)
        c.fill_preserve()
        c.set_source_rgba(*rgb(LINE, 1))
        c.set_line_width(1.5)
        c.stroke()
    return Image.alpha_composite(im, cairo_rgba(w + 2 * m, h + 2 * m, draw)), m


def icon_badge(im, x, y, icon, r=36, size=40, slash=False):
    """A green icon on a soft green circle, centred at (x, y) on an RGBA sprite."""
    d = ImageDraw.Draw(im)
    d.ellipse((x - r, y - r, x + r, y + r), fill=GREEN_SOFT + (255,))
    d.text((x, y), ICON[icon], font=F('lucide', size), fill=GREEN, anchor='mm')
    if slash:
        d.line((x - r * 0.62, y + r * 0.62, x + r * 0.62, y - r * 0.62), fill=GREEN, width=5)


def wrap(text, font, width):
    lines, line = [], ''
    for word in text.split():
        trial = (line + ' ' + word).strip()
        if line and font.getlength(trial) > width:
            lines.append(line)
            line = word
        else:
            line = trial
    return lines + [line]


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


# ---- the launch video ----------------------------------------------------------------------------------------------

def perspective_coeffs(dst, src):
    """Coefficients for Image.transform(PERSPECTIVE): the output's corners dst map to the input's corners src."""
    rows, rhs = [], []
    for (x, y), (u, v) in zip(dst, src):
        rows.append([x, y, 1, 0, 0, 0, -u * x, -u * y])
        rows.append([0, 0, 0, x, y, 1, -v * x, -v * y])
        rhs += [u, v]
    n = 8                                    # Gaussian elimination, no numpy needed
    m = [r + [b] for r, b in zip(rows, rhs)]
    for c in range(n):
        p = max(range(c, n), key=lambda r: abs(m[r][c]))
        m[c], m[p] = m[p], m[c]
        for r in range(n):
            if r != c and m[r][c]:
                k = m[r][c] / m[c][c]
                m[r] = [a - k * b for a, b in zip(m[r], m[c])]
    return [m[i][n] / m[i][i] for i in range(n)]


def tilted(im, tilt):
    """The sprite seen tilted back (tilt 0..1): the top edge narrower and lower, as in a 3D turn."""
    if tilt <= 0.002:
        return im
    w, h = im.size
    inset, drop = w * 0.16 * tilt, h * 0.10 * tilt
    dst = [(inset, drop), (w - inset, drop), (w, h), (0, h)]
    src = [(0, 0), (w, 0), (w, h), (0, h)]
    return im.transform((w, h), Image.Transform.PERSPECTIVE, perspective_coeffs(dst, src), Image.Resampling.BICUBIC)


def fit_font(text, font, size, width):
    while size > 12 and F(font, size).getlength(text) > width:
        size -= 2
    return F(font, size)


class Take:
    """One recorded take through the app, cut with speed ramps, a camera that never cuts the sidebar's text, a drawn
    cursor that glides to each logged click, ripples, and green label pills."""

    def __init__(self, name, scale, order, segs, cam, chips):
        self.INSET = round(20 * scale / 1.2)          # the window's rounded corners are outside this inset
        self.SW, self.SH = round(1120 * scale), round(760 * scale)
        self.WW, self.WH = self.SW - 2 * self.INSET, self.SH - 2 * self.INSET
        self.src = Reader(os.path.join(WORK, f'raw-{name}.mp4'), self.SW, self.SH)
        ck = read_clicks(name)
        c = {k: v[0] for k, v in ck.items()}
        self.segs = segs(c)
        self.out_at, o = [], 0.0
        for a, b, sp in self.segs:
            self.out_at.append(o)
            o += (b - a) / sp
        self.length = o
        self.clicks = [(self.to_out(ck[k][0]), ck[k][1] - self.INSET, ck[k][2] - self.INSET, k) for k in order]
        T = {k: t for t, _, _, k in self.clicks}
        self.cam = cam(T, self)
        self.chips = [(a, b, chip(text, icon)) for a, b, text, icon in chips(T, self)]

    def to_out(self, s):
        for (a, b, sp), o in zip(self.segs, self.out_at):
            if s <= b:
                return o + max(0.0, s - a) / sp
        return self.length

    def to_src(self, t):
        for (a, b, sp), o in zip(self.segs, self.out_at):
            if t <= o + (b - a) / sp:
                return a + (t - o) * sp
        return self.segs[-1][1]

    def camera(self, t):
        z, fy = keyed(self.cam, t)
        for tc, *_ in self.clicks:                          # a small push on every click
            if 0 <= t - tc < 0.32:
                z *= 1 + 0.03 * math.sin(math.pi * (t - tc) / 0.32)
        fx = min(self.WW / 2, W / 2 / z)                    # the whole sidebar stays in view, never cut through
        fy = self.WH / 2 if self.WH * z <= H else clamp(fy, H / 2 / z, self.WH - H / 2 / z)
        return z, fx, fy

    def cursor_at(self, t):
        px, py, prev_t = self.WW * 0.62, self.WH + 60, -1.0
        for tc, x, y, _ in self.clicks:
            start = max(prev_t + 0.15, tc - 0.55)
            if t < tc:
                e = inout_cubic(prog(t, start, tc - 0.04))
                return lerp(px, x, e), lerp(py, y, e), 0.0
            if t < tc + 0.16:
                return x, y, 1 - prog(t, tc, tc + 0.16)
            px, py, prev_t = x, y, tc
        return px, py, 0.0

    def render(self, t, dy=0):
        frame = frame_bg()
        img = self.src.get(round(self.to_src(clamp(t, 0, self.length)) * FPS))
        z, fx, fy = self.camera(t)
        sx = lambda x: W / 2 + (x - fx) * z
        sy = lambda y: H / 2 + (y - fy) * z + dy
        cx0, cy0, cw, ch = sx(0), sy(0), self.WW * z, self.WH * z
        shadow_under(frame, cx0, cy0, cw, ch, 22 * z)
        x0, x1 = max(0.0, fx - W / 2 / z), min(self.WW, fx + W / 2 / z)
        y0, y1 = max(0.0, fy - (H / 2 + dy) / z), min(self.WH, fy + (H / 2 - dy) / z)
        box = (round(sx(x0)), round(sy(y0)), round(sx(x1)), round(sy(y1)))
        if box[2] > box[0] and box[3] > box[1]:
            part = img.crop((x0 + self.INSET, y0 + self.INSET, x1 + self.INSET, y1 + self.INSET))
            if (box[2] - box[0], box[3] - box[1]) != part.size:
                part = part.resize((box[2] - box[0], box[3] - box[1]), Image.Resampling.BICUBIC)
            mask = cairo_mask(W, H, lambda c: (rrect(c, cx0, cy0, cw, ch, 22 * z), c.fill()))
            frame.paste(part, box[:2], mask.crop(box))
        for tc, x, y, _ in self.clicks:
            draw_ripple(frame, sx(x), sy(y), (t - tc) / 0.5)
        x, y, press = self.cursor_at(t)
        draw_cursor(frame, sx(x), sy(y), press)
        for a, b, im in self.chips:
            if a <= t < b:
                p_in, p_out = prog(t, a, a + 0.3), prog(t, b - 0.18, b)
                put(frame, im, W / 2, 1000 + dy + 40 * (1 - out_back(p_in)), alpha=min(p_in * 1.5, 1) * (1 - p_out),
                    anchor='cm')
        return frame


def ffwriter(path):
    return subprocess.Popen(['ffmpeg', '-loglevel', 'error', '-y', '-f', 'rawvideo', '-pix_fmt', 'rgb24', '-s',
                             f'{W}x{H}', '-r', str(FPS), '-i', '-', '-an', '-c:v', 'libx264', '-preset', 'slow',
                             '-crf', '21', '-pix_fmt', 'yuv420p', '-movflags', '+faststart', path],
                            stdin=subprocess.PIPE)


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


def launch():
    main_take = Take(
        'montage', 1.4, ['updateall', 'confirm', 'cleanup', 'more', 'apps', 'uninstall', 'cancel', 'health'],
        lambda c: [(c['updateall'] - 1.3, c['confirm'] - 0.05, 1.0),     # Update all, the question, go on
                   (c['closelog'] + 0.5, c['cleanup'] - 1.3, 3.0),        # the update runs (fast), its log closed
                   (c['cleanup'] - 1.3, c['more'] + 1.9, 1.0),            # done; Cleanup; More
                   (c['more'] + 1.9, c['apps'] + 0.3, 1.6),
                   (c['apps'] + 0.3, c['uninstall'] + 2.3, 1.0),          # Apps; Uninstall's dialog
                   (c['uninstall'] + 2.3, c['health'] + 0.2, 1.6),        # Cancel; Health
                   (c['health'] + 0.2, c['health'] + 2.2, 1.0)],
        lambda T, s: [(0, 1.0, 508), (T['cleanup'] + 0.1, 1.0, 508), (T['more'] - 0.1, 1.3, 560),
                      (T['apps'] + 0.05, 1.3, 560), (T['apps'] + 0.5, 1.22, 470), (T['uninstall'] + 0.4, 1.22, 470),
                      (T['uninstall'] + 0.9, 1.18, 508), (T['cancel'], 1.18, 508), (T['health'] + 0.1, 1.0, 508),
                      (T['health'] + 0.6, 1.14, 520)],
        lambda T, s: [(T['updateall'] - 1.0, T['confirm'] + 0.2, 'Update all', 'DOWNLOAD'),
                      (T['confirm'] + 0.25, s.out_at[2] - 0.05, 'Every source, one run', 'REFRESH_CW'),
                      (s.out_at[2], T['cleanup'] - 0.05, 'Done. Everything is up to date.', 'CIRCLE_CHECK'),
                      (T['cleanup'] + 0.15, T['more'] + 0.1, 'Safe items come ticked', 'SPARKLES'),
                      (T['more'] + 0.15, T['apps'] - 0.05, 'What you lose. How to get it back.', 'INFO'),
                      (T['apps'] + 0.15, T['uninstall'] + 0.1, 'Your apps, with their own icons', 'PACKAGE'),
                      (T['uninstall'] + 0.15, T['cancel'] + 0.1, 'Uninstall shows what goes first', 'TRASH_2'),
                      (T['health'] + 0.15, s.length + 1, 'Health: checks that only read', 'ACTIVITY')])
    prefs_take = Take(
        'prefs', 1.4, ['gear', 'violet', 'green', 'dark', 'light', 'remind', 'sources', 'uvoff', 'history', 'about'],
        lambda c: [(c['gear'] - 0.8, c['remind'] + 0.5, 1.6),             # the gear; colour, style, reminders
                   (c['remind'] + 0.5, c['sources'] - 0.2, 2.6),          # the settings below, scrolled through
                   (c['sources'] - 0.2, c['about'] + 1.0, 1.6)],          # Sources, a switch, History, About
        lambda T, s: [(0, 1.0, 508), (T['gear'] + 0.2, 1.12, 508)],
        lambda T, s: [(T['gear'] - 0.3, T['remind'] + 0.3, 'Your rules. Many options.', 'SLIDERS_HORIZONTAL'),
                      (T['remind'] + 0.35, T['sources'] - 0.05, 'Reminders, the top bar, and more', 'BELL'),
                      (T['sources'] + 0.1, T['history'] - 0.05, 'Every source: on or off', 'LAYERS'),
                      (T['history'] + 0.1, s.length + 1, 'Every change goes to History', 'HISTORY')])

    bonsai = Reader(os.path.join(WORK, 'raw-bonsai.mp4'), 600, 632, skip_black=True)
    bonsai_mask = cairo_mask(600, 632, lambda c: (rrect(c, 0, 0, 600, 632, 40), c.fill()))

    def bonsai_card(t_video):
        im = bonsai.get(round(t_video * FPS)).convert('RGBA')
        im.putalpha(bonsai_mask)
        return im

    # A: the bonsai grows, "Penjing" types in, the line slides up.
    title = 'Penjing'
    tagline = text_sprite('Your Linux laptop, looked after.', 'inter_medium', 56, MUTED)
    card_scale = 0.8

    def scene_a(t, dy=0):
        fr = frame_bg()
        p = prog(t, 0.0, 0.55)
        s = card_scale * (0.6 + 0.4 * out_back(p))
        cx, cy = 300 + 600 * card_scale / 2, 540 + dy
        shadow_under(fr, cx - 300 * s, cy - 316 * s, 600 * s, 632 * s, 40 * s, strength=0.18 * p)
        put(fr, bonsai_card(t * 1.25), cx, cy, alpha=out_cubic(p), scale=s, anchor='cm')
        n = int(len(title) * prog(t, 0.45, 1.1) + 0.999)
        if n:
            put(fr, text_sprite(title[:n], 'geist_medium', 180, INK, 2), 840, 590 + dy, anchor='lb')
        if t < 1.6 and (int(t * 4) % 2 == 0 or t < 1.1):     # the caret
            caret_x = 840 + F('geist_medium', 180).getlength(title[:n]) + 20
            ImageDraw.Draw(fr).rectangle((caret_x, 420 + dy, caret_x + 10, 570 + dy), fill=GREEN)
        q = prog(t, 1.15, 1.6)
        put(fr, tagline, 846, 650 + dy + 40 * (1 - out_cubic(q)), alpha=out_cubic(q))
        return fr

    # B: kinetic words; then the cursor clicks "One click." and the app opens from that point.
    beats = [(0.0, 1.05, 'Every update.'), (1.05, 2.1, 'Every source.'), (2.1, None, 'One click.')]
    beat_sprites = [text_sprite(w, 'geist_medium', 190, GREEN, 3) for _, _, w in beats]
    click_at = (W / 2 + beat_sprites[2].width / 2 + 46, H / 2 + 44)
    B_CLICK = 3.0

    def scene_b(t, dy=0):
        fr = frame_bg()
        for (a, b, _), sp in zip(beats, beat_sprites):
            if t < a or (b is not None and t >= b):
                continue
            p = prog(t, a, a + 0.34)
            q = prog(t, b - 0.2, b) if b is not None else 0.0
            y = H / 2 + 110 * (1 - out_back(p)) - 90 * in_cubic(q)
            put(fr, sp, W / 2, y, alpha=min(1, p * 1.8) * (1 - q), anchor='cm')
            u = out_cubic(prog(t, a + 0.15, a + 0.55)) * (1 - q)        # a green line drawn under the words
            if u > 0:
                x0 = W / 2 - sp.width / 2 + 10
                ImageDraw.Draw(fr).rounded_rectangle((x0, y + 108, x0 + (sp.width - 20) * u, y + 120), radius=6,
                                                     fill=GREEN)
        if t >= beats[2][0] + 0.25:
            e = inout_cubic(prog(t, beats[2][0] + 0.25, B_CLICK - 0.04))
            draw_ripple(fr, click_at[0], click_at[1], (t - B_CLICK) / 0.5)
            draw_cursor(fr, lerp(W - 260, click_at[0], e), lerp(H + 40, click_at[1], e),
                        1 - prog(t, B_CLICK, B_CLICK + 0.16) if t >= B_CLICK else 0.0)
        return fr

    # Kinetic headers used by several scenes: words that rise in one after another.
    def header(fr, t, words, y, size=84, start=0.0, colours=None):
        f = F('geist_medium', size)
        space = f.getlength(' ')
        widths = [f.getlength(w) for w in words]
        x = W / 2 - (sum(widths) + space * (len(words) - 1)) / 2
        for i, (w, wd) in enumerate(zip(words, widths)):
            p = prog(t, start + 0.07 * i, start + 0.07 * i + 0.35)
            col = (colours or {}).get(w, INK)
            put(fr, text_sprite(w, 'geist_medium', size, col, 1), x, y + 50 * (1 - out_back(p)), alpha=min(1, p * 1.6),
                anchor='lm')
            x += wd + space

    # T: Penjing is also a command.
    tlines = terminal_lines()
    TW, TH, TPAD, LH = 1560, 800, 40, 33
    mono, mono_b = F('geist_mono', 23), F('geist_mono', 23)
    cols = int((TW - 2 * TPAD) / mono.getlength('M'))
    wrapped = []                                          # (kind, text) per screen line, wrapped like a terminal
    for kind, text in tlines:
        text = ('$ ' + text) if kind == 'cmd' else text
        chunks = [text[i:i + cols] for i in range(0, max(len(text), 1), cols)] or ['']
        for j, chunk in enumerate(chunks):
            wrapped.append((kind if j == 0 else ('out' if kind != 'cmd' else 'cmd'), chunk, kind == 'cmd' and j == 0))
    # When each line shows: commands type, output pours out.
    times, t = [], 0.7
    for kind, text, first in wrapped:
        if kind == 'cmd' and first:
            t += 0.35
            times.append((t, t + 0.045 * len(text)))
            t += 0.045 * len(text) + 0.25
        else:
            times.append((t, t))
            t += 0.05 if kind == 'head' else 0.028
    T_TYPED = t
    term_bg = cairo_rgba(TW, TH, lambda c: (rrect(c, 0, 0, TW, TH, 26), c.set_source_rgb(0.086, 0.13, 0.11), c.fill(),
                                            rrect(c, 0, 0, TW, 64, 26), c.set_source_rgb(0.12, 0.17, 0.15), c.fill(),
                                            c.rectangle(0, 40, TW, 24), c.fill()))
    d = ImageDraw.Draw(term_bg)
    for i, col in enumerate(((235, 100, 90), (240, 190, 80), (90, 200, 120))):
        d.ellipse((30 + i * 34, 22, 50 + i * 34, 42), fill=col)
    d.text((TW / 2, 32), 'Terminal', font=F('inter_medium', 26), fill=(170, 190, 180), anchor='mm')
    VISIBLE = int((TH - 100) / LH)

    def scene_t(t, dy=0):
        fr = frame_bg()
        header(fr, t, ['Also', 'a', 'command.'], 100 + dy, colours={'command.': GREEN})
        p = prog(t, 0.1, 0.75)
        term = term_bg.copy()
        d = ImageDraw.Draw(term)
        shown = [i for i, (a, b) in enumerate(times) if t >= a]
        first = max(0, len(shown) - VISIBLE)
        for row, i in enumerate(shown[first:]):
            kind, text, is_cmd = wrapped[i]
            a, b = times[i]
            if kind == 'cmd' and is_cmd:
                n = 2 + int((len(text) - 2) * prog(t, a, b))
                d.text((TPAD, 84 + row * LH), text[:2], font=mono, fill=(110, 215, 150))
                d.text((TPAD + mono.getlength('$ '), 84 + row * LH), text[2:n], font=mono, fill=(245, 250, 247))
                if t < b + 0.2 and int(t * 5) % 2 == 0:
                    cx = TPAD + mono.getlength(text[:n])
                    d.rectangle((cx + 2, 86 + row * LH, cx + 14, 84 + row * LH + 26), fill=(110, 215, 150))
            elif kind == 'head':
                d.text((TPAD, 84 + row * LH), text, font=mono_b, fill=(245, 250, 247), stroke_width=1,
                       stroke_fill=(245, 250, 247))
            else:
                d.text((TPAD, 84 + row * LH), text, font=mono, fill=(200, 214, 207))
        im = tilted(term, 1 - out_cubic(p))
        shadow_under(fr, W / 2 - TW / 2, 185 + dy, TW, TH, 26, strength=0.25 * p)
        put(fr, im, W / 2, 185 + dy + 60 * (1 - out_cubic(p)), alpha=out_cubic(p), anchor='ct')
        q = prog(t, 2.2, 2.55)
        put(fr, chip('The window runs these same commands', 'TERMINAL'), W / 2, 1040 + dy + 30 * (1 - out_back(q)),
            alpha=q, anchor='cm')
        return fr

    # D: light, with counting numbers. Only the README's measurements, in its meaning.
    stats = [('PACKAGE', 'Installed', 5.4, '{:.1f} MB', 'command, window, plugins and data'),
             ('ACTIVITY', 'Memory', 15, '{:.0f} MB', 'window open, software drawing'),
             ('CPU', 'CPU when idle', 0, '{:.0f}%', 'it draws only when something changes'),
             ('ZAP', 'Opens in', 150, '{:.0f} ms', 'to the first frame on screen'),
             ('GLOBE', None, None, None, None)]
    CWD, CHT = 540, 330
    stat_cards = []
    for icon, label, *_ in stats:
        im, m = card(CWD, CHT)
        icon_badge(im, m + 70, m + 70, icon, r=40, size=44, slash=label is None)
        d = ImageDraw.Draw(im)
        if label:
            d.text((m + 128, m + 70), label, font=F('inter_medium', 36), fill=MUTED, anchor='lm')
        else:
            f = fit_font('No browser engine.', 'geist_medium', 58, CWD - 80)
            d.text((m + 40, m + 200), 'No Electron.', font=f, fill=INK, anchor='ls')
            d.text((m + 40, m + 272), 'No browser engine.', font=f, fill=INK, anchor='ls')
        stat_cards.append((im, m))
    stat_pos = [(110, 250), (690, 250), (1270, 250), (400, 630), (980, 630)]

    def scene_d(t, dy=0):
        fr = frame_bg()
        header(fr, t, ['Light', 'by', 'design'], 140 + dy, start=0.3, colours={'Light': GREEN})
        for i, ((icon, label, value, fmt, note), (im, m), (x, y)) in enumerate(zip(stats, stat_cards, stat_pos)):
            a = 0.55 + 0.9 * i
            p = prog(t, a, a + 0.45)
            if p <= 0:
                continue
            if label:
                im = im.copy()
                d = ImageDraw.Draw(im)
                k = out_cubic(prog(t, a + 0.1, a + 0.95))
                v = value * k                                  # 0% shows as it is: no counting through other values
                d.text((m + 40, m + 236), fmt.format(v), font=F('geist_medium', 120), fill=INK, anchor='ls')
                d.text((m + 42, m + 290), note, font=fit_font(note, 'inter_regular', 27, CWD - 80), fill=MUTED,
                       anchor='ls')
            put(fr, im, x - m, y - m + dy + 70 * (1 - out_cubic(p)), alpha=out_cubic(p),
                scale=0.94 + 0.06 * out_back(p))
        return fr

    # K: what is different, next to a software centre. The README's figures, same laptop, 19.11.2026.
    comp_rows = [('Installed size', [('GNOME Software', 13.5, '{:.1f} MB'), ('Penjing', 5.4, '{:.1f} MB')]),
                 ("Libraries in ldd's list", [('GNOME Software', 137, '{:.0f}'), ('Penjing (the window)', 8, '{:.0f}')])]

    def scene_k(t, dy=0):
        fr = frame_bg()
        header(fr, t, ["What's", 'different'], 140 + dy, start=0.1, colours={'different': GREEN})
        d = ImageDraw.Draw(fr)
        y = 300 + dy
        for r, (label, bars) in enumerate(comp_rows):
            p = prog(t, 0.4 + 0.9 * r, 0.8 + 0.9 * r)
            if p <= 0:
                y += 300
                continue
            put(fr, text_sprite(label, 'inter_medium', 38, MUTED), 260, y, alpha=p, anchor='lm')
            top = max(v for _, v, _ in bars)
            for j, (who, v, fmt) in enumerate(bars):
                yy = y + 70 + j * 95
                k = out_cubic(prog(t, 0.55 + 0.9 * r + 0.12 * j, 1.35 + 0.9 * r + 0.12 * j))
                put(fr, text_sprite(who, 'geist_medium', 40, INK if who.startswith('Penjing') else MUTED), 260, yy + 32,
                    alpha=p, anchor='lm')
                length = 960 * v / top * k
                col = GREEN if who.startswith('Penjing') else (196, 207, 201)
                if length > 2:
                    d.rounded_rectangle((730, yy + 8, 730 + length, yy + 56), radius=24, fill=col)
                put(fr, text_sprite(fmt.format(v * k), 'geist_medium', 44, INK), 750 + length, yy + 32, alpha=p,
                    anchor='lm')
            y += 300
        q = prog(t, 2.6, 3.0)
        put(fr, text_sprite('Same Fedora 45 laptop, 19.11.2026. Penjing works next to these tools, not instead of '
                            'them.', 'inter_regular', 30, MUTED), W / 2, 980 + dy, alpha=q, anchor='cm')
        return fr

    # L: how it updates, in three lines.
    l_lines = [('LIST_CHECKS', 'Lists first, updates after.'),
               ('SHIELD', 'Refuses an update that would remove a package.'),
               ('REFRESH_CW', 'Looks again afterwards.')]
    l_font = max(s for s in range(72, 30, -2)
                 if all(F('geist_medium', s).getlength(text) <= W - 340 - 120 for _, text in l_lines))
    l_sprites = [text_sprite(text, 'geist_medium', l_font, INK, 1) for _, text in l_lines]

    def scene_l(t, dy=0):
        fr = frame_bg()
        for i, ((icon, _), sp) in enumerate(zip(l_lines, l_sprites)):
            a = 0.25 + 0.7 * i
            p = prog(t, a, a + 0.45)
            if p <= 0:
                continue
            y = 330 + i * 200 + dy
            badge = Image.new('RGBA', (110, 110), (0, 0, 0, 0))
            icon_badge(badge, 55, 55, icon, r=50, size=54)
            put(fr, badge, 250, y, alpha=p, scale=0.6 + 0.4 * out_back(p), anchor='cm')
            w = round(sp.width * out_cubic(p))                 # a mask reveal from the left
            if w > 0:
                put(fr, sp.crop((0, 0, w, sp.height)), 340, y, anchor='lm')
        return fr

    # E: what keeps it safe.
    trust = [('EYE', 'Shows first. Changes after.'), ('TRASH_2', 'Your files go to the Trash.'),
             ('LOCK', "Root only through your system's password dialog."), ('CODE', 'Open source · GPL-3.0')]
    EW, EH = 820, 220
    trust_cards = []
    for icon, text in trust:
        im, m = card(EW, EH)
        icon_badge(im, m + 96, m + EH / 2, icon, r=48, size=50)
        f = F('geist_medium', 44)
        lines = wrap(text, f, EW - 200)
        d = ImageDraw.Draw(im)
        y = m + EH / 2 - (len(lines) - 1) * 30
        for line in lines:
            d.text((m + 180, y), line, font=f, fill=INK, anchor='lm')
            y += 60
        trust_cards.append((im, m))
    trust_pos = [(120, 290), (980, 290), (120, 560), (980, 560)]

    def scene_e(t, dy=0):
        fr = frame_bg()
        header(fr, t, ['Careful', 'by', 'design'], 150 + dy, start=0.15, colours={'Careful': GREEN})
        for i, ((im, m), (x, y)) in enumerate(zip(trust_cards, trust_pos)):
            a = 0.4 + 0.7 * i
            p = prog(t, a, a + 0.45)
            if p > 0:
                put(fr, im, x - m, y - m + dy + 70 * (1 - out_cubic(p)), alpha=out_cubic(p),
                    scale=0.94 + 0.06 * out_back(p))
        return fr

    # F: the agent, through Penjing's MCP server. Real tool names; the refusal is the engine's own sentence.
    def bubble(text, fill, color, width=760, font='inter_medium', size=34, pad=26, lh=46, radius=26):
        f = F(font, size)
        lines = wrap(text, f, width - 2 * pad)
        w = int(max(f.getlength(l) for l in lines)) + 2 * pad
        h = lh * len(lines) + 2 * pad - 8
        im = cairo_rgba(w, h, lambda c: (rrect(c, 0, 0, w, h, radius), c.set_source_rgb(*rgb(fill)), c.fill()))
        d = ImageDraw.Draw(im)
        for i, l in enumerate(lines):
            d.text((pad, pad + i * lh + 32), l, font=f, fill=color, anchor='ls')
        return im

    def tool_row(name, text, refused=False):
        """A tool call: its name in mono, then what Penjing answered."""
        tint = (250, 232, 228) if refused else (236, 245, 240)
        ink = (176, 52, 40) if refused else INK
        head = text_sprite(f'penjing · {name}' + ('  (refused)' if refused else ''), 'geist_mono', 26,
                           (176, 52, 40) if refused else GREEN)
        body = bubble(text, tint, ink, width=900, size=30, lh=40, pad=20, radius=18)
        im = Image.new('RGBA', (max(head.width, body.width), head.height + 6 + body.height), (0, 0, 0, 0))
        im.paste(head, (4, 0), head)
        im.paste(body, (0, head.height + 6), body)
        return im

    refusal = ("trash is the user's to clean, in Penjing's Cleanup (it cannot be undone, or it is never ticked "
               "by default)")
    chat = [                                     # (start, side, sprite)
        (0.7, 'user', bubble("What's waiting on this laptop?", GREEN, WHITE)),
        (1.3, 'tool', tool_row('check_updates', '3 updates: Firefox, mesa-dri-drivers, Calculator')),
        (1.75, 'tool', tool_row('list_cleanup', 'About 1.1 GB is safe to clean')),
        (2.2, 'tool', tool_row('health_checks', '1 to look at: a service failed')),
        (2.75, 'agent', bubble('3 updates, 1.1 GB to clean, and one service to look at.', (238, 243, 240), INK)),
        (3.6, 'user', bubble('Empty the Trash too.', GREEN, WHITE)),
        (4.2, 'tool', tool_row('clean', refusal, refused=True)),
        (5.0, 'agent', bubble("That one is yours to do, in Penjing's window.", (238, 243, 240), INK)),
    ]
    PW, PH = 1240, 700
    panel, pm = card(PW, PH, 32)
    agent_av = Image.new('RGBA', (64, 64), (0, 0, 0, 0))
    ImageDraw.Draw(agent_av).ellipse((0, 0, 63, 63), fill=(226, 232, 229, 255))
    ImageDraw.Draw(agent_av).text((32, 32), ICON['SPARKLES'], font=F('lucide', 32), fill=MUTED, anchor='mm')

    def scene_f(t, dy=0):
        fr = frame_bg()
        header(fr, t, ['Your', 'AI', 'agent', 'can', 'use', 'it.', 'Safely.'], 118 + dy, size=78, start=0.1,
               colours={'Safely.': GREEN})
        p = prog(t, 0.3, 0.7)
        px0, py0 = W / 2 - PW / 2, 210 + dy
        put(fr, panel, px0 - pm, py0 - pm + 50 * (1 - out_cubic(p)), alpha=out_cubic(p))
        # The messages stack; when they reach the bottom, older ones scroll up (eased).
        layer = Image.new('RGBA', (PW, PH), (0, 0, 0, 0))
        ys, y = [], 34
        for a, side, sp in chat:
            ys.append(y)
            y += sp.height + 22
        keys, cur = [(0.0, 0.0)], 0.0
        for (a, _, sp), yy in zip(chat, ys):
            keys.append((a, cur))
            cur = max(cur, yy + sp.height - (PH - 34))
            keys.append((a + 0.35, cur))
        scroll = keyed(keys, t)[0]
        for (a, side, sp), yy in zip(chat, ys):
            q = prog(t, a, a + 0.3)
            if q <= 0:
                continue
            y = yy - scroll + 20 * (1 - out_back(q))
            if side == 'user':
                put(layer, sp, PW - 40, y, alpha=q, anchor='rt')
            else:
                put(layer, agent_av, 36, y, alpha=q)
                put(layer, sp, 120, y, alpha=q)
        clip = cairo_mask(PW, PH, lambda c: (rrect(c, 0, 0, PW, PH, 32), c.fill()))
        fr.paste(layer, (round(px0), round(py0)), Image.composite(layer.getchannel('A'), Image.new('L', (PW, PH), 0),
                                                                     clip))
        q = prog(t, 5.6, 6.0)
        put(fr, text_sprite("Changes ask you first. What can't be undone stays with you.", 'inter_medium', 36, MUTED),
            W / 2, 975 + dy + 20 * (1 - out_cubic(q)), alpha=q, anchor='cm')
        return fr

    # G: the end card.
    name_g = text_sprite('Penjing', 'geist_medium', 170, INK, 2)
    ver_g = text_sprite('0.2.0', 'geist_medium', 80, GREEN, 1)
    url_g = text_sprite('github.com/avtak/penjing', 'inter_medium', 60, GREEN)
    lic_g = text_sprite('Free and open source · GPL-3.0', 'inter_regular', 40, MUTED)

    def scene_g(t, dy=0):
        fr = frame_bg()
        p = prog(t, 0.2, 0.7)
        s = 0.75 * (0.7 + 0.3 * out_back(p))
        cx = 330 + 600 * 0.75 / 2
        shadow_under(fr, cx - 300 * s, 540 - 316 * s, 600 * s, 632 * s, 40 * s, strength=0.18 * p)
        put(fr, bonsai_card(99), cx, 540, alpha=out_cubic(p), scale=s, anchor='cm')
        for i, (sp, x, y) in enumerate(((name_g, 860, 560), (ver_g, 860 + name_g.width + 12, 552),
                                        (url_g, 866, 680), (lic_g, 868, 765))):
            q = prog(t, 0.45 + 0.15 * i, 0.85 + 0.15 * i)
            put(fr, sp, x + 50 * (1 - out_cubic(q)), y, alpha=out_cubic(q), anchor='lb')
        return fr

    # The order, each scene's length, and how each one hands over to the next.
    # (A slot: the agent's app suggestions go after F, once that feature is in and recorded.)
    seq = [('A', scene_a, 3.35, ('fade_up', 0.3)),
           ('B', scene_b, B_CLICK + 0.6, ('wipe', 0.6, click_at)),
           ('C', main_take.render, main_take.length + 0.3, ('zoom', 0.5)),
           ('P', prefs_take.render, prefs_take.length + 0.3, ('push', 0.45)),
           ('T', scene_t, T_TYPED + 1.3, ('push', 0.45)),
           ('D', scene_d, 6.0, ('fade_up', 0.4)),            # every number holds its final value for 1.2 s or more
           ('K', scene_k, 4.4, ('push', 0.45)),
           ('L', scene_l, 2.6, ('fade_up', 0.4)),
           ('E', scene_e, 3.8, ('push', 0.45)),
           ('F', scene_f, 6.8, ('wipe', 0.55, (W / 2, H / 2))),
           ('G', scene_g, 3.6, None)]
    starts, s = [], 0.0
    for name, fn, dur, tr in seq:
        starts.append(s)
        s += dur - (tr[1] if tr else 0)
    total = starts[-1] + seq[-1][2]

    def zoom_frame(im, z, alpha_to=None):
        w, h = round(W / z), round(H / z)
        return im.crop(((W - w) // 2, (H - h) // 2, (W - w) // 2 + w, (H - h) // 2 + h)).resize((W, H),
                                                                                                 Image.Resampling.BILINEAR)

    def render(t):
        for i, (name, fn, dur, tr) in enumerate(seq):
            a = starts[i]
            end = a + dur
            if t >= end and i < len(seq) - 1:
                continue
            lt = t - a
            if not tr or i == len(seq) - 1 or t < end - tr[1]:
                return fn(lt)
            q = prog(t, end - tr[1], end)
            nxt = seq[i + 1][1]
            nt = t - starts[i + 1]
            if tr[0] == 'fade_up':
                return Image.blend(fn(lt, dy=-80 * in_cubic(q)), nxt(nt), q)
            if tr[0] == 'push':
                x = round(W * inout_cubic(q))
                fr = Image.new('RGB', (W, H))
                fr.paste(fn(lt).crop((x, 0, W, H)), (0, 0))
                fr.paste(nxt(nt).crop((0, 0, x, H)), (W - x, 0))
                return fr
            if tr[0] == 'wipe':
                cx, cy = tr[2]
                r = 2300 * inout_cubic(q)
                under = fn(lt)
                mask = cairo_mask(W, H, lambda c: (c.arc(cx, cy, max(r, 0.1), 0, 2 * math.pi), c.fill()))
                under.paste(nxt(nt), (0, 0), mask)
                return under
            if tr[0] == 'zoom':                       # zoom-through: the old scene rushes at you, the new one settles
                e = inout_cubic(q)
                old = zoom_frame(fn(lt), 1 + 1.2 * e)
                new = nxt(nt)
                small = zoom_frame(new, 1.0)
                return Image.blend(old, small, e)
        return seq[-1][1](t - starts[-1])

    path = os.path.join(OUT, 'penjing-0.2.0.mp4')
    w = ffwriter(path)
    for i in range(round(total * FPS)):
        w.stdin.write(render(i / FPS).tobytes())
    w.stdin.close()
    w.wait()
    gif = os.path.join(OUT, 'penjing-0.2.0-preview.gif')
    subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', '-ss', f'{starts[2] + 0.4:.2f}', '-t', '12', '-i', path,
                    '-vf', 'fps=12,scale=720:-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];'
                           '[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle', '-loop', '0', gif],
                   check=True)
    print('launch: %.1f s; ' % total + ', '.join(f'{n} {a:.1f}' for (n, *_), a in zip(seq, starts)))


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
            'suggestion': {k: suggestion[k] for k in ('name', 'link', 'source', 'owner')}}
    with open(os.path.join(dst, 'src', 'data.ts'), 'w', encoding='utf-8') as f:
        f.write('// Written by tools/video.py: the recordings\' click logs, the icons, the fake engine\'s terminal output.\n')
        f.write('export const DATA = ' + json.dumps(data, ensure_ascii=False, indent=1) + ' as const;\n')
    print(f'remotion inputs: {dst}')


if ONLY == 'pillow':
    launch()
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
