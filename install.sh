#!/usr/bin/env bash
# Installs penjing from this source folder: the engine, the window, the top bar icon, the plugins, the app
# catalogue, the root helper's sources, a launcher and an icon. Copies, not links: the source folder can go afterwards.
#
#   ./install.sh                    build and install for this user (prefix ~/.local, no root)
#   ./install.sh --prefix /usr/local    for every user (run with sudo)
#   ./install.sh --uninstall        remove what an install put there; settings and history stay
#   ./install.sh --purge            remove it and also ~/.config/penjing and ~/.local/state/penjing
#   ./install.sh --no-build         install what is built already (target/release); the ready-built
#                                   download needs no option: it has no sources to build
#
# The root helper (battery limit, cleanup, repositories, Arch upgrades without a terminal) is separate and
# optional: sudo <prefix>/share/penjing/helper/install.sh   (and --remove to take it out).
set -euo pipefail
src="$(cd "$(dirname "$0")" && pwd)"
prefix="${HOME}/.local"; mode=install; build=1
while [ $# -gt 0 ]; do
  case "$1" in
    --prefix) prefix="${2:?--prefix needs a folder}"; shift ;;
    --prefix=*) prefix="${1#*=}" ;;
    --uninstall) mode=uninstall ;;
    --purge) mode=purge ;;
    --no-build) build=0 ;;
    -h|--help) sed -n '2,13p' "$0" | sed 's/^# \{0,1\}//'; exit 0 ;;
    *) echo "Unknown option: $1 (see --help)" >&2; exit 1 ;;
  esac
  shift
done
# The ready-built download (tools/dist.sh) has the programs and no sources: nothing to build.
[ -f "$src/Cargo.toml" ] || build=0
case "$prefix" in /*) ;; *) echo "--prefix must be an absolute path" >&2; exit 1 ;; esac
prefix="${prefix%/}"
[ -n "$prefix" ] || { echo "--prefix / is not a place for penjing; use /usr/local, /usr or ~/.local" >&2; exit 1; }
bin="$prefix/bin"; share="$prefix/share/penjing"
apps="$prefix/share/applications"; icons="$prefix/share/icons/hicolor/scalable/apps"
# Where systemd looks for a user's units: ~/.local/share/systemd/user for a home install, and
# <prefix>/lib/systemd/user for /usr and /usr/local. (A prefix elsewhere is not on systemd's path: the files are
# installed, and `penjing remind on` says the timer is not found.)
if [ "$prefix" = "${HOME:-/nonexistent}/.local" ]; then units="$prefix/share/systemd/user"; else units="$prefix/lib/systemd/user"; fi
id=app.penjing.Penjing
list="$share/installed-files"   # what an install wrote, for --uninstall

refresh_desktop() {
  command -v update-desktop-database >/dev/null && update-desktop-database -q "$apps" 2>/dev/null || true
  command -v gtk-update-icon-cache >/dev/null && gtk-update-icon-cache -q -t "${icons%/scalable/apps}" 2>/dev/null || true
}

uninstall() {
  # A home install may have turned the reminders on for this user: turn them off before the files go.
  if [ "$prefix" = "${HOME:-/nonexistent}/.local" ] && [ -f "$units/penjing-remind.timer" ] && command -v systemctl >/dev/null; then
    systemctl --user disable --now penjing-remind.timer >/dev/null 2>&1 || true
  fi
  # This user's top bar icon: ended, and its login entry removed when it starts this install's copy.
  if [ -x "$bin/penjing-tray" ]; then "$bin/penjing-tray" --quit >/dev/null 2>&1 || true; fi
  # The window writes the program's real path (links resolved); an older entry may name it as installed.
  autostart="${XDG_CONFIG_HOME:-${HOME:-/nonexistent}/.config}/autostart/app.penjing.Tray.desktop"
  real="$(readlink -f -- "$bin/penjing-tray" 2>/dev/null || true)"; real="${real:-$bin/penjing-tray}"
  if [ -f "$autostart" ] && grep -qF -e "Exec=\"$bin/penjing-tray\"" -e "Exec=\"$real\"" "$autostart"; then rm -f -- "$autostart"; fi
  # lpf's icons that Penjing hid from this user's menu (plugins/common_lpf.py) come back: only files with its mark.
  for f in "${XDG_DATA_HOME:-${HOME:-/nonexistent}/.local/share}"/applications/lpf*.desktop; do
    if [ -f "$f" ] && grep -qx 'X-Penjing-Hidden=true' "$f"; then rm -f -- "$f"; fi
  done
  if [ -f "$list" ]; then
    while IFS= read -r f; do
      # Only files under this prefix that an install recorded.
      case "$f" in "$prefix"/*) rm -f -- "$f" ;; esac
    done < "$list"
  else
    rm -f -- "$bin/penjing" "$bin/penjing-cui" "$bin/penjing-tray" "$apps/$id.desktop" "$icons/$id.svg"
  fi
  rm -f -- "$units/penjing-remind.service" "$units/penjing-remind.timer"
  rm -rf -- "${share:?}/plugins" "${share:?}/apps" "${share:?}/helper" "${share:?}/repos"
  rm -f -- "$list" "$share/LICENSE" "$share/LICENSE.CUI" "$share/THIRD-PARTY-NOTICES"
  rmdir "$share" 2>/dev/null || true
  refresh_desktop
  echo "Removed penjing from $prefix."
  if [ -x /usr/local/libexec/penjing-root ]; then
    echo "The root helper is still installed. Remove it with: sudo $src/helper/install.sh --remove"
  fi
}

if [ "$mode" != install ]; then
  uninstall
  if [ "$mode" = purge ] && [ "$(id -u)" = 0 ] && [ -n "${SUDO_USER:-}" ]; then
    # Under sudo, $HOME is root's: the user's settings are not here. Their own --purge removes those.
    echo "Settings and history belong to each user: run ./install.sh --purge as $SUDO_USER (no sudo) to remove theirs."
  elif [ "$mode" = purge ]; then
    cfg="${XDG_CONFIG_HOME:-$HOME/.config}"; case "$cfg" in /*) ;; *) cfg="$HOME/.config" ;; esac
    state="${XDG_STATE_HOME:-$HOME/.local/state}"; case "$state" in /*) ;; *) state="$HOME/.local/state" ;; esac
    # Plugin state always lives under ~/.local/state; the history follows XDG_STATE_HOME. Both go.
    rm -rf -- "${cfg:?}/penjing" "${state:?}/penjing" "${HOME:?}/.local/state/penjing"
    echo "Also removed your settings ($cfg/penjing) and history ($state/penjing)."
  else
    echo "Your settings (~/.config/penjing) and history (~/.local/state/penjing) stay; --purge removes them too."
  fi
  exit 0
fi

# The nearest folder that exists must be writable (a new ~/opt/penjing is fine).
probe="$prefix"; while [ ! -e "$probe" ]; do probe="$(dirname "$probe")"; done
if [ ! -w "$probe" ]; then
  echo "Cannot write to $prefix. For a system-wide prefix: make build, then sudo ./install.sh --no-build --prefix $prefix" >&2; exit 1
fi
for t in cargo cc; do
  [ "$build" = 0 ] || command -v "$t" >/dev/null || { echo "$t is needed to build penjing (see the README: Install)." >&2; exit 1; }
done
if [ "$build" = 1 ]; then
  (cd "$src" && cargo build --release)
  (cd "$src/ui-cui-rs" && cargo build --release)
fi
for f in "$src/target/release/penjing" "$src/target/release/penjing-tray" "$src/ui-cui-rs/target/release/penjing-cui"; do
  [ -x "$f" ] || { echo "$f is not built (run without --no-build)." >&2; exit 1; }
done

mkdir -p "$bin" "$share" "$apps" "$icons" "$units"
written=()
put() {  # mode source destination: copy, replacing a link or file there
  rm -f -- "$3"; install -m "$1" -- "$2" "$3"; written+=("$3")
}
put 755 "$src/target/release/penjing" "$bin/penjing"
put 755 "$src/ui-cui-rs/target/release/penjing-cui" "$bin/penjing-cui"
put 755 "$src/target/release/penjing-tray" "$bin/penjing-tray"   # the top bar icon (Preferences turns it on)
put 644 "$src/ui-cui-rs/assets/$id.svg" "$icons/$id.svg"
# What GNOME Software and KDE Discover read about the app.
mkdir -p "$prefix/share/metainfo"
put 644 "$src/data/$id.metainfo.xml" "$prefix/share/metainfo/$id.metainfo.xml"
put 644 "$src/LICENSE" "$share/LICENSE"
put 644 "$src/ui-cui-rs/third_party/cui/LICENSE" "$share/LICENSE.CUI"   # the window has CUI built in (MIT)
put 644 "$src/THIRD-PARTY-NOTICES" "$share/THIRD-PARTY-NOTICES"   # the licences of CUI's fonts and icons and of the Rust crates
# Plugins, the app catalogue, the helper's sources and the vendor list, as in this folder (no build output).
for d in plugins apps helper repos; do
  rm -rf -- "${share:?}/$d"
  mkdir -p "$share/$d"
  (cd "$src/$d" && find . -type f ! -path '*/__pycache__/*' ! -name '*.pyc' -print0) |
    while IFS= read -r -d '' f; do
      install -D -m "$( [ -x "$src/$d/$f" ] && echo 755 || echo 644 )" -- "$src/$d/$f" "$share/$d/$f"
    done
done

# The reminder's timer and service, with this install's path to `penjing` written in. Installed, never turned on:
# the user switches the reminders on in Preferences (`penjing remind on`).
unit_text() {  # file: its text with the program's path in (quoted for ExecStart, % doubled for systemd)
  local t q p; t="$(cat -- "$1")"
  p="${bin//%/%%}"; q="${p//\\/\\\\}"; q="${q//\"/\\\"}"
  t="${t//@PATH@/"$p/penjing"}"; t="${t//@EXEC@/"$q/penjing"}"
  printf '%s\n' "$t"
}
for u in penjing-remind.service penjing-remind.timer; do
  rm -f -- "$units/$u"; unit_text "$src/data/systemd/$u" > "$units/$u"; chmod 644 "$units/$u"; written+=("$units/$u")
done

# The launcher: written to a new file and renamed over the old one, so a desktop that keeps launchers in memory
# (GNOME Shell) reads it again. It also opens downloaded packages and AppImages (Open With).
tmp="$apps/.$id.desktop.new"
cat > "$tmp" <<DESKTOP
[Desktop Entry]
Type=Application
Name=Penjing
Comment=Update and look after this laptop
Exec=env "PENJING_BIN=$bin/penjing" "$bin/penjing-cui" %u
Icon=$id
Categories=System;PackageManager;
Keywords=update;upgrade;package;flatpak;snap;firmware;cleanup;disk;uninstall;battery;startup;backup;
MimeType=application/x-rpm;application/x-redhat-package-manager;application/vnd.debian.binary-package;application/x-deb;application/vnd.appimage;application/x-iso9660-appimage;
StartupWMClass=$id
Terminal=false
DESKTOP
mv -f -- "$tmp" "$apps/$id.desktop"; written+=("$apps/$id.desktop")
printf '%s\n' "${written[@]}" > "$list"
refresh_desktop

echo "Installed penjing in $prefix: $bin/penjing (the command), $bin/penjing-cui (the window), and Penjing in your apps."
case ":$PATH:" in *":$bin:"*) ;; *) echo "Note: $bin is not on your PATH; add it to use the penjing command." ;; esac
echo "Optional, for the battery limit, cleanup and repositories with one password dialog (or none):"
echo "  sudo $share/helper/install.sh"
