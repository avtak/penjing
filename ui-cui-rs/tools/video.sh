#!/usr/bin/env bash
# Penjing's launch video: real recordings of the window, on a private X server with the fake engine, then zooms,
# captions and crossfades. Nothing touches your display, the real engine or the system: the window runs on its own
# display (Xvfb), in a throwaway home, with xdg-open stubbed. Only the fake engine's demo data is on screen.
#
#   ui-cui-rs/tools/video.sh [OUT_DIR]          default: ~/Videos/penjing-launch
#
# Writes into OUT_DIR:
#   penjing-0.2.0.mp4              the walkthrough, 1920x1080, H.264, no sound (about a minute)
#   penjing-0.2.0-preview.gif      a 12 s loop of Update all, for the top of the README
#   penjing-section-updates.mp4    the section clips for the welcome tour's Watch buttons (20 to 40 s, no sound)
#   penjing-section-cleanup.mp4
#   penjing-section-apps.mp4
#   penjing-section-health.mp4
#
# Needs: Xvfb, xdotool, ImageMagick (import), ffmpeg with drawtext and zoompan, python3. Fedora:
#   sudo dnf install xorg-x11-server-Xvfb xdotool ImageMagick ffmpeg python3
# The window is built with cargo (under nice) if it is not built yet. Refuses to run below 3000 MB free RAM.
# Env: PENJING_VIDEO_KEEP=1 (keep the raw recordings in the work folder), PENJING_VIDEO_CHECK_ONLY=1 (stop after the
# safety probe and the icon screenshots in OUT_DIR/checks).
set -euo pipefail
# The user's own display is never used: remember it only to refuse it, then unset it for the whole script.
user_display=${DISPLAY:-}
# Icons: "" = the app icons found on this laptop (the fake engine looks them up by name); "drawn" = stand-ins.
icons=${PENJING_VIDEO_ICONS-drawn}
unset DISPLAY WAYLAND_DISPLAY

here=$(cd "$(dirname "$0")/.." && pwd)
bin=$here/target/release/penjing-cui
out=${1:-$HOME/Videos/penjing-launch}
SC=1.2                  # CUI_SCALE: the window opens at 1120x760 logical, so 1344x912 here
W=1344 H=912            # the private screen is exactly the window
TRIM=0.5                # seconds cut from the start of each recording (the window is not up yet)

# ---- checks -----------------------------------------------------------------------------------------------------
for t in Xvfb xdotool import ffmpeg ffprobe python3; do
    command -v "$t" >/dev/null || {
        echo "missing: $t. Install it (Fedora): sudo dnf install xorg-x11-server-Xvfb xdotool ImageMagick ffmpeg python3" >&2
        exit 1
    }
done
avail=$(awk '/MemAvailable/ { print int($2 / 1024) }' /proc/meminfo)
[ "$avail" -ge 3000 ] || { echo "only ${avail} MB of RAM available; this needs 3000 MB" >&2; exit 1; }
if [ ! -x "$bin" ]; then
    (cd "$here" && nice -n 19 cargo build --release)
fi
num=
for n in $(seq 97 119); do [ -e "/tmp/.X$n-lock" ] || { num=$n; break; }; done
[ -n "$num" ] || { echo "no free private display between :97 and :119" >&2; exit 1; }
DISP=":$num"
[ "$DISP" != "$user_display" ] || { echo "refusing: $DISP is the user's display" >&2; exit 1; }
mkdir -p "$out"

work=$(mktemp -d "${TMPDIR:-/tmp}/penjing-video-XXXX")
xvfb= app= ff= WIN=
cleanup() {
    [ -n "$app" ] && kill "$app" 2>/dev/null || true
    [ -n "$xvfb" ] && kill "$xvfb" 2>/dev/null || true
    [ -n "${PENJING_VIDEO_KEEP:-}" ] || rm -rf "$work"
}
trap cleanup EXIT

# The window's own body font (Inter Medium), unpacked from the vendored CUI sources (raw DEFLATE).
python3 -I - "$here/third_party/cui/src/cui_font_data.c" "$work/Inter-Medium.ttf" <<'PY'
import re, sys, zlib
src = open(sys.argv[1]).read()
body = re.search(r'const unsigned char cui_font_inter_medium\[\d+\] = \{(.*?)\};', src, re.S).group(1)
packed = bytes(int(n) for n in re.findall(r'\d+', body))
open(sys.argv[2], 'wb').write(zlib.decompressobj(-15).decompress(packed))
PY

# ---- the private display and the recordings ----------------------------------------------------------------------
Xvfb "$DISP" -screen 0 "${W}x${H}x24" -nolisten tcp >/dev/null 2>&1 &
xvfb=$!
for _ in $(seq 50); do [ -e "/tmp/.X$num-lock" ] && break; sleep 0.1; done
sleep 0.5
export DISPLAY=$DISP

# Refuse to go on unless this is the private display and nothing else is on it yet.
[ "$DISPLAY" != "$user_display" ] || { echo "refusing: DISPLAY is the user's display" >&2; exit 1; }
[ "$(xdotool getdisplaygeometry)" = "$W $H" ] || { echo "refusing: $DISP is not ${W}x${H}" >&2; exit 1; }
if xdotool search --name Penjing >/dev/null 2>&1; then
    echo "refusing: a Penjing window is on $DISP before the start" >&2; exit 1
fi

px() { awk -v a="$1" -v s="$SC" 'BEGIN { printf "%d", a * s }'; }   # logical (1120x760) to pixels
ck() { xdotool mousemove --window "$WIN" "$(px "$1")" "$(px "$2")" click --window "$WIN" 1; }      # click at a logical position

# The actions of each scene, as a person would do them (logical coordinates of the 1120x760 window).
a_welcome()       { sleep 6; }
a_updates()       { sleep 7; }
a_updateall()     { sleep 3; ck 997 83; sleep 1.5; ck 710 477; sleep 1.2; xdotool key --window "$WIN" ctrl+l; sleep 6.5; }
a_cleanup()       { sleep 4.2; ck 376 318; sleep 5; }                    # More on the first row
a_cleanup2()      { sleep 1.5; xdotool mousemove --window "$WIN" "$(px 600)" "$(px 500)"; local i; for i in 1 2 3 4; do xdotool click --window "$WIN" 5; sleep 0.6; done; sleep 2; }
a_cleanupconfirm(){ sleep 1.5; ck 975 93; sleep 3.5; xdotool key --window "$WIN" Escape; sleep 1; }
a_apps()          { sleep 2; xdotool mousemove --window "$WIN" "$(px 600)" "$(px 500)"; xdotool click --window "$WIN" 5; sleep 1.2; xdotool click --window "$WIN" 5; sleep 3.5; }
a_appssearch()    { sleep 1; ck 600 155; sleep 0.4; xdotool type --window "$WIN" --delay 150 fire; sleep 3; }
a_uninstall()     { sleep 7; }
a_health()        { sleep 8; }
a_battery()       { sleep 7; }
a_memory()        { sleep 7; }
a_closing()       { sleep 4; }

# find_window: the window started just now, by its process, else by name; WIN is its id on the private display.
find_window() {
    local _
    WIN=
    for _ in $(seq 150); do
        WIN=$(xdotool search --pid "$app" 2>/dev/null | head -1 || true)
        [ -n "$WIN" ] || WIN=$(xdotool search --name Penjing 2>/dev/null | head -1 || true)
        [ -n "$WIN" ] && break
        sleep 0.1
    done
    [ -n "$WIN" ] || { echo "no window appeared on $DISP" >&2; exit 1; }
}

# record NAME SECONDS ACTIONS ENV...: the window with ENV (a fresh throwaway home), recorded for SECONDS + TRIM.
record() {
    local name=$1 secs=$2 acts=$3; shift 3
    local sb; sb=$(mktemp -d "$work/home.XXXX")
    mkdir -p "$sb/home/.config/penjing" "$sb/bin"
    printf '[window]\nwelcomed=1\n' > "$sb/home/.config/penjing/window.ini"
    printf '#!/bin/sh\necho "$*" >> %s/opened.log\n' "$sb" > "$sb/bin/xdg-open"
    chmod +x "$sb/bin/xdg-open"
    local len; len=$(awk -v a="$secs" -v b="$TRIM" 'BEGIN { print a + b }')
    ffmpeg -loglevel error -y -f x11grab -framerate 30 -draw_mouse 0 -video_size "${W}x${H}" -i "$DISP" \
        -t "$len" -c:v libx264 -preset ultrafast -crf 12 -pix_fmt yuv420p "$work/raw-$name.mp4" &
    ff=$!
    env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS DISPLAY="$DISP" HOME="$sb/home" \
        XDG_CONFIG_HOME="$sb/home/.config" PATH="$sb/bin:$PATH" CUI_RENDERER=software CUI_SCALE="$SC" \
        CUI_THEME=light PENJING_BIN="$here/fake/penjing" PENJING_TRAY_BIN="$here/fake/penjing-tray" \
        PENJING_FAKE_DELAY=0.3 PENJING_FAKE_ICONS="$icons" PENJING_FAKE_STATE="$sb/state.json" \
        "$@" nice -n 19 "$bin" >/dev/null 2>&1 &
    app=$!
    find_window
    sleep 1.5
    "$acts"
    wait "$ff" || true
    kill "$app" 2>/dev/null || true
    wait "$app" 2>/dev/null || true
    app=
    rm -rf "$sb"
    echo "recorded $name"
}

# Safety probe: one harmless click on the private display must show on the private display. Then the icons.
probe() {
    local sb; sb=$(mktemp -d "$work/probe.XXXX")
    mkdir -p "$sb/home/.config/penjing" "$sb/bin"
    printf '[window]\nwelcomed=1\n' > "$sb/home/.config/penjing/window.ini"
    env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS HOME="$sb/home" XDG_CONFIG_HOME="$sb/home/.config" \
        CUI_RENDERER=software CUI_SCALE="$SC" CUI_THEME=light PENJING_BIN="$here/fake/penjing" \
        PENJING_TRAY_BIN="$here/fake/penjing-tray" PENJING_FAKE_DELAY=0.3 PENJING_FAKE_ICONS="$icons" \
        PENJING_FAKE_STATE="$sb/state.json" PENJING_CUI_PAGE=cleanup nice -n 19 "$bin" >/dev/null 2>&1 &
    app=$!
    find_window
    sleep 2
    import -window root "$work/probe-before.png"
    xdotool mousemove --window "$WIN" "$(px 376)" "$(px 318)" click --window "$WIN" 1
    sleep 1.5
    import -window root "$work/probe-after.png"
    local diff; diff=$(compare -metric AE "$work/probe-before.png" "$work/probe-after.png" null: 2>&1 || true)
    kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true; app=
    echo "probe: $diff changed pixels after one click on the private display"
    awk -v d="$diff" 'BEGIN { exit !(d + 0 > 2000) }' || { echo "refusing: the probe click had no visible effect" >&2; exit 1; }
    # The icons: Updates and Apps, every row, from the same throwaway setup.
    mkdir -p "$out/checks"
    for page in updates apps; do
        sb=$(mktemp -d "$work/icons.XXXX")
        mkdir -p "$sb/home/.config/penjing"
        printf '[window]\nwelcomed=1\n' > "$sb/home/.config/penjing/window.ini"
        env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS HOME="$sb/home" XDG_CONFIG_HOME="$sb/home/.config" \
            CUI_RENDERER=software CUI_SCALE="$SC" CUI_THEME=light PENJING_BIN="$here/fake/penjing" \
            PENJING_TRAY_BIN="$here/fake/penjing-tray" PENJING_FAKE_DELAY=0.3 PENJING_FAKE_ICONS="$icons" \
            PENJING_FAKE_STATE="$sb/state.json" PENJING_CUI_PAGE=$page nice -n 19 "$bin" >/dev/null 2>&1 &
        app=$!
        find_window
        sleep 3
        import -window root "$out/checks/icons-$page.png"
        kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true; app=
        echo "checked icons on $page: $out/checks/icons-$page.png"
    done
}
probe
[ -z "${PENJING_VIDEO_CHECK_ONLY:-}" ] || { echo "checks only: stopping before the recordings"; exit 0; }

record welcome        5   a_welcome        PENJING_CUI_WELCOME=1
record updates        8   a_updates        PENJING_CUI_PAGE=updates
record updateall      13  a_updateall      PENJING_CUI_PAGE=updates
record cleanup        9   a_cleanup        PENJING_CUI_PAGE=cleanup
record cleanup2       7   a_cleanup2       PENJING_CUI_PAGE=cleanup
record cleanupconfirm 6   a_cleanupconfirm PENJING_CUI_PAGE=cleanup
record apps           7   a_apps           PENJING_CUI_PAGE=apps
record appssearch     5   a_appssearch     PENJING_CUI_PAGE=apps
record uninstall      8   a_uninstall      PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=system:firefox
record health         8   a_health         PENJING_CUI_PAGE=health
record battery        7   a_battery        PENJING_CUI_PAGE=battery
record memory         7   a_memory         PENJING_CUI_PAGE=memory
record closing        4   a_closing        PENJING_CUI_PAGE=updates

kill "$xvfb" 2>/dev/null || true
xvfb=

# ---- the composition: zooms, captions, the progress line, crossfades (no display needed from here) -----------------
WORK=$work OUT=$out TRIM=$TRIM python3 -I - <<'PY'
import os, subprocess

work, out = os.environ['WORK'], os.environ['OUT']
TRIM = float(os.environ['TRIM'])
FONT = os.path.join(work, 'Inter-Medium.ttf')
W, H, FPS = 1920, 1080, 30
WW, WH = 1344, 912                       # the window's recorded size
WX, WY = (W - WW) // 2, 24               # where the window sits on the canvas
BG, INK, MUTED, GREEN = '0xf2f6f4', '0x1f2b26', '0x5b6a63', '0x1a8553'
XFADE = 0.5                              # crossfade between scenes, seconds


def ff(*args):
    subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', *args], check=True)


def duration(path):
    r = subprocess.run(['ffprobe', '-v', 'error', '-show_entries', 'format=duration', '-of', 'csv=p=0', path],
                       capture_output=True, text=True, check=True)
    return float(r.stdout.strip())


def ease(keys, var):
    """keys [(t, v)] -> an ffmpeg expression: a smooth move from each value to the next (smoothstep)."""
    e = f'{keys[0][1]}'
    for (t0, v0), (t1, v1) in zip(keys, keys[1:]):
        s = f'clip(({var}-{t0})/{t1 - t0},0,1)'
        e += f'+({v1 - v0})*(3*{s}*{s}-2*{s}*{s}*{s})'
    return e


def zoompan(keys):
    """keys [(t, zoom, x, y)] in window pixels: a camera that moves and zooms inside the window."""
    if not keys:
        keys = [(0, 1, WW / 2, WH / 2)]
    T = f'(on/{FPS})'
    z = ease([(t, z) for t, z, _, _ in keys], T)
    cx = ease([(t, x) for t, _, x, _ in keys], T)
    cy = ease([(t, y) for t, _, _, y in keys], T)
    x = f'min(max(({cx})-iw/zoom/2,0),iw-iw/zoom)'
    y = f'min(max(({cy})-ih/zoom/2,0),ih-ih/zoom)'
    return f"zoompan=z='{z}':x='{x}':y='{y}':d=1:s={WW}x{WH}:fps={FPS}"


caption_n = 0


def captions(caps):
    """caps [(start, end, text, size, y, colour)]: one plain line each, fading in and out."""
    global caption_n
    f = ''
    for a, b, text, size, y, colour in caps:
        caption_n += 1
        path = os.path.join(work, f'caption-{caption_n}.txt')
        open(path, 'w', encoding='utf-8').write(text)
        alpha = f'clip((t-{a})/0.4,0,1)*clip(({b}-t)/0.4,0,1)'
        f += (f",drawtext=fontfile={FONT}:textfile={path}:fontsize={size}:fontcolor={colour}"
              f":x=(w-text_w)/2:y={y}-text_h/2:alpha='{alpha}':enable='between(t,{a},{b})'")
    return f


def progress(dur):
    """A thin green line along the bottom that grows over the scene."""
    return f",drawbox=x=0:y=1070:w='{W}*min(t/{dur:.3f},1)':h=10:color={GREEN}:t=fill"


# The scenes. zoom: [(seconds, zoom, x, y)] with x, y in window pixels (the window is 1344x912).
# caps: [(start, end, text)] or with size, y, colour; all text is one plain English line.
MAIN_Y, SUB_Y = 990, 1036
def cap(a, b, text, size=46, y=MAIN_Y, colour=INK):
    return (a, b, text, size, y, colour)

SCENES = {
    'welcome': dict(secs=5, zoom=[(0, 1, 672, 456), (4.5, 1.08, 990, 428)],
                    caps=[cap(0.4, 4.6, 'Penjing looks after your Linux laptop.')]),
    'updates': dict(secs=8, zoom=[(0, 1, 672, 456), (1.5, 1, 672, 456), (7.5, 1.12, 640, 260)],
                    caps=[cap(0.4, 7.4, 'Every update source, in one list.')]),
    'updateall': dict(secs=13,
                      zoom=[(0, 1, 672, 456), (2.2, 1.4, 1197, 100), (3.6, 1.4, 1197, 100), (4.6, 1, 672, 456),
                            (10, 1.15, 700, 300), (13, 1.15, 700, 300)],
                      caps=[cap(0.4, 3.4, 'One click. It shows what it will do first.'),
                            cap(4.0, 8.8, 'Then it runs each update.'),
                            cap(9.2, 12.6, 'Done. Everything is up to date.')]),
    'cleanup': dict(secs=9, zoom=[(0, 1, 672, 456), (4.2, 1.35, 760, 380), (9, 1.35, 760, 380)],
                    caps=[cap(0.4, 3.9, 'Safe items are ticked for you.'),
                          cap(4.8, 8.8, 'Each item says what you lose, and how to get it back.')]),
    'cleanup2': dict(secs=7, zoom=[(0, 1, 672, 456)],
                     caps=[cap(0.4, 6.6, 'Items that need a look stay unticked.')]),
    'cleanupconfirm': dict(secs=6, zoom=[(0, 1, 672, 456)],
                           caps=[cap(0.4, 5.4, 'Clean asks first. Nothing goes until you say yes.')]),
    'apps': dict(secs=7, zoom=[(0, 1, 672, 456), (2.5, 1.2, 700, 420)],
                 caps=[cap(0.4, 6.6, 'Your apps, with their own icons.')]),
    'appssearch': dict(secs=5, zoom=[(0, 1, 672, 456)],
                       caps=[cap(0.4, 4.6, 'Search by name.')]),
    'uninstall': dict(secs=8, zoom=[(0, 1.15, 672, 456)],
                      caps=[cap(0.4, 7.6, 'Uninstall shows what goes with the app first.')]),
    'health': dict(secs=8, zoom=[(0, 1, 672, 456)],
                   caps=[cap(0.4, 7.6, 'Health checks only read. They change nothing.')]),
    'battery': dict(secs=7, zoom=[(0, 1, 672, 456)],
                    caps=[cap(0.4, 6.6, 'Battery: power mode and a charge limit.')]),
    'memory': dict(secs=7, zoom=[(0, 1, 672, 456)],
                   caps=[cap(0.4, 6.6, 'Memory: see what uses it. Stop asks first.')]),
    'closing': dict(secs=4, zoom=[(0, 1, 672, 456)],
                    caps=[cap(0.5, 3.8, 'Penjing 0.2.0. Free software under GPL-3.0.', 46, 975),
                          cap(0.5, 3.8, 'github.com/avtak/penjing', 36, 1030, MUTED)]),
}


def compose_scene(name, spec):
    dst = os.path.join(work, f'comp-{name}.mp4')
    dur = spec['secs']
    vf = (zoompan(spec['zoom']) + f',pad={W}:{H}:{WX}:{WY}:color={BG}'
          + captions(spec['caps']) + progress(dur) + ',format=yuv420p')
    ff('-ss', str(TRIM), '-i', os.path.join(work, f'raw-{name}.mp4'), '-t', str(dur), '-vf', vf, '-an',
       '-c:v', 'libx264', '-preset', 'medium', '-crf', '20', '-r', str(FPS), dst)
    return dst


def compose_card(name, lines, dur):
    """A card with no window: the lines fade in and out on the same background, with the same progress line."""
    global caption_n
    dst = os.path.join(work, f'comp-{name}.mp4')
    vf = ''
    for a, b, text, size, y, colour in lines:
        caption_n += 1
        path = os.path.join(work, f'caption-{caption_n}.txt')
        open(path, 'w', encoding='utf-8').write(text)
        alpha = f'clip((t-{a})/0.4,0,1)*clip(({b}-t)/0.4,0,1)'
        vf += (f"drawtext=fontfile={FONT}:textfile={path}:fontsize={size}:fontcolor={colour}"
               f":x=(w-text_w)/2:y={y}-text_h/2:alpha='{alpha}':enable='between(t,{a},{b})',")
    vf += progress(dur)[1:] + ',format=yuv420p'
    ff('-f', 'lavfi', '-i', f'color=c={BG}:s={W}x{H}:r={FPS}:d={dur}', '-vf', vf, '-an',
       '-c:v', 'libx264', '-preset', 'medium', '-crf', '20', dst)
    return dst


def concat(files, dst):
    """Crossfade the clips one after another (all 1920x1080, 30 fps)."""
    if len(files) == 1:
        ff('-i', files[0], '-c', 'copy', dst)
        return
    durs = [duration(f) for f in files]
    args, filt, prev, total = [], '', '[0:v]', durs[0]
    for f in files:
        args += ['-i', f]
    for i in range(1, len(files)):
        off = total - XFADE
        lab = '[vout]' if i == len(files) - 1 else f'[x{i}]'
        filt += f'{prev}[{i}:v]xfade=transition=fade:duration={XFADE}:offset={off:.3f}{lab};'
        prev, total = lab, off + durs[i]
    ff(*args, '-filter_complex', filt.rstrip(';'), '-map', '[vout]', '-an', '-c:v', 'libx264',
       '-preset', 'medium', '-crf', '21', '-pix_fmt', 'yuv420p', '-r', str(FPS), '-movflags', '+faststart', dst)


comp = {name: compose_scene(name, spec) for name, spec in SCENES.items()}
comp['mcp'] = compose_card('mcp', [
    (0.4, 4.6, 'Your AI agent can use Penjing too.', 64, 470, INK),
    (0.8, 4.6, 'Through its MCP server, it can check and update. What cannot be undone stays with you.', 36, 560, MUTED),
], 5)

main = ['welcome', 'updates', 'updateall', 'cleanup', 'apps', 'uninstall', 'health', 'mcp', 'closing']
sections = {
    'updates': ['updates', 'updateall'],
    'cleanup': ['cleanup', 'cleanup2', 'cleanupconfirm'],
    'apps': ['apps', 'appssearch', 'uninstall'],
    'health': ['health', 'battery', 'memory'],
}

concat([comp[n] for n in main], os.path.join(out, 'penjing-0.2.0.mp4'))
for sec, names in sections.items():
    concat([comp[n] for n in names], os.path.join(out, f'penjing-section-{sec}.mp4'))
subprocess.run(['ffmpeg', '-loglevel', 'error', '-y', '-t', '12', '-i', comp['updateall'], '-vf',
                'fps=12,scale=720:-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];'
                '[b][p]paletteuse=dither=bayer:bayer_scale=5:diff_mode=rectangle',
                '-loop', '0', os.path.join(out, 'penjing-0.2.0-preview.gif')], check=True)
for f in sorted(os.listdir(out)):
    p = os.path.join(out, f)
    if os.path.isdir(p):
        continue
    print(f'{p}  {os.path.getsize(p) / 1e6:.1f} MB  {duration(p):.1f} s')
PY

echo "done: $out"
