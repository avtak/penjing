# Contributing to Penjing

Thank you for helping. Penjing grows by sources, checks and tested systems, and most contributions are small.

## Ways to help

- **Try it and tell us.** Run Penjing on your distribution and desktop. Something wrong or odd: open an issue with
  what happened and the output of `penjing doctor`. Everything worked somewhere new: an issue saying so helps too.
- **Add a source or a check.** A plugin is a folder with a `plugin.toml` and a program in any language that prints
  JSON: [PLUGINS.md](PLUGINS.md).
- **Add an app or a vendor's repository.** An app Penjing should keep updated: [APPS.md](APPS.md). A vendor's
  official signed repository goes in `repos/vendors.toml`, with the key's fingerprint copied from the vendor's own
  documentation (say where in the pull request).
- **Run the VM round** on a distribution that is not in the README's table (below).
- **Fix a bug** from the issues.

For anything bigger than a fix, open an issue first, so we can agree on the shape before you spend time on it.

## Build and test

You need Rust 1.89 or newer, a C compiler and the X11 headers (the README's Install section lists the packages).

```bash
make build                 # the engine (penjing) and the window (penjing-cui)
make test                  # both crates' tests
cargo clippy --release --all-targets -- -D warnings          # and the same in ui-cui-rs/
make lint                  # before every push: shellcheck on every script, execute bits, Python syntax
```

CI runs all of this on every push and pull request, on stable Rust and on 1.89.

Run what you built without installing it:

```bash
target/release/penjing check
PENJING_BIN=target/release/penjing ui-cui-rs/target/release/penjing-cui
```

`ui-cui-rs/README.md` explains the window, its fake engine (nothing changes) and its screenshot tool.

### The VM round

`test/vm/fetch.sh` downloads the images, once. `test/vm/vmtest.sh ubuntu|ubuntu26|debian|fedora|opensuse|arch` boots a fresh cloud image of that distribution, follows
the README's install steps as a new user, then runs `test/vm/checks.sh`: updates, cleanup, the root helper, adding
an app, MCP, German and English, uninstall. It needs qemu and KVM, and never touches your own system. Never run
`checks.sh` on your own computer: it updates, cleans and uninstalls. On a laptop with a small charger,
`PENJING_VM_CPUS=2` gives the VM two cores instead of four, which uses less power. Without room for a VM, run the
same round on GitHub's machines: Actions, VM round, Run workflow (in your fork too).

## What every change keeps true

Penjing runs with root and changes people's computers, so these hold for every change:

- **Show before doing.** A cleanup or a change lists what it will do first; nothing irreversible is ticked by default.
- **Never remove the user's work.** When in doubt, keep it, or move it to the Trash.
- **Root only through the helper's named jobs**, each with checked arguments. A change to `helper/` needs a reason
  in the pull request and a careful review.
- **Check afterwards.** Read the system's state after an action; do not trust an exit code alone.
- **No telemetry and no new network destinations** beyond where the software itself comes from.
- **Plain English in the interface:** say what happens and why, in short sentences, without jargon.

## Pull requests

- One change per pull request, with a message that says what changed and why.
- Say how you tested it (which system, which commands, or which VM).
- CI must be green.
- Your contribution is under the GPL-3.0-or-later, like the rest of Penjing. By sending it, you confirm that you
  wrote it or may contribute it, and you agree that avtak may also license it under other terms (for example for a
  version of Penjing for another platform). It stays available under the GPL-3.0-or-later here either way.
- The name and the logo are covered by [TRADEMARKS.md](TRADEMARKS.md), not by the licence.

## Releases

The maintainer makes them: the version in both `Cargo.toml` files, `docs/releases/v<version>.md`, the CHANGELOG
and the AppStream release line, `tools/catalogue.py` (every app in Get apps still verified on Flathub), then the **Release** workflow in GitHub Actions, which builds, tests and publishes
the tarball, `.deb` and `.rpm` on a page of their own. A version that
has a tag already is refused, and a published one is never built again, so older releases stay as they were.

## Security

A security problem goes privately, never in an issue: see [SECURITY.md](SECURITY.md).

## For AI coding agents, and conduct

[AGENTS.md](AGENTS.md) tells coding agents (and people in a hurry) how to build, test and change Penjing safely.
Everyone taking part keeps to the [Code of Conduct](CODE_OF_CONDUCT.md).

Be kind and specific, in issues and in reviews.
