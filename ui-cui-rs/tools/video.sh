#!/usr/bin/env bash
# Penjing's launch video: real recordings of the window on a private X server with the fake engine, then motion
# graphics around them (tools/video.py). Nothing touches your display, the real engine or the system: the window runs
# on its own display (Xvfb), in a throwaway home, with xdg-open stubbed. Only the fake engine's demo data is on screen.
#
#   ui-cui-rs/tools/video.sh [OUT_DIR]          default: ~/Videos/penjing-launch
#
# Writes into OUT_DIR:
#   penjing-VERSION.mp4            the launch video, 1920x1080, H.264, no sound (about 75 s)
#   penjing-VERSION-preview.gif    a 12 s loop of the app montage, for the top of the README (under 8 MB)
#   penjing-section-updates.mp4    the section clips for the welcome tour's Watch buttons (20 to 40 s, no sound)
#   penjing-section-cleanup.mp4
#   penjing-section-apps.mp4
#   penjing-section-health.mp4
#   checks/                        the safety probe's icon screenshots (Updates, Apps)
#
# Needs: Xvfb, xdotool, ImageMagick (import, compare), ffmpeg with drawtext and zoompan, python3 with Pillow, and
# Node.js with npm for Remotion (installed once in the Remotion folder, see the end). Fedora:
#   sudo dnf install xorg-x11-server-Xvfb xdotool ImageMagick ffmpeg python3-pillow nodejs
# The window is built with cargo (under nice) if it is not built yet. Refuses to run below 3000 MB free RAM.
# Env: PENJING_VIDEO_KEEP=1 keeps the recordings in the work folder (then `python3 tools/video.py WORK OUT` composes
# again without recording); PENJING_VIDEO_CHECK_ONLY=1 stops after the safety probe and the icon screenshots;
# PENJING_VIDEO_ICONS=drawn uses the fake engine's drawn stand-ins instead of this computer's app icons;
# PENJING_VIDEO_WORK=DIR records into DIR and keeps it; PENJING_VIDEO_TAKES="montage prefs" records only those takes;
# PENJING_VIDEO_NOCOMPOSE=1 records and stops; PENJING_VIDEO_REMOTION=DIR is the Remotion folder (OUT_DIR/remotion);
# PENJING_VIDEO_VERSION is the release on the end card and in the file names (0.3.0).
set -euo pipefail
# The user's own display is never used: remember it only to refuse it, then unset it for the whole script.
user_display=${DISPLAY:-}
icons=${PENJING_VIDEO_ICONS-}
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR

here=$(cd "$(dirname "$0")/.." && pwd)
bin=$here/target/release/penjing-cui
out=${1:-$HOME/Videos/penjing-launch}
VERSION=${PENJING_VIDEO_VERSION:-0.3.0}   # the release the video is for: the end card and the file names
SCALE=1.2               # CUI_SCALE of a recording (the window is 1120x760 logical); a recording can set its own
XW=2240 XH=1520         # the private screen: the window at CUI_SCALE 2 fits
TRIM=0.5                # seconds the composition cuts from the start of a section recording (the window is not up)

# ---- checks -----------------------------------------------------------------------------------------------------
for t in Xvfb xdotool import compare ffmpeg ffprobe python3; do
    command -v "$t" >/dev/null || {
        echo "missing: $t. Install (Fedora): sudo dnf install xorg-x11-server-Xvfb xdotool ImageMagick ffmpeg python3" >&2
        exit 1
    }
done
python3 -c 'import PIL' 2>/dev/null || {
    echo "missing: Pillow. Install (Fedora): sudo dnf install python3-pillow" >&2; exit 1; }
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

if [ -n "${PENJING_VIDEO_WORK:-}" ]; then
    work=$PENJING_VIDEO_WORK PENJING_VIDEO_KEEP=1
    mkdir -p "$work"
else
    work=$(mktemp -d "${TMPDIR:-/tmp}/penjing-video-XXXX")
fi
xvfb='' app='' ff='' WIN='' REC='' T0='' runs=()
cleanup() {
    [ -n "$app" ] && kill "$app" 2>/dev/null || true
    [ -n "$ff" ] && kill "$ff" 2>/dev/null || true
    [ -n "$xvfb" ] && kill "$xvfb" 2>/dev/null || true
    local d; for d in "${runs[@]}"; do [[ "$d" == /tmp/pjv-run.* ]] && rm -rf "$d"; done
    if [ -n "${PENJING_VIDEO_KEEP:-}" ]; then echo "recordings kept in $work"; else rm -rf "$work"; fi
}
trap cleanup EXIT

# ---- the private display ------------------------------------------------------------------------------------------
Xvfb "$DISP" -screen 0 "${XW}x${XH}x24" -nolisten tcp >/dev/null 2>&1 &
xvfb=$!
for _ in $(seq 50); do [ -e "/tmp/.X$num-lock" ] && break; sleep 0.1; done
sleep 0.5
export DISPLAY=$DISP

# Refuse to go on unless this is the private display and nothing else is on it yet.
[ "$DISPLAY" != "$user_display" ] || { echo "refusing: DISPLAY is the user's display" >&2; exit 1; }
[ "$(xdotool getdisplaygeometry)" = "$XW $XH" ] || { echo "refusing: $DISP is not ${XW}x${XH}" >&2; exit 1; }
if xdotool search --name Penjing >/dev/null 2>&1; then
    echo "refusing: a Penjing window is on $DISP before the start" >&2; exit 1
fi

px() { awk -v a="$1" -v s="$SCALE" 'BEGIN { printf "%d", a * s }'; }   # logical (1120x760) to pixels
now() { awk -v a="$(date +%s.%N)" -v b="$T0" 'BEGIN { printf "%.3f", a - b }'; }
# ck X Y [LABEL]: click at a logical position in the window; with LABEL, the time and place go to the click log
# (clicks-NAME.txt: seconds since the recording started, x, y in window pixels), where the composition finds them.
ck() {
    xdotool mousemove --window "$WIN" "$(px "$1")" "$(px "$2")" click --window "$WIN" 1
    [ -z "${3:-}" ] || echo "$(now) $(px "$1") $(px "$2") $3" >> "$work/clicks-$REC.txt"
}
key() { xdotool key --window "$WIN" "$@"; }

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

# start_window ENV...: the window with the fake engine, a fresh throwaway home and a stub xdg-open; sets app, WIN.
# Its own runtime folder: the window allows one copy, found there, and a real one that is open would be raised instead.
# The window ignores a runtime folder with a path of 70 characters or more (src/desktop.rs), so it is not in $work.
start_window() {
    local sb; sb=$(mktemp -d "$work/home.XXXX")
    mkdir -p "$sb/home/.config/penjing" "$sb/bin"
    local rt; rt=$(mktemp -d /tmp/pjv-run.XXXXXX)      # mktemp makes it 0700
    runs+=("$rt")
    printf '[window]\nwelcomed=1\n' > "$sb/home/.config/penjing/window.ini"
    printf '#!/bin/sh\necho "$*" >> %s/opened.log\n' "$sb" > "$sb/bin/xdg-open"
    chmod +x "$sb/bin/xdg-open"
    env -u WAYLAND_DISPLAY -u DBUS_SESSION_BUS_ADDRESS HOME="$sb/home" XDG_CONFIG_HOME="$sb/home/.config" \
        XDG_RUNTIME_DIR="$rt" PATH="$sb/bin:$PATH" CUI_RENDERER=software CUI_SCALE="$SCALE" CUI_THEME=light \
        PENJING_BIN="$here/fake/penjing" PENJING_TRAY_BIN="$here/fake/penjing-tray" PENJING_FAKE_DELAY=0.3 \
        PENJING_FAKE_ICONS="$icons" PENJING_FAKE_STATE="$sb/state.json" "$@" nice -n 19 "$bin" >/dev/null 2>&1 &
    app=$!
    find_window
}
stop_window() { kill "$app" 2>/dev/null || true; wait "$app" 2>/dev/null || true; app=; }

# want NAME: is this take wanted (PENJING_VIDEO_TAKES="montage prefs" records only those; empty: all)?
want() { [ -z "${PENJING_VIDEO_TAKES:-}" ] || [[ " $PENJING_VIDEO_TAKES " == *" $1 "* ]]; }

# record NAME SECONDS ACTIONS ENV...: the window with ENV, recorded for SECONDS + TRIM. SCALE=... sets its size;
# REGION=WxH+X+Y records only that part of the screen.
record() {
    local name=$1 secs=$2 acts=$3; shift 3
    want "$name" || return 0
    rm -f "$work/clicks-$name.txt"
    local size input=$DISP len
    size="$(px 1120)x$(px 760)"
    if [ -n "${REGION:-}" ]; then
        size=${REGION%%+*}
        local offs=${REGION#*+}
        input="$DISP.0+${offs/+/,}"
    fi
    len=$(awk -v a="$secs" -v b="$TRIM" 'BEGIN { print a + b }')
    REC=$name
    T0=$(date +%s.%N)
    ffmpeg -loglevel error -y -f x11grab -framerate 30 -draw_mouse 0 -video_size "$size" -i "$input" \
        -t "$len" -c:v libx264 -preset ultrafast -crf 12 -pix_fmt yuv420p "$work/raw-$name.mp4" &
    ff=$!
    start_window "$@"
    sleep 1.5
    "$acts"
    wait "$ff" || true
    # How late the recorder started: it stops LEN seconds after its first frame. The click times are moved by this.
    awk -v a="$(now)" -v b="$len" 'BEGIN { printf "%.3f\n", a - b }' > "$work/lag-$name.txt"
    ff=
    stop_window
    echo "recorded $name"
}

# ---- safety probe: one harmless click on the private display must show on the private display; then the icons ---
probe() {
    start_window PENJING_CUI_PAGE=cleanup
    sleep 2
    import -window root -crop "$(px 1120)x$(px 760)+0+0" "$work/probe-before.png"
    xdotool mousemove --window "$WIN" "$(px 376)" "$(px 318)" click --window "$WIN" 1
    sleep 1.5
    import -window root -crop "$(px 1120)x$(px 760)+0+0" "$work/probe-after.png"
    local diff; diff=$(compare -metric AE "$work/probe-before.png" "$work/probe-after.png" null: 2>&1 || true)
    stop_window
    echo "probe: $diff changed pixels after one click on the private display"
    awk -v d="$diff" 'BEGIN { exit !(d + 0 > 2000) }' || { echo "refusing: the probe click had no visible effect" >&2; exit 1; }
    mkdir -p "$out/checks"
    local page
    for page in updates apps; do
        start_window PENJING_CUI_PAGE=$page
        sleep 3
        import -window root -crop "$(px 1120)x$(px 760)+0+0" "$out/checks/icons-$page.png"
        stop_window
        echo "icons on $page: $out/checks/icons-$page.png"
    done
}
probe
[ -z "${PENJING_VIDEO_CHECK_ONLY:-}" ] || { echo "checks only: stopping before the recordings"; exit 0; }

# ---- the recordings ------------------------------------------------------------------------------------------------
# What a person does in each, in logical coordinates of the 1120x760 window.

# The launch video's montage: one take through the app, at CUI_SCALE 1.4. Every click is logged for the cursor.
a_montage() {
    sleep 1.2
    ck 997 83 updateall; sleep 1.3          # Update all asks first
    ck 710 477 confirm; sleep 0.15          # ... and goes on
    sleep 0.3; ck 1076 505 closelog; sleep 6.2   # the live log opens by itself: close it; the update runs on
    ck 90 247 cleanup; sleep 1.4            # Cleanup
    ck 376 318 more; sleep 2.6              # More on the first row: what you lose, how to get it back
    ck 90 174 apps; sleep 1.5               # Apps
    ck 1007 344 uninstall; sleep 2.6        # Uninstall on Firefox: the dialog from the dry run
    ck 672 567 cancel; sleep 1.0            # Cancel
    ck 90 613 health; sleep 2.5             # Health
}
a_bonsai() { sleep 4; }
# An app an agent suggested: the card above Apps, Install, the question, yes.
a_suggest() {
    sleep 1.6
    ck 1006 371 install; sleep 1.8
    ck 723 477 yes; sleep 0.15
    ck 1076 505 closelog; sleep 3.5         # the live log opens by itself: close it
}                      # the welcome's bonsai grows (about 3.5 s)
# Preferences, quickly through: colour, style, reminders, the settings below, Sources, History, About.
a_prefs() {
    sleep 1.0
    ck 235 47 gear; sleep 1.1
    ck 622 331 violet; sleep 0.8
    ck 682 331 green; sleep 0.7
    ck 776 282 dark; sleep 1.0
    ck 752 282 light; sleep 0.9
    ck 798 546 remind; sleep 1.0
    xdotool mousemove --window "$WIN" "$(px 560)" "$(px 450)"
    local _; for _ in 1 2 3 4 5 6; do xdotool click --window "$WIN" 5; sleep 0.25; done; sleep 1.0
    for _ in 1 2 3 4 5 6; do xdotool click --window "$WIN" 5; sleep 0.25; done; sleep 1.0
    ck 496 174 sources; sleep 1.2
    ck 798 511 uvoff; sleep 1.4
    ck 622 174 history; sleep 1.5
    ck 749 174 about; sleep 1.5
}

# The section clips.
a_updates()       { sleep 7; }
a_updateall()     { sleep 3; ck 997 83; sleep 1.5; ck 710 477; sleep 0.15; ck 1076 505; sleep 7.5; }
a_cleanup()       { sleep 4.2; ck 376 318; sleep 5; }
a_cleanup2()      { sleep 1.5; xdotool mousemove --window "$WIN" "$(px 600)" "$(px 500)"; local _; for _ in 1 2 3 4; do xdotool click --window "$WIN" 5; sleep 0.6; done; sleep 2; }
a_cleanupconfirm(){ sleep 1.5; ck 975 93; sleep 3.5; ck 648 497; sleep 1; }
a_apps()          { sleep 2; xdotool mousemove --window "$WIN" "$(px 600)" "$(px 500)"; xdotool click --window "$WIN" 5; sleep 1.2; xdotool click --window "$WIN" 5; sleep 3.5; }
a_appssearch()    { sleep 1; ck 600 155; sleep 0.4; xdotool type --window "$WIN" --delay 150 fire; sleep 3; }
a_wait()          { sleep 7; }

SCALE=1.4 record montage 24 a_montage PENJING_CUI_PAGE=updates PENJING_FAKE_SUGGESTIONS=0
SCALE=1.4 record prefs 22 a_prefs PENJING_CUI_PAGE=updates
SCALE=1.4 record suggest 12 a_suggest PENJING_CUI_PAGE=apps
# The bonsai card of the welcome at CUI_SCALE 2: 600x632 px at (1352, 400).
SCALE=2 REGION=600x632+1352+400 record bonsai 5 a_bonsai PENJING_CUI_WELCOME=1

record updates        8   a_updates        PENJING_CUI_PAGE=updates
record updateall      13  a_updateall      PENJING_CUI_PAGE=updates
record cleanup        9   a_cleanup        PENJING_CUI_PAGE=cleanup
record cleanup2       7   a_cleanup2       PENJING_CUI_PAGE=cleanup
record cleanupconfirm 6   a_cleanupconfirm PENJING_CUI_PAGE=cleanup
record apps           7   a_apps           PENJING_CUI_PAGE=apps PENJING_FAKE_SUGGESTIONS=0
record appssearch     5   a_appssearch     PENJING_CUI_PAGE=apps PENJING_FAKE_SUGGESTIONS=0
record uninstall      8   a_wait           PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=system:firefox PENJING_FAKE_SUGGESTIONS=0
record health         8   a_wait           PENJING_CUI_PAGE=health
record battery        7   a_wait           PENJING_CUI_PAGE=battery
record memory         7   a_wait           PENJING_CUI_PAGE=memory

kill "$xvfb" 2>/dev/null || true
xvfb=

# ---- the composition (no display from here) ------------------------------------------------------------------------
[ -z "${PENJING_VIDEO_NOCOMPOSE:-}" ] || { echo "recorded into $work"; exit 0; }
TRIM=$TRIM nice -n 19 python3 -I "$here/tools/video.py" "$work" "$out" sections

# The launch video: Remotion (tools/launch-video), in its own folder outside the repo, with npm there only.
remotion=${PENJING_VIDEO_REMOTION:-$out/remotion}
mkdir -p "$remotion/src"
cp "$here/tools/launch-video/package.json" "$remotion/"
cp "$here"/tools/launch-video/src/* "$remotion/src/"
if [ ! -d "$remotion/node_modules/remotion" ]; then
    echo "Remotion is not installed in $remotion. Once (npm, about 260 MB, and a 100 MB headless browser):" >&2
    echo "  cd $remotion && npm install && npx remotion browser ensure" >&2
    exit 1
fi
VERSION=$VERSION nice -n 19 python3 -I "$here/tools/video.py" "$work" "$remotion" remotion
avail=$(awk '/MemAvailable/ { print int($2 / 1024) }' /proc/meminfo)
[ "$avail" -ge 3000 ] || { echo "only ${avail} MB of RAM available; the render needs 3000 MB" >&2; exit 1; }
# One browser tab, a small frame cache, and the render first in line if memory runs out (its own process group, so
# the watchdog stops all of it below 1500 MB available; nothing else is touched).
( echo 1000 > /proc/self/oom_score_adj; cd "$remotion"
  exec setsid nice -n 19 npx remotion render src/index.ts Launch "$out/penjing-$VERSION.mp4" --concurrency=1 --crf=20 \
      --offthreadvideo-cache-size-in-bytes=536870912 --log=error ) &
rp=$!
while kill -0 "$rp" 2>/dev/null; do
    avail=$(awk '/MemAvailable/ { print int($2 / 1024) }' /proc/meminfo)
    if [ "$avail" -lt 1500 ]; then
        echo "only ${avail} MB of RAM available: the render is stopped" >&2
        kill -TERM -- "-$rp" 2>/dev/null || kill "$rp"
        wait "$rp" 2>/dev/null
        exit 1
    fi
    sleep 2
done
wait "$rp"
# The README's loop: 12 s of the app montage.
ffmpeg -loglevel error -y -ss 6.4 -t 12 -i "$out/penjing-$VERSION.mp4" -vf \
    'fps=12,scale=720:-2:flags=lanczos,split[a][b];[a]palettegen=stats_mode=diff[p];[b][p]paletteuse=dither=bayer:bayer_scale=4:diff_mode=rectangle' \
    -loop 0 "$out/penjing-$VERSION-preview.gif"
ls -la "$out"
echo "done: $out"
