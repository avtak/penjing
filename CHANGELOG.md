# Changelog

## Unreleased

- **Homebrew is a new source.** Its updates stand beside the others, a formula you pinned says so and stays, and Cleanup offers
  old versions. A setup snapshot keeps what you installed with it.
- **Built on this computer is a new source,** for apps a distribution may not hand on, such as Spotify from RPM Fusion. Their package
  (`lpf-spotify-client`) is only a builder: Penjing says so, offers to build the app, and shows when it must be built again. The
  licence and your password are asked by lpf's own windows. lpf's extra icons are hidden from your app menu; a switch in Preferences
  brings them back.
- **Every app shows its own logo.** Penjing now finds it in each kind of package: in an archive, inside an AppImage, and, when a
  download brings none (Telegram, Neovide), in the app's project on GitHub. The dock knows the app's windows too. An app that is
  installed already gets its logo with the next update of any app from GitHub.
- **Get apps and Add an app show the logo before you install.** Penjing carries none of them: it fetches each once from its maker's
  page on GitHub or from Flathub.
- An AppImage file you add yourself, and a plain program with a window, get a menu entry.
- Obsidian, Joplin and others whose files do not name a processor can be added from GitHub on a PC.
- **An app that closes at once and says nothing:** Health names it when an old lock is the reason (Spotify, Chrome and others built on it,
  after the computer got another name), and Cleanup moves the lock to the Trash. Your login and settings stay.
- An app you added by its link is known in Get apps as the same app.

## 0.4.6

- **You can type Persian and Arabic in the search and link fields:** the letters join, the text runs from right to left, and
  the cursor and Delete follow it. Before, the letters stood alone and in the wrong order.
- **An open window that does nothing now sleeps.** With some graphics drivers (Mesa) it could go on drawing, which costs
  battery.
- **Get apps has four more:** Maia (a file manager), Sung (a music player), Bloodshed (a launcher) and BloodLust (a download
  manager).
- The number pad follows Num Lock in text fields.
- The window's library is CUI 1.6.

## 0.4.5

- **Add an app takes a link to Flathub.** Before anything is installed, Penjing shows who makes the app, whether Flathub has
  verified them, and what the app may use on your computer. The app then updates with your other Flatpak apps.
- A GitHub page whose releases have nothing for your computer leads to the app's page on Flathub, when its README names it.
- A release with only a Flatpak file is called that. Before, Penjing said it had "no Linux file for this computer".

## 0.4.4

- **An app that cannot update now waits, instead of making the whole update fail.** Its own updater says why (too little
  free memory, say), or the app is open. The row in Updates shows the reason and **Try again**, and History says what waits.
- **Cleanup finds what developer tools left in the temporary folder:** Node.js, tsx, Jest, Metro, pnpm, Go and Cargo. On
  Fedora, Arch and others that folder is held in memory. Only known names, never one in use, and never ticked for you.
- **More tools that update themselves:** Codex, Flutter, Rust (rustup) and Deno. For Ollama, whose installer needs root,
  Penjing says when a newer version is out and shows the command.
- A repository whose signature needs a second look is named once in an update, not twice.

## 0.4.3

- **Projects shows the git state of each project:** its branch, commits to push, how far it is behind, and what is not
  committed. The list can be narrowed to those. **Fetch** asks one project's server what is new, **Fetch all** every
  server; no file, branch or commit of yours changes. **Open in** hands the folder to your editor or git app, and **On
  GitHub** opens its page. Penjing never commits, pulls or pushes. On the command line: `penjing projects git` and
  `projects fetch`.

## 0.4.2

- **System packages can go back to an older version** (Fedora, Ubuntu, Debian), when a source still has one. The clock beside a
  package in Apps > Packages lists them, shows what would go back together, and refuses when something would be removed or
  a part the system needs would change. "Update all" then leaves the newer version alone until the next one. On the command
  line: `penjing packages older NAME [VERSION]` and `packages go-back NAME VERSION`.
- **Apps has a third list, Packages: everything your system is made of.** First what you installed yourself, then everything,
  and what has no source any more and so gets no updates. Each can be uninstalled with the same preview and the same
  refusals as an app. **Search the sources** finds what your system's repositories have, with Install. On the command line:
  `penjing packages`, `packages search TEXT`, `packages install NAME`.
- **A source that is gone is no longer silent.** When the maker deletes a COPR project or a PPA, or a repository you added has
  said "not found" for three days, Updates says so and names the app that gets no updates any more. **Turn off** takes the
  source out of use (Fedora), and **Uninstall** the app. On the command line: `penjing repo off ID` and `repo on ID`.

## 0.4.1

- **Fedora: a new kernel no longer stops all system updates.** Fedora keeps three kernels, so from the fourth on an
  update removes the oldest. Penjing took that for a surprise and refused the whole plan. It now agrees when nothing but
  the oldest kernel goes, never the running one, and the new one is installed in the same step.
- AI agents (MCP): a tool that only reads answers with its result alone. Progress lines came behind it, hundreds of them
  for app data. The tools now also say why an update waits, which version an app can go back to, and that the waiting
  period is the user's.
- The guide has the waiting period and the apps an agent suggests, and the documents were checked against the program.

## 0.4.0

0.4 makes what 0.3 brought dependable: an outside review of the code named 28 mistakes, and all are fixed here.

- **An app's folder is replaced only when what is in it is the app's.** A version file beside the folder counted as proof,
  so something you put in the folder's place could be moved aside, and removed two updates later. A link or a folder in
  the place of an AppImage or a program is left alone too.
- **A setup restore shows where each app goes,** its command included, before it installs. An app from a snapshot cannot go
  over a hidden file such as `~/.bashrc` or outside your home folder.
- **Going back twice leaves both versions:** "Update all" brought the newer one back. Cleanup no longer offers the copy
  you would go back to in two more cases.
- A pre-release from npm, pnpm or Bun is never taken back to an older version, nor a stable one to its pre-release.
- Removing a Flatpak or Snap counts as done only when that is certain. With snapd down, Penjing took the app for removed
  and moved what you had ticked to the Trash.
- An agent's suggestion cannot take the name of an app Penjing knows, and with it that app's updates.
- Fedora: Docker's own repository is recognised when it is set up already.
- Ubuntu and Debian: an app removed with `apt remove` no longer counts as installed; a package installed for two
  processors is two rows; and names that begin alike (`foo`, `foo-2`) are no longer mixed up.
- Arch: apps that come only as an .rpm are no longer offered.
- A restore of Snaps asks for the password in Penjing too, and one Snap that cannot be installed does not stop the rest.
- Get apps says so when an app is there already but its command is not found yet, in place of a failed install.
- The reminder no longer brings back an old number when you update while its notification is on the screen.
- The question before "Update all" says which updates have a way back. It said that none has, also where Apps then shows
  a Go back button.
- The window opens inside a small screen at 100% too (1366x768 with a panel).
- History names the app you took back. The question before removing an app no longer shows another app's error.
- `penjing setup restore`, `repo add` and `repo remove` wait for a running update, and `repo add` always asks before it
  installs.

## 0.3.14

- **History in plain words.** Preferences > History says "Updated 3 apps and 7 system packages" or "Cleaned 4 items,
  freed about 1.9 GB" in place of the command, by day, with a mark for what worked, worked in part, or failed and why.
  Open an entry to see all of it. Older entries read the same way.
- **The window opens inside a small or scaled screen.** On 1920x1080 at 150% it was taller than the screen, so its lower
  end, with the Log button, was out of reach. Where the screen is very low, the sections in the sidebar scroll.
- **Setup restore, tried for real on fresh desktops, with Flatpaks, Snaps and GNOME extensions.** An extension is waited
  for while GNOME asks (it was reported as declined at once). Snaps ask for the password once, not once each, and a
  classic Snap on Fedora says which folder it needs. A Flatpak from another place than Flathub is saved with that
  address. npm's global folder in your home folder is accepted before npm has made it. The end of a run says what
  failed and why, and what was left out.
- **The question before a cleanup is exact:** it says how each thing comes back, from the Trash, by itself, or what you
  would have to do. It said "Your files go to the Trash" for a cache too.
- **Preferences > Sources shows the official repositories at once.** On Fedora it took 15 seconds: dnf was asked the same
  question for every vendor.
- **Go back, four corrections:** a version you left and then took again is a way back like any other; Cleanup no longer
  offers the copy you would go back to; with `XDG_STATE_HOME` set, "Update all" leaves the version you left alone; and
  an update after going back does not keep an old folder for good because of a link Penjing made itself.
- **An update that is refused names the package it would remove or replace,** and the command that shows the plan. On
  openSUSE Tumbleweed one replaced package holds up all updates there: `sudo zypper dup` does them.
- npm, pnpm and Bun packages that are newer than the registry's latest version are left alone. With the waiting period
  off they were offered the older one as an update.
- With no Flatpak app installed, its remotes are not asked: on a fresh Fedora that took over a minute.
- The log no longer marks a line like "10 passed, 0 failed", or a package called libgpg-error, as an error.
- Tested on KDE Plasma, at 100% and 150%: the window, and the password dialog of the root helper.

## 0.3.13

- **Ubuntu and Debian: one update no longer stops all the others.** When an update would have removed another package,
  Penjing refused "Update all" as a whole, security updates included. Now that one waits, and the rest installs.
- **Ubuntu, Debian and openSUSE say why an update waits,** as Fedora does: something it needs is in no repository yet, it
  would remove or conflicts with a package, you put it on hold, or Ubuntu gives it out step by step. Such an update has
  no Update button any more (it had one on Ubuntu and Debian, which then failed), and the reason says what you can do.
- **Go back to an app's previous version:** when an update of an app Penjing unpacks itself (Claude, Antigravity,
  T3 Code) goes wrong, **Go back** in Apps, or `penjing go-back ID`, puts the version from before it in its place. Nothing
  is downloaded, and what you saved in the app's folder stays. "Update all" leaves the version you went back from alone;
  a newer one is offered as always. Packages and Flatpaks have no such button.

## 0.3.12

- **After Penjing updates itself, the window no longer offers that update again** while it checks anew.
- **What is new, in the window:** Preferences > About lists what changed in this version. After Penjing has updated
  itself, the Updates page says so once, with a link there.
- **Preferences no longer shows a line cut in half** at the top or bottom of its list: the fade there now hides it.
- An update run says "Only checked" for firmware only when there is firmware to install, and says once, not twice, that
  a repository's InRelease has a bad signature.

## 0.3.11

- **Get apps has AI assistants and coding agents:** ChatGPT with Codex, Claude, Claude Code, Codex CLI, GitHub Copilot CLI,
  Qwen Code, DeepSeek Harness, Antigravity, Cursor, ZCode, OpenCode, T3 Code, and apps that run AI models on
  your own computer (Jan, Alpaca). Also Vivaldi, the GitHub CLI and more developer tools: over 110 apps. They come from
  their makers' signed repositories (five new ones, so install the root helper again to use them), their own releases or
  their own npm packages. Hermes and the Antigravity CLI come only with their makers' installer scripts, which Penjing
  does not run: their Get it opens the page.
- **AI agents can read the Get apps list** (MCP's new `app_catalogue`), so they look there first when you ask for an app.
  Installing from it stays yours.

## 0.3.10

- **Updating one system package no longer waits for ever** when a repository also holds it as a source package or for
  other processors. That hit Penjing's own update on Fedora (COPR keeps source packages) and VS Code's **Update** button;
  Update all was never affected. Penjing now names the exact package.

## 0.3.9

- **The window opens at once** with what the last check found and says when that was ("Checked 3 hours ago"), instead of
  after every source has answered. It checks again by itself when that is older than most of a day, or when packages
  were installed or removed since, by anyone. The checks of the top bar icon and the daily reminder count too.
- **Two copies of Penjing on one computer** (the package, and one in your home folder or built from source) no longer
  mix: each uses its own plugins. Before, a copy built from source ran the package's plugins.
- **Get apps:** a list of over 80 apps to pick from, in Apps (and `penjing get`). Each has an Install button and says who
  makes it. An app is in it only when its own maker publishes it for Linux: in their signed repository, or on Flathub
  with the "verified" mark. Before, Preferences named Brave, Edge or Docker without a way to get them, and Signal and
  Spotify also on Fedora, for which they publish nothing.
- **Ubuntu and Debian:** a package that a vendor's repository lists for several processors (Sublime Text) could not be
  installed: the system's tool asks which one. On Debian and Ubuntu 24.04 Penjing then waited for ever. Now it takes the
  one for this computer when exactly one fits, and otherwise stops and says so.
- **ARM computers** (Raspberry Pi 5, Snapdragon laptops, Asahi Linux). Every release now also has a `.deb`, an `.rpm` and
  a ready-built download for ARM (aarch64), and so have the COPR and apt repositories. The apps Penjing knows by itself
  take their ARM files there. Tested on GitHub's ARM machines; little tested on real laptops, so please report.
- An app whose download lies in a folder for another kind of processor (`linux-x64/App.tar.gz`) is refused, as one whose
  file name says so already was.

## 0.3.8

- **Penjing's own update comes first.** When Penjing is installed with dnf or apt and a new version is waiting, Updates
  shows it at the top with one button. Penjing installs it, closes and opens again, and the rest of the list is still
  there. After an update that brought a new Penjing in another way, the window offers to open it.
- **A setup snapshot holds every app Penjing updates.** Apps Penjing knows by itself (Maia, Claude Desktop, T3 Code)
  were left out, and nothing said so; now they are saved, and a restore installs them. Tools with their own installer
  (Claude Code, Hermes Agent) are listed by name, for you to install.

## 0.3.7

A review of the whole code (20.12.2026). Nothing here is known to have harmed anyone; each point could have.

- **An app you add no longer deletes or hides what you have.** A chosen AppImage replaced a command of the same name in
  `~/.local/bin` for good; now that is kept as `.old`, as with updates. An app from an archive gets a folder of its own
  (`~/.local/opt/NAME`): many programs keep their data in `~/.local/share/NAME`, and an update moved that folder aside
  and later removed it. What an app saved inside its own folder now comes along into the new version.
- **An agent cannot suggest an app that takes the place of a command** (`sudo`, `git`), also when the app is a plain
  program. Looking at a suggested link starts no program, and an agent's update of a named app keeps every check.
- **"Updated" and "removed" mean it.** When Penjing cannot look again after an update, or PackageKit's plan was refused,
  it now says so. Before, both could be shown as done (system packages, Arch, Snap, apps from an .rpm).
- **Cleanup removes only what the list showed.** A container image made after the list was drawn could go with a group.
  Nothing with a disk or folder mounted inside is moved to the Trash. A worktree with a file open in it, or with a link
  that holds the only copy, is kept. Working launchers with extra Flatpak options are no longer called broken. The
  Trash itself is never ticked for you.
- **A repository in your home cannot start its own programs** through the hooks that Git 2.54 and later read from its
  settings. (The older kinds were off already.)
- **Arch:** the upgrade stops when pacman's plan cannot be read, and no longer stops for a package that only carries an
  old package's name. Needs the root helper installed again: `sudo /usr/share/penjing/helper/install.sh`.
- **Other languages:** a signed .rpm you add is recognised as signed on a desktop that is not in English.
- **Firmware** installs while a laptop charges over USB-C, also when its other plug is empty. **Flatpak:** restoring or
  removing a system-wide app may ask for your password instead of failing.
- **The window** shows file and app names without characters that hide or turn around a part of them.
- New tests for the root helper's repositories, the Arch upgrade, app updates, the cleanups and the agent server.

## 0.3.6

- **Ubuntu 26.04 works.** It ships PackageKit's new command, `pkgcli`, and no longer the old one, `pkcon`. Penjing lists,
  updates, installs and removes system packages with either, under the same rules: the password dialog is the system's,
  and a change that would remove another package is refused. The `.deb` installs there too.
- **Fedora: a COPR repository.** `sudo dnf copr enable avtak/penjing`, then `sudo dnf install penjing`: signed, and new
  versions come with the system's updates. Each release goes there by itself.

## 0.3.5

- **Storage is easier to read.** Every app shows its own logo, and what has none shows a clear sign. Each one says in a
  sentence what it is, and opens to show its cache, settings and data as a bar and as parts. Old screenshots are shown
  as pictures, copies of a file are together in one place, and a picture, document or video opens with one click.
- **Cleanup, Memory, Startup and Projects look the same way.** Logos and clear signs everywhere. Cleanup puts what is
  safe, what to look at first and what cannot be undone in cards of their own. Memory shows your apps, the system and
  what is free. Startup separates apps that open from work in the background. A project shows its language and opens to
  its parts.
- **Hermes Agent is updated** with the tools that have their own updater. Penjing asks Hermes itself whether there is a
  new version, without installing it.
- **What you update by hand is shown** under Updates, with a button to let Penjing watch a tool again (in a terminal:
  `penjing coverage --forget NAME`). Until now that list was hidden, so a tool on it could fall behind unseen.
- **An app that names its own windows is shown once in Memory** (Antigravity was there twice).
- **The window is easier to resize.** Its edge can be grabbed in the whole gap around the page, and the round corners
  work: at the visible corner nothing could be grabbed before.
- **One password for a cleanup.** The package cache and the items that always ask (old kernels, logs, crash dumps,
  unused packages) used two password dialogs; together they now use one. Needs the root helper installed again.
- **The npm cache can be emptied while an AI agent is open.** A tool server an agent started with `npx` no longer
  counts as npm at work. A cache whose tool really is running says so on its row, before you tick it.
- **openSUSE: cleaning the package cache keeps the package lists.** They went too, and "Save snapshot" then failed
  until the next refresh. Needs the root helper installed again.
- **Old downloads and screenshots** in Storage: what came or last changed more than 30 days ago, with its age and size.
  Downloads go one by one; screenshots also all at once, after a question. Everything goes to the Trash. Projects,
  programs you start from Downloads and your wallpaper are left out. In a terminal: `penjing files` and
  `penjing trash --old screenshots`.
- **A cleanup goes on when a row is already gone.** Claude Code can remove its own old version between the list and
  your click; Penjing then stopped with "failed" and cleaned nothing. It now skips that row, says so, and cleans the
  rest.
- **An image one of your commands starts is no longer called unused.** Penjing looks in your own commands
  (`~/.local/bin`, `~/bin`), shell start files and user services for the image's name, and then says "Keep it" and
  which file uses it.
- **No second icon in the dock.** The menu entry Penjing makes for an unpacked Electron app now names the app's
  windows, so the dock matches them to its icon. If your own menu entry no longer fits after an update (Antigravity
  2.42.0 renamed its windows to `antigravity-app`), the update note says which line to set. Penjing does not change
  your entry.

## 0.3.1

- **Antigravity updates again.** Version 2.42.0 renamed its program from `antigravity` to `antigravity-app`, and
  Penjing stopped before installing it ("unexpected layout"). Penjing now installs the new name and keeps the old
  one as a link, so menu entries and commands made for `antigravity` keep working.
- **Claude Desktop is checked again.** Its repository's `InRelease` file carries a bad signature (since 18.12.2026),
  while its `Release` file with `Release.gpg` is signed correctly by the same pinned key. Penjing now uses that pair
  when `InRelease` fails. When both fail, it still stops.

## 0.3.0

- **Your AI agent can suggest an app; you decide.** An agent that found an app online gives Penjing its link
  (MCP's new `suggest_app`, or `penjing suggest LINK`). Penjing looks at the link itself, works out where updates
  would come from, and shows it in Apps as "Suggested by your agent", with the link, the source and who publishes
  it. Install asks you first; Dismiss takes it off the list. The agent installs nothing, and cannot press Install or
  Dismiss. Penjing reads an agent's link only from public web addresses over https, also after a redirect, so a link
  cannot reach this computer or your local network, and without your GitHub login. Only apps that install into
  your home folder are suggested: one that comes only as a system package (.rpm, .deb) is yours to add with +, and
  a suggested app never takes a command name that exists already (`sudo`). A card cannot change under you: the same
  link is not suggested twice, and Install refuses a suggestion that changed since it was shown. At most 10
  suggestions wait, each for 14 days; an agent may try 20 a day. The history records the suggestion and your
  decision.
- **A stuck MCP call is stopped** with an error (reading tools after 10 minutes), instead of hanging the server.
- **A link is one address:** curl no longer reads `[1-100]` or `{a,b}` in a link as many.

## 0.2.0

The first public version. What changed since the last test version, 0.1.4:

- **Cleanup in plain words.** Each row now says four things: Advice, From (the project or app it belongs to),
  You lose, and Get it back. Where Penjing cannot know, it says so. The technical text is one click further.
- **The sidebar's Cleanup line** counts only what is safe to clean, as the page does.
- **The window's corners** follow the sidebar's: both curves share one centre.
- **A calmer, clearer window**, from a design review: Safe rows come first in Cleanup, and its button is red only when
  something goes for good; quieter badges in dark mode; darker small text and green, easier to read; sizes and badges
  line up; dialogs no longer show the page through; a running job fits in the sidebar.
- **Three more tools for AI agents (MCP)**, all reading only: the health and backup checks, what uninstalling an
  app would take with it (uninstalling stays yours), and `penjing doctor` for a bug report.
- **A failed look at Cleanup says so**; the page stayed on "Looking ..." for good. Updates no longer says "Everything
  is up to date" when one app could not be checked.
- From a safety audit before the public release:
  - **Every source says when it could not look**: Flatpak, uv, pipx, npm, pnpm, cargo and firmware answered "up to
    date" without a connection.
  - A podman image built here under a registry's name is no longer called a download.
  - An AI agent can no longer switch the waiting period off.
  - Control characters in file and image names never reach the terminal.
  - The uv cache is not ticked when uv links projects into it; advice on old app backups says only what is known.
  - The packages ask for `curl`, `gpg` and `gio`, and for the glibc they are built with. `penjing doctor` hides the
    user name too.
- From a second review:
  - **An update that would remove a package is refused, also when pkcon prints a long plan**; the check looked at
    only the end of it.
  - **Only one change at a time:** a second update, clean or uninstall (in the window, the top bar or a terminal)
    says Penjing is busy instead of running beside the first.
  - Settings are written whole or not at all, so a full disk cannot switch your sources back on.
  - Uninstall leaves an app's settings folder unticked when it holds a git repository (Neovim, Emacs, fish).
  - A dead command link in `~/.local/bin` whose target is on a disk that is not connected is not ticked.
  - On Arch, "Unused packages" lists everything `pacman -Rns` would remove, not only the orphans.
  - Cleanup does not search network shares and other disks mounted in your home folder.
  - An AI agent can switch a source off, but only you can switch it back on.
  - When GitHub's hourly limit for checks without a login is used up, Penjing says so and how to raise it
    (`gh auth login`), instead of "could not read".

## 0.1.4 (test version)

A test version, from two weeks of daily use: updates that were missed, and a Cleanup that is easy to trust. What
changed since 0.1.3:

- **"Bug fix" system updates are listed and installed** (Fedora, openSUSE). PackageKit names that kind with two
  words, and Penjing read the second word as the package: such updates were missing, or shown as "can't be
  installed yet", and with nothing else waiting Update all did not install them.
- **Claude Code and Bun updates are listed.** Before, they were updated unseen, and only when agy had an update
  too. Now each is listed when its own updater has a newer version, and only what is listed is updated.
- **serde_json 1.0.157**, for RUSTSEC-2026-0649 and RUSTSEC-2026-0650 (a crafted reply could crash Penjing).
- **Claude Desktop updates again.** Anthropic's apt repository stopped publishing `InRelease` and now has only
  `Release` with its signature in `Release.gpg`. Penjing could not read it and said "Up to date" for two weeks
  (6.28899.6 while 18.19841.1 was out). It now takes either form, as apt does, still checked against the pinned
  key; adding a vendor's apt repository does the same.
- **A feed that cannot be read is said**: "Couldn't check Claude Desktop" on the source's card, with the address
  and whether the server answered, instead of "Up to date".
- **Each clean says what it freed**, measured on the disk ("Cleanup done. Freed about 1.2 GB."), and how much went
  to the Trash instead. The command prints the same line, and the history keeps it.
- **The line under Cleanup counts only the Safe rows** ("About 840 MB is safe to clean. 37 GB more is yours to look
  at first."), not one sum of everything listed.
- **uv and pnpm prunes are left unticked for a week after they ran**, marked "Cleaned 2 days ago": they would
  come back at about the same "up to" size and free little again.
- **npm's cache is now "empty it", unticked, with its real size.** `npm cache verify` was ticked every time and freed
  almost nothing; npm has no prune, so it is like pip's row now.
- **A waiting period for new versions** (Preferences, Updates: 3 days at first; Off, 1 or 7 days): uv tools and npm,
  pnpm and Bun global packages get a new version only once it has been out that long, and uv, npm and pnpm make
  the dependencies wait too. A bad or hijacked release is usually pulled within days. From a study of
  Topgrade's most-asked features.
- **pnpm global packages** are a new update source. Penjing finds pnpm's bin folder itself, so `pnpm setup` is not
  needed first.
- **Penjing's own commands** (`penjing`, `penjing-cui`, `penjing-tray`) are no longer named as "not updated by
  anything": its update reminder covers them.
- **Podman images that free nothing on their own are one row**, "images that share their layers (53)", sized by
  what removing them all frees, instead of dozens of 0 B rows.

## 0.1.3 (test version)

A test version, from two reviews before the first public release. What changed since 0.1.2:

- **Update reminders** no longer hang when no notification server answers (a desktop still starting, or none at all):
  Penjing asks the server first and waits for a click only when it has buttons. Found by the Fedora VM round.
- **Penjing in the top bar** (off until you choose it): Preferences > General > Top bar, "When the window closes:
  Quit / Keep in the top bar", and "Start in the top bar at login". The icon is a small program of its own,
  `penjing-tray` (about 3 MB of memory; no new libraries), not the window kept hidden. Its menu: Open Penjing (a
  click on the icon too), "3 updates waiting" (opens Updates) or "Up to date", Check now, Quit. It shows the count
  the reminders keep, which `penjing check` now keeps too, and checks again quietly (no password, nothing in the
  history) when the count is over four hours old. While it runs, the daily reminder only says more updates than it
  said before. Where the desktop shows no top bar icons (GNOME without the AppIndicator extension), the choice is
  greyed out and says why. `penjing remind check` is the quiet check alone.
- The top bar icon skips a message it cannot read instead of quitting, refuses ones over 1 MB without holding
  them, and reads byte arrays as bytes. Its login entry has `TryExec`, so after removing a package the desktop
  skips it, and `install.sh --uninstall` finds it by either path. A `%` in its path is written as `%%`.
- **Cleanup** says when the installed root helper is older than this Penjing and the rows it cleans need the new
  one, with the command that updates it (and a Copy button).
- **Keyboard:** Ctrl+F goes to the page's search field; Ctrl+1 to Ctrl+9 and Ctrl+0 open a section by its place
  in the sidebar; Alt+Up and Alt+Down the one above or below.
- **Narrow window:** the window can be 640 pixels wide, so it fits half of a 1366 pixel screen; below 800 pixels the
  sidebar shows only icons. The Apps line no longer breaks inside a phrase ("used 6 / days ago").
- **Cleanup:** the button says what is ticked ("Clean 4 items, 1.1 GB"); **Select all** ticks only the Safe rows
  (never Look first or Can't undo) and **Select none**. The question no longer says "Files go to the Trash" for
  unused packages and old kernels: it names them as removed by the package manager, which can install them again.
- **Updates:** the firmware card and the Update all question say plainly that Update all skips firmware.
- **Health:** a failed service names the real command that says why (`systemctl --user status syncthing.service`),
  not "systemctl status NAME".

- **Releases** carry a build provenance attestation for the tarball, the `.deb` and the `.rpm` once the repository
  is public: `gh attestation verify FILE --repo avtak/penjing` shows that GitHub's release workflow built it.
- **CI** checks the crates of both lock files for known security advisories (also once a week on its own), and
  validates the metainfo and the launcher an install writes. Dependabot proposes updates to the pinned actions and
  the crates each week.
- The metainfo has keywords and brand colours, and the launcher has keywords, so app menus and software centres
  find Penjing by "update", "cleanup" and the like. The metainfo no longer calls 0.1.0 the first public version:
  it was never published.
- Issue forms for a "Works on my distro" report and for a new source or plugin. `SECURITY.md` links GitHub's private
  vulnerability reporting form.
- An AUR PKGBUILD for `penjing-bin` in `packaging/aur/`, built from the release tarball (not published yet).
- **Docs:** the README puts Install under the screenshots, says how Penjing differs from Topgrade, GNOME Software
  and BleachBit, and names the Apps sorts as the window shows them. `docs/DETAILS.md` follows the guide's sections.
  The roadmap says a Flatpak is not planned, and why.
- **Safety:** listing cleanups, the projects map and the backup check no longer start programs that a git
  repository under home names in its own config or hooks (fsmonitor, filters, hooks, gpg).
- Uninstall answers PackageKit only for packages it planned, by exact name; a plan it cannot read is refused.
- Startup: switching off an app whose autostart entry is a link no longer changes the file the link points to,
  such as the app's menu entry.
- "No password" now covers only the battery limit and the package cache. Removing unused packages, old kernels,
  logs and crash dumps always asks, and needs the root helper installed again.
- Old kernels are offered only on systems with dnf5.
- A Flatpak bundle update leaves an older system-wide copy and tells you how to remove it.
- A broken menu entry is ticked only when it is certain the program is gone; otherwise it is offered unticked,
  with the reason.
- An agent's cleanup is checked against every item with the ID it names.

## 0.1.2 (test version)

A test version, from what using 0.1.1 showed. What changed since 0.1.1:


- **Projects** (new section): your projects and the environments they use, both ways, read from files only.
- **Cleanup**: broken and duplicate menu entries and dead command links; leftovers of removed apps, only when proven
  gone (caches ticked, settings and data unticked, all to the Trash); uv, pnpm and npm caches show "up to" their size.
- **Backup**: `~/.config/penjing/backup-ignore` quiets folders and local branches you keep only here on purpose.
- Each list remembers the order you chose.
- Coloured tags are filled in dark mode, where their light tint left the words hard to read.
- **Uninstall** no longer waits forever when PackageKit has removed the app but `pkcon` never finishes: once the app
  is gone by the system's own records and `pkcon` is quiet, Penjing stops it and checks the removal as always.
- **Apps**: sort by name, size, most used, last used (from GNOME) or newest (installed or updated last); each row
  says when the app was last used.
- **Cleanup**: one short line per item, when it last changed, and its state (a worktree's Claude session archived
  or open, a background job finished or stopped); the full text under More. Search, and sort by size, age or name.
- **Storage**: search over files and app data, big files sorted by size, age or name; long paths are shortened so
  the size stays on the page.
- **Health**: Start-up lists each part and the slowest services one per line.
- **Updates**: a new Antigravity CLI (agy) shows as waiting, from agy's own update server.
- An app whose own menu entry starts it through `env VAR=value` (OpenNOW) or a link (Antigravity) no longer gets a
  second entry from Penjing, and a second one Penjing made before goes at the next update.
- **Cleanup** tags have colours: Safe green, Look first yellow, Can't undo red, Information only blue; a state is green
  when settled and yellow when something may still use it.

## 0.1.1 (test version)

A test version for the people trying Penjing before the first public one. What changed since 0.1.0:

- **Uninstall** removes only what removing the app newly leaves unused (apt's auto-remove is global and took other
  orphans along), reads package names exactly, protects what the system needs on every distribution, and works on
  openSUSE and Arch. Without a terminal and without `-y` it refuses instead of going ahead.
- **Apps from an archive** (`.tar.gz`) and AppImages with a window are in the app menu now, and a downloaded
  `.tar.gz` can be added when GitHub has that very file (same SHA-256).
- **Arch**: an update that would replace (remove) a package is refused, by Penjing and by its root helper; uninstall
  works with PackageKit 1.4's `pkgcli`.
- **openSUSE**: uninstall finds an app installed a moment ago with zypper.
- An app whose name is longer than 15 characters is seen as open, so it is never updated while it runs.
- The MCP server keeps working after Penjing itself was updated.
- AI agents: commands that change something refuse without a terminal unless they are told `-y`; worktrees are
  judged by what build tools vouch for, not by folder names; stopped containers and replaced images that cannot
  come back are unticked and marked as permanent.
- A click on an update reminder opens the window reliably; the licences of everything inside ship with every copy.
- **Battery**: the system's own charge setting (GNOME's "Preserve Battery Health") comes first: while it is on,
  Penjing shows its limit and does not set another. Other tools that set the limit too (TLP, asusctl, auto-cpufreq,
  udev rules, other start-up services) are named, with how to keep only one.
- **Health**: "Battery on the charger" says when the battery fell while plugged in during the last 24 hours, from
  UPower's own history, with what the charger gives.

## 0.1.0 (preview)

The first public version. Linux only. Free software under the GPL-3.0-or-later; the name and logo: TRADEMARKS.md.

- **Updates** from system packages (PackageKit for dnf, apt and zypper; pacman on Arch), Flatpak, Snap, uv, pipx,
  npm, Bun, cargo, tools that update themselves, apps from GitHub releases and vendor feeds (`penjing add` drafts one from a
  link or a downloaded file, .tar.gz included when GitHub has that very file, finds the program inside an
  archive, and puts an app with a window in the app menu), and firmware (fwupd).
  Updates that cannot be installed yet are shown with the reason. Vendor repositories (Chrome, VS Code, AnyDesk
  and more) added with pinned signing keys.
- **Cleanup** with a dry run first: package caches, unused packages, old kernels, logs, crash dumps, the Trash,
  Flatpak runtimes, tool caches, container images and stopped containers, build output, leftover git worktrees,
  installers already installed, data of removed Flatpak apps, AI agents' old working folders.
- **Storage**, **Memory**, **Startup**, **Battery**, **Health** and **Backup** sections; a history of every change.
- **A window** (Rust over the CUI library), a **command line** (`penjing`), and an **MCP server** for AI agents
  (`penjing mcp`).
- An optional **root helper** with one polkit action per job.
- `penjing doctor` for bug reports; ready-built downloads, built in Debian 12 by the release workflow: a `.rpm`
  (Fedora, openSUSE), a `.deb` (Ubuntu, Debian) and a tarball for anything else; AppStream data for software centres; CI for both crates, shellcheck and the plugins' Python.
- **Bold text and Text size** in Preferences > General > Appearance, for people who find the text too thin or too
  small. Bold text (a switch, off by default) gives ordinary text a heavier weight at once; with a SemiBold or
  Bold Inter installed (the `rsms-inter-fonts` package), labels use it. Text size is Normal, Larger (115%) or
  Largest (130%), on top of the screen's own scale; it applies the next time the window opens, and **Restart
  now** opens a new window right away. Both are kept in `window.ini` (`bold=1`, `text_size=larger`). On a small
  screen the first window is cut to the screen. The window gets a third small patch to CUI
  (`ui-cui-rs/third_party/patches/0003-x11-scale-factor.patch`).
- **A welcome on the first start**, in three short steps: what Penjing does and promises; your choices (the style,
  the update reminder, and the optional root helper with the command that installs it and a Copy button); and
  the no-warranty sentence with where help is. It is shown once. Preferences > About has **Show the welcome
  again** and **How to use Penjing**.
- **Choose a colour**: eight accents (neutral, violet, blue, green, amber, orange, coral, rose) as round swatches in
  the welcome's second step and in Preferences > General. It applies at once, is kept in `window.ini` next to the
  style, and tints the whole window, the background too. Green stays the default.
- **A guide**, [docs/GUIDE.md](docs/GUIDE.md): every section in order, Preferences, what each button does, what asks
  for the password, the questions before changes, uninstall, reminders, the Log and the keyboard shortcuts, with
  screenshots.
- `penjing helper [--json]` says whether the root helper is installed here and prints the command that installs it.
- **One question before every change.** Update all, updating one app, Clean selected, adding a vendor's
  repository, setting up a source and the battery charge limit now ask first, in the same shape as Stop, Clear
  and the Trash: a title with the count, then what happens, what it may ask (the password dialog) and whether it
  can be undone.
- **Update reminders**, off until you turn them on (Preferences > General > Tell me when updates are waiting). `penjing remind`
  checks quietly, never asks for a password, and sends one desktop notification when updates are waiting. A systemd
  user timer (daily, at a random time within an hour, run again after the laptop was off) starts it;
  `penjing remind on` and `off` switch the timer, `penjing remind status` reads it. `install.sh` and the
  `.deb` and `.rpm` install the timer's two files (never turned on) and remove them again. A reminder is not
  recorded in History.
- **A newer Penjing is announced**, only with reminders on: once a day it asks GitHub's public API for the latest
  release (no token), and says so once in a notification, in About and in a quiet line on Updates. This is the only
  new network call; with reminders off there is none. README and docs/SAFETY.md say so.
- **The welcome has a picture:** Penjing's bonsai grows in, takes the chosen colour and gets a sun (or moon) on the
  last step. It rests after a few seconds (no CPU), and is still with "reduce animations".
- **Updates show each app's own icon** and its proper name (`code` becomes Visual Studio Code), from the Apps list;
  developer tools and libraries get a plain icon.
- **Apps** section (`penjing apps`): the apps you have, each with its own icon, from system packages, Flatpak, Snap,
  AppImages and apps Penjing installs.
- **Uninstall** (`penjing uninstall ID`, the Uninstall button): shows what would go first, then removes the app
  with everything the package manager would remove with it, refusing a plan that would take more or anything the
  system needs. The files it leaves behind are found by exact names only (settings and caches ticked,
  the app's data unticked) and go to the Trash. Penjing checks afterwards that the app is gone, and records it in the history. Agents can read the list
  (`list_apps`) but never uninstall.
- **Arch: the plan is read first.** Before an upgrade, Penjing reads pacman's own plan from a private copy of the
  package lists and refuses one that would replace (remove) an installed package, with the reason and nothing
  changed; the root helper checks it again before it upgrades. A conflict is stopped by pacman itself.
- **A click on the reminder opens the window** as a service of its own (it was started as a child of the reminder's
  oneshot service, which could end it).
- **Licence notices** for everything inside the programs (CUI's fonts and icons, Unicode data, the Rust crates) in
  `THIRD-PARTY-NOTICES`, shipped with every download and install.
