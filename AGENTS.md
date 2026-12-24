# Instructions for AI coding agents

Penjing updates a Linux laptop from every source (system packages, Flatpak, Snap, uv, pipx, npm, cargo, apps from
GitHub, firmware) and looks after it (cleanup, storage, memory, startup, battery, health, backup). It runs with
root through polkit and changes people's computers, so safety comes before features. People can read this file too.

## Map

| Path | What |
|---|---|
| `src/` | the engine, binary `penjing`: commands (`main.rs`), plugin runner (`plugin.rs`), MCP server (`mcp.rs`), history (`history.rs`), adding and updating apps (`apps.rs`, with one file per job in `apps/`), the apps to pick from (`catalogue.rs`), the last check's answer for the window's start (`last_check.rs`), repositories (`repos.rs`) |
| `plugins/` | one folder per source or care tool: `plugin.toml` plus a program that prints JSON ([PLUGINS.md](PLUGINS.md)) |
| `src/bin/penjing-tray/` | the optional top bar icon, binary `penjing-tray` |
| `ui-cui-rs/` | the window, binary `penjing-cui`, a separate crate over the vendored CUI C library; `fake/penjing` is a fake engine ([ui-cui-rs/README.md](ui-cui-rs/README.md)) |
| `helper/` | the optional root helper `penjing-root` and its polkit actions: one named job per action |
| `apps/`, `repos/vendors.toml` | app manifests ([APPS.md](APPS.md)) and vendors' signed repositories with pinned key fingerprints |
| `repos/catalogue.toml` | the apps in Get apps. Only an app its own maker publishes (a vendor above, or Flathub's "verified" mark); `tools/catalogue.py` asks Flathub again |
| `tests/` | Rust integration tests of the plugins; unit tests are inside `src/` |
| `test/vm/` | the VM round: a fresh cloud image per distribution (qemu and KVM) |
| `test/distros/` | podman containers per distribution, for `penjing check` and the setup round trip |
| `docs/` | `SAFETY.md` (what Penjing touches), `MCP.md` (agent tools), `DETAILS.md` (how each part works) |
| `data/` | what an install puts beside the programs: the reminder's systemd timer and the AppStream entry |
| `packaging/` | the stores: `copr/` (`.copr/Makefile` calls it), `apt/`, `aur/`; `.github/workflows/publish.yml` runs them |
| `install.sh`, `Makefile`, `tools/` | install, uninstall, tarball, `.deb` and `.rpm`; `lint.sh`, the check before every push |

The window never changes anything itself: every action is `penjing <command>` and the engine's JSON comes back.

## Build, test, check

Rust 1.89 or newer (the minimum in `Cargo.toml`), a C compiler and the X11 headers. Two crates: the root and `ui-cui-rs/`.

```bash
make build
make test
cargo clippy --release --all-targets -- -D warnings
(cd ui-cui-rs && cargo clippy --release --all-targets -- -D warnings)
make lint                  # before every push: shellcheck on every script, execute bits, Python syntax
python3 -m py_compile $(git ls-files 'plugins/*.py' 'plugins/**/*.py')
```

CI builds and tests on stable Rust and on 1.89; clippy, shellcheck and the Python check run on stable only. Fix warnings; do not silence them. Run `target/release/penjing check`
to read what is waiting; it only reads.

## Code rules

The computer checks what it can (`make lint`, Clippy in CI), so a review can look at what the code does.

- **One format.** `cargo fmt` in both crates, before every commit.
- **One job for each file,** named after it: `src/apps/swap.rs` puts a new install in an old one's place. A folder of
  files has its list in the file beside it (`src/apps.rs`), never a `mod.rs`. At most 800 lines before the tests; a few
  older files are longer and may only shrink (`tools/lint.sh` names them).
- **One job for each function,** at most 100 lines. A table (one arm for each command) may be longer, with
  `#[expect(clippy::too_many_lines, reason = "...")]`.
- **Nothing is public without a user:** no `pub`, then `pub(super)`, then `pub(crate)`.
- **Errors are sentences for the user,** passed up with `?`. No `unwrap()` outside tests: say what to do instead.
- **A folder or lock cleans up after itself** with `Drop` (`Work` in `src/apps/apt_repo.rs`), so no early return forgets it.
- **Comments say why,** with the date when a real case taught it. What the code does, its names say.
- **Tests sit beside the code they test;** a test of a whole command goes in `tests/`, with stand-in programs and a
  throwaway home.
- **Moving code and changing it are two commits,** so a move can be checked for being only a move.
- **No new crate** for what 20 lines can do. Each one is more code that runs with the user's rights.

## Run the window safely

Never start the window against the real engine on a developer's own machine to try a change: a click can update,
clean or remove for real. Use a private X server, a throwaway home and the fake engine, which only prints what an
action would do:

```bash
Xvfb :98 -screen 0 1200x800x24 -nolisten tcp &
sandbox=$(mktemp -d)
DISPLAY=:98 HOME=$sandbox XDG_CONFIG_HOME=$sandbox/.config CUI_RENDERER=software \
  PENJING_BIN=$PWD/ui-cui-rs/fake/penjing ui-cui-rs/target/release/penjing-cui
```

`PENJING_CUI_PAGE=cleanup` (and the other variables in `ui-cui-rs/README.md`) opens a section. For screenshots of
every section, `ui-cui-rs/tools/shots.sh` does the same on its own display (needs `xdotool` and ImageMagick).
Change the fake engine when you change the shape of the engine's JSON.

## Anything that really installs or removes

Unit tests and the fake engine do not prove it. Run the VM round on a distribution:

```bash
test/vm/vmtest.sh ubuntu    # or debian, fedora, opensuse, arch
```

It needs qemu and KVM and never touches your system. Never run `test/vm/checks.sh` on a real computer: it updates,
cleans and uninstalls. If you cannot run a VM, say so in the pull request; do not claim the change is tested.

## Rules every change keeps

- **Show before doing.** A cleanup or change lists what it will do first. Nothing irreversible is ticked by default.
- **Never remove the user's work.** When in doubt keep it, or move it to the Trash.
- **Root only through the helper's named jobs**, each with checked arguments. Never add `sudo`, never ask for a
  password. A change to `helper/` needs a reason in the pull request and a careful review.
- **Check afterwards.** Read the system's state after an action. An exit code alone is not proof.
- **No telemetry, no new network destination** beyond where the software itself comes from.
- **Plain English in the interface:** short sentences, what happens and why, no jargon.

## The agent refusals stay

The engine refuses an agent (`PENJING_CALLER=agent`, which `penjing mcp` sets for every tool) what the window and
the command line keep for the user. The check is `history::agent()` in `src/history.rs`. It is used in
`src/main.rs` (switching care plugins or the system's packages, the password setting, the waiting period, firmware and sources that
are off, repositories, installs, `save-app`, setup restores, the Trash and cleared caches) `src/apps/commands.rs` (an
app's first install) and `src/care.rs` (cleanups that cannot be undone). `src/mcp.rs` decides which tools exist and what their arguments may be, and
refuses permanent cleanup items too. The mark is set by the caller, so the MCP server is the gate: an agent with a
shell acts as the user. Do not claim in a document that the engine refuses an agent "however it is called". What
holds for every caller is that a change with no terminal and no `-y` is refused (`care::confirm`). An agent can be
talked into things by what it reads, so:

- Never weaken, bypass or remove these checks, and never make them depend on an argument or an environment value
  the caller chooses.
- Never add an MCP tool for repositories, installs, setup restores, the Trash or the password setting.
  `suggest_app` only puts a link on the user's list (`src/suggest.rs`); accepting or dismissing it stays the
  user's. Anything that fetches a link an agent chose goes through the address check (`src/netguard.rs`).
- A command that updates, cleans, installs or removes asks first: `-y`, or a terminal to ask on, or nothing happens
  (`care::confirm`, or `ask::ask` for an install). Never "no terminal means yes". Settings and `repo remove` do not ask.
- A new change tool is marked as a change (`readOnlyHint: false`), checks its arguments against its schema and
  lands in the history as "agent".
- Keep `checks_refuse_what_an_agent_may_not_do` in `src/mcp.rs` passing, and extend it when you add a refusal.

## Which docs go with which change

- User-visible change: the README (its table of what it does and tested systems, when they change) and `CHANGELOG.md`.
- MCP tools or refusals: `docs/MCP.md`, and the README's "For AI agents" section. What Penjing touches or does as
  root: `docs/SAFETY.md`.
- Plugin contract: `PLUGINS.md`. App manifests: `APPS.md`. Window: `ui-cui-rs/README.md`. Behaviour in detail:
  `docs/DETAILS.md`.
- A tested distribution: the README's "Tested on" table, after a VM round.
- A change to `Cargo.lock` or the vendored CUI: run `tools/notices.py` and commit `THIRD-PARTY-NOTICES` (CI checks it).

## Pull requests

One change per pull request; say what changed, why, and how you tested it (system, commands or VM). See
[CONTRIBUTING.md](CONTRIBUTING.md) and [CODE_OF_CONDUCT.md](CODE_OF_CONDUCT.md). Do not push to `main`. Do not commit
secrets or personal paths. Report a security problem privately ([SECURITY.md](SECURITY.md)), never in an issue.

Copilot reviews each pull request by itself. Check every comment against the code and the tests before acting on it: fix
what is real, and say in the pull request which comments you did not take and why. The maintainer decides the merge.
Small fixes (a typo, a link) may go without a pull request, so the review is kept for changes that need one.
