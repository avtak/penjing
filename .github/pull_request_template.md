## What changed and why

<!-- One change per pull request. Say what it does and the reason. Link the issue if there is one. -->

## How it was tested

<!-- Which system (distribution, desktop), and which commands or which VM round (test/vm/vmtest.sh ...).
     Anything that really installs or removes needs the VM round. Say what you could not test. -->

## Checklist

- [ ] CI is green (build, tests, clippy, shellcheck)
- [ ] Docs updated: README, `CHANGELOG.md`, and `docs/MCP.md` or `docs/SAFETY.md` where they apply
- [ ] The rules in [CONTRIBUTING.md](https://github.com/avtak/penjing/blob/main/CONTRIBUTING.md) hold: show before doing, never remove the user's work, root only through the helper's named jobs, check afterwards, plain English in the interface
- [ ] No new network destination and no telemetry
- [ ] The agent refusals in the engine are not weakened (`history::agent()`, `src/main.rs`, `src/mcp.rs`)
