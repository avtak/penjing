# How to use Penjing

Penjing updates your laptop from every source and looks after it. This guide goes through the window, section by
section: what you see, what each button does, and what asks for your password.

Four things hold everywhere:

- **It asks first.** Before any change, a small question tells you what will happen, what it may ask, and whether
  it can be undone. Nothing runs until you press its button. Esc, or a click outside it, closes the question and
  nothing happens.
- **Passwords come from the system.** Penjing never asks for your password itself. When a change needs root, the
  system's own password dialog appears. A lock icon marks the jobs that need it.
- **Your work is kept.** What Penjing removes from your home folder goes to the Trash. The few things that cannot
  be undone are marked "Can't undo", start unticked, and are named in the question.
- **Everything is recorded.** Preferences > History lists every change: when, who asked, and how it ended.

Everything in the window is also a command: see [From the command line](#from-the-command-line).

## The first start

The first time the window opens, a welcome shows in three short steps. It is shown once. Esc or the close button
counts as seen.

1. **Welcome to Penjing.** What it does, and its four promises: it shows you what it will do first, your
   files go to the Trash and what can't be undone is marked in red, it asks for your password only in the system's
   own dialog, and every change is written to History.
2. **Your choices.** The style (light, dark, or as the system says) and the colour (eight to choose from; both
   apply at once), the update reminder
   (off until you turn it on), and the optional root helper: what it adds, whether it is installed here, and if
   not, the command that installs it, with a Copy button. Penjing never runs that command itself.
3. **Before you start.** Penjing changes your system. It shows you each change first. It comes with no warranty:
   see the licence (GPL-3.0). And where help is: this guide, and Preferences > History.

![The welcome, step 2](../ui-cui-rs/screenshots/welcome-2-light.png)

To see it again: Preferences > About > **Show the welcome again**. **How to use Penjing** there opens this guide.

When the window is wide enough, a small picture sits beside the steps: Penjing's bonsai grows in, takes the colour
you choose, and a sun (a moon in the dark style) rises on the last step. It moves for a few seconds after each
step and then rests; with your desktop's "reduce animations" setting it is a still picture.

## The window

The sidebar on the left lists the sections in the order of this guide. Each shows a short status under its name
(the window drops them when it is shorter than 700 pixels, so everything still fits). Battery is there only on a
laptop with a battery. The gear opens Preferences. **Log** at the bottom shows what Penjing prints.

The window opens at 1120 by 760 and can be as small as 640 by 560, so it fits half of a 1366 pixel screen. Below
800 pixels wide the sidebar shows only the icons: point at one for its name and status. It draws its own title
bar: drag an empty place at the top to move it, and double-click to maximise.

![Updates in a narrow window](../ui-cui-rs/screenshots/updates-640-light.png)

**Keyboard shortcuts**

| Keys | What it does |
|---|---|
| Ctrl+R | Look at every source again (the same as **Check again**). Not while a job runs. |
| Ctrl+F | Go to the search field of Apps, Cleanup, Storage or Projects |
| Ctrl+1 to Ctrl+9, Ctrl+0 | Open a section by its place in the sidebar: Ctrl+1 is Updates, Ctrl+0 the tenth |
| Alt+Up, Alt+Down | Open the section above or below in the sidebar |
| Ctrl+, | Open Preferences |
| Ctrl+L | Show or hide the Log |
| Esc | Close the open dialog or question, doing nothing; in a text field, leave it first |
| Tab, Shift+Tab | Move between the gear, the sections, Log, the window's buttons and the page's own controls |
| Enter, Space | Press the button, or tick the box, that has the focus |
| Enter | In Add an app, the same as **Look it up** |

The section keys and Ctrl+F do nothing while a dialog is open or you are typing in a text field.

### The Log

**Log** (Ctrl+L) shows, live, what the engine prints while it works: the commands it runs and what they answer.
It opens by itself when a job starts (an update, a cleanup, adding or removing an app), and the sidebar shows the
running job with **Show the log**. Hide it with the x or Ctrl+L. It is the place to look when something fails.

![The log while updating](../ui-cui-rs/screenshots/updates-log-dark.png)

## Updates

![Updates](../ui-cui-rs/screenshots/updates-light.png)

One card for each source that has something to install: system packages, Flatpak, Snap, developer tools (uv,
pipx, npm, pnpm, Bun, cargo, Homebrew), apps your computer builds itself, apps you added from GitHub or a vendor, and firmware. Each row shows the app's own icon
(from the Apps list, where Penjing knows the app), the version you have and the new one.

The list is there as soon as the window opens: it is what the last check found, and the line under the title says when
that was ("Checked 3 hours ago"). Penjing checks again by itself when that is older than most of a day, or when something
was installed or removed since, with Penjing or without. The round arrow checks now.

**Penjing's own update** stands at the top, when Penjing was installed with dnf or apt. **Update Penjing** asks first,
installs it, closes the window and opens the new version; the rest of the list is still there. A copy installed from the
download is updated by installing the new download over it: with reminders on, a quiet line under the title says when one
is out.

| Button | What it does | Password |
|---|---|---|
| **Update all (n)** | Asks first, then installs every update except firmware. Apps that are open are skipped. | The system's dialog may ask, once. |
| **Update** (on a row) | Asks first, then installs that one update. | The system's dialog may ask. |
| **i** (on a row) | Opens the app's page in your software centre, or its website. | No |
| **Check again** (Ctrl+R) | Looks at every source again. | No |
| **+** | Adds an app (see below). | Only to install a package or add a repository |

Both update buttons ask first:

![The question before Update all](../ui-cui-rs/screenshots/confirm-update-light.png)

- Penjing cannot take back an update of a package or a Flatpak. The question says so. Where it keeps the old version,
  Apps has a **Go back** button afterwards.
- A row marked **Order unknown** has a different version that may not be newer. It is shown so you can look, but
  Update all leaves it alone.
- **Can't be installed yet** lists updates the system knows of but cannot install, with the reason: something it
  needs is not there yet, it would remove another package, you put it on hold. They have no button. Most install on
  their own once what they wait for arrives; where it is up to you, the line says what you can do.

  ![Updates that can't be installed yet, each with its reason](../ui-cui-rs/screenshots/updates-held-light.png)

- Firmware has its own **Update** button on its card ("Update all skips this. Use Update below."), because a firmware
  update can need a restart. Update all never installs firmware, and its question says so.
- A source that failed shows the reason, and the other sources still work.
- **An app that cannot update now waits.** It is open, or its own updater needs something first, such as more free memory.
  Its row says what to do and has **Try again**. The other updates are done, and nothing counts as failed.

  ![An app that waits, with the reason and Try again](../ui-cui-rs/screenshots/updates-waits-light.png)


Below the cards:

- **A source is gone** appears when a repository you added does not exist any more: its maker deleted the COPR project
  or the PPA, or its server has said "not found" for three days. Your system leaves such a source out without a word, so
  its app would stay on its version for good. The card names the app. **Turn off** takes the source out of use, with the
  system's password dialog (Fedora; elsewhere your system's own software settings do it); the app stays installed.
  **Uninstall** is there when the app is on the Apps page. A server that is only slow or down is not named.

  ![A source that is gone](../ui-cui-rs/screenshots/updates-gone-light.png)

- **Up to date** lists the sources with nothing to do.
- **Not updated by anything** lists tools and apps that no source covers. **Find sources** looks on GitHub for
  where each one comes from; if it finds one, **Add** opens Add an app with that link, and you check that it is the
  right project. **Updated by hand** tells Penjing you look after that one yourself, so it is not named again; those
  are listed under **You update these yourself**, where **Watch it** lets Penjing look for their updates again. A
  Python environment that no longer loads its packages is listed here too, with the advice to rebuild it with uv.

### Add an app

The **+** button takes a link (the app's GitHub page, its page on Flathub, its download page, the link behind its
Download button, or an update feed), or a downloaded `.rpm`, `.deb`, AppImage or `.tar.gz` (the folder button chooses one).

![Add an app](../ui-cui-rs/screenshots/add-light.png)

**Look it up** finds where new versions come from and drafts a small file. You read it, change any line you like,
and press **Save** (or **Save and install**, when the app is not installed yet). From then on the app is updated
with the rest. For a downloaded file the button is **Save and install this file**. Installing a package may
ask for your password.

For a vendor with an official signed repository (Chrome, VS Code, AnyDesk and others), Penjing shows the vendor,
the repository and its signing key, and offers to add that repository instead: **Add repository and install**. It
checks the key against a fingerprint it already has, and asks first. The system's password dialog asks.

![A vendor's repository](../ui-cui-rs/screenshots/add-repo-light.png)

For an app on [Flathub](https://flathub.org), Penjing shows who makes it, whether Flathub has **verified** them, how much
it downloads, and what the app may use on your computer: your files, the internet, the camera. Nothing is installed until
you press **Install**. It then updates with your other Flatpak apps. A GitHub page works too, when its releases have
nothing for your computer and its README names the app on Flathub.

![An app on Flathub](../ui-cui-rs/screenshots/add-flathub-light.png)

**Not verified** means that Flathub has not checked who publishes the app there. Many good apps are not verified (VLC, for
one), so it is no alarm, but look at the app's page first. Penjing does not install an app that Flathub marks as ended.

## Apps

![Apps](../ui-cui-rs/screenshots/apps-light.png)

The apps you have, each with its own icon and where it came from: System package, Flatpak, Snap, AppImage, or
Added with Penjing. Only apps with a launcher are listed, as in your app menu. The search box finds an app by name,
package or source. The list beside it sorts: **Name**, **Biggest first**, **Most used**, **Last used**, or **Newest
first** (installed or updated last). How much and when an app was used comes from GNOME; on other desktops those
two keep the name order.
**Look again** (the arrows) reads the list again.

**Suggested by your agent.** An AI agent connected to Penjing can suggest an app by its link. It waits above the list,
with the link, where its updates would come from, and who publishes it. **See the publisher** opens their page,
**Install** asks first, and **Dismiss** takes it off the list. Nothing is installed until you decide. Penjing has not
checked who made it, and says so; for a vendor on its own list it says **Official signed repository**.

**Go back** is there for an app whose last update kept the version before it: an app Penjing unpacks itself, an
AppImage or a single program (Added with Penjing). It asks first, then puts that version back, with nothing to download.
Close the app before. What you saved in the app's folder stays; an older version may not read all of a newer one's
settings. **Update all** then leaves the version you went back from alone; its own Update button in Updates takes it
again, and a newer version is offered as always. An AppImage or a single program can go back from its first update with
Penjing 0.3.13 or newer. Flatpaks, Snaps and apps with
their own updater have no Go back; for system packages see Packages below.

![The question before an app goes back to the version before](../ui-cui-rs/screenshots/confirm-go-back-light.png)

**Uninstall** opens a question that shows what removing would do, before anything is removed:

![Uninstall](../ui-cui-rs/screenshots/uninstall-light.png)

- **The app and anything removed with it.** What the package manager's own simulation says: the app, and the
  packages that only it used (not the ones already unused before). If another app needs it, or the plan would take
  something the system needs (the kernel, the login manager, the package manager and the like), Penjing refuses
  and says why. There is no button then. On openSUSE only the app's own package goes. On Arch, apps are removed
  through PackageKit: without it Penjing says which package to install.
- **Files it leaves behind.** Settings, caches and state found by their exact names (`~/.config/NAME`,
  `~/.cache/NAME`, a Flatpak's `~/.var/app/ID`, and a short list of known apps). Never a fuzzy match. Settings and
  caches are ticked; a settings folder over 5 MB is shown as data instead, because an app's whole profile can sit
  there. **Your own data in the app** (a browser profile, messages, a library) is not ticked: tick it
  if you want it gone too.
- **How it goes.** A system package is removed through the system's password dialog. A Flatpak or Snap goes with
  its own tool. An AppImage, or an app Penjing installed, goes to the Trash. What you tick under leftovers goes to
  the Trash, so you can restore it.

**Remove** does it, with the live log, and then Penjing checks that the app is really gone and records it in
History. **Cancel** or Esc changes nothing.

### Packages

![Packages](../ui-cui-rs/screenshots/packages-light.png)

Every package of the system, also those without a launcher (Fedora, Ubuntu, Debian, openSUSE). The list begins with what
**You installed**; the rest came with your system or because something needs it. **Everything** shows all, and **No source**
the ones no repository has any more: from a file, or from a source that is off or gone. Nothing updates those.

With words in the search field the list shows every installed package that fits. **Search the sources** then looks in your
system's repositories. **Install** asks first and goes through the system's password dialog; an install that would remove
another package is refused. **Uninstall** opens the same preview as in Installed: what goes with it, and why Penjing refuses
when something else needs it.

A package named `lpf-...` is only a **builder**: the app itself may not be handed on by your system (Spotify, on Fedora with RPM
Fusion). After its install Penjing asks whether to build the app now. lpf then opens its own windows for the licence, the
package to install and your password. Later the app stands in Updates, under **Built on this computer**, when it must be built again.
Keep the builder: without it the app stays, but gets no more updates. lpf's own icons are hidden from your app menu, as
Penjing does what they do; **Preferences**, General, "Hide lpf's icons in the app menu" brings them back.

The **clock** beside a package lists the **older versions** its sources still have (Fedora, Ubuntu, Debian). Fedora and
Ubuntu keep few: mostly the one the release came with. Some vendors keep many. **Look** shows what would go back together,
because parts of one program need the same version. Penjing refuses when going back would remove, install or update something
else, when it would touch a part the system needs, or when more than 25 packages would go. **Go back** then does it, with the
system's password dialog. An older version can miss security fixes, so take the newer one again when it works for you:
**Update all** leaves the version you went back from alone until a newer one is out; its own **Update** button takes it.

![What going back would change](../ui-cui-rs/screenshots/older-plan-light.png)

### Get apps

![Get apps](../ui-cui-rs/screenshots/get-light.png)

Apps to pick from, by kind: browsers, AI assistants and coding agents, chat, documents, pictures and video, passwords,
games, developer tools and more. **Install** asks first and names the source. An app is in this list only when **its own
maker** publishes it for Linux: in the maker's signed repository (Brave, ChatGPT, Claude Code, VS Code), whose key Penjing
knows; in the maker's own releases that Penjing already knows (Claude, Antigravity, T3 Code); as the maker's own package
on npm (Codex CLI, Qwen Code); or on Flathub with the "verified" mark. A few tools come only with an installer script of
their maker (Hermes, the Antigravity CLI): Penjing runs no script from the internet, so **Get it** opens their page, and
once they are there Penjing keeps them up to date. A repository added since your root helper was installed asks you to
install the helper again (Preferences, Security). So some well-known apps are missing: others package VLC, Steam or Audacity there, and your system's own
software centre has them. An app you have already says **Installed**, wherever it came from. One that cannot be installed
here says why. On the command line: `penjing get`, and `penjing get brave`.

## Cleanup

![Cleanup](../ui-cui-rs/screenshots/cleanup-light.png)

A list of what can go, each with its size: package caches, unused packages, old kernels, logs, crash dumps, the
Trash, unused Flatpak runtimes, tool caches, old container images, build output, and more. Safe items are ticked
at first. The button says what is ticked ("Clean 4 items, 1.1 GB"), and **nothing is removed until you press it**
and agree to the question. **Select all** ticks the **Safe** rows shown (search narrows them); **Look first** and
**Can't undo** rows you always tick yourself. **Select none** unticks every row shown. The question says what
happens to what is ticked: your files go to the Trash, caches are made again, unused packages and old kernels are
removed by the package manager (which can install them again), and what can't be undone is named.

Each row has one short line, when it last changed, and its state where Penjing knows it: a leftover worktree's
Claude session ("Session archived" or "Session open"), a background job ("Job finished" or "Job stopped").
Open a row for the whole explanation. Search finds a row by any word in it; the list beside it sorts by size, age
(oldest or newest first) or name.

- A **lock** marks an item that needs root. The system's password dialog asks once for all of them. The
  package cache alone asks not at all if you turned the password off in Preferences > General and installed the root
  helper. Unused packages, old kernels, system logs and crash dumps always ask, as they cannot be undone or are never
  ticked by default. With the root helper of
  Penjing 0.3.1 or older it can ask twice: install it again. With a much older one, those four say "Update the helper"
  and are not cleaned until you do.
- The rows are in four cards. **Safe** (green): ticked, and it comes back by itself (a cache, a download). **Look
  first** (yellow): left unticked, as it may hold something you want. **Can't undo** (red): gone once cleaned, not to
  the Trash (emptying the Trash, a leftover git worktree); it starts unticked, and the question names it ("Cannot be
  undone"). **Information only** (blue): big but not safe to offer, with no box, and the Clean button never sends it.
- Broken and duplicate **menu entries** (an entry whose program is gone, which can hide the system's
  own; two entries starting the same app), dead links in `~/.local/bin`, and **leftovers of removed apps**: their cache,
  settings and data, only when Penjing can prove the app is gone (its uninstall, or the package manager's removal log),
  nothing installed has that name, and nothing touched the folder for 90 days. Caches are ticked; settings and data
  are unticked, so you look first. Everything goes to the Trash.
- **Temporary** rows are what developer tools (Node.js, pnpm, Cargo and a few more) left in the temporary folder. On Fedora
  and Arch that folder is held in memory, so cleaning it gives memory back to your programs. They start unticked.
- A cache that a tool prunes itself (uv, pnpm, npm) shows "up to" its size: the tool decides how much goes.
- A state is coloured too: green when settled ("Session archived", "Job finished"), yellow when something may still
  use it ("Session open", "Job stopped").
- Everything else of yours goes to the Trash. Caches are made again when needed.

![The question before a cleanup with the Trash ticked](../ui-cui-rs/screenshots/confirm-clean-light.png)

## Storage

![Storage](../ui-cui-rs/screenshots/storage-light.png)

Free space in your home folder, then **Look**, which finds big files (over 100 MB), copies of the same file, old
downloads and screenshots, and what each app keeps in its hidden folders (apps over 100 MB, biggest first). Search finds files and apps by name or
folder; big files sort by size, age or name. A long folder path is shortened in the middle.

- The bar on top shows where the space goes. Each row opens to show its parts: an app's cache, settings and data, or the
  files in a group. Old screenshots are shown as pictures.
- The eye opens a picture, document, sound or video. It is not there for anything that could run.
- The folder icon shows a file or folder in Files.
- The trash icon moves a file to the Trash at once, with no question. Files can restore it from there.
- **Old downloads** and **Old screenshots** came or last changed more than 30 days ago. Penjing cannot tell when you
  last opened a file, so nothing here means "not needed": look first. Your projects, programs you start from Downloads
  and your wallpaper are left out. **Move all to the Trash** (screenshots only) asks first.
- **Clear** (on an app's cache folder) asks first, then moves the cache to the Trash. The app makes it again when
  needed, so it may start slower once. Only caches have Clear. Settings and data go when you uninstall the app.

Nothing here asks for a password. To free the space, empty the Trash under Cleanup.

## Projects

![Projects](../ui-cui-rs/screenshots/projects-light.png)

Your projects (git repositories in your home folder) and the environments they use, both ways. **Shared
by your projects** lists each Python, Node version, Rust toolchain and Conda environment with what uses it: projects (a
venv built on it, `.python-version`, `.nvmrc`, `rust-toolchain`), Jupyter kernels, scripts in `~/.local/bin` and your
own services. **In use** (green) means something names it; **Default** (blue) is the one your system or tool starts by
default; **No link found** (yellow) means no file names it, which is not the same as unused: a script may still pick
it when it runs. Each says the one command that brings it back. **Projects** lists each project, newest change first,
with its languages and size; **Only here** means it has no copy on a server such as GitHub. Open a project for its
environments and its folder. Nothing here is changed or offered for deletion.

**What git says of each.** The row shows the branch, and as labels the two things that matter most: a conflict, only on this
computer, commits **to push**, files **not committed**, or commits **behind** its server. The box beside the search narrows
the list to one of these. Open a project for the whole sentence and its buttons:

![A project's git state](../ui-cui-rs/screenshots/projects-git-light.png)

- **Fetch** asks its server what is new (`git fetch`). No file, branch or commit of yours changes, and Penjing never
  commits, pulls or pushes. "Behind" is as git last heard, so fetch first when it matters. **Fetch all** asks for every
  project that has a server.
- A server that wants a login only a terminal can give, and a repository whose own settings start a program, are named in
  the message: run `git fetch` there yourself.
- **Open in** is there for VS Code, VSCodium, Cursor, Zed, GitKraken, Sublime Merge, gitg and Git Cola, when installed.
  **On GitHub** (or GitLab, Codeberg, Bitbucket) opens the project's page.

## Memory

![Memory](../ui-cui-rs/screenshots/memory-light.png)

What your apps hold in memory right now, biggest first (apps over 20 MB). **Stop** closes an app at once, after
asking. Unsaved work in it may be lost. No password.

## Startup

![Startup](../ui-cui-rs/screenshots/startup-light.png)

Apps that open when you log in, and work in the background. A switch turns each on or off, at once. No password.

## Battery

![Battery](../ui-cui-rs/screenshots/battery-light.png)

Shown only on a laptop with a battery.

- **Power mode** chooses power saver, balanced or performance. It applies at once.
- **Charge limit** stops charging at a level that keeps the battery healthier for longer. Move the slider, press
  **Apply**, and agree to the question. It stays after a restart. Set it back to its highest value to turn it off.
  This needs root: the system's password dialog asks, unless you installed the root helper and turned the password
  off for these jobs.

![The question before the charge limit](../ui-cui-rs/screenshots/confirm-battery-light.png)

Only one tool should set the charge limit: two that both do take turns, and the limit is whichever wrote last.
- **Your system's own setting** (GNOME: Settings > Power > Battery Charging, "Preserve Battery Health", which stops
  at 80%) comes first. While it is on, the page shows its limit and offers no slider. To choose your own, set it to
  "Maximize Charge" there; Penjing then keeps yours.
- **Another tool** that sets the limit too (TLP, asusctl, auto-cpufreq, a udev rule or another start-up service) is
  named in an amber box with how to keep only one. KDE's Power Management can set one too; the note says so on KDE.

![Another tool sets the limit too](../ui-cui-rs/screenshots/battery-conflict-light.png)

If this laptop offers neither, the page says "Nothing to set here".

## Health

![Health](../ui-cui-rs/screenshots/health-light.png)

Read-only checks: failed services, disk wear, battery health, start-up time (each part and the slowest services, one
per line) and filesystem errors in this start's log. A failed service names the command that says why, for
example `systemctl --user status syncthing.service`. **Battery on the charger** says when the battery fell while the laptop was plugged in, in the last 24 hours: the
laptop then used more than the charger gives (heavy work at once, or a phone or tablet charging from its other
USB-C port). A tick means nothing was found where it looked, not that all is well. Nothing here changes the system.

## Backup

![Backup](../ui-cui-rs/screenshots/backup-light.png)

**Save snapshot** records what is installed (system packages, Flatpaks, Snaps, developer tools, every app Penjing
updates, GNOME extensions and the addresses of extra repositories) in one file, to set up a new laptop the same way.
Tools with an installer of their own (Claude Code, Hermes) are in it by name and page only: a restore lists them for
you to install. Your files, logins and settings are not in it, nor what Updates shows under "Not updated by anything".
Keep a copy of the file somewhere else: on this laptop alone it is lost with it. It shows when
and where it was last saved. Restoring stays on the command line: the page shows the two commands to copy, a dry
run first. Restore only your own snapshots.

Below that, **What else is backed up** checks what exists only on this laptop: backup tools, git repositories
with no remote or with commits that were never pushed, and big data that git ignores. No password.

To quiet a warning about something you keep only here on purpose, list it in `~/.config/penjing/backup-ignore`, one
per line: a folder (`~/scratch`) skips its repositories and ignored data; `~/dev/proj:br/*` stops those local
branches counting as unpushed. A check shortened this way says so.

## Preferences

The gear in the sidebar, or Ctrl+,. Four tabs.

### General

![Preferences](../ui-cui-rs/screenshots/preferences-light.png)

- **Style.** Light, dark, or as the system says. It applies at once and is kept for the next start.
- **Colour.** The accent of buttons, switches and the background: neutral, violet, blue, green (the default),
  amber, orange, coral or rose. Point at a swatch for its name. It applies at once and is kept for the next start.
- **Bold text.** A switch, off by default. Ordinary text gets a heavier weight, which is easier to read for many
  people. It applies at once and is kept for the next start. If the laptop has a SemiBold or Bold Inter font
  (for example from the `rsms-inter-fonts` package), the labels and headings use it, so they stay a step heavier
  than the text under them.
- **Text size.** **Normal**, **Larger** (115%) or **Largest** (130%). Everything in the window grows with it,
  on top of the screen's own scale. A new size applies the next time the window opens: Preferences says so under
  the control, and **Restart now** closes the window and opens a new one at once. It is not offered while an
  update or a cleanup is running.

  ![Bold text on, Larger chosen: the note and Restart now](../ui-cui-rs/screenshots/preferences-text-light.png)

  ![The Updates page at Largest, on a 1366x768 screen](../ui-cui-rs/screenshots/updates-largest-light.png)

- **Reminders.** **Tell me when updates are waiting** is off until you turn it on. See below.
- **Top bar.** **When the window closes:** **Quit** (the default) or **Keep in the top bar**, which leaves Penjing's
  small icon there (see [Penjing in the top bar](#penjing-in-the-top-bar)). With the icon kept, **Start in the top
  bar at login** starts the icon alone when you log in (off by default). Where the desktop shows no icons in its
  top bar, the choice is greyed out and says why.

  ![Preferences > General > Top bar](../ui-cui-rs/screenshots/preferences-topbar-light.png)

- **Security.** **Ask for the password** is a switch for the battery limit and the package cache cleanup. On, both
  ask. Off, they run without the dialog. It needs the root helper (see below); without it the page says so and
  every root job asks. Cleaning old kernels, logs, crash dumps or unused packages, and installing or removing
  software, always asks. Changing this switch asks for the password
  once.

- **Updates.** **Wait before installing new versions** holds back new versions of uv tools and of npm, pnpm and Bun
  packages for some days (3 at first; or Off, 1 or 7): a bad release is usually found and taken back within days.

Another care tool you installed may add its own settings here.

### Sources

![Sources](../ui-cui-rs/screenshots/sources-light.png)

Where updates come from. Each source shows its tool, its version and where its updates come from. A switch turns
a source on or off; a source that is off is never checked or updated. A source whose tool is missing says so. If
Penjing can install what it needs (snapd for Snap, say), **Set up** asks first and then installs it through the
system's password dialog. Under **Official repositories** are the vendors' repositories set up on this laptop; they
update with System packages. **Get apps from their makers** opens the list to pick more from (see Apps); **+** on the
Updates page adds one by its link.

![The question before setting up a source](../ui-cui-rs/screenshots/confirm-setup-light.png)

### History

![History](../ui-cui-rs/screenshots/history-light.png)

Every change Penjing made, by day, newest first, in plain words: "Updated 3 apps and 7 system packages", "Cleaned 4
items, freed about 1.9 GB". A mark says how it ended: all of it, only a part, or not at all, and then why. A change
from the command line or an AI agent says so; the others came from this window. Open an entry to see everything in
it: what each source did, what did not work, and the command. "Also ran the updater for" names what a source was
asked to update when it does not say itself what it did. The arrows read it again.

![One entry opened: what each source did, and the command](../ui-cui-rs/screenshots/history-open-light.png)

### About

![About](../ui-cui-rs/screenshots/about-dark.png)

The version, **What is new** in it (from the changelog built into Penjing, so it needs no network), what Penjing
is, **How to use Penjing** (this page) and **Show the welcome again**. When a newer Penjing is out and reminders are
on, a line says so, with **See what is new**. After Penjing has updated itself, the Updates page says so once, with a
link here.

## Update reminders

Off until you turn them on in Preferences > General. When on, a systemd timer in your own account runs `penjing
remind` once a day, mid-morning or when the laptop is next on. It looks at every source, and if updates are
waiting, sends one desktop notification (clicking it opens Penjing). It installs nothing, never asks for a
password, and the check itself is not written to History (turning the switch on or off is). It does not repeat the
same count within 12 hours, and while Penjing's top bar icon runs, it tells you only when more updates are waiting
than it last said.

With reminders on, it also asks GitHub's public API once a day whether a newer Penjing is out. That is the only
network call Penjing adds, and with reminders off there is none. A newer one shows in About, in a quiet line on
Updates, and once in a notification. If reminders cannot be turned on here, the switch says why. Turn them off from the same switch. [SAFETY.md](SAFETY.md) has the details.

## Penjing in the top bar

Off until you choose **Keep in the top bar** in Preferences > General. The icon is a small program of its own,
`penjing-tray` (about 3 MB of memory), not the window kept hidden: closing the window ends the window. Its menu:

- **Open Penjing**, which a click on the icon does too;
- **3 updates waiting**, which opens the Updates page, or **Up to date**;
- **Check now**;
- **Quit**, which removes the icon until the window opens again (or the next login, with **Start in the top bar at
  login** on).

The count is the one the reminders keep, and the window's own checks update it. When it is older than four hours,
the icon checks again the same quiet way: no password, nothing installed, nothing in History. There is no CPU or
memory readout. While the icon runs, the daily reminder does not repeat its count: it sends a notification only
when more updates are waiting than it last said.

It is a StatusNotifierItem, the kind of tray icon KDE Plasma shows, and most other desktops whose panel has a
system tray. GNOME shows it with the **AppIndicator and KStatusNotifierItem Support** extension (the package
`gnome-shell-extension-appindicator` on Fedora, Ubuntu and Debian); without it, the choice is greyed out and
closing the window quits. Tested so far with GNOME 51 and that extension.

## The optional root helper

Four jobs need it: the battery charge limit, the cleanups that need root, adding a vendor's repository, and
upgrades on Arch. Everything else works without it. Install it once, in a terminal. It shows what it installs and
asks first. Penjing never runs it for you.

```bash
penjing helper
```

says whether it is installed here and prints the exact command for your install (the welcome shows the same
command with a Copy button). What the helper can and cannot do: [SAFETY.md](SAFETY.md).

## From the command line

Everything in the window is a command, and the window only runs them and shows what comes back. `penjing --help`
lists them all, and the README's [Using it](../README.md#using-it) shows the common ones:

```bash
penjing check                 # what is waiting
penjing update                # update everything, asking first
penjing clean --dry-run       # what can be cleaned
penjing history               # what Penjing changed
```

## For AI agents

An AI agent such as Claude Code can use Penjing through its MCP server (`penjing mcp`). It reads everything, and
its client asks you before each change. What cannot be undone, repositories, installs, restores, the Trash,
uninstalling an app and the password and reminder switches are not open to an agent at all. Every change an agent
makes is in History as "agent". See [For AI agents](../README.md#for-ai-agents-mcp) in the README and
[MCP.md](MCP.md).

## When something is wrong

Run `penjing doctor` and paste the result into an issue: [github.com/avtak/penjing/issues](https://github.com/avtak/penjing/issues).
It names no user, host or home folder; read it first, because its last lines quote error messages.

**"GitHub refused for now"**: without a login, GitHub allows 60 checks an hour from one internet address, and each
app from GitHub takes one. Wait an hour, or log in once with the [GitHub CLI](https://cli.github.com) (`gh auth
login`): Penjing then uses that login, for reading only, and the limit is 5,000 an hour.
