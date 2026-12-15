# Penjing for AI agents (MCP)

`penjing mcp` serves Penjing over the [Model Context Protocol](https://modelcontextprotocol.io) on stdin and
stdout. Any MCP client can use it.

## Connect

Claude Code, for every project:

```bash
claude mcp add --scope user penjing -- penjing mcp
```

Other clients: run the command `penjing mcp` (stdio transport). If `penjing` is not on the client's `PATH`, give
the full path, e.g. `~/.local/bin/penjing mcp`.

## Tools

Reading (marked read-only; a client may run them without asking):

| Tool | Answers |
|---|---|
| `check_updates` | what is waiting, per source, with versions; also updates that cannot be installed yet, and why |
| `list_cleanup` | what Cleanup would remove, per item, with its id and size |
| `care_status` | power mode, charge limit (and any other tool that sets it too), memory per app (ids for `stop_app`), startup apps and jobs |
| `list_sources` | every source: on, off or not usable and why, its tool and version |
| `coverage` | installs no source updates, and Python environments left on an old Python |
| `repositories` | vendors with an official signed repository, and which are set up |
| `big_files` | big and duplicate files in the home folder |
| `app_data` | what hidden folders hold, per app |
| `projects` | the projects and the environments each uses, and what uses each environment (read from files) |
| `list_apps` | the apps installed here that have a launcher: id, name, source, package or app ID, size, icon file. Reading only |
| `health_checks` | failed services, disk wear, battery health, boot time, filesystem errors; backup tools, and what exists on this computer only |
| `uninstall_preview` | what removing an app would take with it, and the files it leaves behind, or why it is refused. Only the plan: uninstalling stays yours |
| `doctor` | what a bug report needs (names no user, host or home folder) |
| `history` | the last changes Penjing made |

Changing (marked as changes, so the client asks you before each call):

| Tool | Does |
|---|---|
| `update` | installs waiting updates: all, one source, or named items |
| `clean` | cleans the named Cleanup items |
| `set` | changes a care setting (power mode, charge limit, an app or job at startup). The charge limit is refused while the system's own battery setting is on |
| `stop_app` | stops an app from the memory list |
| `set_source` | switches an update source off (back on is yours, in Preferences) |

## What an agent may not do

An agent can be talked into things by what it reads (a web page, a file, an issue). So the MCP server offers only
the tools above, and it runs every one of them as an agent (`PENJING_CALLER=agent`). The engine refuses these to
anything marked that way, so a tool cannot be steered into them:

- cleanup items that cannot be undone or are not ticked by default (the Trash, worktrees, unused packages, old
  kernels, containers with data);
- updating a source you switched off, or firmware;
- switching care plugins or the system's own packages off, and switching any source back on;
- the password setting, and turning update reminders on or off.

Not offered at all: adding or removing repositories, installing apps or tools, restoring a setup, moving files to
the Trash, clearing an app's cache, uninstalling an app (the engine refuses `uninstall` to an agent; only its dry run, the
plan, is allowed). Those stay in the window and the command line, where you see exactly what happens.

**The MCP server is the gate, not the engine alone.** The mark is an environment value that the caller sets, so an
agent that can run shell commands can run `penjing` without it, and then it acts as you, like anything you could
type. The engine cannot tell the two apart. What binds such an agent is your own confirmation: with no terminal and
no `-y`, an update, a cleanup, stopping an app, moving files to the Trash or clearing a cache is refused ("there is
no terminal to ask on. Run it in a terminal, or add -y"), and an agent that adds `-y` is bound only by what its
client asks you before it runs a shell command. So: connect agents through `penjing mcp`, and keep your client's
prompts for shell commands switched on. Do not give an agent a shell that never asks and expect Penjing to stop it.

Arguments are checked against each tool's schema; anything unexpected is refused, not ignored. Every change an
agent makes is recorded in the history as "agent" (`penjing history`, or Preferences > History in the window).
