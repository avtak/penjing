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
| `care_status` | power mode, charge limit, memory per app (ids for `stop_app`), startup apps and jobs |
| `list_sources` | every source: on, off or not usable and why, its tool and version |
| `coverage` | installs no source updates, and Python environments left on an old Python |
| `repositories` | vendors with an official signed repository, and which are set up |
| `big_files` | big and duplicate files in the home folder |
| `app_data` | what hidden folders hold, per app |
| `list_apps` | the apps installed here that have a launcher: id, name, source, package or app ID, size, icon file. Reading only |
| `history` | the last changes Penjing made |

Changing (marked as changes, so the client asks you before each call):

| Tool | Does |
|---|---|
| `update` | installs waiting updates: all, one source, or named items |
| `clean` | cleans the named Cleanup items |
| `set` | changes a care setting (power mode, charge limit, an app or job at startup) |
| `stop_app` | stops an app from the memory list |
| `set_source` | switches an update source on or off |

## What an agent may not do

An agent can be talked into things by what it reads (a web page, a file, an issue). So Penjing's engine refuses
these whenever it is called as an agent, not only through MCP:

- cleanup items that cannot be undone or are not ticked by default (the Trash, worktrees, unused packages, old
  kernels, containers with data);
- updating a source you switched off, or firmware;
- switching care plugins or the system's own packages off;
- the password setting.

Not offered at all: adding or removing repositories, installing apps or tools, restoring a setup, moving files to
the Trash, uninstalling an app (the engine refuses `uninstall` to an agent, also as a dry run). Those stay in the window and the command line, where you see exactly what happens.

Arguments are checked against each tool's schema; anything unexpected is refused, not ignored. Every change an
agent makes is recorded in the history as "agent" (`penjing history`, or Preferences > History in the window).
