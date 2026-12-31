# Plugin contract, version 1

A plugin is a folder with a `plugin.toml` and one executable. penjing runs the executable with a subcommand and reads JSON from its stdout. Any language works.

## plugin.toml

```toml
contract = 1                  # this document's version
id = "flatpak"                # unique, lowercase, also the folder name
name = "Flatpak apps"         # shown to the user
kind = "packages"             # "packages" or "care"
exec = "flatpak.sh"           # path relative to the folder
order = 20                    # lower runs first; system packages are 10
needs = ["flatpak"]           # commands that must exist, or the plugin is skipped ("a|b": one of them)
subcommands = ["list", "check", "update"]   # what it answers; others are never called
critical = false              # true: if this plugin fails, `update` stops before the next one (system packages)
manual = false                # true: `penjing update` only checks it; `update -p <id>` installs (firmware)

[source]                      # optional, for kind "packages": what the window's Sources page shows
tool = "flatpak"              # the command whose --version is shown; "" for none; default: the first of needs
version_line = "fwupd"        # optional: read the version only from the first line containing this
from = "Flathub"              # where its updates come from, in words
setup = { dnf = ["flatpak"], apt = ["flatpak"], zypper = ["flatpak"] }
                              # what `penjing setup-source ID` installs when the plugin is skipped
                              # (through PackageKit, with the password dialog); a package manager not
                              # listed gets no Set up button. Check each name in that distribution first.
setup_note = "Log out and back in."   # shown after setting it up
```

## Subcommands

stdout carries exactly one JSON object. Progress and tool output go to stderr, and penjing passes stderr to the user's terminal. Exit 0 means the JSON is valid. Any other exit is a failure, and stderr says why.

| Subcommand | stdout |
|---|---|
| `detect` | `{"present": true}` if this machine uses the source. Optional: without it, `needs` decides |
| `list` | `{"items": [{"id", "name", "version", "covers"}]}`. `covers` (optional): package names and paths this item updates, so `penjing coverage` does not name them (an RPM name, an AppImage path, a command in `~/.local/bin`). The self-update plugin also gives `homepage`, where each tool is installed from: a setup snapshot keeps names and pages |
| `check` | `{"updates": [{"id", "name", "installed", "available"}]}`. `installed` may be `null`. `"unsure": true` (optional): a different version that may not be newer; shown, but "Update all" skips it. `"left": true` beside it (optional): the version the user went back from. `"held": [{"id", "name", "installed", "available", "reason", "next"}]` (optional): updates the package manager knows of that cannot be installed yet, with why; shown without an Update button, never installed (the system plugin: `dnf_held.py`, `apt_held.py` and `zypper_held.py` in `plugins/system`). `next` (optional): a sentence on what the user can do; without it, that it installs once what it waits for is there. `"sources": [{"id", "name", "url", "since", "reason", "packages", "off"}]` (optional): package sources that are gone, with what is installed from them (`dead_sources.py`); `off`: `source-off ID` can switch it off. `"errors": [{"id", "name", "error"}]` (optional): items whose newest version could not be looked up (a feed that moved or did not answer); the window shows "Couldn't check NAME" on the source's card, never "up to date". `check --json` adds `appstream` (the app's software-centre ID, from the distribution's catalogue or the Flatpak ID) and `homepage` where penjing knows them (`src/info.rs`); plugins need not |
| `update [<id>...]` | Updates the named items, or all of them without ids. `{"updated": [ids], "failed": [{"id", "error"}], "notes": [text]}`. `"waiting": [{"id", "name", "reason"}]` (optional): not updated now, and nothing is wrong (its own updater said "later"); the update as a whole still ends well |
| `remove <id>` | `{"removed": [ids]}` |
| `running <id>` | `{"running": true}` if the app is open, so penjing will not replace it |
| `clean --dry-run` | `{"items": [{"id", "name", "bytes", "detail", "root", "permanent"}]}`. Changes nothing. `bytes` may be null when the plugin cannot know; `root`: needs the password; `permanent`: cannot be undone (the Trash); `summary` (optional): one plain line of 80 characters or fewer, what it is and why it can go, no long paths or hashes (the window shows it beside the name; `detail` sits behind "More"); `advice`, `from`, `lose`, `back` (optional): the four plain lines the window shows first under "More": what to do ("Clean it.", "Keep it."), where it comes from (the project or app, if known), what is lost, and how to get it back; short sentences without tool words, only what the plugin knows, and "Penjing can't tell" where it does not (`detail` then sits behind "Technical details"); `modified` (optional): integer Unix seconds of its last change, only where the plugin knows it, never guessed; `status` (optional): 24 characters or fewer for a state the user wants to see ("Session archived", "Job finished"), only where known; `holds` (optional): integer bytes the item's folder holds now, given where `bytes` is null because the tool has no dry run (a clean frees at most this; the window shows "up to" and leaves it out of the total); `status_tone` (optional): `ok` (settled: green), `warn` (may still be in use: yellow) or `info` (blue), the colour of that state; `"info": true`: shown for information only (big, but not safe to offer: the window draws no checkbox, the engine never cleans it and refuses it by name, and its size is not counted in what can go) |
| `clean [ID...]` | `{"cleaned": [ID], "failed": [{"id", "error"}]}`. No IDs: everything the dry run lists. Ask for the password once for all root items (one `pkexec` call) |
| `status` | care plugins: `{"settings": [{"id", "name", "value", "options"` or `"min", "max", "step", "unit", "note"}]}`, or `{"settings": [], "note"}` when the machine has nothing to set. A `true`/`false` value is an on/off switch (`set ID on|off`). An optional `"group"` title and `"description"` give the plugin its own group in the window |
| `status` (a list) | care plugins that list running things: `{"group", "description", "items": [{"id", "name", "bytes", "detail", "stop": true}]}`; the window shows a size and a Stop button per item |
| `status` (checks) | care plugins with `checks = true` in plugin.toml: `{"group", "description", "checks": [{"id", "name", "state", "detail"}]}`, `state` one of `ok`, `warn`, `bad`, `unknown`. Read-only. `penjing checks [-p ID] [--json]` runs them; `penjing care` leaves them out, as they take seconds. Plain words, few rows; `ok` says what was looked at, never that all is safe |
| `stop ID` | care plugins: stop that item; `{"ok": true, "notes": [...]}` after checking it is gone. `penjing stop ID` asks first on a terminal unless `-y` |
| `scan` | the files plugin: `{"root", "files", "seconds", "big": [{"path", "bytes", "modified"}], "dups": [{"bytes", "paths": [{"path", "modified", "project"}]}]}` |
| `trash PATH...` | the files plugin: move to the Trash; `{"trashed": [...], "failed": [{"path", "error"}]}` |
| `sizes` | the app-data plugin: `{"root", "seconds", "folders", "total", "apps": [{"id", "name", "bytes", "clearable", "folders": [{"id", "path", "bytes", "kind", "clear", "hint"}]}]}`; a running total on stderr |
| `clear ID` | the app-data plugin: move one cache folder (ID `.cache/NAME` or `.var/app/APP/cache`) to the Trash; `{"ok": true, "notes": [...]}` |
| `set ID VALUE` | care plugins: `{"ok": true, "notes": [...]}`; check the value really changed before saying so |

| `snapshot` | package plugins, optional: `{"items": [ID], "manager", "sources": [{"name", "url", "kind", "detail"}]}`. What the user chose (not dependencies), as IDs `restore` can install again. Leave out what cannot be fetched again by name (a package from a file, a tool from git or a path). `manager` (dnf, apt, zypper, pacman): restored only where the same one runs. `sources`: extra repositories or remotes, URLs only, never credentials |
| `restore --dry-run ID...` | `{"install": [ID], "have": [ID], "skipped": [{"id", "reason"}], "manager"}`: each ID in exactly one list. `have`: installed already. Installs nothing; may refresh package lists |
| `packages`, `search TEXT` | the system plugin: every installed package, and what the repositories have (`packages.py` says the fields). Reads only |
| `older NAME [VERSION]`, `go-older NAME VERSION` | the system plugin (dnf, apt): the older versions the sources have, or what going back to one would change (`older.py`), and doing it: `{"back": [...], "failed": [NAME]}` |
| `source-off ID`, `source-on ID` | the system plugin (dnf): switch one repository off or on; `{"ok": true}` only when dnf says so afterwards |
| `restore ID...` | Installs the IDs: `{"installed": [ID], "have": [ID], "failed": [{"id", "error"}], "notes": [text]}` (`have`, optional: installed already). Check each one afterwards; penjing checks again with a dry run, and an ID not in `have` then failed, whatever the plugin said |

`notes` holds lines the user must read after an update, for example "Reboot recommended" or "Restart T3 Code".

## Environment

penjing sets these for every call:

| Variable | Meaning |
|---|---|
| `PENJING_CONTRACT` | `1` |
| `PENJING_YES` | `1` if the user passed `-y`; the plugin then asks no questions |
| `PENJING_BIN` | the `penjing` that calls, for a plugin that needs the engine again |
| `PENJING_STATE` | a folder the plugin may write, `$XDG_STATE_HOME/penjing/<id>` (`~/.local/state/penjing/<id>` by default) |
| `PENJING_NO_PROMPT` | `1` when `penjing remind` runs the plugin's `check` in the background: it must not ask for a password or a refresh as root, and use what is known; it has no stdin, and its messages are dropped. `0` otherwise |

## Python plugins with little code

`plugins/common_dev.py` gives a plugin the whole contract from three functions: `installed()` ->
`{id: version}`, `pending()` -> `{id: (installed, newest)}`, `upgrade(ids)`, and optionally `covers()`.
It runs the before-and-after check itself. `plugins/pipx`, `npm`, `pnpm`, `bun` and `cargo` use it.

## Checking that an update worked

Do not trust a tool's exit code alone. `pkcon` returned 0 when PackageKit did not answer and for a package
name that does not exist (Ubuntu, 16.11.2026). `plugins/system` therefore lists what is waiting before and
after: a name asked for that was not waiting, or is still waiting after, goes into `failed`, as does an
error line from the tool.

`plugins/system` calls `pkcon`, or `pkgcli` where a distribution ships only that (Ubuntu 26.04). pkgcli's lists are read
from its `--json`, an update names the package id from that list (for a name that fits several packages it would ask
which one and wait), and `install` and `remove` get `--no-autoremove`.

## Setup snapshots

`penjing setup save [FILE]` asks every package plugin that answers `snapshot` and `restore`, and writes one TOML file
(default `~/.config/penjing/setup.toml`): a `[[packages]]` table per plugin (`plugin`, `manager`, `items`,
`[[packages.sources]]`), and `[[apps]]` with each manifest from `~/.config/penjing/apps` as written. `penjing setup
restore FILE --dry-run` asks each plugin's `restore --dry-run` and prints what would be installed, what is installed
already, and what is skipped with the reason: a section another package manager recorded (dnf on an apt system), a
plugin whose tool is missing (unless the system packages above install it: then a real restore asks again after
them), a name not in this machine's repositories. A real restore asks once, installs section by section, then runs the
dry run again: only an item now in `have` counts as installed.

Plugins with `restore`: `system` (PackageKit: `pkcon resolve` for what the repositories have; PackageKit's own
simulation first, and a name whose install would remove a package is refused, as apt would drop
`systemd-timesyncd` for `chrony` (Ubuntu container, 17.11.2026); then `pkcon install -y`, and `rpm -q` or
`dpkg-query` per name; one name PackageKit cannot place fails its transaction, so missing ones are tried alone, up
to 50 and not after a closed password dialog; pkcon runs with `LC_ALL=C`, as its words are translated), `pacman` (the root helper's `install` job: `pacman -S --needed`, no `-y`; always asks), `flatpak`
(`system/flathub/org.gnome.Calculator`: the installation, remote and app; Flathub is added the usual way if missing,
other remotes are listed for the user to add), `snap` (`NAME` or `NAME:classic`), `uv`, `pipx`, `npm`, `pnpm`, `bun`, `cargo`, `brew` (`NAME` or `cask:NAME`, from Homebrew's own lists only)
(registry names only), and `gnome-extensions` (an installed extension is turned on; another is installed by GNOME
Shell's own dialog from extensions.gnome.org). Repositories and remotes are recorded with their URL only (no
`user:password@`, and of a query only `repo`, `arch` and the like; a URL that still holds an `@` is left out) and
are never added by penjing: each asks the user to trust its signing key. A token inside the path itself (some
private repositories) cannot be told apart: look at the file before you share it. App manifests are written back
to `~/.config/penjing/apps` and installed by the github-release plugin. The dry run runs nothing a manifest names
(its `version_cmd` or `updater`): it looks for the app's files and packages only, and prints the commands penjing
will run from then on, and where the app goes (its path, version file and command): only to a place for apps in the
home folder, never over a hidden file; an `updater` manifest's command is never run by the restore itself. Every ID is checked
before it is passed on (no leading `-`, no spaces or shell characters; a `/` only in npm's `@scope/name`, since npm
and bun read `user/repo` as GitHub). Without a terminal to ask on, a restore installs only with `-y`. Still: a
snapshot can name any package and app, so restore your own snapshots, not one from someone else.

## Root

A plugin never stores or reads a password. For a root step it calls `pkexec`, and polkit (the system's password dialog) asks the user. User-level sources need no root.

**The root helper** (`helper/`, installed once with `sudo helper/install.sh`, which shows the SHA-256 of its files (the helper, its polkit actions, the vendor catalogue) and asks `[y/N]` (`--yes` for scripts); `--remove` takes it out) runs a fixed list of root jobs with checked arguments: `battery-limit N`, `clean ITEM...` (`pkg-cache`), `remove-old ITEM...` (`autoremove`, `old-kernels`, `journal`, `coredumps`), `set-policy JOB=yes|ask`, on Arch `system-upgrade` (`pacman -Syu`) and `install NAME...` (`pacman -S --needed`, for a setup restore), and `add-repo` and `remove-repo` (below, "Vendor repositories"). The installs and the repositories always ask, and `set-policy` cannot list them. Each job is its own polkit action (`org.penjing.*`, matched on the helper path and its first argument), so a rule can lift the password for exactly these jobs: Preferences > General > Security > Ask for the password (one switch for all of them), or `penjing set password no`. That writes `/etc/polkit-1/rules.d/50-penjing.rules` (admins in `wheel`, `sudo` or `admin`, at this computer, in an active session). Changing the choice always asks. The rule is safe only because the installed copy is root-owned: after editing `helper/penjing-root`, run the install again. Root jobs go only through the installed, root-owned helper, whose dialog names the job; without it the battery and cleanup plugins say how to install it. There is no `pkexec /bin/sh -c` fallback: a dialog that only says "run /bin/sh" teaches people to approve anything (safety review, 16.11.2026). Cleanup items may carry `"default": false` (unused packages, old kernels): unticked in the window, and `penjing clean` without names skips them, as it skips `permanent` ones.

## Vendor repositories

Some vendors publish an official, signed package repository for Linux (AnyDesk, Google Chrome, VS Code, Edge,
Brave, Tailscale, Docker CE, Signal, Spotify, 1Password, Sublime Text). `repos/vendors.toml` lists them: per vendor
the links that identify it, the package, and per package manager (dnf, apt, zypper) the exact repository, the
signing key's https address and the full fingerprint of every key in that file, each with the source it was
verified from. `penjing add LINK` gives a `{"repo": {...}}` draft when the link is a vendor's (matched locally,
nothing fetched), and so does `penjing add FILE` for a downloaded `.rpm` or `.deb` whose package name (`rpm -qp`,
`dpkg-deb -f`, header only, nothing in it runs) is a vendor's package, or whose URL/Homepage field is a vendor's link.
For a file, the draft also carries the file's manifest (`toml`, `file`): the window offers "Add repository and
install" first and "Install this file only" second; on a terminal, `--file-only` drafts just the file.
`penjing repo list` and `penjing repo add ID` / `penjing repo remove ID` do the rest. The app then
updates with System packages, like any package.

`penjing repo add ID`:
1. If a repository file not written by penjing already has the same address (the vendor's own), nothing is added,
   and the app is installed through it, but only if that entry checks signatures (dnf `gpgcheck=1`; zypper not
   `gpgcheck=0`; apt not `[trusted=yes]`, `allow-insecure`, `Trusted: yes`). An entry with checks off is refused:
   penjing neither installs through it nor adds a second copy beside it.
2. Downloads the key over https only into `~/.local/state/penjing/repos/key-<random>/` (mode 700), and refuses it
   unless it holds exactly the pinned primary keys (a key more, a key fewer, another key, a secret key, or a revoked
   or expired primary key: stop).
3. Downloads the repository's signed metadata (`repodata/repomd.xml` and `.asc`, or `InRelease`) and checks it with
   `gpgv` against exactly those keys.
4. `pkexec penjing-root add-repo ID URL FPR[,FPR...] KEYFILE`, then checks the repository file is there.
5. `pkcon refresh` and `pkcon install PACKAGE` through `plugins/system/pkcon_ask.py` (which refuses a plan that
   removes packages), then `rpm -q` or `dpkg-query`: the installed version is the proof, not an exit code. Then where
   it came from (dnf's `from_repo`, `apt-cache policy`, zypper's installed mark in the repository): only then does
   penjing say "installed from its official repository"; a package of that name from another repository is named.
6. Some vendors' packages write their own repository file when installed (Chrome and Edge do, under another
   address). On apt, two sources for one address with different keyrings stop apt altogether ("Conflicting values
   set for option Signed-By"), so when that happens penjing removes its own copy (`remove-repo`, asking again).

**`add-repo ID URL FPR[,FPR...] KEYFILE`** (polkit `org.penjing.add-repo`, `auth_admin`, always asks):
- Arguments: the id matches `[a-z0-9-]+`; the URL is https (`^https://host/path`, `$` only for dnf's variables);
  the fingerprints are full (40 hex); the key file is `<home of PKEXEC_UID>/.local/state/penjing/repos/key-<16 hex>/key`,
  its real path (no links), a plain file of the calling user's. It is read once, as the calling user (`setpriv`, so a
  path swapped after the checks opens nothing the user could not; at most 256 KB and 10 seconds), into a folder under
  `/run` only root can enter; only that copy is used, and its content is never shown.
- The vendor must be in the helper's own catalogue, `/usr/local/share/penjing/vendors.toml` (root-owned, not
  writable by others; `helper/install.sh` installs it from `repos/vendors.toml`). The URL must be that vendor's
  address there for this package manager and system (`{codename}` from `/etc/os-release`), the fingerprints exactly
  its pins, the machine one of its architectures. A vendor penjing does not list cannot be added through the helper,
  whatever the caller passes. After changing `repos/vendors.toml`, run `sudo helper/install.sh` again.
- The key copy must hold exactly the pinned keys (`gpg --show-keys`, in a throwaway `GNUPGHOME`; a secret key, or a
  revoked or expired primary key, fails); only those keys are exported from it (`--export FPR!`), and the export is
  checked again.
- It writes one fixed format, never a string through a shell:
  dnf: `/etc/yum.repos.d/penjing-ID.repo` (`gpgcheck=1`, `repo_gpgcheck=1` unless the catalogue says `0`,
  `gpgkey=file:///etc/pki/rpm-gpg/penjing-ID.asc`), and the keys imported into rpm (`rpm --import`, one armored block
  per key); apt: `/etc/apt/sources.list.d/penjing-ID.sources` (deb822: URIs, Suites, Components, Architectures,
  `Signed-By: /etc/apt/keyrings/penjing-ID.gpg`, a keyring of only the pinned keys); zypper: the keys imported into
  rpm, then `zypper -n addrepo --refresh --gpgcheck-strict URL penjing-ID` (metadata and packages both signed; `-n`: an
  unknown key is refused, never trusted).
- Check after: the package manager reads only the new repository (`dnf makecache --repo`, `apt-get update` with
  only that source list, `zypper refresh -r`) and the package must be listed in it (`dnf repoquery`, `apt-cache
  madison`, `zypper search -r`). `dnf makecache` exits 0 even when it skipped the repository over a signature it could
  not read (Sublime's two-signature `repomd.xml.asc`, Fedora 45), so the listing is the proof. On any failure
  everything written is taken out again, including keys rpm took because of it.
- A key rpm did not have before is recorded in `/var/lib/penjing/rpm-keys/FINGERPRINT`. Keys are matched by their full
  fingerprint, also on rpm 4, which names them by 8 hex digits (the key is read back from rpm and compared).
- The helper runs with `umask 022` and `LC_ALL=C`, whatever the caller's.

**`remove-repo ID`** (polkit `org.penjing.remove-repo`, `auth_admin`, always asks): removes only penjing's own
files for that id (`penjing-ID.repo`, `penjing-ID.sources`, `penjing-ID.gpg`, `penjing-ID.asc`, zypper's
`penjing-ID`), and the rpm keys add-repo imported for it, unless another penjing repository still uses them
(VS Code and Edge share Microsoft's key), or a repository file not written by penjing names the same server (the
vendor's own, which Chrome or Edge write when installed). Then checks that none of them is left. Installed packages stay.

Needs `gpg` (Fedora: gnupg2, Ubuntu: gpg, openSUSE: gpg2) and `setpriv` (util-linux), which desktops have.
Not done: the polkit dialog cannot name the vendor (pkexec shows the action's fixed message), and a vendor repository
may offer any package name to later updates (no `includepkgs`), as when it is added by hand.

## Language

penjing runs every plugin with `LC_ALL=C.UTF-8` (and no `LANGUAGE`), so the tools a plugin calls answer in
English, whatever the desktop's language: plugins may parse their output by its words.

## Where penjing finds plugins

In this order; the first folder with a given `id` wins:

1. `$PENJING_PLUGIN_PATH` (colon-separated)
2. `~/.config/penjing/plugins` (your own; an install never touches it)
3. penjing's own: `<prefix>/share/penjing/plugins` next to an installed one (`/usr` for a package, `~/.local` for
   `./install.sh`), or `plugins/` of the checkout when it runs from that checkout's `target/` (development). Two
   penjings on one computer do not share theirs. A penjing with neither looks in `/usr/local/share` and `/usr/share`

A plugin that hides another of the same `id` (yours replacing a shipped one, say) is said so: `penjing plugins` ends
with a "Note:" line for each (`--json`: a `shadowed` list), and `penjing doctor` has a "note:" line under the sources.
Nothing is hidden silently, because a plugin of yours runs with the same rights as penjing's own.

## On and off

`~/.config/penjing/config.toml`:

```toml
disabled = ["fwupd"]
```

`penjing enable <id>` and `penjing disable <id>` edit this list.

## Care plugins

`kind = "care"`: settings, cleanup and checks, not updates (`plugins/power`, `plugins/battery`, `plugins/passwords`, `plugins/update-wait`, `plugins/system-clean`, `plugins/startup`, `plugins/memory`, `plugins/files`, `plugins/app-data`, `plugins/worktrees`, `plugins/downloads`, `plugins/flatpak-leftovers`, `plugins/containers`, `plugins/vm-disks`, `plugins/build-output`, `plugins/tool-caches`, `plugins/temp-files`, `plugins/old-versions`, `plugins/agent-leftovers`, `plugins/app-leftovers`, `plugins/menu-entries`, `plugins/health`, `plugins/backup-check`, `plugins/projects`).

A care plugin's `status` may add `"warnings": [{"title", "detail"}]` (things the person should know about these
settings: the battery plugin names other tools that set the charge limit), and a setting may carry `"locked": "why"`
when the system sets it itself: the window then shows the reason instead of a control, and `set` should refuse.
The engine never cleans without a dry run first: `penjing clean` shows the list, and items marked `permanent`
are cleaned only when named (`penjing clean trash`); the window leaves them unticked and asks once more.
`plugins/memory` reads each app's systemd scope (`app.slice`, sub-cgroups included, as Chrome puts tabs there): anon + shmem,
file cache left out. Scopes are merged by the app's `.desktop` name; terminal tabs are named by what runs in them; the
user's own services are listed too; the desktop's own parts and penjing's own scope are not. Stop is `systemctl --user stop`.
`plugins/system-clean` items follow the package manager: `autoremove` (dnf, apt, pacman orphans; none on openSUSE, which has no safe equivalent), `pkg-cache` (`dnf clean all`, `apt-get clean`, `zypper -n clean`, `paccache -rk2`), `old-kernels` (Fedora only; Ubuntu's autoremove and openSUSE's purge-kernels cover theirs). `coredumps`: systemd-coredump's crash dumps in `/var/lib/systemd/coredump` older than 7 days, with what keeps
crashing (`coredumpctl list --json=short`, crashes per program over 30 days) in its detail. The helper's job removes
only regular files directly in that folder named by systemd's own pattern (`core.COMM.UID.BOOTID.PID.USEC`, then
`.zst`, `.xz` or `.lz4`), with `find -P -xdev`, and only while the folder is root's own and writable by root alone;
its in-progress files (`.#core...`), links, folders and other names stay; it checks none is left after. Deleted for
good, like the logs (`journal`): both items are `permanent` and unticked, cleaned only when named, never by an agent.
While the installed helper is older than the coredumps job, the item's detail gives the install command, and it is
never sent to the old helper (which would refuse the whole call over an item it does not know).
`plugins/downloads` looks at the files directly in the XDG download folder (`xdg-user-dir DOWNLOAD`; not when that is
home itself; not subfolders, links, hidden files or another user's files). An installer counts only when its package
is installed at the same or a newer version, read from the package's own metadata, never the file name (only headers
are read, through `/proc/self/fd/N` of the file opened without following links, since rpm expands `*?[]` in a
path itself; nothing in the file runs): `.rpm` by `rpm -qp` against `rpm -q` (same name and architecture or noarch,
rpm's version order; source packages never), `.deb` by `dpkg-deb -f` against `dpkg-query` (`ii`) and `dpkg
--compare-versions`, a `.flatpak` bundle by the ref and commit inside it (read with GLib, PyGObject) against `flatpak
info` in the user and system installations (the same commit, or an installed commit at least as new, by the commit's
own time in that installation's repository), and an `.AppImage` only when one of penjing's app manifests (kind
`appimage`) installs that app elsewhere as the very same file (SHA-256): an AppImage has no version penjing can read
without running it, so another download of the same app stays. They form one item, ticked, every file named; its id
(`installers-<hash>`) stands for exactly those files, and clean refuses it when the set changed since (a file came,
went or changed). ISO images (by content, `CD001`) are one item each, unticked: "a disc image, usually an installer;
keep it if you still need it". Everything is judged again at clean time, moved to the Trash (`gio trash`) only if it is still the file the survey saw, and checked gone.
`plugins/flatpak-leftovers` offers each `~/.var/app/<ID>` folder (a real folder with an app ID for a name, not a link:
Flatpak links an old ID to a renamed app's folder) whose app no installation has (`flatpak list --app`, read again at
clean time; when it fails, or inside a toolbox or distrobox container (`/run/.containerenv`, `/.dockerenv`), whose
system installation is not the host's, nothing is offered), one item each, unticked, to the Trash, refused while a process of the
user's works or has a file open in it. A package plugin's `list` names only what it can update: packages installed from a file are left out, or `penjing coverage` would count them as covered.
`plugins/files` (`penjing files`, `penjing trash`) looks at the user's own files under home: over 100 MB, and duplicates
over 1 MB (same size, first 64 KB, last 64 KB, then the whole file). Hidden folders (app data) and build folders are
skipped, and trash refuses links, folders and anything hidden or outside home. Files go to the Trash, never deleted.
It also lists what is older than 30 days in the download folder (files and whole folders) and the screenshots: age is the
later of mtime and ctime, as when a file was last opened cannot be told (any search reads it). Left out: a folder with a
`.git` inside or anything newer in it, and whatever a menu entry, a command in `~/.local/bin`, a start file, a user
service or the wallpaper setting names. Such a folder is the one kind `trash` takes, judged again at that moment.
`trash-old ID UNTIL` (`penjing trash --old screenshots`) moves a whole group, nothing newer than the list's `until`.
`plugins/app-data` (`penjing appdata`, `penjing appdata clear ID`) sizes the hidden folders in home per app: each folder in
`~/.cache`, `~/.config`, `~/.local/share`, each Flatpak app's folders in `~/.var/app`, and every other hidden folder. One
`du -sx` under nice and idle I/O, no links followed, mount points left out; apps over 100 MB are listed, named from
Flatpak ids, `.desktop` files and a short list. Clear is for caches only (`~/.cache/NAME`, `~/.var/app/APP/cache`): to the
Trash, never deleted, and refused while a process of the user's has a file open in it, runs under the app's name, or
the app's scope or Flatpak instance runs. Settings and data are shown read-only: removing the app frees them.
`plugins/containers` (rootless podman, and docker when the user can reach a local daemon; a remote podman service, docker
context or `DOCKER_HOST` is not looked at; podman-docker is not counted twice; docker's items are never ticked, as its
daemon is shared by all users). Untagged images no container uses, with their unnamed parents whose every child goes
too, as up to three items per tool: those that once had a name (podman's name history, `<hash>-tmp` build names left
out: older versions a newer build replaced) that a registry can give again (a registry name and a digest from a pull),
ticked; the same built here (`localhost/`, no digest), unticked and `permanent`; those that never had a name (a
nameless `commit`, `load`, `import`, which may be the only copy of a container's state), unticked and `permanent`. Both remove exactly that list by ID, leaves
first (`rmi`, never `image prune`, never `--force`). Stopped containers one each (`rm`, never `--force` or
`--volumes`) is for good, so: ticked only with nothing written inside (size known and 0), an image a registry can give
again, no volume (an anonymous one would be left with nothing pointing to it) and no systemd unit, compose,
devcontainer or kind label; any written byte, an unknown size or an image built here: unticked and `permanent`; the id
changes with that, so a container that wrote data after the list is refused. Toolbox, distrobox and
pod containers are not listed. Tagged images no container refers to (podman's build containers included) and no image
is built on, one each, unticked (`rmi` by name, each name checked to still point at the image): "can be pulled again
from REGISTRY", or built here (`localhost/`), `permanent`. Never volumes. Sizes: the layers only those images use
(podman's overlay layer sizes, else `system df -v`'s UNIQUE SIZE), "up to" the full size in the detail. `clean` judges
again without the sizes, and checks with `image exists`/`container exists`: a tool that cannot say is a failure.
`plugins/vm-disks` lists VM disks under home, one each, unticked: every disk file in GNOME Boxes' folders (also the
Flatpak's) and libvirt's `~/.local/share/libvirt/images`, and `*.qcow2` (or a qcow2 `*.qcow`/`*.img`) up to 4 folders
deep, caches, the Trash, container storage and other mounts left out. The detail gives allocated and apparent size,
how big a qcow2 may grow, the last change, the VM using it (virsh `domblklist` for the user session and, read only,
`qemu:///system`, where installed; the domain files of libvirt's user session and Flatpak Boxes), its backing file and
internal snapshots. Kept, not listed: a disk another disk is built on (qcow2 headers of any owner up to 8 folders deep,
caches included, under the usual disk names; path, `file:` and `json:` backing strings; libvirt's `<backingStore>`), a
disk a process of the user's has open or mapped or any process locks (`/proc/locks`: QEMU locks its disks, also as
another user), a disk of a running VM. To the Trash with `gio trash`, judged again first, then checked gone and in the
Trash. Compaction (`qemu-img convert`) is not offered: not tested.
`plugins/build-output`, `plugins/tool-caches` and `plugins/old-versions` share `plugins/care_common.py` (what runs
where, what points where, mount points from `/proc/self/mountinfo`, sizes, `gio trash`, JSON with undecodable file
names made safe). Each judges again right before acting, and an item's ID is made from exactly what it removes, so a
list that changed since the dry run removes nothing. Nothing that has a mount point at or below it is removed (a bind
mount on the same disk is invisible to `du -x` and `rm --one-file-system`).
`plugins/build-output`: generated folders in git repositories under home (main checkouts, 4 deep): `target` (Cargo.toml,
CACHEDIR.TAG), `node_modules` (package.json and a lockfile), `.dart_tool` and Flutter's `build` (pubspec.yaml), `.venv`/`venv`
(pyvenv.cfg; a lockfile, or pyproject.toml or requirements*.txt with a note that versions may differ) and `__pycache__`.
Only what the tool wrote: `target` holds only cargo's folders and, in each profile, binaries, libraries and `.d` files
(not criterion's baselines, not a database a program wrote next to itself); a venv holds only files an installed
package's RECORD lists, `.pyc` and the venv's scaffolding, with `bin/activate` unchanged since the venv was made. Only
folders `git check-ignore` reports and git tracks nothing in, with no repository inside; only in repositories with
no file change or deletion, commit, checkout, index change, build into the folder or linked-worktree activity for 14
days, and no worktree link into the folder; where no process works (folder, program, mapped or open file, path
argument, relative ones resolved against the process's folder) and nothing points in: every folder on PATH,
`~/.local/bin`, launchers, autostart, user and system services, global node packages (npm, nvm, fnm, volta, mise, bun),
Jupyter kernels, native-messaging hosts, shell and git config, Claude's MCP servers and hooks (not its list of projects),
config files under `~/.config` (not editors' recent lists or history), running containers' mounts, the crontab.
Penjing itself runs from `~/dev/penjing/target`, so that is kept. One item per repository over 10 MB, unticked, naming
each folder and the command that makes it again; processes and references are looked at again right before each
repository, and each folder is checked again right before `rm -rf --one-file-system`.
`plugins/tool-caches`: `pnpm store prune` (bytes `null`: the tool decides; the size before and after goes to stderr) and,
unticked, `npm cache clean --force`, which empties the whole cache, never while that tool runs (a node tool's title `npm install x`, `python -m pip`). Unticked: Gradle version
folders (`caches/<ver>`, `wrapper/dists/gradle-<ver>-*`) older than the newest version a `gradle-wrapper.properties` under
home names (linked folders followed), named by none, not a `gradle` command's or sdkman's version, unused for 30 days,
never while Gradle runs; `pip cache purge`; `go clean -cache`.
`plugins/temp-files`: what known programs left in `$TMPDIR` or `/tmp` (`node-compile-cache`, `v8-compile-cache-UID`, `tsx-UID`,
`jest_UID`, `metro-cache`, `.pnpm-store`, `go-build*`, `cargo-install*`), one unticked item per program over 10 MB, permanent.
Only a real folder of this user with no mount inside and no process that works in it or has a file of it open; pnpm's, Go's
and Cargo's also only while that tool does not run and after an hour without a change. Anything else there is not shown.
`plugins/old-versions`: older backups github-release left for apps a manifest installs into `~/.local/opt` or `~/.local/share`
(`<app>.bak-<version>-<stamp>`; the copy `go-back` takes stays, and what is newer; an older one once the current install has run since the newest,
remembered in the state folder, or after 7 days; never without a current install or while one runs from it), and
Playwright revisions of its own browser names (never a profile folder like `mcp-chrome-*`) that a newer, completely
installed revision replaced and that no Playwright still names (the store's `.links`, and playwright-core in projects and
venvs under home; without `.links` nothing goes), both to the Trash; and, unticked, uv-managed Pythons no venv under home
(pyvenv.cfg, `bin/python`; linked folders followed), `~/.local/bin` link, `.python-version` or process uses, through
`uv python uninstall`.
`plugins/startup` lists what starts at login: XDG autostart apps (`app:<file>.desktop`; a system entry is switched off
by a user copy with `Hidden=true`, which switching on deletes) and the user's own systemd user units with an `[Install]`
section (`job:<unit>`, `systemctl --user enable|disable --now`). GNOME's own parts (`NoDisplay=true`) are left out.
`plugins/app-locks` offers dead locks of Chrome-based apps from when the computer had another name (`plugins/common_locks.py`, which the
health check uses too).

`plugins/menu-entries` offers broken and duplicate app-menu entries in the user's own folders (`~/.local/share/applications`,
`~/.config/autostart`) and dead links in `~/.local/bin`; system folders are only read. A broken entry (its Exec or TryExec
program missing, or a Flatpak app not installed) is ticked and says when it hides a system entry of the same name. A
duplicate (two visible entries starting the same program with the same arguments) is unticked, and only the user's file
is offered, a `penjing-*` one first. Hidden or NoDisplay entries whose program exists are never offered, and what cannot
be judged (`sh -c` and the like) is left alone. All to the Trash; `clean` judges again first.

`plugins/app-leftovers` offers the cache, settings and data folders (`~/.cache`, `~/.config`, `~/.local/share`, `~/snap`,
known hidden folders) of apps proven gone: named by Penjing's own uninstall history, by a removal in the dnf, dpkg or
pacman log a user can read, or a snap that is not installed; installed under no source (packages, Flatpak, Snap, desktop
entries, PATH); not on a list of shared names; nothing inside open or changed for 90 days or since the removal; no
link, mount or `.git`. An unreadable package list means nothing is offered. Caches are ticked, settings and data
unticked, all to the Trash; `clean` checks every rule again. Folders whose app cannot be proven gone appear only as one
information row, when they add up to over 100 MB.

`plugins/projects` answers `repos` (the git state of each project) and `fetch [PATH...]` (asks their servers, over https and ssh only, and never for a repository whose own settings name a program: `repos.py`), and `map`: the git repositories under home (depth 4, 20 s budget) and the environments each
uses (a venv and the Python it was built on, `.python-version`, `.nvmrc`, `.tool-versions`, `rust-toolchain`,
`environment.yml`, compose images, Gradle), and back the other way: each shared Python, Node, Rust toolchain or Conda
environment with the projects, Jupyter kernels, `~/.local/bin` scripts and user services that name it, whether it is the
default, and the one command that brings it back. Read from files only, never run; "no link found" is not "unused".
`penjing projects` prints it.

`plugins/backup-check` reads `~/.config/penjing/backup-ignore`: one folder per line (its repositories and ignored data
are not counted) or `FOLDER:BRANCH-GLOB` (those local branches are not counted as unpushed); a check shortened that
way says so.

`plugins/agent-leftovers` acts only on the layouts it was checked against (18.11.2026) and keeps anything else.
Claude Code background jobs (`~/.claude/jobs/<8 hex>/`: `state.json`, `timeline.jsonl`, `tmp/`, nothing more): of
a job whose state is done or stopped with no tasks in flight, last updated over 30 days ago, with nothing in it newer, not in `pins.json`
(which must be a list, or no job is offered) and no process of the user's with its folder, program, an open or
mapped file in it, only `tmp/` is offered, never ticked (agents write notes and results there too; the detail
counts environments, notebooks, documents and scripts), goes to the Trash, and an empty `tmp/` is put back; the record and the conversation
(`~/.claude/projects`) stay; settings, plugins, skills and file-history are never touched. Claude Code versions
(`~/.local/share/claude/versions/<x.y.z>`, with `~/.local/bin/claude` a link into it): only those older than the
three newest (Claude Code keeps three itself), never one a link in `~/.local/bin` points at, none that runs; to the Trash. Claude desktop's
`~/.config/Claude/vm_bundles` is an `info` row: its `sessiondata.img` is the disk Cowork sessions work on, and
`rootfs.img` changes after it is unpacked, so penjing cannot confirm the app makes it all again. Codex, OpenCode and
Gemini/Antigravity had no clear, sizeable cache here (their folders hold conversations).
`plugins/health` (checks): failed units, system and user (one-off `systemd-run` units named, not counted); NVMe and
SATA wear from UDisks (`SmartGetAttributes`, readable without a password; without UDisks it says reading needs root
and leaves it); battery `energy_full`/`energy_full_design` or `charge_*` (warn under 80%); the battery on the charger (UPower's `GetHistory` over D-Bus: warn when it fell 10 points or more while plugged in during the last 24 hours, or is falling now); `systemd-analyze` time and
the three longest units of `blame` (warn when userspace takes over a minute; the initrd holds the passphrase wait);
filesystem and disk errors in this start's kernel log (`bad`: worth a backup first; `warn` when only a removable drive,
disc or loop device has them, and mount-option typos are not errors). NVMe: `bad` for spare, degraded or read-only
warnings, `warn` for temperature and for 100% of rated writes (an estimate, not a failure).
`plugins/backup-check` (checks): timers that are on (system and user) and crontabs whose command names a backup tool
(restic, borg, Déjà Dup, kopia ...) and Déjà Dup's schedule: `ok` only when one ran successfully in the last 14
days. rsync and rclone timers, cron entries (no record of their last run), Pika Backup, Vorta and a timer named like
a backup are named, as penjing cannot tell what they copy; Snapper, Timeshift and btrbk as snapshots on the same disk. Then git repositories under home (4 folders deep, caches and agent worktrees skipped):
no remote, only a remote on this computer (a path), commits on no remote (`rev-list --branches --not --remotes`;
uncommitted work and stashes are not looked at), a repository git cannot read (named, never counted either way), and
git-ignored data of 500 MB or more per top folder (summed), not build output, caches or an agent's `.claude` folder.
