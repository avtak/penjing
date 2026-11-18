# Changelog

## Unreleased

- **One question before every change.** Update all, updating one app, Clean selected, adding a vendor's
  repository, setting up a source and the battery charge limit now ask first, in the same shape as Stop, Clear
  and the Trash: a title with the count, then what happens, what it may ask (the password dialog) and whether it
  can be undone.

## 0.1.0 (preview)

The first public version. Linux only. Free software under the GPL-3.0-or-later; the name and logo: TRADEMARKS.md.

- **Updates** from system packages (PackageKit for dnf, apt and zypper; pacman on Arch), Flatpak, Snap, uv, pipx,
  npm, Bun, cargo, tools that update themselves, apps from GitHub releases and vendor feeds (`penjing add` drafts one from a
  link, and finds the program inside an archive), and firmware (fwupd).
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
