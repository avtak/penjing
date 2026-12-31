# What Penjing touches

Penjing updates software and cleans a computer, so it can change a lot. This page says what it changes, how it
asks, and what it never does.

## The rules it keeps

1. **Look first.** Every cleanup is listed with its size before anything goes (`penjing clean --dry-run`, the
   Cleanup page). Updates are listed per source before they install.
2. **Never your work.** Files you made go to the Trash, never straight away. A git worktree is offered only when
   its last commit is in the main branch, every commit its own history points at (its last 500 moves) is kept by a
   branch, tag or remote, nothing is uncommitted, it has no submodules, and its ignored files are build output,
   caches marked as such (`CACHEDIR.TAG`) or copies of the main checkout's. Build output only where git ignores it, the tool can make it again, and nothing
   runs from it.
3. **"Can't undo" is marked.** Anything that cannot be undone (the Trash, worktrees, a container's data, system logs
   and crash dumps, Gradle's old versions, uv's Pythons, temporary files) is unticked and labelled; `penjing clean` without names
   never cleans it, and an agent may not clean it.
4. **Root only through polkit.** Penjing never runs `sudo` and never asks for your password itself. Root steps go
   through PackageKit, snapd, flatpak or fwupd (each asks through polkit), or through Penjing's root helper.
5. **Checked afterwards.** After an update or a cleanup, Penjing looks again; an exit code alone is not proof.
6. **Signed sources.** A vendor repository is added only if its signing key matches the fingerprint pinned in
   Penjing (`repos/vendors.toml`), over https. A downloaded app installed as root (an `.rpm` or `.deb`) needs a
   matching published checksum or a signature the system trusts, unless you chose that very file yourself. One installed into your home folder (an AppImage,
   an archive) is checked against the vendor's published checksum where there is one, and only by its size where
   the vendor publishes none. The apps in **Get apps** (`repos/catalogue.toml`) come from such a repository, the maker's
   releases as Penjing's own manifests name them, the maker's own package on npm, or Flathub where their maker is verified.
   Any other app from Flathub needs its link from you: Penjing shows first whether its maker is verified and what it may use.
   Penjing runs no installer script from the internet; the list is inside Penjing and is checked again before a release.
7. **A record.** Every change is a line in `~/.local/state/penjing/history.jsonl` (`penjing history`).

## Files Penjing writes as you

| Where | What |
|---|---|
| `~/.config/penjing/` | `config.toml` (sources on or off, names you update by hand, whether reminders are on), `window.ini` (style, whether the welcome was shown, and whether the top bar icon stays when the window closes), `apps/` (apps you added), `plugins/` (your own plugins), `setup.toml` (a setup snapshot, when you save one) |
| `~/.local/state/penjing/` | per-plugin state, downloads in progress, the history, `reminder.json` (the updates waiting per source: what the last reminder, `penjing check` or the top bar icon's check saw), `last-check.json` (what the last check found, for the window's start), and `suggestions.json` (apps an agent suggested: at most 10, each kept 14 days) |
| the install prefix (`~/.local` by default) | `bin/penjing`, `bin/penjing-cui`, `bin/penjing-tray`, `share/penjing/`, the launcher and icon, and the reminder's two systemd files (below) |
| `~/.config/systemd/user/timers.target.wants/` | a link to the reminder's timer, only while you have reminders on |
| `~/.config/autostart/app.penjing.Tray.desktop` | starts the top bar icon at login, only while **Start in the top bar at login** is on; removed when it is switched off, when **Quit** is chosen, and by `install.sh --uninstall` for the user who runs it. Removing the .deb, .rpm or AUR package cannot reach each user's home: the entry stays, but its `TryExec` makes the desktop skip it once `penjing-tray` is gone, and you can delete it |
| `~/.local/share/applications/lpf*.desktop` | only where lpf builds an app: copies of lpf's menu entries with `NoDisplay=true`, which hide them from your menu. Each has the line `X-Penjing-Hidden=true`, and only such a file is removed again: by the switch in Preferences, and by `install.sh --uninstall` for the user who runs it. Removing the .deb, .rpm or AUR package cannot reach your home, so turn the switch off before that if you keep lpf, or delete these files |
| `$XDG_RUNTIME_DIR/penjing-tray.lock` | held while the top bar icon runs: one icon per user, and the reminder reads it so as not to repeat the icon's count |
| apps you added | where their manifest says (`~/Applications`, `~/.local/opt/<app>`, or `~/.local/share/<app>` for apps added before 0.3.7); the previous version is kept beside the new one, that of a single program in `~/.local/state/penjing/github-release` |

## The root helper (optional)

`sudo <prefix>/share/penjing/helper/install.sh` installs `/usr/local/libexec/penjing-root`, its polkit actions
(`/usr/share/polkit-1/actions/org.penjing.policy`) and the vendor list (`/usr/local/share/penjing/vendors.toml`),
all owned by root. The installer copies the files to a folder only root can write, shows their SHA-256 sums and
asks before installing. `--remove` takes out the helper, its policy, the no-password rule and the vendor list; what
the helper did before stays, because it belongs to the system now: vendor repositories with their keys (take them out
first with `penjing repo remove NAME`, which needs the helper; `--remove` lists any that are left) and the charge
limit's boot service (`/etc/systemd/system/penjing-battery-limit.service`; set the limit to 100 first, or disable
that service).

The helper runs only these jobs, each its own polkit action, so the dialog says which job is asking:

| Job | What it does, as root |
|---|---|
| `battery-limit N` | sets the charge limit (20 to 100) in the kernel and a small service that sets it again at boot. Never offered while the system's own setting (UPower's charge threshold, GNOME's "Preserve Battery Health") is on: that one sets the limit itself |
| `clean ITEM...` | only the package cache: downloaded packages, fetched again when needed |
| `remove-old ITEM...` | only these items: unused packages, old kernels (Fedora with dnf5; the newest two and the running one stay), logs beyond 200 MB, crash dumps older than 7 days in systemd's own folder, and the package cache when it is cleaned together with them, so the password is asked once; always asks |
| `set-policy` | writes the rule that lets the battery limit and the package cache run without a password, or removes it; changing it always asks |
| `add-repo` / `remove-repo` | adds or removes a vendor repository from the root-owned vendor list, after checking its key; always asks |
| `system-upgrade` | Arch only: `pacman -Syu`, after reading its plan and refusing one that would replace a package; always asks |
| `install NAME...` | Arch only: installs packages for a setup restore; always asks |

**The "no password" setting** (Preferences > General > Security) lets members of `wheel`, `sudo` or `admin`, at the
computer and in an active session, run the battery limit and the package cache cleanup without the password
(the helper's `battery-limit` and `clean` jobs). Anyone who can use your unlocked session as you could then empty
the package cache or change the charge limit. Removing unused packages, old kernels, logs and crash dumps
(`remove-old`), installs and repositories always ask: they cannot be undone, or they are off by default.

## Update reminders (optional, off until you turn them on)

Preferences > General has a switch, "Tell me when updates are waiting". On, it runs `systemctl --user enable
--now penjing-remind.timer`; off, `disable --now`. The timer (`data/systemd/`, installed beside the program: under
`~/.local/share/systemd/user` for a home install, `/usr/lib/systemd/user` for a package) starts
`penjing remind` once a day, mid-morning, or when the laptop is next on. `penjing remind`:

- checks every source that is on (not firmware), with the same plugins as Check again, **never asks for a password** (a plugin gets
  `PENJING_NO_PROMPT=1` and no stdin; the system plugin then does not refresh PackageKit as root and uses what it
  already knows, and a source that cannot answer keeps its last known count), and **changes nothing**: it installs
  and removes nothing, and the history stays empty (turning the switch on or off is recorded, as the change it is);
- sends one desktop notification ("5 updates are waiting") through `notify-send`, or the
  `org.freedesktop.Notifications` D-Bus interface, and opens Penjing if you click it; it does not repeat the same
  count within 12 hours;
- remembers the counts per source, when it looked, and the newest Penjing it saw, in `reminder.json`, and the updates
  it found in `last-check.json`, where the window reads them as it opens.

**Fetch, on the Projects page, runs `git fetch`** in a project, when you press it: over https or ssh, with your own keys and
saved logins, never with a question. It is refused where the repository's own settings name a program for git to start, and
its hooks do not run. Penjing never commits, pulls or pushes. Agents have no tool for it.

**A check also asks the repositories you added** whether they still exist, at most once a day each: the address your package
manager asks, and for a COPR project or a PPA COPR's or Launchpad's own service, which gets the project's name. An address
with a name, a password or a token in it is left out.

**One network call, only with reminders on, at most once a day:** `GET https://api.github.com/repos/avtak/penjing/releases/latest`
(https only, no token, the user agent `penjing`), to learn whether a newer Penjing exists. Like any web request it
shows GitHub your address; it sends nothing else. The answer is used only if it is a release page of this project.
The window shows what the timer last saw (About, and a quiet line on Updates) and never asks the network itself.
An AI agent cannot switch reminders on or off.

## The top bar icon (optional, off until you choose it)

`penjing-tray` is a separate small program (no new libraries: it speaks the few D-Bus messages a StatusNotifierItem
needs itself). It registers one icon with the desktop's `org.kde.StatusNotifierWatcher` on your session bus, owns
the names `app.penjing.Tray` and `org.kde.StatusNotifierItem-<pid>-1`, and answers the menu. It shows the count in
`reminder.json`; when that is older than four hours, or on **Check now**, it runs `penjing remind check`: the
reminder's quiet check (no password, `PENJING_NO_PROMPT=1`, nothing in the history), without a notification and
without the network call above. It changes nothing on the system, starts the window when you click it, and asks
for no permission. An AI agent has no tool for it.

## What uninstall can remove

`penjing uninstall` (the Apps section) removes an app and the files it leaves behind. What it touches:

- **The app, with what the package manager would remove with it.** It first asks the package manager to simulate
  the removal. It goes ahead only when that is the app's own package and the dependencies nothing else uses. It is
  refused, with the reason, when other installed software needs the app, or when the plan contains something the
  system needs: the kernel, systemd, PackageKit, the package manager (dnf, apt, zypper, pacman), the desktop shell
  and login manager, glibc, sudo and polkit, NetworkManager, the boot loader and the like, under each distribution's
  own names (`network-manager`, `xorg-server`, `libsystemd0`). The dependencies it counts are only those that
  removing the app newly orphans: packages that were unused before (apt's auto-remove list, old kernels) are not
  the app's and stay. Penjing gives PackageKit exactly the planned names, never "auto-remove". PackageKit then
  shows its own plan, and Penjing's helper answers its question only when that whole plan, read to the end, holds
  nothing beyond Penjing's. Each package on it must be exactly a planned name, by the longest name the system's
  own records say is installed (planning `gcc` never lets `gcc-13` through). A plan it cannot read, one with
  no package read from it, or one with anything but packages between its header and the question, is answered no.
  The plan needs no root: `apt-get -s`, `dnf --assumeno`, `pacman -Rs --print`, and on openSUSE `rpm -e --test`
  (zypper's own dry run needs root). openSUSE therefore removes only the app's package, and its unused
  dependencies stay. Without PackageKit (Arch has none by default) a system package is not removed: Penjing says
  so and names the package to install, because the root helper has no job that removes packages.
- **Through the system's own tools:** system packages through PackageKit (the password dialog), Flatpak with
  `flatpak uninstall`, snaps with `snap remove`. An AppImage or an app Penjing installed goes to the Trash with its
  older copies, its link and menu entry. A manifest that kept a removed package updated goes to the Trash too.
- **Files it leaves behind, by exact names only:** `~/.config/NAME`, `~/.cache/NAME`, `~/.local/share/NAME`,
  `~/.local/state/NAME`, `~/.var/app/FLATPAK-ID`, `~/snap/NAME`, and a short list of known paths (Firefox's
  `~/.mozilla/firefox`). Never a guess, never a symbolic link, never a folder the desktop shares, never a folder
  another installed app is also named for. Only settings, caches and state named exactly like the app are ticked; its data (profiles, mail, messages) is offered unticked, and so is a `~/.config/NAME` over 5 MB (an app's whole profile can sit there). They go to the Trash,
  where they can be restored.
- **Checked afterwards:** the package is looked for again, the files are looked for again. A failure is said, not hidden.
- **Never an agent:** the engine refuses `uninstall` to an agent. MCP can list apps and show an uninstall's plan
  (its dry run), nothing more.

Nothing else is removed: no other package, no hidden folder that merely looks similar, nothing outside the home folder
except through the package manager's own plan.

## AI agents

`penjing mcp` gives agents reading tools and a few change tools; their client asks you before each change. The
MCP server is the gate: it runs each tool as an agent (`PENJING_CALLER=agent`), and the engine then refuses cleanups
that cannot be undone or are not ticked by default, firmware, sources you switched off, switching care plugins or
the system's packages, the password setting, the waiting period, repositories, installs, setup restores, moving files to the Trash,
clearing caches, uninstalling an app and putting one back to an older version (those are not offered as tools at all). See [MCP.md](MCP.md).

**Suggesting an app.** An agent may put an app on a list for you, by its link (`suggest_app`); installing it is
yours, in Apps. Penjing reads that link itself, and while it does, every connection goes through an address check
in Penjing (a small proxy inside the process that resolves each name and connects only to a public address on port
443): a redirect, a second host or a name that points into your network is refused. So an agent cannot use a link
to make Penjing reach this computer, your router or anything else on your local network. The window shows the link,
the source and its publisher as Penjing found them, never the agent's own words, and without invisible or
direction-changing characters. A suggestion never installs a downloaded system package, and never gives the app a
command name that exists already. The one suggestion that installs as administrator is a vendor Penjing knows: the
card then says "Official signed repository", and Install adds that repository (its key is pinned in Penjing) and
installs the app from it, with your password. Install acts on what the card showed. The app's file
is downloaded at Install and checked like any app's; after that, its update checks go to its source directly, not
through the address check. See [MCP.md](MCP.md).

**What this does not cover.** The mark is set by the caller. An agent with a shell can run `penjing` without it and
is then the same as you to the engine. For that case Penjing keeps one rule: with no terminal to ask on and no `-y`,
a command that updates, cleans, stops an app, moves files to the Trash or clears a cache refuses ("run it in a
terminal, or add -y"). Beyond that, such an agent is bound by the confirmations your own agent client asks for
shell commands. Connect agents through `penjing mcp` and leave those prompts on.

## What Penjing never does

- delete your own files outright (they go to the Trash);
- remove a package as a side effect of an update or install through PackageKit (a plan that would remove,
  replace or downgrade packages is refused; only a kernel update may take the oldest kernel away, as Fedora keeps
  three, and never the running one). Going back to an older version, which you start yourself, changes only the
  packages it showed you. On Arch there is no such plan to ask for, so Penjing reads pacman's
  own plan first, from a private copy of the package lists, and refuses an upgrade that would replace an installed
  package (pacman would swap them without asking); the helper checks it again as root before it upgrades. A
  conflict is not swapped either: pacman stops, because nothing answers its question under `--noconfirm`;
- start a program that a git repository in your home names. The cleanup list, the projects map and the backup
  check read every repository under home, and one may come from someone else (an archive unpacked in Downloads).
  Every git call turns off what a repository's own config or hooks can start: fsmonitor, hooks, the filters it
  defines, signature checks, the pager and any network fetch;
- add a repository that is not signed with a pinned key, or install a download whose published checksum does not match;
- send anything anywhere: no telemetry, no account. It talks only to the sources it updates from, the pages and feeds of an app you add,
  GitHub's public API when you look for an app's source, Flathub's when you add an app from there (it gets the app's ID),
  GitHub and Flathub once for the logos when you open Get apps, the link an agent suggests (public addresses only), and, only with update
  reminders on, once a day to ask GitHub for its own latest release.

Found a way around any of this? Please report it privately (see the repository's security policy) rather than in
a public issue.
