# Penjing in detail

How each part of Penjing works, what it checks and what it leaves alone. The sections follow
[How to use Penjing](GUIDE.md), which says what you see in the window; this page says what happens underneath. The
[README](../README.md) is the short version.

## Where it runs

The window needs only X11 (on Wayland desktops through XWayland) and OpenGL or none: without OpenGL it draws in
software. Building needs a C compiler and the X11 headers.

System packages go through PackageKit on Fedora (dnf), Ubuntu and Debian (apt) and openSUSE (zypper). Arch has its
own plugin, `plugins/pacman` (see Updates). `test/distros/run.sh` checks and updates in podman containers of Ubuntu,
Debian, openSUSE, Arch and Fedora (`run.sh fedora`). Snap is tested against a stand-in there, as snapd cannot run in
a rootless container.

Flatpak, uv, apps from GitHub, firmware, memory, startup and files work on any Linux with systemd. The cleanup
(unused packages, the package cache, old kernels with dnf5) and the root helper's clean job follow the package
manager: dnf, apt, zypper or pacman, checked in the same containers.

## Updates

### System packages

On Fedora, Ubuntu, Debian and openSUSE, PackageKit looks and installs, and the system's password dialog asks. An
update that cannot be installed yet is shown apart, with the reason and what you can do, and has no Update button:
something it needs is in no repository yet, it conflicts with an installed package or would remove one, you put it on
hold or locked it, or Ubuntu gives it out step by step. dnf's own service gives the reason (`dnf_held.py`). On apt,
`apt-get -s`, a simulation, says what installs now (`apt_held.py`), and Update all names just those, so one update that
would remove a package no longer stops the others. zypper tells its reason only to root, so Penjing looks up what the
new version needs and conflicts with (`zypper_held.py`). All three only read. A plan that would remove, replace or downgrade a package is refused as a whole, and the message
names the package and the command that shows the same plan. One removal is part of a normal update: Fedora keeps three
kernels, so a new one takes the oldest away, never the running one, and the drivers built for it.

**All packages** (`packages.py`): `penjing packages` reads the package manager's own lists as they are, without a refresh. Who
chose a package is dnf's reason, apt's manual mark or zypper's `i+`. `packages install NAME` installs as a setup restore
does, and counts only when the system's records have the package afterwards. `penjing uninstall system:NAME` removes any.

**Older versions** (`older.py`, `left.py`): the plan is `dnf downgrade --assumeno` or `apt-get -s install NAME=VERSION`, read
line by line; anything in it but going back refuses it. `go-older` plans anew and hands PackageKit those very packages with
`--allow-downgrade`; if PackageKit's own plan names another one, `pkcon_ask.py` answers no. What rpm or dpkg says afterwards
decides. The versions gone back from are in `~/.local/state/penjing/system-left.json`. When another update needs the newer
version, it comes along, and the update says so. zypper simulates only as root, so openSUSE has no Go back.

**Sources that are gone** (`dead_sources.py`). Each check asks every repository you added for its list, at most once a day,
as the package manager does; your distribution's own are left out. "Not found" (404 or 410) for three days, or a server
name that does not exist while others answer, counts as gone. For a COPR project or a PPA, COPR's and Launchpad's own
service says at once whether it exists. Any other answer counts for nothing, and one good answer starts the count anew.
What it saw is in `~/.local/state/penjing/sources.json`. `penjing repo off ID` switches a repository off through
PackageKit and `penjing repo on ID` on again (dnf); nothing is deleted.
 On Tumbleweed PackageKit always plans the whole system, so one
replaced package holds up every update there; `sudo zypper dup` does them. On openSUSE an update that only another
maker has (Packman) is not listed: the system stays with the maker you have.

On Arch, `plugins/pacman` looks with `checkupdates`. It always installs the whole `pacman -Syu`, through the root
helper's `system-upgrade` job, which always asks for the password. That job first refuses an upgrade whose plan
would replace an installed package. The plan is read from a private copy of the package lists, by the plugin
before the dialog and by the helper again before it upgrades.

### Flatpak, Snap and firmware

Flatpak covers user and system installs. Snap apps have `plugins/snap`; snapd asks through polkit itself. Firmware
comes from fwupd (the Linux Vendor Firmware Service) and has its own button, because a firmware update can need a
restart. Update all never installs firmware.

### Built on this computer (lpf)

A distribution may not hand on every app. For these, RPM Fusion has a builder package, `lpf-NAME`, and lpf makes the package
NAME on your computer from the maker's files. A new builder comes with the system packages; `plugins/lpf` then shows that NAME must
be built again. It reads lpf's files and rpm, and starts lpf only when you press Build: lpf asks in windows of its own, and
Penjing accepts no licence for you. So Update all and the reminder leave it out, and an agent cannot start it. lpf works only for
members of the group `pkg-build`: it offers to add you, and that counts from your next login. An app you built once and
uninstalled is offered again only when a builder is updated; to end that, uninstall its `lpf-NAME` too.

### Developer tools

pipx, npm, pnpm and Bun global packages, and `cargo install` tools (from crates.io's index; an update builds from
source). Homebrew's formulae and casks: `brew` is found in its usual folders too, as an app started
from the menu does not have it on PATH. A Homebrew that belongs to another user is left to that user. An upgrade keeps the old version, and Cleanup offers old versions and, unticked, the
packages nothing needs any more. A pinned formula is shown with the reason and never upgraded. pnpm's global commands need its bin folder on PATH; Penjing adds it, so `pnpm setup` is not needed.

**The waiting period** (Preferences, Updates; 3 days at first, or Off, 1 or 7 days): a new version of a uv tool or an
npm, pnpm or Bun global package is installed only once it has been out that long. A bad release is often pulled or
fixed within days, and a hijacked package is often found in that time. uv waits for the dependencies too
(`--exclude-newer`, which uv keeps in the tool's receipt; Off clears what Penjing set there), and so do npm
(`--min-release-age`) and pnpm (`minimum-release-age`). A package whose newer versions are all too new is offered
once one is old enough. System packages, Flatpaks, firmware and cargo do not wait.
Claude Code, agy, Bun, Hermes Agent, Codex, Flutter, Rust (rustup) and Deno update themselves; Penjing reads each one's newest version from where its own updater gets
it, lists it, and runs the updater only for what is listed (or for one you name whose newest version cannot be read). Claude Code follows its channel (`autoUpdatesChannel`).
Flutter follows its channel (stable or beta), and is left alone when its version is no release, because `flutter upgrade`
drops commits made in it. Deno is updated on its stable channel only. For rustup, its own `check` says what waits, for
every toolchain. Ollama has no updater on Linux: Penjing says when a newer one is out and shows the command of its
installer, which needs root. One that a package manager installed is left to that source. npm in a root-owned folder is refused, with how
to move it into your home folder.

### Not updated by anything

`penjing coverage` names every install that no plugin updates: RPMs and Flatpaks installed from a file, AppImages,
`/opt`, `~/.local/bin`, and Python environments left on an old Python. The window shows them under the updates. It
finds packages installed from a file on each package manager: dnf's `@commandline`, apt's `local`, zypper's
orphaned and pacman's foreign packages.

`penjing scan` (the window: Find sources) looks on GitHub for the source of each. A "same file" match is a release
with the very file you have. "Same name" only matches the name, so check the project before you add it. It uses
your `gh` login or `GITHUB_TOKEN` for read-only calls, if there is one.

Names you update by hand are not named again: the "Updated by hand" button, or `[coverage] known` in
`~/.config/penjing/config.toml`. `penjing coverage --forget NAME` takes one off that list.

### Add an app

`penjing add LINK|FILE` finds where an app's new versions come from (a GitHub or download page, a latest-version
link, an update feed, or a downloaded `.rpm`, `.deb` or AppImage) and drafts its manifest. `--write` saves it and
installs the file if the app is not installed. Manifests are described in [APPS.md](../APPS.md).

A vendor with an official signed repository (`repos/vendors.toml`) gives a repository draft instead. `--write` adds
it (`penjing repo add`): the vendor's key is checked against the fingerprint pinned there, and the app then updates
with System packages.

An app's page on Flathub (`https://flathub.org/apps/ID`, a `.flatpakref` link, or `github.com/flathub/ID`) gives what
Flathub's public API says about it: the maker, the verified mark, version, licence, size, and its sandbox permissions in
words. `--write` asks, then installs it (`flatpak install`) into the installation that has Flathub already. An add-on, a
runtime, an app marked as ended, and one not built for this processor are refused. For a GitHub project that Penjing cannot
install from, it looks in the README for links to Flathub. One link is shown, with a note when the Flathub entry does not
name that project (also by its older name); of two to four, the first whose entry names it. A GitHub link itself never
installs from Flathub: `--write` then only names the command with the Flathub page.

### The last check

Each full `penjing check` keeps its answer in `~/.local/state/penjing/last-check.json`. `penjing check --last --json`
prints it at once, with `checked` (when) and `old`. The window opens with it and checks again only when it is old: after
20 hours, after another version of Penjing wrote it, or when a package, a Flatpak, Penjing's settings or its history
changed since. A check of one source (`-p`) and the quiet checks of the reminder and the top bar icon put their answers
in the place of the old ones; the time stays that of the last full check. A source that failed keeps what it said before.

### One package of many

A package name can fit several packages: for other processors (VS Code's repository), or a source package beside the real
one (COPR). PackageKit's commands then ask which. Penjing updates by the exact package id from PackageKit's own list of
updates. When it is asked all the same, it answers only if exactly one fits this computer's processor and is the version
the package manager would take; otherwise nothing is done (`plugins/system/pkcon_ask.py`).

### Get apps

`penjing get` lists the apps in `repos/catalogue.toml`, which is built into Penjing, and `penjing get ID` installs one, by
the first way that works here: its maker's signed repository, where there is one for this system and the root helper
knows it (`penjing repo add`); its maker's releases as Penjing's own manifest in `apps/` names them (their first install,
through the github-release plugin); its maker's own package on npm (through the npm plugin); else Flathub, where the app
has the "verified" mark (`flatpak install`, for everyone when Flathub is set up
for the system, else for you). A Flatpak source that only calls itself "flathub" is refused. An app counts as installed
when its Flatpak, one of its package names or its name is in `penjing apps`, or one of its commands is on PATH. Afterwards
Penjing looks whether it arrived. A tool its maker installs only with a script (`script = true`) has no Install: the window
opens its page.

## Apps

`penjing apps` lists the apps a person thinks of as apps: those with a visible launcher (a desktop entry that is not
`NoDisplay`). They come from system packages (the owning package found with `rpm -qf`, `dpkg -S` or `pacman -Qo`),
Flatpak (user and system), Snap, AppImages (`~/Applications`, `~/.local/bin`) and the apps Penjing installs (its
manifests).

Each has an id (`system:firefox`, `flatpak:org.gnome.Calculator`, `penjing:t3code`), a name, its source, its
package or app ID, and its size where that is cheap to know. The window sorts them by name, biggest first, most
used, last used (use comes from GNOME) or newest first.

### Icons

Each app's own icon: the desktop entry's `Icon=` in the icon theme (the current theme, then hicolor; a PNG of 48 to
128 px first), Flatpak's exported icons, Snap's own folder, `/usr/share/pixmaps`, then the AppStream caches dnf, apt
and Flatpak keep. Nothing is downloaded.

The window draws PNG and JPEG, not SVG. An SVG is used only when `rsvg-convert` (or GdkPixbuf through python3) can
make a PNG of it, into `~/.cache/penjing/icons/`. With neither, or no icon, the window draws a plain one.

An app Penjing installs brings its icon along: from the menu entry in its archive, from the AppImage (`.DirIcon`), from the best
picture in its folder, else from its project on GitHub (`src/apps/logo.rs`: a square PNG or SVG named like the app, `icon` or
`logo`, never a screenshot or a word mark; for an organisation without one, its picture there, and never a person's). It is kept
as `penjing-ID` in `~/.local/share/icons`, and uninstall takes it.

An app that is not here yet has a picture in Get apps and Add an app as well. `penjing logos` fetches those that are missing,
each once, from the address in `repos/catalogue.toml` or from Flathub, into `~/.cache/penjing/logos/`. The window runs it when
you open Get apps. One that was not found is asked for again after a month.

### Going back to the version before

`penjing go-back` lists the apps that can, and `penjing go-back ID` does it (`src/apps/back.rs`). The copy an update
kept and the install change places, through the same code as an update (`swap::exchange`), so a step that fails puts
the app back where it was. An unpacked app's kept folder is named by its version; for one kept file, `ID.kept` in the
state folder notes the version and the size, and a file that does not fit its note is not offered. `ID.files` lists what
each install brought, for the kept ones too, so a file you saved comes along both ways. Where nobody noted that (a copy
kept by 0.3.12 or older) and both have a file of that name, the newer folder is kept for good and named. `ID.left`
holds the versions you went back from, one a line: `check` marks them `left` and `unsure`. An app that is open is refused, and so is an agent.

### Uninstall: the plan

`penjing uninstall ID --dry-run [--json]` shows what removing an app would do, and `penjing uninstall ID [-y]
[--keep-leftovers | --leftovers PATH,PATH]` does it. The plan comes from the package manager's own simulation
(`dnf remove --assumeno`, `apt-get -s remove`, `pacman -Rs --print`): the app, and the dependencies that removing it
newly leaves unused. On openSUSE zypper gives no plan without root, so `rpm -e --test` says what needs the app, and only
the app's own package goes.

It is refused, with the reason, when something else installed needs the app, or when anything in the plan is a
package the system needs: the kernel, systemd, PackageKit, the package manager, the desktop shell and login
manager, glibc and the like.

### Uninstall: how it goes

A system package goes through PackageKit with the password dialog. `plugins/system/pkcon_remove.py` drives `pkcon`,
or `pkgcli` where a distribution ships only that (Arch, Ubuntu 26.04). It answers PackageKit's one question only
when PackageKit's own plan lists nothing beyond what Penjing planned.

When PackageKit has not seen an app installed a moment ago (as on openSUSE after a zypper install), it refreshes
PackageKit's lists first. A `pkcon` that keeps waiting after the app is gone by the system's own records is stopped
once it has been quiet, and the removal is checked as always.

A Flatpak goes through `flatpak uninstall`, a snap through `snap remove` in a terminal Penjing provides. An AppImage
or an app Penjing installed goes to the Trash: the file, its older copies, its link in `~/.local/bin`, its menu entry
and icons. A manifest that kept a removed package updated goes to the Trash too, or the next update would install
the app again.

### Uninstall: files it leaves behind

They are found only by exact names: `~/.config/NAME`, `~/.cache/NAME`, `~/.local/share/NAME`,
`~/.local/state/NAME`, `~/.var/app/FLATPAK-ID` and `~/snap/NAME`. NAME is the package name, the launcher's file name,
the Flatpak ID (its last part is offered but not ticked) or the snap's name. A short list of known apps keeps its
data elsewhere (Firefox's `~/.mozilla/firefox`, Chrome's `~/.config/google-chrome`, and others in
`src/uninstall.rs`).

Never a fuzzy match, never a link, never a folder the desktop shares (`autostart`, `fonts` ...), and never one that
another installed app is also named for. Each has its size. Only settings, caches and state named exactly like the
app are ticked; a settings folder over 5 MB is shown as data. Data (a browser profile, mail, messages, a library, a
Flatpak's or snap's own folder) is offered unticked.

They go to the Trash (`gio trash`), each checked gone, after the app is checked gone. Every uninstall is a line in
the history. It is refused to an agent: MCP offers only the plan (`uninstall_preview`, the dry run).

## Cleanup

`penjing clean --dry-run` lists what can go, with sizes, before `penjing clean` removes anything. Each item says
whether it needs root, whether it is ticked by default, and whether it can be undone. What is yours goes to the
Trash; what cannot be undone is never ticked by default and is refused to an agent.

### System and packages

Unused packages, the package cache and old kernels (old kernels with dnf5 only). Root, through the helper: clearing the
cache is its clean job, the rest its remove-old job, which always asks for the password. System logs beyond
200 MB, oldest first, and crash dumps older than 7 days, with what keeps crashing: both deleted for good, so never
ticked by default. The Trash, emptied for good and so never ticked either. Thumbnail previews, and Flatpak runtimes
nothing uses.

### Downloads and removed apps

Installers in Downloads whose app is installed at the same or a newer version, by the package's own metadata.
Installer images (unticked). The settings and data of Flatpak apps no longer installed (unticked). All to the
Trash.

Leftovers of removed apps: their cache, settings and data, only when Penjing can prove the app is gone (its own
uninstall, or the package manager's removal log), nothing installed has that name, and nothing touched the folder
for 90 days. Caches are ticked; settings and data are not. Everything goes to the Trash.

App locks: Chrome and the apps built on it (Spotify, Discord, VS Code) keep a lock in their profile that names the computer. When
the app was closed hard and the computer has another name now, the lock looks like another computer's, and some apps close at once
without a word. Offered only when the name in it is not this computer's, nothing answers at its socket, and the home folder is
not on a network drive. The three links go to the Trash; nothing else in the profile is touched (`plugins/common_locks.py`).
Menu entries: an entry whose program is gone (it can hide the system's own), two entries that start the same app,
and dead links in `~/.local/bin`.

### Leftover git worktrees

Agent sessions leave many. One item per repository, never ticked by default, and only worktrees where nothing can
be lost: every commit (including the worktree's own history) is in the main branch; nothing is uncommitted; the
folder is where git expects it; it is not locked; and no process is inside it, such as an open Claude Code session.

Ignored files may only be what a build tool made and marks as its own (cargo's `target`, `node_modules`, a venv, a
cache with a `CACHEDIR.TAG`), Flutter's generated `local.properties`, or exact copies of the main checkout's.
Removal is for good, with git's own `worktree remove` and `branch -d` (never main or master). The rest are named
with why they stay.

### Containers and images

Podman, and docker on this computer. Ticked: old untagged versions of named images that a registry can give again,
and stopped containers with nothing written inside, an image a registry can give again, and no volume.

Unticked: nameless images (a `podman commit` without a name), replaced images built here, other stopped containers
(those with anything written inside go for good) and tagged images no container uses ("can be pulled again from
..." or "built here"). Never volumes or anything running. They are removed with the tools' own `rm` and `rmi`,
exactly what was listed, and checked gone.

### Virtual machine disks

Disks under your home folder (GNOME Boxes, libvirt, any `*.qcow2`), never ticked, with their real and apparent
size and the VM that uses them. They go to the Trash, and only while no program has them open or locked, no running
VM uses them, and no other disk is built on them.

### Build output and tool caches

Build output in projects untouched for 14 days: `target`, `node_modules`, `.dart_tool`, `.venv`, `__pycache__`.
Only what git ignores and what the tool itself wrote, never in a project something runs from or points into. One
unticked item per repository, naming the command that rebuilds it.

Tool caches pruned by the tool's own command: `uv cache prune` and `pnpm store prune`. Their size shows as "up
to", because the tool decides how much goes; after a prune they are left unticked for a week, so a cache that frees
little does not come back ticked each time. Unticked: Gradle versions no project's wrapper names, `pip cache purge`,
`npm cache clean --force`, `go clean -cache` (npm, pip and Go have no prune, so these empty the whole cache).

Temporary files: what Node.js, tsx, Jest, Metro, pnpm, Go and Cargo left in `/tmp`. Fedora, Arch and others hold that
folder in memory, so it takes memory from your programs until the next start. Penjing knows these by name; anything else
there it leaves alone and does not list. Unticked, and never while a program uses them.

After each clean Penjing says how much space it freed, measured on the disk, and how much went to the Trash.

What updaters leave: older app backups and replaced Playwright browsers (to the Trash), and uv Pythons nothing uses.

### Leftovers of AI coding agents

The working folders (`tmp/`) of finished Claude Code background jobs untouched for 30 days, never ticked, since an
agent may have written results there. Claude Code versions older than the three it keeps. Both go to the Trash.
Claude desktop's virtual machine is shown for information only: its disk holds your sessions' work.

## Storage

`penjing files` finds big files (over 100 MB) and copies of the same file in your home folder, leaving hidden
folders out, and the downloads and screenshots older than 30 days. `penjing trash PATH...` moves files to the Trash,
where they can be restored; `penjing trash --old screenshots` (or `downloads`) moves a whole group of old ones.

`penjing appdata` shows what hidden folders (app data and caches) hold, per app. `penjing appdata clear ID` moves one
cache folder to the Trash, for example `.cache/pip`. Only caches can be cleared this way; settings and data go when
you uninstall the app.

## Projects

`penjing projects` maps the git repositories under your home folder and the environments they use, both ways:
Python (venvs, `.python-version`), Node (`.nvmrc`), Rust (`rust-toolchain`), Conda (`environment.yml`) and container
images (compose files). It also follows Jupyter kernels, shebang lines in `~/.local/bin` and your own systemd units.

It reads files only. The only programs it starts are `git` (newest commit, remotes) and `du` under nice (sizes).
Projects deeper than 4 folders or in hidden folders are not looked at, and the walk stops after 20 seconds.

"No link found" is not the same as unused: a bare `python3` in a script, a conda venv or a shell alias cannot be
read from a file. So the map offers nothing for deletion.

## Memory

`penjing care` lists memory per app, biggest first. `penjing stop APP` stops one, for example
`penjing stop 'app:Google Chrome'`. Unsaved work in it may be lost.

## Startup

`penjing care` also lists the apps and background jobs that start when you log in. `penjing set
app:discord.desktop off` keeps an app from starting; your own systemd user services and timers are `job:<unit>`.

## Battery

`penjing care` shows the power mode and the battery charge limit. `penjing set profile power-saver` and `penjing
set charge-limit 80` change them. The limit needs root: the helper's job, or the password dialog.

The system's own charge setting comes first. While UPower's charge threshold is on (GNOME's "Preserve Battery
Health"), Penjing shows its limit and refuses to set another.

Penjing names every other tool that sets the limit too: TLP, asusctl, auto-cpufreq, a udev rule, a second start-up
service, or a boot unit that no longer agrees with the live limit. Two tools that both set it take turns, and the
limit is whichever wrote last.

## Health

`penjing checks` looks without changing anything: failed services, disk wear, battery health, start-up time (each
part and the slowest services), and filesystem errors in this start's log. It also says whether the battery fell
while on the charger in the last 24 hours, from UPower's history over D-Bus.

It says what it looked at, never that you are safe.

## Backup

### What exists only here

The backup checks (also in `penjing checks`) look for a backup tool that runs, git repositories with no remote or
with unpushed commits, and big data that git ignores. `~/.config/penjing/backup-ignore` quiets folders and local
branches you keep only here on purpose, one per line; a check shortened this way says so.

### Setup snapshot

`penjing setup save` records what is installed into `~/.config/penjing/setup.toml` (or a file you name): the system
packages you chose (dnf, apt, zypper or pacman; not their dependencies), Flatpak apps and their remotes, Snaps, uv,
pipx, npm, pnpm, Bun and cargo tools, your own app manifests, the GNOME Shell extensions that are on, and extra
repositories (dnf repo files, apt sources and PPAs: their addresses only, never credentials).

On a new laptop, `penjing setup restore FILE --dry-run` shows what would be installed, and what is skipped and why
(another distribution's package manager, installed already, not in this machine's repositories). Without
`--dry-run` it installs (system packages through PackageKit, never sudo; everything else with each tool's own
command) and then checks that each item really arrived.

Extra repositories are only listed: add the ones you want first, since each asks you to trust its key. The window's
Backup section has Save snapshot; restoring stays on the command line. `test/distros/setup-test.sh` does the round
trip in podman (Ubuntu, Fedora, openSUSE).

## Preferences

Preferences > General holds the style, the colour, text size, update reminders, the top bar icon, and the password
setting (Security). The password setting lets the battery limit and clearing the package cache run without the dialog; removing
unused packages, old kernels, logs and crash dumps always asks. It needs the
root helper, installed once with `penjing helper`'s command; changing the setting asks for the password once.

Preferences > Sources switches sources on or off (`penjing enable ID`, `penjing disable ID`). `penjing setup-source
ID` installs what a source needs (snapd for Snap, say), with the password dialog.

### History

Every change Penjing makes (an update, a cleanup, a setting, a stopped app, a repository, a source set up) is one
line in `~/.local/state/penjing/history.jsonl`. It records when, who asked (the window, the command line, or an
agent through `penjing mcp`), the command, how it ended, and what the plugins reported.

Reading never writes there. `penjing history` shows it; so does Preferences > History. A change that never finished
(killed, closed) shows as unfinished.

## Update reminders

`penjing remind on` turns on a systemd user timer that runs `penjing remind` once a day. It looks at every source
that is on, but not at firmware, and, if updates are waiting, sends one desktop notification (`notify-send`, or the freedesktop API through
`gdbus`). It installs nothing, never asks for a password, and does not write to the history; the switch itself does.

With reminders on, it also asks GitHub's public API once a day for the latest Penjing release, without a token.
With reminders off, Penjing never makes that call. `penjing remind status` says whether it is on and what it last
saw.

## The top bar icon

`penjing-tray` is Penjing's icon in the top bar: a StatusNotifierItem with a dbusmenu, in a process of its own (the
window is not kept hidden). Preferences > General > Top bar starts it ("Keep in the top bar") and can add a login
entry (`~/.config/autostart/app.penjing.Tray.desktop`, which runs `penjing-tray --login`: it waits up to two minutes
for the top bar). It shows the count in `~/.local/state/penjing/reminder.json`, which `penjing remind`, `penjing
check` and `penjing remind check` write; when the count is over four hours old, or on Check now, it runs `penjing
remind check` (the reminder's quiet check, without a notification or the GitHub call). One runs per user (a lock in
`$XDG_RUNTIME_DIR`, and the bus name `app.penjing.Tray`); while it runs, `penjing remind` notifies only when more
updates are waiting than it last said. `penjing-tray --probe` exits 0 when the session has a StatusNotifierWatcher
and 2 when not (stock GNOME); `--quit` ends a running one. It speaks the D-Bus protocol itself, with the standard
library only, and stays at about 3 MB.

## The optional root helper

`penjing helper` says whether the root helper is installed and prints the command that installs it. The helper
runs a fixed list of named jobs with checked arguments, each its own polkit action. What it can do, and what it
refuses: [SAFETY.md](SAFETY.md).

## For AI agents

`penjing mcp` serves Penjing over the Model Context Protocol (stdio). An agent can read what is waiting, what
Cleanup would free, the sources and the history, and ask for changes. Claude Code: `claude mcp add penjing --
penjing mcp`.

Reading tools are marked read-only. The change tools (`update`, `clean`, `set`, `stop_app`, `set_source`, `suggest_app`) are not,
so the agent's client asks you before each one, and root steps still show the password dialog unless you turned it
off. Arguments are checked against each tool's schema. Every change an agent makes is in the history as "agent".

`penjing mcp` marks every call as an agent's (`PENJING_CALLER=agent`), and the engine refuses those calls what an
agent can be talked into by what it reads. Cleanup items that cannot be undone or are never ticked by default (the
Trash, worktrees, unused packages, old kernels). Updating a source the user switched off, or firmware. Switching care
plugins or the system's own packages. The password setting, the waiting period and the reminder
switch.

Not offered at all: repositories, installing tools or apps, restoring a setup, moving files to the Trash, clearing
a cache, putting an app back to an older version, uninstalling an app, and installing or dismissing a suggestion. An agent that runs shell commands is not marked and acts as the user. What holds
for every caller: an update, a cleanup, an install or a removal with no terminal to ask on and no `-y` is refused. Details: [MCP.md](MCP.md).

## Plugins

Each source or care tool is a folder in `plugins/<id>/`: a `plugin.toml` and a program in any language that prints
JSON. The contract: [PLUGINS.md](../PLUGINS.md).

## The window

`ui-cui-rs/` is the window: Rust driving [CUI](https://github.com/yappologistic/CUI), a small C library compiled
in (no GTK or Qt). It runs the engine for everything (`penjing check --json`, `plugins --json`, `update`, `enable`,
`disable` ...) and changes nothing itself. `PENJING_BIN` names the engine (default: `penjing` on `PATH`).

`make install` (the root `install.sh`) builds and installs it with the engine, and writes the Penjing launcher,
which also opens downloaded `.rpm`, `.deb` and AppImage files. Building needs the X11 headers (`libX11-devel` or
`libx11-dev`). Details: [ui-cui-rs/README.md](../ui-cui-rs/README.md).

### How light it is

The README's numbers were measured with Penjing 0.3.5 on a Fedora 45 laptop on 19.12.2026. The window ran on a private X server (Xvfb,
1120x760) with a throwaway home folder and a stand-in engine that only prints what an action would do, given the
real engine's list of 50 apps.

The window was left alone for 25 seconds, then its resident memory was read from `/proc/PID/status` (`VmRSS`). The
CPU is the change in its user and system time over the next 30 seconds. Three runs each; the memory is the lowest
to the highest run.

"Software drawing" is `CUI_RENDERER=software`. "Default" is how you start it: the window first tries OpenGL. An Xvfb
display has no graphics card, so there OpenGL means Mesa's software renderer (llvmpipe), which brings its own
threads and buffers: that is the 99 to 108 MB (31 to 41 MB of it private to Penjing). On a laptop with a graphics card the default was not measured.

The first frame is the time from the start until the first picture of the window is drawn and saved
(`CUI_SCREENSHOT_FRAMES=1`), seven runs each: 196 to 229 ms by default, 128 to 167 ms with software drawing.
[ui-cui-rs/README.md](../ui-cui-rs/README.md) has older numbers beside the first C prototype's. The installed size is
what `install.sh` puts in an empty folder (7,259,362 bytes). GNOME Software, for comparison, was counted the same way on the same laptop
(19.12.2026, version 51.1): its package is 13.5 MB (`rpm -q --qf '%{SIZE}' gnome-software`), and its program has 137 entries in
`ldd`'s list.
