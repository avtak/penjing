#!/usr/bin/env bash
# Screenshots of every section, light and dark, on a private X server (Xvfb :99), with the fake engine.
# Nothing touches the real system or the real desktop: PENJING_BIN is fake/penjing, settings go to a throwaway
# home, there is no session bus, and `xdg-open` is a stub that only writes down what it was asked to open.
#
#   ui-cui-rs/tools/shots.sh [OUT_DIR]          default: ui-cui-rs/screenshots/
#
# Needs Xvfb, xdotool and ImageMagick's import. Build first: cargo build --release (in ui-cui-rs).
set -euo pipefail
here=$(cd "$(dirname "$0")/.." && pwd)
out=${1:-$here/screenshots}
bin=$here/target/release/penjing-cui
disp=${PENJING_SHOTS_DISPLAY:-:99}
W=1120 H=760
# PENJING_SHOTS_ONLY=text: a laptop screen of 1366x768, for the largest text size.
[ "${PENJING_SHOTS_ONLY:-}" = text ] && W=1366 H=768 ROOM=0
# The window keeps a little of the screen free when it opens, so the screen is larger than the picture.
ROOM=${ROOM-40}
mkdir -p "$out"
sandbox=$(mktemp -d)
xvfb=
pid=
cleanup() {
    [ -n "$pid" ] && kill "$pid" 2>/dev/null || true
    [ -n "$xvfb" ] && kill "$xvfb" 2>/dev/null || true
    rm -rf "$sandbox"
}
trap cleanup EXIT

if [ -e "/tmp/.X${disp#:}-lock" ]; then
    echo "display $disp is in use; set PENJING_SHOTS_DISPLAY" >&2
    exit 1
fi
Xvfb "$disp" -screen 0 $((W + ROOM))x$((H + ROOM))x24 -nolisten tcp >/dev/null 2>&1 &
xvfb=$!
for _ in $(seq 50); do [ -e "/tmp/.X${disp#:}-lock" ] && break; sleep 0.1; done
sleep 0.5

export DISPLAY=$disp
unset WAYLAND_DISPLAY DBUS_SESSION_BUS_ADDRESS
# Its own runtime folder: the window allows one copy, found there, and a real one that is open would be raised instead.
export XDG_RUNTIME_DIR=$sandbox/run
mkdir -p "$XDG_RUNTIME_DIR" && chmod 700 "$XDG_RUNTIME_DIR"
export PENJING_BIN=$here/fake/penjing PENJING_FAKE_DELAY=0.3 CUI_RENDERER=software CUI_SCALE=1
# This version's number in About, and no suggested apps: two of their cards push the list of apps off the page.
version=$(sed -n 's/^version = "\(.*\)"/\1/p' "$here/Cargo.toml" | head -1)
export PENJING_FAKE_VERSION=$version PENJING_FAKE_SUGGESTIONS=0
# The top bar icon is a stand-in too: it shows nothing and answers --probe with PENJING_FAKE_TRAY (0: a top bar).
export PENJING_TRAY_BIN=$here/fake/penjing-tray
# A throwaway home, so the Backup page shows ~/.config/penjing/setup.toml and nothing personal.
export HOME=$sandbox/home XDG_CONFIG_HOME=$sandbox/home/.config PENJING_CUI_DISK=/
mkdir -p "$XDG_CONFIG_HOME/penjing" "$sandbox/bin"
printf '# fake snapshot\n' > "$XDG_CONFIG_HOME/penjing/setup.toml"
# The welcome shows only on a first start: this home has seen it (PENJING_CUI_WELCOME=1|2|3 shows a step). It has seen
# this version too, else a line about what is new moves the page down. fresh_home KEY=VALUE adds a choice.
fresh_home() {
    printf '%s\n' '[window]' welcomed=1 "seen_version=$version" "$@" > "$XDG_CONFIG_HOME/penjing/window.ini"
}
fresh_home
touch -d '2026-11-14 18:42' "$XDG_CONFIG_HOME/penjing/setup.toml"
printf '#!/bin/sh\necho "$*" >> %s/opened.log\n' "$sandbox" > "$sandbox/bin/xdg-open"
chmod +x "$sandbox/bin/xdg-open"
export PATH=$sandbox/bin:$PATH

# PENJING_SHOTS_MATCH='^(apps|history)-': only the pictures whose name matches (a regular expression).
wanted() { [[ $1 =~ ${PENJING_SHOTS_MATCH:-} ]]; }

# The pointer out of the way: no row lit up, no tooltip. Two moves, as the window sees only a change.
away() {
    xdotool mousemove 4 4 mousemove 2 2
    sleep 0.3
}

# shot NAME WAIT_SECONDS [VAR=VALUE ...]. Each picture has its own state file: a job of the fake engine that outlives
# its window writes there, not into the next picture.
shot() {
    local name=$1 wait=$2
    wanted "$name" || return 0
    shift 2
    env PENJING_FAKE_STATE="$sandbox/$name.json" "$@" "$bin" >/dev/null 2>&1 &
    pid=$!
    sleep "$wait"
    away
    # SIZE=WxH shot ...: the window resized to that (640x560 is the smallest), the picture cut to it.
    if [ -n "${SIZE:-}" ]; then
        win=$(xdotool search --name Penjing | head -1)
        xdotool windowsize "$win" "${SIZE%x*}" "${SIZE#*x}" windowmove "$win" 0 0
        sleep 1
        import -display "$disp" -window root -crop "${SIZE}+0+0" +repage "$out/$name.png"
    else
        # At a large text size the window is smaller than the screen: only the window, not the black around it.
        eval "$(xdotool search --name Penjing getwindowgeometry --shell | grep -E '^(X|Y|WIDTH|HEIGHT)=[0-9]+$')"
        import -display "$disp" -window root -crop "${WIDTH}x$HEIGHT+$X+$Y" +repage "$out/$name.png"
    fi
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    echo "$out/$name.png"
}

# clicked NAME SIZE 'XDOTOOL STEPS' [VAR=VALUE ...]: start the window, make it SIZE (640x560 is the smallest it
# opens at; empty keeps 1120x760), run the steps as a person would, and save the top left corner of that size.
clicked() {
    local name=$1 size=$2 steps=$3
    wanted "$name" || return 0
    shift 3
    env PENJING_FAKE_STATE="$sandbox/$name.json" "$@" "$bin" >/dev/null 2>&1 &
    pid=$!
    sleep 2.5
    away
    if [ -n "$size" ]; then
        xdotool search --name Penjing windowsize "${size%x*}" "${size#*x}"
        sleep 0.8
    fi
    eval "$steps"
    sleep 1
    import -display "$disp" -window root -crop "${size:-${W}x$H}+0+0" +repage "$out/$name.png"
    kill "$pid" 2>/dev/null || true
    wait "$pid" 2>/dev/null || true
    echo "$out/$name.png"
}

# The welcome, its three steps at the smallest size (760x560), light and dark; step 1 large.
welcome_shots() {
    local theme step
    for theme in light dark; do
        for step in 1 2 3; do
            clicked "welcome-$step-$theme" 760x560 'sleep 0.5' CUI_THEME=$theme PENJING_CUI_WELCOME=$step
        done
    done
    # Large, the bonsai beside the text, grown in (it takes about 3.5 seconds): the README's pictures.
    clicked welcome-1-large-light "" 'sleep 4' CUI_THEME=light PENJING_CUI_WELCOME=1
    clicked welcome-1-large-dark "" 'sleep 4' CUI_THEME=dark PENJING_CUI_WELCOME=1
    clicked welcome-3-large-light "" 'sleep 4' CUI_THEME=light PENJING_CUI_WELCOME=3
    clicked welcome-3-large-dark "" 'sleep 4' CUI_THEME=dark PENJING_CUI_WELCOME=3
}
# Down to the switch of the reminders, in the small window.
reminders='xdotool mousemove 380 400 click --repeat 3 --delay 80 5; sleep 0.8; away'
# Preferences > General after choosing Bold text and Larger: the note and Restart now (the choices are written to
# window.ini, so the throwaway home is reset after).
text_prefs_shots() {
    local theme
    for theme in light dark; do
        clicked "preferences-text-$theme" "" 'xdotool mousemove 798 382 click 1; sleep 0.5; xdotool mousemove 704 431 click 1; sleep 0.5; xdotool mousemove 600 700; sleep 0.5' CUI_THEME=$theme PENJING_CUI_PREFS=general
        fresh_home
    done
}
# Preferences > General, scrolled to Top bar: kept in the top bar (light), and a desktop without one (dark).
topbar_shots() {
    fresh_home on_close=tray
    clicked preferences-topbar-light "" 'xdotool mousemove 560 400; sleep 0.3; xdotool click 5 click 5 click 5 click 5; sleep 0.8' CUI_THEME=light PENJING_CUI_PREFS=general
    fresh_home
    clicked preferences-topbar-none-dark "" 'xdotool mousemove 560 400; sleep 0.3; xdotool click 5 click 5 click 5 click 5; sleep 0.8' CUI_THEME=dark PENJING_CUI_PREFS=general PENJING_FAKE_TRAY=2
}
# Preferences > History: the list, and its first entry opened. PENJING_SHOTS_ONLY=history: just those.
history_shots() {
    local theme
    for theme in light dark; do
        shot "history-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_PREFS=history
    done
    clicked history-open-light "" 'xdotool mousemove 565 334 click 1; sleep 0.5; away' CUI_THEME=light PENJING_CUI_PREFS=history
}
if [ "${PENJING_SHOTS_ONLY:-}" = history ]; then
    history_shots
    exit 0
fi
if [ "${PENJING_SHOTS_ONLY:-}" = topbar ]; then
    topbar_shots
    exit 0
fi
if [ "${PENJING_SHOTS_ONLY:-}" = prefs ]; then
    text_prefs_shots
    exit 0
fi

# Text size and bold text: Updates and Preferences at 130% on a 1366x768 screen (the window is cut to the screen
# and fits), and Updates with bold text, light and dark. PENJING_CUI_TEXT and PENJING_CUI_BOLD are never saved.
if [ "${PENJING_SHOTS_ONLY:-}" = text ]; then
    for theme in light dark; do
        shot "updates-largest-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_TEXT=largest
        shot "updates-largest-bold-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_TEXT=largest PENJING_CUI_BOLD=1
        shot "preferences-largest-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_TEXT=largest PENJING_CUI_PREFS=general
        SIZE=1120x760 shot "updates-bold-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_BOLD=1
    done
    exit 0
fi

# The Battery page when another tool sets the charge limit too, and when the system's own setting is on.
battery_shots() {
    shot battery-conflict-light 2.5 CUI_THEME=light PENJING_CUI_PAGE=battery PENJING_FAKE_BATTERY=conflict
    shot battery-system-dark 2.5 CUI_THEME=dark PENJING_CUI_PAGE=battery PENJING_FAKE_BATTERY=system
}
# The narrow window, light and dark: 760 px and 640 px (the smallest; the sidebar shows only icons below 800).
narrow_shots() {
    local theme page
    for theme in light dark; do
        for page in updates apps cleanup health; do
            SIZE=760x560 shot "$page-760-$theme" 4 CUI_THEME=$theme PENJING_CUI_PAGE=$page
            SIZE=640x560 shot "$page-640-$theme" 4 CUI_THEME=$theme PENJING_CUI_PAGE=$page
        done
    done
}
# The lists with search and order (Apps, Cleanup, Storage) and Health, light and dark, and the narrow window.
if [ "${PENJING_SHOTS_ONLY:-}" = lists ]; then
    for theme in light dark; do
        for page in apps cleanup health projects; do
            shot "$page-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_PAGE=$page
        done
        shot "storage-$theme" 5 CUI_THEME=$theme PENJING_CUI_PAGE=storage PENJING_CUI_LOOK=1
    done
    narrow_shots
    SIZE=760x560 shot "projects-760-light" 4 CUI_THEME=light PENJING_CUI_PAGE=projects
    clicked confirm-clean-light 760x560 'xdotool mousemove 330 238 click 1; sleep 0.4; xdotool type 312; sleep 0.6; xdotool mousemove 111 380 click 1; sleep 0.5; xdotool mousemove 232 175 click 1' CUI_THEME=light PENJING_CUI_PAGE=cleanup
    exit 0
fi
# Get apps: the apps their own makers publish, with Install. PENJING_SHOTS_ONLY=get: just those.
get_shots() {
    for theme in light dark; do
        shot "get-$theme" 3.5 CUI_THEME=$theme PENJING_CUI_PAGE=apps PENJING_CUI_GET=1
        SIZE=640x560 shot "get-640-$theme" 4 CUI_THEME=$theme PENJING_CUI_PAGE=apps PENJING_CUI_GET=1
    done
}
# Updates after Update all, with one app that waits. PENJING_SHOTS_ONLY=waits: just those.
waits_shots() {
    local theme
    for theme in light dark; do
        clicked "updates-waits-$theme" "" 'xdotool mousemove 1035 70 click 1; sleep 0.8; xdotool mousemove 710 508 click 1; sleep 6; away' CUI_THEME=$theme PENJING_FAKE_WAITS=1
    done
}
if [ "${PENJING_SHOTS_ONLY:-}" = waits ]; then
    waits_shots
    exit 0
fi
if [ "${PENJING_SHOTS_ONLY:-}" = get ]; then
    get_shots
    exit 0
fi
if [ "${PENJING_SHOTS_ONLY:-}" = battery ]; then
    battery_shots
    exit 0
fi

# PENJING_SHOTS_ONLY=welcome: just those.
if [ "${PENJING_SHOTS_ONLY:-}" = welcome ]; then
    welcome_shots
    # Preferences > General has the colour row.
    shot "preferences-light" 2.5 CUI_THEME=light PENJING_CUI_PREFS=general
    shot "preferences-dark" 2.5 CUI_THEME=dark PENJING_CUI_PREFS=general
    clicked preferences-reminders-light 760x560 "$reminders" CUI_THEME=light PENJING_CUI_PREFS=general
    shot "preferences-violet-dark" 2.5 CUI_THEME=dark PENJING_CUI_PREFS=general PENJING_CUI_ACCENT=violet
    # The window in the other accents (also a choice in the welcome's second step).
    for accent in neutral violet blue amber orange coral rose; do
        shot "updates-$accent-light" 2.5 CUI_THEME=light PENJING_CUI_ACCENT=$accent
    done
    for accent in violet amber rose; do
        shot "updates-$accent-dark" 2.5 CUI_THEME=dark PENJING_CUI_ACCENT=$accent
    done
    # The welcome's second step has the colour row.
    clicked welcome-2-rose-light 760x560 'sleep 0.5' CUI_THEME=light PENJING_CUI_WELCOME=2 PENJING_CUI_ACCENT=rose
    clicked welcome-2-violet-dark 760x560 'sleep 0.5' CUI_THEME=dark PENJING_CUI_WELCOME=2 PENJING_CUI_ACCENT=violet
    # About has the welcome's two buttons.
    shot "about-dark" 2.5 CUI_THEME=dark PENJING_CUI_PREFS=about
    clicked about-newer-light 760x560 'sleep 0.5' PENJING_FAKE_VERSION= CUI_THEME=light PENJING_CUI_PREFS=about PENJING_FAKE_NEWER=1
    exit 0
fi

if [ "${PENJING_SHOTS_ONLY:-}" != clicks ]; then   # clicks: only the clicked-through pictures below
battery_shots
for theme in light dark; do
    for page in updates apps cleanup projects memory startup battery health backup; do
        shot "$page-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_PAGE=$page
    done
    shot "storage-$theme" 5 CUI_THEME=$theme PENJING_CUI_PAGE=storage PENJING_CUI_LOOK=1
    shot "preferences-$theme" 2.5 CUI_THEME=$theme PENJING_CUI_PREFS=general
done
text_prefs_shots
topbar_shots
history_shots
# Cleanup while an older root helper is installed: the line with the command that updates it.
shot cleanup-helper-old-light 3 CUI_THEME=light PENJING_CUI_PAGE=cleanup PENJING_FAKE_HELPER=old
SIZE=640x560 shot cleanup-helper-old-640-dark 4 CUI_THEME=dark PENJING_CUI_PAGE=cleanup PENJING_FAKE_HELPER=old
# Apps: the list, the dialogs built from the dry run (the smallest window too), a Persian name, a refusal.
shot "apps-search-light" 3.5 CUI_THEME=light PENJING_CUI_PAGE=apps
get_shots
narrow_shots
SIZE=760x560 shot "projects-760-light" 4 CUI_THEME=light PENJING_CUI_PAGE=projects
for theme in light dark; do
    shot "uninstall-$theme" 4 CUI_THEME=$theme PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=system:firefox
    SIZE=760x560 shot "uninstall-760-$theme" 4.5 CUI_THEME=$theme PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=system:firefox
done
shot "uninstall-trash-light" 4 CUI_THEME=light PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=penjing:t3code
shot "uninstall-persian-light" 4 CUI_THEME=light PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=flatpak-user:org.example.Yaddasht
shot "uninstall-refused-light" 4 CUI_THEME=light PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=system:gnome-software
shot "sources-light" 2.5 CUI_THEME=light PENJING_CUI_PREFS=sources
shot "about-dark" 2.5 CUI_THEME=dark PENJING_CUI_PREFS=about
shot "add-light" 3 CUI_THEME=light PENJING_CUI_ADD=https://github.com/zellij-org/zellij
shot "add-dark" 3 CUI_THEME=dark PENJING_CUI_ADD=https://github.com/zellij-org/zellij
shot "add-repo-light" 3 CUI_THEME=light PENJING_CUI_ADD=https://anydesk.com/en/downloads/linux
shot "add-repo-dark" 3 CUI_THEME=dark PENJING_CUI_ADD=https://anydesk.com/en/downloads/linux
shot "add-flathub-light" 3 CUI_THEME=light PENJING_CUI_ADD=https://github.com/Riff-Developers/riff
SIZE=760x560 shot "add-flathub-760-light" 4 CUI_THEME=light PENJING_CUI_ADD=https://github.com/Riff-Developers/riff
shot "add-flathub-unverified-dark" 3 CUI_THEME=dark PENJING_CUI_ADD=https://flathub.org/apps/org.videolan.VLC
shot "add-repo-file-light" 3 CUI_THEME=light PENJING_CUI_ADD=/home/user/Downloads/anydesk_8.1.0-1_x86_64.rpm
shot "add-repo-file-dark" 3 CUI_THEME=dark PENJING_CUI_ADD=/home/user/Downloads/anydesk_8.1.0-1_x86_64.rpm
fi

# Clicks, as a person would (coordinates for the 1120x760 window at scale 1): Update all (the question, then
# the live log), then the confirmations for Stop and for emptying the Trash.
env PENJING_FAKE_STATE="$sandbox/clicks.json" CUI_THEME=light "$bin" >/dev/null 2>&1 &
pid=$!
sleep 2.5
xdotool mousemove 997 83 click 1                    # Update all asks first
sleep 0.8
xdotool mousemove 710 477 click 1                   # ... and goes on
sleep 1.3
import -display "$disp" -window root -crop "${W}x$H+0+0" +repage "$out/update-running-light.png"; echo "$out/update-running-light.png"
sleep 3
xdotool mousemove 90 423 click 1                    # Memory
sleep 1
xdotool mousemove 1017 ${STOP_Y:-374} click 1       # Stop on the first app
sleep 1
import -display "$disp" -window root -crop "${W}x$H+0+0" +repage "$out/confirm-stop-light.png"; echo "$out/confirm-stop-light.png"
xdotool key Escape
sleep 0.6
xdotool mousemove 90 247 click 1                    # Cleanup
sleep 0.8
xdotool mousemove 600 175 click 1; sleep 0.4; xdotool type 312; sleep 0.6   # the search leaves only the Trash
xdotool mousemove ${TRASH_X:-340} ${TRASH_Y:-325} click 1   # tick the Trash
sleep 0.4
xdotool mousemove ${CLEAN_X:-975} 93 click 1        # Clean
sleep 1
import -display "$disp" -window root -crop "${W}x$H+0+0" +repage "$out/confirm-trash-light.png"; echo "$out/confirm-trash-light.png"
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

# The log while Update all runs, dark.
clicked updates-log-dark "" 'xdotool mousemove 997 83 click 1; sleep 0.8; xdotool mousemove 710 477 click 1; sleep 0.5; away' CUI_THEME=dark
# Updates that can't be installed yet, each with its reason, as on Ubuntu.
clicked updates-held-light 760x560 'away' CUI_THEME=light PENJING_FAKE_HELD=1

# A package source that is gone, and the question before it is turned off.
clicked updates-gone-light 760x560 'away; xdotool mousemove 480 400; for i in 1 2 3 4 5 6 7 8 9 10 11 12; do xdotool click 5; done; sleep 0.6' CUI_THEME=light PENJING_FAKE_GONE=1

# A project opened: its git state and the ways to open it.
clicked projects-git-light 1120x760 'xdotool mousemove 560 294 click 1; sleep 0.8; away' CUI_THEME=light PENJING_CUI_PAGE=projects "PENJING_CUI_OPEN_IN=VS Code"
# Every package of the system, and a search in its sources.
clicked packages-light 1120x760 'xdotool mousemove 948 83 click 1; sleep 0.8; away' CUI_THEME=light PENJING_CUI_PAGE=apps
clicked packages-search-light 1120x760 'xdotool mousemove 948 83 click 1; sleep 0.8; xdotool mousemove 500 150 click 1; sleep 0.3; xdotool type top; sleep 0.5; xdotool mousemove 990 345 click 1; sleep 1.2; away' CUI_THEME=light PENJING_CUI_PAGE=apps

# The older versions of a package, and what going back to one takes along.
clicked older-light 1120x760 'xdotool mousemove 948 83 click 1; sleep 0.8; xdotool mousemove 954 511 click 1; sleep 1.2; away' CUI_THEME=light PENJING_CUI_PAGE=apps
clicked older-plan-light 1120x760 'xdotool mousemove 948 83 click 1; sleep 0.8; xdotool mousemove 954 511 click 1; sleep 1.2; xdotool mousemove 772 367 click 1; sleep 1.2; away' CUI_THEME=light PENJING_CUI_PAGE=apps

# The question before a change, at 760x560: Update all, one item, a cleanup with the Trash
# ticked (for good), a source's Set up over Preferences, the charge limit, and an app going back to its last version.
clicked confirm-update-light 760x560 'xdotool mousemove 662 82 click 1' CUI_THEME=light
clicked confirm-update-one-light 760x560 'xdotool mousemove 677 212 click 1' CUI_THEME=light
clicked confirm-clean-light 760x560 'xdotool mousemove 330 238 click 1; sleep 0.4; xdotool type 312; sleep 0.6; xdotool mousemove 111 380 click 1; sleep 0.5; xdotool mousemove 232 175 click 1' CUI_THEME=light PENJING_CUI_PAGE=cleanup
clicked confirm-setup-light 760x560 'xdotool mousemove 606 337 click 1' CUI_THEME=light PENJING_CUI_PREFS=sources
clicked confirm-battery-light 760x560 'xdotool mousemove 498 430 click 1; sleep 0.3; xdotool key Left Left Left Left Left; sleep 0.5; xdotool mousemove 677 420 click 1' CUI_THEME=light PENJING_CUI_PAGE=battery
clicked confirm-go-back-light 760x560 'xdotool mousemove 420 400 click --repeat 6 --delay 80 5; sleep 0.8; xdotool mousemove 588 446 click 1' CUI_THEME=light PENJING_CUI_PAGE=apps

# Update reminders: the switch in Preferences, and the quiet line when a newer Penjing was seen (the fake engine
# says so with PENJING_FAKE_NEWER=1).
clicked preferences-reminders-light 760x560 "$reminders" CUI_THEME=light PENJING_CUI_PREFS=general
clicked updates-newer-light 760x560 'sleep 0.5' PENJING_FAKE_VERSION= CUI_THEME=light PENJING_FAKE_NEWER=1
clicked about-newer-light 760x560 'sleep 0.5' PENJING_FAKE_VERSION= CUI_THEME=light PENJING_CUI_PREFS=about PENJING_FAKE_NEWER=1

# Uninstall, as a person would: the dialog, then Remove, with the live log (760x560).
env PENJING_FAKE_STATE="$sandbox/uninstall-running.json" CUI_THEME=light PENJING_CUI_PAGE=apps PENJING_CUI_UNINSTALL=system:firefox "$bin" >/dev/null 2>&1 &
pid=$!
sleep 4
win=$(xdotool search --name Penjing | head -1)
xdotool windowsize "$win" 760 560 windowmove "$win" 0 0
sleep 1.2
xdotool mousemove 593 468 click 1                   # Remove
sleep 2.2
import -display "$disp" -window root -crop 760x560+0+0 +repage "$out/uninstall-running-light.png"; echo "$out/uninstall-running-light.png"
kill "$pid" 2>/dev/null || true
wait "$pid" 2>/dev/null || true

[ "${PENJING_SHOTS_ONLY:-}" = clicks ] || welcome_shots
