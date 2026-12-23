#!/usr/bin/env bash
# Penjing's tour video: the real window, recorded on a private X server with the fake engine, inside motion graphics
# (Remotion, launch-video/src) with music calculated in code (launch-video/music). Nothing touches your display, the
# real engine or the system: the window runs on its own display (Xvfb), in a throwaway home, with xdg-open stubbed.
# Only the fake engine's sample data is on screen; the size of the disk is this computer's.
#
#   ui-cui-rs/tools/video.sh [OUT_DIR]          default: ~/Videos/penjing-launch
#
# Writes into OUT_DIR:
#   penjing-VERSION-tour.mp4       the tour, 1920x1080, H.264 and AAC, 66 s
#   penjing-VERSION-short.mp4      half a minute of it, for a post
#   post/                          pictures for a post, one also in Persian, 1600x900 at twice the size (launch-video/src/post.tsx)
#   checks/                        the safety probe's icon screenshots (Updates, Apps)
# With PENJING_VIDEO_SECTIONS=1 also penjing-section-{updates,cleanup,apps,health}.mp4, silent clips of 20 to 40 s for
# the welcome's Watch buttons. Their clicks were placed on the 0.3.0 window: check each on a still before you use them.
#
# Needs: Xvfb, xdotool, ImageMagick (import, compare), ffmpeg, python3 with Pillow, and Node.js with npm for Remotion
# (installed once in the Remotion folder, see the end). Fedora:
#   sudo dnf install xorg-x11-server-Xvfb xdotool ImageMagick ffmpeg python3-pillow nodejs
# The window is built with cargo (under nice) if it is not built yet. Refuses to run below 3000 MB free RAM.
# Env: PENJING_VIDEO_KEEP=1 keeps the recordings in the work folder; PENJING_VIDEO_CHECK_ONLY=1 stops after the safety
# probe and the icon screenshots; PENJING_VIDEO_ICONS=drawn uses the fake engine's drawn stand-ins instead of this
# computer's app icons; PENJING_VIDEO_WORK=DIR records into DIR and keeps it; PENJING_VIDEO_TAKES="tourupdates bonsai"
# records only those takes; PENJING_VIDEO_NOCOMPOSE=1 records and stops; PENJING_VIDEO_COMPOSE_ONLY=1 uses the
# recordings already in PENJING_VIDEO_WORK; PENJING_VIDEO_REMOTION=DIR is the Remotion folder (OUT_DIR/remotion);
# PENJING_VIDEO_VERSION is the release in the file name.
set -euo pipefail
# The user's own display is never used: remember it only to refuse it, then unset it for the whole script.
user_display=${DISPLAY:-}
icons=${PENJING_VIDEO_ICONS-}
unset DISPLAY WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR

here=$(cd "$(dirname "$0")/.." && pwd)
bin=$here/target/release/penjing-cui
out=${1:-$HOME/Videos/penjing-launch}
VERSION=${PENJING_VIDEO_VERSION:-0.3.14}   # the release the video is for: the file name
SCALE=1.2               # CUI_SCALE of a recording (the window is 1120x760 logical); a recording can set its own
XW=2560 XH=1800         # the private screen: larger than the window at CUI_SCALE 2 (2240x1520), which else opens smaller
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
    xdotool windowmove "$WIN" 0 0       # the recordings and pictures are cut from the corner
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
    local codec=(-c:v libx264 -preset ultrafast -crf 12 -pix_fmt yuv420p)
    [ -z "${LOSSLESS:-}" ] || codec=(-c:v libx264rgb -preset ultrafast -qp 0)      # exact colours, for single frames
    REC=$name
    T0=$(date +%s.%N)
    ffmpeg -loglevel error -y -f x11grab -framerate 30 -draw_mouse 0 -video_size "$size" -i "$input" \
        -t "$len" "${codec[@]}" "$work/raw-$name.mp4" &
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
if [ -z "${PENJING_VIDEO_COMPOSE_ONLY:-}" ]; then
probe
[ -z "${PENJING_VIDEO_CHECK_ONLY:-}" ] || { echo "checks only: stopping before the recordings"; exit 0; }

# ---- the recordings ------------------------------------------------------------------------------------------------
# What a person does in each, in logical coordinates of the 1120x760 window.

# The welcome's bonsai grows (about 3.5 s).
a_bonsai() { sleep 4; }

# The section clips.
a_updates()       { sleep 7; }
a_updateall()     { sleep 3; ck 997 83; sleep 1.5; ck 710 477; sleep 0.15; ck 1076 505; sleep 7.5; }
a_cleanup()       { sleep 4.2; ck 376 318; sleep 5; }
a_cleanup2()      { sleep 1.5; xdotool mousemove --window "$WIN" "$(px 600)" "$(px 500)"; local _; for _ in 1 2 3 4; do xdotool click --window "$WIN" 5; sleep 0.6; done; sleep 2; }
a_cleanupconfirm(){ sleep 1.5; ck 975 93; sleep 3.5; ck 648 497; sleep 1; }
a_apps()          { sleep 2; xdotool mousemove --window "$WIN" "$(px 600)" "$(px 500)"; xdotool click --window "$WIN" 5; sleep 1.2; xdotool click --window "$WIN" 5; sleep 3.5; }
a_appssearch()    { sleep 1; ck 600 155; sleep 0.4; xdotool type --window "$WIN" --delay 150 fire; sleep 3; }
a_wait()          { sleep 7; }

# The tour (launch-video/src): the moments in which the window itself moves, at twice its size, every pixel kept.
# video.py cuts them into pictures. The pointer rests beside the cards, where no row lights up.
rest() { xdotool mousemove --window "$WIN" "$(px 1092)" "$(px 470)"; }
a_tourupdates() { rest; sleep 1.5; ck 997 83 ask; sleep 1.6; ck 710 477 yes; sleep 1.6; ck 1076 505 closelog; sleep 0.2; rest; sleep 7; }
a_tourback()    { rest; sleep 2.5; ck 922 710 open; rest; sleep 3; }
a_tourcleanup() { rest; sleep 1.5; ck 690 324 open; rest; sleep 2; }
SCALE=2 LOSSLESS=1 record tourupdates 16 a_tourupdates PENJING_CUI_PAGE=updates PENJING_CUI_DISK=/ PENJING_FAKE_SUGGESTIONS=0
SCALE=2 LOSSLESS=1 record tourback 7 a_tourback PENJING_CUI_PAGE=apps PENJING_CUI_DISK=/ PENJING_FAKE_SUGGESTIONS=0
SCALE=2 LOSSLESS=1 record tourcleanup 7 a_tourcleanup PENJING_CUI_PAGE=cleanup PENJING_CUI_DISK=/

# still NAME ENV...: one picture of the window, the same size.
still() {
    local name=$1; shift
    want "$name" || return 0
    local SCALE=2
    start_window PENJING_CUI_DISK=/ PENJING_FAKE_SUGGESTIONS=0 PENJING_FAKE_VERSION="$VERSION" "$@"
    rest; sleep 3.5
    import -window root -crop "$(px 1120)x$(px 760)+0+0" +repage "$work/still-$name.png"
    stop_window
    echo "still $name"
}
still get PENJING_CUI_PAGE=apps PENJING_CUI_GET=1
still history PENJING_CUI_PREFS=history
still storage PENJING_CUI_PAGE=storage PENJING_CUI_LOOK=1
for p in updates cleanup storage apps memory battery; do still "$p-dark" "PENJING_CUI_PAGE=$p" PENJING_CUI_LOOK=1 CUI_THEME=dark; done
for c in violet blue amber coral rose; do still "updates-$c" PENJING_CUI_PAGE=updates "PENJING_CUI_ACCENT=$c"; done
# The bonsai card of the welcome at CUI_SCALE 2: 600x632 px at (1352, 400).
SCALE=2 REGION=600x632+1352+400 record bonsai 5 a_bonsai PENJING_CUI_WELCOME=1

if [ -n "${PENJING_VIDEO_SECTIONS:-}" ]; then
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
fi

fi      # PENJING_VIDEO_COMPOSE_ONLY

kill "$xvfb" 2>/dev/null || true
xvfb=

# ---- the composition (no display from here) ------------------------------------------------------------------------
[ -z "${PENJING_VIDEO_NOCOMPOSE:-}" ] || { echo "recorded into $work"; exit 0; }
[ -z "${PENJING_VIDEO_SECTIONS:-}" ] || TRIM=$TRIM nice -n 19 python3 -I "$here/tools/video.py" "$work" "$out" sections

# The tour: Remotion (tools/launch-video), in its own folder outside the repo, with npm there only.
remotion=${PENJING_VIDEO_REMOTION:-$out/remotion}
mkdir -p "$remotion/src"
cp "$here/tools/launch-video/package.json" "$remotion/"
cp "$here"/tools/launch-video/src/* "$remotion/src/"
if [ ! -d "$remotion/node_modules/remotion" ]; then
    echo "Remotion is not installed in $remotion. Once (npm, about 260 MB, and a 100 MB headless browser):" >&2
    echo "  cd $remotion && npm install && npx remotion browser ensure" >&2
    exit 1
fi
nice -n 19 python3 -I "$here/tools/video.py" "$work" "$remotion" tour
avail=$(awk '/MemAvailable/ { print int($2 / 1024) }' /proc/meminfo)
[ "$avail" -ge 3000 ] || { echo "only ${avail} MB of RAM available; the render needs 3000 MB" >&2; exit 1; }
# film COMPOSITION NAME: two browser tabs, a small frame cache, and the render first in line if memory runs out (its own
# process group, so the watchdog stops all of it below 1500 MB available; nothing else is touched). Then its music.
film() {
    node "$here/tools/launch-video/music/beat.mjs" "$2" "$work/$2.wav"
    ( echo 1000 > /proc/self/oom_score_adj; cd "$remotion"
      exec setsid nice -n 19 npx remotion render src/index.tsx "$1" "$work/$2-silent.mp4" --concurrency=2 --crf=18 \
          --offthreadvideo-cache-size-in-bytes=536870912 --log=error ) &
    local rp=$!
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
    ffmpeg -loglevel error -y -i "$work/$2-silent.mp4" -i "$work/$2.wav" -map 0:v -map 1:a -c:v copy -c:a aac -b:a 192k -shortest \
        -movflags +faststart "$out/penjing-$VERSION-$2.mp4"
}
film Tour tour
film Short short
# The pictures for a post, at twice their size.
mkdir -p "$out/post"
for id in post-1-one-button post-2-cleanup post-3-dark post-4-all-in-one post-1-farsi; do
    [ $id != post-1-farsi ] || [ -f "$remotion/public/fonts/vazirmatn.ttf" ] || continue
    (cd "$remotion" && nice -n 19 npx remotion still src/index.tsx "$id" "$out/post/$id.png" --scale=2 --log=error)
done
ls -la "$out" "$out/post"
echo "done: $out"
