<p align="center">
  <img src="ui-cui-rs/assets/app.penjing.Penjing.svg" width="112" alt="Penjing's icon: a small tree in a shallow pot">
</p>

<h1 align="center">Penjing</h1>

<p align="center">
  <b>Updates everything on your Linux laptop, from every source, and looks after it.</b><br>
  One window, one command, and an MCP server your AI agent can use safely.
</p>

<p align="center">
  <a href="https://github.com/avtak/penjing/actions/workflows/ci.yml"><img src="https://github.com/avtak/penjing/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <a href="../../releases"><img src="https://img.shields.io/badge/version-0.4.7-2e7d32" alt="Version 0.4.7"></a>
  <img src="https://img.shields.io/badge/platform-Linux-1f6feb" alt="Linux">
  <a href="LICENSE"><img src="https://img.shields.io/badge/licence-GPL--3.0-555" alt="GPL-3.0 licence"></a>
</p>

<p align="center">
  <a href="#install">Install</a> ·
  <a href="#what-it-does">What it does</a> ·
  <a href="#why-you-can-trust-it">Trust</a> ·
  <a href="#how-it-differs">Compared</a> ·
  <a href="#light-by-design">Light</a> ·
  <a href="#tested-on">Tested on</a> ·
  <a href="#where-it-is-going">Roadmap</a> ·
  <a href="#contributing">Contributing</a>
</p>

https://github.com/user-attachments/assets/e39ed9bf-e01d-4edb-add2-c02cc8291fed

<p align="center">
  The 66-second tour, with music. Also <a href="https://avtak.github.io/penjing/tour.mp4">on its own page</a>.
</p>

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="ui-cui-rs/screenshots/updates-dark.png">
  <img src="ui-cui-rs/screenshots/updates-light.png" alt="Penjing's window: updates waiting, grouped by source">
</picture>

<table>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="ui-cui-rs/screenshots/welcome-1-large-dark.png">
        <img src="ui-cui-rs/screenshots/welcome-1-large-light.png" alt="The welcome on the first start: what Penjing promises, beside a growing bonsai">
      </picture>
      <p align="center"><b>A welcome</b> in three steps, with a bonsai that grows in</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="ui-cui-rs/screenshots/apps-dark.png">
        <img src="ui-cui-rs/screenshots/apps-light.png" alt="Apps: every installed app with its icon, size and an Uninstall button">
      </picture>
      <p align="center"><b>Apps</b> from every source, each with its own icon</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="ui-cui-rs/screenshots/uninstall-dark.png">
        <img src="ui-cui-rs/screenshots/uninstall-light.png" alt="Remove Firefox: the app, the two packages only it used, and its profile folder unticked">
      </picture>
      <p align="center"><b>Uninstall</b> shows what goes first; your data stays unticked</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="ui-cui-rs/screenshots/cleanup-dark.png">
        <img src="ui-cui-rs/screenshots/cleanup-light.png" alt="Cleanup: what is safe to clean is ticked, each item with its size; what to look at first is not ticked">
      </picture>
      <p align="center"><b>Cleanup</b> with sizes first; "Can't undo" is never ticked for you</p>
    </td>
  </tr>
  <tr>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="ui-cui-rs/screenshots/storage-dark.png">
        <img src="ui-cui-rs/screenshots/storage-light.png" alt="Storage: a bar of what fills the disk, then big files, old downloads, old screenshots and copies, each with its size">
      </picture>
      <p align="center"><b>Storage</b> shows what fills your disk, and you choose what goes</p>
    </td>
    <td width="50%">
      <picture>
        <source media="(prefers-color-scheme: dark)" srcset="ui-cui-rs/screenshots/history-dark.png">
        <img src="ui-cui-rs/screenshots/history-light.png" alt="History: every change in plain words, by day, with how it ended and who asked for it">
      </picture>
      <p align="center"><b>History</b> tells every change in plain words, also what an AI agent did</p>
    </td>
  </tr>
</table>

<sub>The pictures show the window with sample data from its test engine, light or dark as your GitHub theme is.</sub>

## Install

### Fedora 44 and 45

From the project's own [COPR repository](https://copr.fedorainfracloud.org/coprs/avtak/penjing/): the package is
signed, and new versions come with your normal system updates.

```bash
sudo dnf copr enable avtak/penjing
sudo dnf install penjing
```

dnf says that COPR is not part of Fedora and asks first. Fedora 45 also asks about packages from another vendor:
`1` is right, as only this repository has Penjing. For 64-bit PCs (x86_64) and ARM (aarch64).

### Ubuntu 24.04 or newer, Debian 12 or newer

From the project's own signed apt repository, so new versions come with your normal system updates. Once:

```bash
sudo install -d /etc/apt/keyrings
sudo curl -fsSL -o /etc/apt/keyrings/penjing.asc https://avtak.github.io/penjing/apt/penjing.asc
echo "deb [arch=$(dpkg --print-architecture) signed-by=/etc/apt/keyrings/penjing.asc] https://avtak.github.io/penjing/apt stable main" | sudo tee /etc/apt/sources.list.d/penjing.list
sudo apt update
sudo apt install penjing
```

The key signs only this repository. Its fingerprint: `B0CF 73EC BFF5 745D 84AD A005 C4CD 7815 F640 2CD3`
(`gpg --show-keys /etc/apt/keyrings/penjing.asc`). No `curl` yet: `sudo apt install curl`. For 64-bit PCs
(x86_64) and ARM (arm64).

### Every other system: pick the file

From the [Releases page](../../releases), download the one file for your system (`x86_64` and `amd64`
in a name: PCs; `aarch64` and `arm64`: ARM, such as a Raspberry Pi 5 or a Snapdragon laptop, little tested so far).
The newest is **0.4.7**.
Download it, and `SHA256SUMS` if you want to check it first: `sha256sum -c --ignore-missing SHA256SUMS`.

| Your system | Download | Install it |
|---|---|---|
| **openSUSE**, or Fedora without COPR | `penjing-<version>-1.x86_64.rpm` | `sudo zypper install --allow-unsigned-rpm ./penjing-*.rpm`<br>Fedora: `sudo dnf install ./penjing-*.rpm` |
| **Ubuntu, Debian** without the repository, and systems based on them | `penjing_<version>_amd64.deb` | `sudo apt install ./penjing_*.deb` |
| **Arch, or anything else**, or just for you without root | `penjing-<version>-x86_64-linux.tar.gz` | `tar -xzf penjing-*.tar.gz`, then `cd` into its folder and run `./install.sh` (it installs in `~/.local`) |

The packages install system-wide in `/usr`, with **Penjing** in your apps menu, and remove cleanly with
`sudo dnf remove penjing` or `sudo apt remove penjing`. The tarball installs for you alone; keep its folder, since
`make uninstall` runs from it. Use one way at a time: a copy in `~/.local` comes first and hides a package.

**Ubuntu 26.04** needs Penjing 0.3.6 or newer: it replaced the tool Penjing updates system packages with.

The files on the Releases page are not signed (the COPR and apt repositories are), so check `SHA256SUMS`. Releases from
0.2.0 on also carry a build provenance attestation, which shows that GitHub's release workflow built the file
from this repository. With the [GitHub CLI](https://cli.github.com):
`gh attestation verify penjing_<version>_amd64.deb --repo avtak/penjing` (or the `.rpm` or tarball you downloaded).

### From source

You need **Rust 1.89 or newer**, a C compiler and the X11 headers:

| Distribution | Command |
|---|---|
| Fedora | `sudo dnf install git make cargo gcc libX11-devel` |
| openSUSE Tumbleweed | `sudo zypper install git make cargo gcc libX11-devel` |
| Arch | `sudo pacman -S git make rust gcc libx11` |
| Ubuntu, Debian | `sudo apt install git build-essential libx11-dev`, then Rust from [rustup.rs](https://rustup.rs) (their packaged Rust is too old) |

Then, as your normal user:

```bash
git clone https://github.com/avtak/penjing.git
cd penjing
make install
```

This builds Penjing and installs it for you alone in `~/.local` (no root): the `penjing` command, the window
`penjing-cui`, and **Penjing** in your apps menu. `~/.local/bin` must be on your `PATH` for the command (it is on
most distributions). For every user instead: `make build`, then `sudo ./install.sh --no-build --prefix /usr/local`.

Penjing needs Python 3.11 or newer, `curl`, `gpg` and `gio`, which the packages bring along. It uses what your system already has: PackageKit (`pkcon`, or `pkgcli` where a distribution ships only that) for system packages, `python3`, and polkit's
`pkexec` for anything that needs root. A source whose tool is missing is shown as "not installed"; Preferences >
Sources can set it up for you.

### Optional: the root helper

Four features need it: the battery charge limit, the cleanup items that need root (package cache, unused packages,
old kernels, logs, crash dumps), adding a vendor's repository, and upgrades on Arch. Everything else works without
it (system updates ask through PackageKit's own password dialog). With the helper, each job is its own named action
in the dialog, and you can choose to allow the battery limit and clearing the package cache without a password (removing
packages, old kernels, logs and crash dumps always asks):

```bash
sudo /usr/share/penjing/helper/install.sh          # installed from a repository, a .rpm or a .deb
sudo ~/.local/share/penjing/helper/install.sh      # installed from the tarball or from source
```

It needs `pkexec`. If it is missing, install the package `pkexec` (Ubuntu, Debian, openSUSE) or `polkit` (Fedora,
Arch). It shows the SHA-256 of each file before installing and asks first. [docs/SAFETY.md](docs/SAFETY.md) lists
exactly what it can do.

## The idea

Penjing (盆景) is the Chinese art of shaping miniature trees, the art bonsai came from: small, patient care that
keeps something healthy for years. That is what this app does for a laptop. It does not replace your package
manager or your software centre; it tends everything around them, carefully, and tells you what it did.

## Why

A Linux laptop gets software from many places, and each has its own updater: the system's package manager,
Flatpak, Snap, `uv`, `pipx`, `npm`, `cargo`, apps downloaded from GitHub or a vendor's site, and firmware.
GNOME Software and Discover cover some of them; the rest are updated by hand, or forgotten. Meanwhile caches,
old kernels, container images, build folders and leftovers from AI coding agents fill the disk, and nobody checks
whether the work on the laptop exists anywhere else.

## How it helps

- **Monday morning:** one list shows what is waiting in every source, and one button updates all of it. Apps you
  have open are left for later, and an update that cannot install yet says why instead of failing quietly.
- **The disk is full:** Cleanup shows what can go and how big it is, marks what cannot be undone, and moves files to
  the Trash rather than deleting them.
- **A new laptop:** one file records what is installed (packages, Flatpaks, Snaps, developer tools, extensions,
  repositories) and sets the new one up the same way.
- **Before something breaks:** Health reads failed services, disk wear, battery health and filesystem errors, and
  Backup finds data and git repositories that exist only on this laptop.
- **Your AI agent:** ask it "what is waiting?" or "what can I clean?". It reads everything, and it asks you before
  every change; the things that cannot be undone are not open to it at all. It can suggest an app it found;
  installing it stays yours.

## What it does

Prefer the terminal? Every section is also a command: `penjing check`, `penjing update`, `penjing clean --dry-run`,
`penjing apps` and the rest ([Using it](#using-it)).

| Section | What you get |
|---|---|
| **Updates** | Every source in one list: system packages (dnf, apt, zypper through PackageKit, or pacman), Flatpak, Snap, uv, pipx, npm, pnpm, Bun, cargo, Homebrew, apps your computer builds itself (lpf, such as Spotify on Fedora), apps from GitHub releases and vendor feeds, firmware (fwupd). One button updates everything; open apps are left alone. New versions of uv, npm, pnpm and Bun packages wait three days first (Preferences changes that). Updates that cannot be installed yet are shown with the reason. **+** adds an app from a link (its GitHub page, its page on Flathub, a download page) or a downloaded `.rpm`, `.deb`, AppImage or `.tar.gz` (an archive when its GitHub release has that very file), puts an app with a window in your app menu, and adds a vendor's official signed repository where one exists (Chrome, VS Code, AnyDesk, Brave, Docker and more, with pinned signing keys). |
| **Apps** | The apps you have, with their own icons: from system packages, Flatpak, Snap, AppImages and apps Penjing installs. **Packages** has everything else of your system: search, install, uninstall, go back to an older version, and see what no source updates any more. Apps your AI agent suggested wait above the list, with the link and who publishes them, for you to install or dismiss. **Get apps** offers over 100 apps that their own makers publish for Linux, AI assistants and coding agents among them (ChatGPT, Claude, Claude Code, Codex, Antigravity), each with Install. Search, and sort by name, biggest first, most used, last used (both from GNOME) or newest first. **Go back** puts an app Penjing unpacked back to the version before its last update. **Uninstall** shows first what would go: the app, and only what removing it newly leaves unused, never other packages that were unused before (an app that would take something the system needs is refused, with the reason); then the files it leaves behind, found by exact names only: settings and caches ticked, your data in them (profiles, messages) unticked. The app goes through your system's password dialog, the leftovers to the Trash, and Penjing checks afterwards that it is really gone. |
| **Cleanup** | What can go, with sizes, age and state (a worktree's session archived, a job finished), searchable and sortable, before anything goes: package caches, unused packages, old kernels, logs, crash dumps, the Trash, unused Flatpak runtimes, tool caches (uv, pnpm, npm, pip), what developer tools left in the temporary folder (which often sits in memory), old container images, build output of projects you have not touched in weeks, leftover git worktrees, installers you already installed, data of removed Flatpak apps, leftovers of removed apps (only when proven gone), broken and duplicate menu entries, AI agents' old working folders. Anything that cannot be undone is unticked and marked "Can't undo". |
| **Storage** | Free space, big and duplicate files in your home folder, old downloads and screenshots, and what each app keeps in hidden folders, searchable and sortable. Files go to the Trash, never straight away. |
| **Projects** | Your projects with their git state (what to push, how far behind, what is not committed), Fetch, and a button to your editor; and the environments each uses (Python, Node, Rust, Conda, container images), and what uses each environment, with the command that brings it back. Read-only. |
| **Memory** | Memory per app, biggest first, with Stop. |
| **Startup** | Apps and background jobs that start when you log in, on or off. |
| **Battery** | Power mode and a charge limit that keeps the battery healthy (where the laptop supports one). Your system's own setting (GNOME's "Preserve Battery Health") comes first, and another tool that also sets the limit (TLP, asusctl and others) is named, so two never fight. |
| **Health** | Read-only checks: failed services, disk wear, battery health, the battery falling while on the charger, start-up time, filesystem errors. |
| **Backup** | A snapshot of what is installed (to set up a new laptop the same way), and a check of what exists only on this laptop: data no backup covers, git repositories with no remote or unpushed commits. |
| **History** (in Preferences) | Every change Penjing made: when, who asked (you in the window, the command line, or an AI agent), and how it ended. |

Everything in the window is also a command (`penjing --help`), and AI agents can use it too (see below).

## Why you can trust it

- **A dry run first, always.** Cleanup lists everything with its size; nothing goes until you choose it.
- **Your work is never removed.** A git worktree goes only if every commit is in the main branch and nothing is
  uncommitted; build output only if git ignores it and the tool can make it again; files go to the Trash.
- **Root only through polkit.** Penjing never uses `sudo`. The optional root helper runs a fixed list of named jobs
  with checked arguments, and each job is its own action in the password dialog.
- **Checked afterwards.** After an update or a cleanup, Penjing looks again rather than trusting an exit code.
- **Nothing removed as a side effect.** An update that would remove a package (Arch replaces packages that way) is
  refused with the reason, and an uninstall that would take more than its plan is stopped before it starts.
- **Signed repositories only**, with the vendor's key checked against a fingerprint pinned in Penjing.
- **Everything is recorded.** The history says what changed, when, and who asked: you, the command line, or an agent.
- **No telemetry, no account.** Penjing talks only to where your software comes from: your distribution's mirrors
  (through PackageKit, or pacman on Arch), Flathub and the other Flatpak remotes you use, the Snap Store (through
  snapd), PyPI (uv, pipx), the npm registry (npm, pnpm and Bun packages), crates.io (cargo tools), Homebrew, the makers of apps lpf builds here, the Linux Vendor
  Firmware Service (LVFS, through fwupd), GitHub and the download pages or feeds of apps you add with **+**, the
  vendors' own update feeds and tool updaters (Claude Code, Bun, Antigravity, Hermes Agent, Codex, Flutter, rustup, Deno, Ollama), the vendors whose
  repositories you add, and a link your AI agent suggests (public web addresses only). **Find sources** (`penjing scan`)
  sends the names of programs installed from a file to GitHub's search, with your `gh` login if you have one, and only
  when you ask. One more call exists, and only if you turn on **update reminders**: once a day it asks GitHub's public
  API for the latest Penjing release (no token, nothing about you), so it can tell you a newer Penjing is out. With
  reminders off, it never makes that call.
- **Free software** under the GPL-3.0: anyone can use, change and share it, and every copy, changed or not, stays
  open and credits its authors. CI checks every change.

What Penjing touches, and exactly what the root helper can do: [docs/SAFETY.md](docs/SAFETY.md).

## How it differs

Penjing works next to these tools, not instead of them. What each is for, and what Penjing does another way:

| Tool | What it is for | What Penjing does another way |
|---|---|---|
| **Topgrade** | One command that runs the update step of every package manager and tool it finds. It knows many more tools than Penjing. | Penjing first lists what is waiting in each source, with versions, and updates from a window or a command. It leaves open apps alone, refuses an update that would remove a package, and looks again afterwards. It also does the cleanup and care below. |
| **GNOME Software**, KDE Discover | Finding, installing and reviewing apps, and updating system packages, Flatpaks and firmware. | Penjing is not a store: you cannot browse apps in it. It adds the sources a software centre leaves out (uv, pipx, npm, Bun, cargo, apps from GitHub and vendor feeds), uninstall with leftovers shown first, and the cleanup and care sections. |
| **BleachBit** | Cleaning caches, logs, browser data and history of many apps, and shredding files. | Penjing's cleanup is narrower and leans on the tools' own commands: package caches, old kernels, containers, build output, git worktrees, leftovers of removed apps. It does not clean browser data or shred files, and files of yours go to the Trash. |

## Light by design

Penjing is small, and it stays out of the way when you are not using it. Measured with Penjing 0.3.5
on a Fedora 45 laptop (19.12.2026), the window on a private X server (Xvfb, 1120x760) with a stand-in engine that only
prints what an action would do, and the real engine's list of 50 apps:

| | Penjing |
|---|---|
| Download | about 2 MB (`.deb`) to 3 MB (`.rpm` or tarball) |
| Installed | about 7.3 MB: the command (3.8 MB), the window (1.9 MB), the top bar icon (0.9 MB), plugins, data and licence texts (0.7 MB) |
| Libraries it needs | the window: the C library, X11 and what X11 needs, 8 in `ldd`'s list; the command: 4 |
| Memory, window open, software drawing | 14 MB on Updates; 18 to 19 MB on Storage; 26 to 27 MB on Apps, with the 50 apps and their icons |
| Memory, window open, default drawing | 99 to 108 MB, on a display with no graphics card (see how it was measured) |
| CPU when idle | 0 to 2 ticks (hundredths of a second) in 30 seconds: the window draws only when something changes |
| First frame on screen | about 0.2 s (0.13 to 0.17 s with software drawing) |

How it was measured, and what "default drawing" means: [docs/DETAILS.md](docs/DETAILS.md#how-light-it-is).

No browser engine, no Electron, no bundled runtime: the window is drawn with [CUI](https://github.com/yappologistic/CUI),
a small C library, and the plugins are short scripts run by the Python and shell every Linux desktop already has.
Nothing runs in the background unless you switch it on: Penjing works when you open it or run a command. The optional
update reminder looks once a day, and the optional top bar icon stays while you use it. For comparison, GNOME Software on the same laptop is a 13.5 MB package whose program has 137
entries in `ldd`'s list (version 51.1, checked 19.12.2026).

## Tested on

| System | Desktop | What was checked |
|---|---|---|
| Fedora 45 | GNOME (Wayland) | Used every day: every section, the window, the root helper, MCP |
| Ubuntu 26.04 | headless VM | Install, a real update, a package installed and one refused that would remove another, the root helper, adding an app, MCP, uninstall, all with `pkgcli` |
| Ubuntu 24.04 | headless VM | Install, a real update, the root helper, adding an app, MCP, uninstall (other unused packages stay) |
| Debian 13 | headless VM | Install, a cleanup through the root helper, adding an app, MCP, uninstall |
| openSUSE Tumbleweed | headless VM | Install, a real update, the root helper, adding an app, MCP, uninstall (also right after a zypper install) |
| Arch | headless VM | Install, a full upgrade through the root helper (one that would replace a package is refused), adding an app from an archive, MCP, uninstall with PackageKit 1.4's `pkgcli` |
| Fedora 45 | KDE Plasma 6.8 (Wayland), at 100% and 150% | The window, and the root helper through KDE's password dialog, in a VM |
| Ubuntu 24.04 | KDE Plasma 5.27 (X11) | The window, and system updates through KDE's password dialog |

The `.rpm` was installed, run and removed on Fedora 45 and openSUSE Tumbleweed, the `.deb` on Debian 12, Debian 13,
Ubuntu 24.04 and 26.04 (on all four also from the apt repository), the COPR package on Fedora 44 and 45, and the tarball on Fedora 45 and Ubuntu 24.04. The VM round is in [`test/vm/`](test/vm/): anyone with KVM can run it. Not verified yet: a real firmware update, and a real ARM laptop. The window was tried at 125% to 300% on test screens and at 150% on KDE. If you run Penjing
somewhere else, an issue saying how it went helps.

**Limits:** Linux only. The window is X11 (it runs through XWayland on Wayland desktops) and draws its own frame. No
screen reader support yet, and the interface is in English only. The battery charge limit needs a laptop whose
kernel driver offers one.

## How it is made

Penjing is made with a lot of help from AI tools, which wrote much of the code. I decide what it does, use it every day on my own
laptop, and answer for its bugs. Every version passes about 500 automatic tests and is tried on seven Linux systems before it is
released ([Tested on](#tested-on)). What it may never do to your computer is written down in [docs/SAFETY.md](docs/SAFETY.md).

## Uninstall

**Remove the root helper first**, if you installed it: `sudo /usr/share/penjing/helper/install.sh --remove` (from the
tarball or source: `sudo ~/.local/share/penjing/helper/install.sh --remove`). Removing the `.deb` or `.rpm` or running
`make uninstall` does not remove it: the helper, its polkit actions and, if you chose it, the no-password rule stay
on the system until you do. It also leaves what it set up before: vendor repositories you added (take them out first
with `penjing repo remove NAME`) and the charge limit's boot service; it lists them. If you turned on
update reminders, turning them off in Preferences first is tidy (`make uninstall` does it for a home install; a
package removed with the reminders on leaves a timer that does nothing without Penjing). Then:

```bash
sudo dnf remove penjing                          # installed from COPR or the .rpm (openSUSE: sudo zypper remove penjing)
sudo dnf copr remove avtak/penjing               # the COPR repository too
sudo apt remove penjing                          # installed from the apt repository or the .deb
sudo rm /etc/apt/sources.list.d/penjing.list /etc/apt/keyrings/penjing.asc   # the apt repository too
make uninstall                                   # tarball or source, from its folder; settings and history stay
make purge                                       # also removes ~/.config/penjing and ~/.local/state/penjing
```

## Using it

Open **Penjing** from your apps. A short welcome shows the first time. The sidebar has every section above except
History; the gear opens Preferences, which holds the style, the password setting, the sources and History.
Preferences also has a daily reminder for when updates are waiting, and a small top bar icon that shows the count
and opens Penjing (both off until you turn them on).
**[How to use Penjing](docs/GUIDE.md)** goes through every section, what its buttons do, and what asks for a
password. Or from a terminal:

```bash
penjing check                 # what is waiting, per source
penjing update                # update everything (asks before system packages; -y to skip asking)
penjing clean --dry-run       # what can be cleaned, and how much
penjing clean journal uv-cache   # clean the items you name
penjing care                  # power mode, charge limit, memory per app, startup
penjing set charge-limit 80
penjing add https://github.com/owner/app           # draft how to keep an app from GitHub updated (saves nothing)
penjing add https://github.com/owner/app --write   # check the draft, then save it (and install the app if it is not installed)
penjing history               # what Penjing changed
penjing --help                # everything
```

## For AI agents (MCP)

Penjing is an [MCP](https://modelcontextprotocol.io) server, so an AI agent such as Claude Code can see what is
waiting, what Cleanup would free, the health and backup checks, what removing an app would take with it, the sources
and the history, and ask for changes for you:

```bash
claude mcp add --scope user penjing -- penjing mcp
```

Your agent can also suggest an app it found online: it gives Penjing the link, and Apps shows it as "Suggested by
your agent", with the link, where updates would come from and who publishes it. You press Install or Dismiss; the
agent installs nothing.

Reading is free. Every change (update, clean, a setting, stopping an app, switching a source, a suggestion) is marked as one,
so your agent asks you before each call, and root steps still show the password dialog. Some things an agent can
never do, because an agent can be talked into things by what it reads: cleanups that cannot be undone or are not
ticked by default, updating a source you switched off, firmware, repositories, installing apps, the password
setting and the reminder switch. The MCP server is the gate: it offers an agent only the tools above, and marks each of its calls as an
agent's, so the engine refuses it those things (and uninstalling, the Trash, restoring a setup) even if a tool were
asked in a roundabout way. Every change an agent makes is in the history.

An agent that can also run shell commands does not have to use MCP. It runs `penjing` as you, and Penjing cannot
tell it from you, so the gate does not apply to it. What still holds: with no terminal to ask on, Penjing updates,
cleans, installs, removes and restores nothing unless the command has `-y` (settings do not ask), and an agent's own shell access is only as safe as the confirmations you
keep on in your agent's client. Give your agent the MCP server, and keep the prompts for shell commands on.
Details: [docs/MCP.md](docs/MCP.md).

## Where it is going

The aim: one careful caretaker for a Linux laptop, current, clean and healthy, that you can trust with root and
that lets AI agents help without being able to do harm.

- **Now, 0.4:** everything above, on Linux only. Every version keeps its own page on the Releases page.
- **Next:** the AUR and openSUSE's Build Service.
- **Later:** interface languages, screen readers and native Wayland for the window, macOS (the engine with a
  Homebrew source), and backing up your files, not only the list of what is installed.

Snap and Flathub are not planned: a sandboxed package cannot manage the host's software.

The full list: [ROADMAP.md](ROADMAP.md).

## Contributing

Penjing grows by sources and checks, and most of them are small. You can help by:

- **Trying it** on your distribution and desktop, and telling us how it went with the **Works on my distro**
  [issue form](../../issues/new/choose) (it asks for `penjing doctor`'s output).
- **Adding a source or a check** as a plugin, in any language that prints JSON ([PLUGINS.md](PLUGINS.md)), or
  asking for one with the **New source or plugin request** form.
- **Adding an app or a vendor's repository** that Penjing should know ([APPS.md](APPS.md)).
- **Running the VM round** on a distribution not in the table above.

How to build, test and send a change: [CONTRIBUTING.md](CONTRIBUTING.md). Using an AI coding agent on Penjing:
[AGENTS.md](AGENTS.md). How we treat each other: [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md).

## Reporting a problem

[Open an issue](../../issues/new/choose) with what happened and the output of `penjing doctor`: your system,
desktop, the tools Penjing uses and their versions, which sources are on, and the last changes that failed. It
names no user, host or home folder; read it before you paste it. A security problem goes privately, as
[SECURITY.md](SECURITY.md) says.

## More

- [docs/DETAILS.md](docs/DETAILS.md): how each part works, in detail
- [docs/SAFETY.md](docs/SAFETY.md): what Penjing touches; the root helper; the threat model
- [docs/MCP.md](docs/MCP.md): the tools agents get, and what they may not do
- [PLUGINS.md](PLUGINS.md): write a plugin for another source or care tool
- [APPS.md](APPS.md): keep an app from GitHub or a vendor's feed updated
- [ui-cui-rs/README.md](ui-cui-rs/README.md): the window
- [ROADMAP.md](ROADMAP.md), [CHANGELOG.md](CHANGELOG.md) and [CONTRIBUTING.md](CONTRIBUTING.md)

## Licence

Penjing is free software under the GPL-3.0-or-later ([LICENSE](LICENSE)). Copyright © 2026 avtak and the Penjing
contributors. You may use it, change it and share it; whatever you share, changed or not, stays under the same
licence, with its source. The name and the logo are not part of the licence: [TRADEMARKS.md](TRADEMARKS.md).

The window is drawn with [CUI](https://github.com/yappologistic/CUI) (MIT), vendored with seven small patches in
`ui-cui-rs/third_party/`. The programs also contain CUI's embedded fonts (Inter and Geist, SIL Open Font License),
the Lucide icons (ISC), Unicode data, stb (public domain or MIT) and Rust crates (mostly MIT or Apache-2.0); their
licence texts are in [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES), which every download and install includes
(`/usr/share/doc/penjing/` for the packages). `tools/notices.py` writes it from Cargo.lock and the vendored CUI.
