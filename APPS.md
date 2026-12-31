# App manifests (the github-release plugin)

**The quick way:** the **+** button in the window, or `penjing add <link or file>`. It prints a manifest, and `--write` saves it to `~/.config/penjing/apps/` (and installs a downloaded file if the app is not installed yet). The window shows the same draft, editable, before Save. `penjing-cui <file or link>` (Files: Open With Penjing) opens that dialog filled in. What `add` understands, best first:

- a GitHub repo link, or a web page that links to one: releases with a SHA-256;
- an update feed (`latest-linux.yml`);
- a downloaded `.rpm`, `.deb` (Ubuntu, Debian) or `.AppImage`: its name and version are read, then GitHub is searched for a release with the very same file: GitHub's SHA-256 of the asset must equal your file's (a name and version alone are only shown as "same version", never used by themselves), then the RPM's website. A downloaded `.tar.gz` (or `.tar.xz`, `.tgz`) is added only when a GitHub release has that very file, since an archive names no website;
- a "latest" link that redirects to the newest file (Discord, Zoom): `format = "redirect"`;
- a download page or folder that lists the files in its HTML: `format = "page"`.

Nothing found: a file gets `format = "manual"` (listed, never checked). A page that builds its links with JavaScript shows none; give the link behind its Download button instead, or ask an agent once.

One TOML file per app with no repo behind it. penjing reads them from, in order (first `id` wins): `$PENJING_APPS_PATH`, `~/.config/penjing/apps/`, and `apps/` of the penjing that runs (`/usr/share/penjing/apps/` in a package, or this checkout).

```toml
id = "t3code"
name = "T3 Code"
process = ["t3code"]            # pgrep -x names; an open app is never replaced
# process_ignore = ["--portal"]  # a process with one of these arguments does not count as open

[source]
github = "pingdotgg/t3code"     # owner/repo
asset = "-x86_64.AppImage"      # the asset whose name ends with this
pre = "nightly"                 # optional: also count tags with "-nightly."; the newest version wins

[install]
kind = "appimage"               # appimage | binary | rpm | deb | deb-unpack | tar | flatpak-bundle | updater
path = "~/Applications/T3-Code.AppImage"
version_file = "~/Applications/T3-Code.version"   # holds the installed tag
link = "t3code"                 # optional: ~/.local/bin/t3code
```

- **ARM computers:** a manifest names the PC's file. An `[aarch64]` table at the end gives what is different on ARM: any of `asset`, `feed`, `file`, `url` and `from`. Without it, a file whose name (or folder) says it is for another processor is refused. `penjing add` picks the file for the computer it runs on.
- **appimage:** downloads to `<path>.part`, checks GitHub's SHA-256, keeps the previous file as `.AppImage.old`, for `penjing go-back`.
- **The app menu:** an AppImage, and a tar whose program links a display library (X11, Wayland, SDL, GTK, Qt), gets `~/.local/share/applications/penjing-ID.desktop`, unless another menu entry already starts it. A command-line tool gets only its command. Uninstall removes the entry. For an Electron tar the entry names the app's windows (`StartupWMClass`), so the dock shows it once; when your own entry names them wrongly, the update note says what to set, and your file stays as it is. Its picture and `StartupWMClass` come from the menu entry the app brings: a tar's `share/applications/` and `share/icons/hicolor/`, or an AppImage's own entry and `.DirIcon`. For the AppImage, Penjing starts it once with `--appimage-extract`, which only unpacks those files (no display, 20 seconds at most), and puts the picture in `~/.local/share/icons` as `penjing-ID`.
- **A vendor feed instead of GitHub:** `[source] feed = "<url>"`, `format = "electron"` (electron-updater's `latest-linux.yml`, used by most Electron apps: ZCode, OpenCode), `file = "<end of the file name>"`. The feed's SHA-512 is checked.
- **An apt repository:** `format = "apt"`, `feed` = the repo base, `package`, `arch` (default this computer's: `amd64` or `arm64`), `dist` (default `stable`), `key_url`, `key_fingerprint`. penjing checks the whole chain: key fingerprint, signed InRelease, Packages hash, .deb hash.
- **A "latest" link:** `format = "redirect"`, `feed` = the link. penjing follows it with HEAD requests; the version is read from where it lands (the file name, else the path: `.../1.0.169/Discord.tar.gz`). Only the size is checked.
- **A download page:** `format = "page"`, `feed` = the page, `file` = the file name with `{version}` (`"windscribe_{version}_amd64_fedora.rpm"`). The highest matching link wins. Only the size is checked.
- **No source:** `format = "manual"`. Listed, never checked.
- **`asset` with `{version}`** (what `add` writes now) must match the whole asset name, so `windscribe_{version}_...` never picks `windscribe-cli_...`. Without it, `asset` is the end of the name.
- **`version_file`** works for every kind with no version inside (tar, binary): penjing writes it after each install.
- **A vendor's own JSON:** `format = "json"`, `feed`, `version` (a JSON pointer such as `/0/version`), `url` (a template with `{pointer}` placeholders), and `sha256` (a pointer) or, when the vendor publishes no hash, `size_header` (a header of the download that gives its size; penjing says that only the size was checked).
- **tar:** unpacks the archive, installs its `from` folder at `path` like deb-unpack, and copies `keep` files over from the old install. `add` writes `path = "~/.local/opt/<id>"`: many programs keep their own data in `~/.local/share/<name>`, and an update moves the whole install folder aside.
- **The app's own files in `path`** (deb-unpack, tar): what the app or you saved there since it was installed comes along into the new version. Where the new version has a file of that name, or copying fails, the old folder is kept for good as `<path>.data-<version>-<time>` and the update note names it. A `path` that exists and holds something else than this app is refused; nothing is moved.
- **What a manifest may name:** `link` is one plain name; `from`, `exec` and `keep` are paths inside the app, without `..`; `path` and `version_file` are full paths (`~/...`). A manifest with anything else is skipped, with the reason.
- **deb-unpack:** unpacks the .deb's `from` folder to `path` (for a .deb-only app on Fedora), copies its menu entry and icons into `~/.local/share`, links `exec` as `link`. The old install is kept as `<path>.bak-<version>-<time>`; the two newest such backups stay, older ones are removed after an update (the update note names them). `penjing go-back` puts the newest one back.
- **version_asar:** read the installed version from an Electron `app.asar`.
- **old_exec:** names the program had before a vendor renamed it (Antigravity's `antigravity`, now `antigravity-app`). Each becomes a link to `exec` inside the install, so a menu entry or `~/.local/bin` link made for the old name keeps working.
- **process_match:** `pgrep -f` names; any match counts as open (a helper process).
- **rpm:** `rpm = "<package name>"`. Downloads, checks the hash, installs through PackageKit (`pkcon install-local`), which asks through polkit.
- **deb:** `deb = "<package name>"`: the same for a `.deb` on Ubuntu and Debian.
- **homepage** (at the top, optional): the page "More info" opens; a GitHub source has one by itself.
- **binary:** a plain executable at `path`; `version_cmd` prints the version (last word counts). The old one is kept in penjing's state folder, for `penjing go-back`. A version with `+` (`0.4.0+local`) is a local build and is never replaced.
- **flatpak-bundle:** `flatpak = "<app ID>"`. Installs for the user (`--user`); an older system-wide copy is left alone, with the command that removes it.
- **updater:** `[source] updater = "<command>"`. For a vendor feed penjing cannot read yet. The command must answer `--check` with `installed:` and `newest:` (or `available:`) lines and the words `Update available`, and update when run with no arguments. If it cannot update now but nothing is wrong (too little free memory, say), it changes nothing, ends with exit code 75 and gives the reason as its last line on stdout: penjing then shows that the app waits, not that it failed. Without an `installed:` line, `install.version_cmd` (or `version_file`) gives the version, else penjing shows "version unknown".
- **link:** `~/.local/bin/<link>` is replaced only when it is a symlink into the app's own install; anything else there is moved aside to `<link>.old` and the update note says so.
- **Version order:** an update is offered only when the new version is known to be newer. A tag penjing cannot order (not a version number) that differs from the installed one is shown as "different version, check": its own Update button installs it, "Update all" does not.

No SHA-256 from GitHub means no install.

## Installing as root

A `.deb` has no signature of its own: as root only with a matched published checksum, or when you chose the file. Penjing offers only the system's own format (`.deb` on Ubuntu and Debian, `.rpm` on Fedora and openSUSE, neither on Arch). After any install from a file it checks the package is really there, since `pkcon` can fail silently.

An RPM is installed through PackageKit. Signed by a key the system trusts: signature checking stays on. Unsigned (Windscribe's): only when the source published a real checksum (SHA-256 or SHA-512) and the download matched it. A size alone never suffices; penjing then refuses. Every download is https only, also after redirects. An apt-style source's key file must hold exactly one key, the pinned one. A failed install puts the old copy back.

## The built-in catalogue

The manifests in this checkout's `apps/` (and `/usr/share/penjing/apps` in a package) are a catalogue: each
applies only when its app is already on the machine (its install path, RPM, Flatpak or version is there).
A new user is never sent an app they did not choose. Apps added with `penjing add` or the window's +
live in `~/.config/penjing/apps`, always apply, and may be installed for the first time by an update.
A user manifest with the same id overrides a built-in one.
