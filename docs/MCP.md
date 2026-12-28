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
| `big_files` | big and duplicate files in the home folder, and downloads and screenshots older than 30 days |
| `app_data` | what hidden folders hold, per app |
| `projects` | the projects and the environments each uses, and what uses each environment (read from files) |
| `list_apps` | the apps installed here that have a launcher: id, name, source, package or app ID, size, icon file. Reading only |
| `app_catalogue` | the apps in **Get apps**: what each is, who makes it, whether it is installed or cannot be here, and why. Only the list: installing one stays yours |
| `health_checks` | failed services, disk wear, battery health, boot time, filesystem errors; backup tools, and what exists on this computer only |
| `uninstall_preview` | what removing an app would take with it, and the files it leaves behind, or why it is refused. Only the plan: uninstalling stays yours |
| `doctor` | what a bug report needs (names no user, host or home folder) |
| `history` | the last changes Penjing made |

Changing (marked as changes, so the client asks you before each call):

| Tool | Does |
|---|---|
| `update` | installs waiting updates: all, one source, or named items. An app from GitHub or a vendor's page only when its update is waiting: never a first install, an older version or a local build |
| `clean` | cleans the named Cleanup items |
| `set` | changes a care setting (power mode, charge limit, an app or job at startup). The charge limit is refused while the system's own battery setting is on |
| `stop_app` | stops an app from the memory list |
| `set_source` | switches an update source off (back on is yours, in Preferences) |
| `suggest_app` | puts an app on your suggestions list, by its link (below). Installs nothing |

## Suggesting an app

For an app that is in **Get apps** (`app_catalogue`), an agent only names it: you press Install there. An agent that
finds another app online can suggest it with `suggest_app` and its link: a GitHub page or a download page.
The link is all it gives: no name, no description. A link to Flathub is refused: you add such an app yourself with the **+**,
where you see its maker and what it may use. Penjing then:

1. accepts only `https://` with a public web address, in plain ASCII: no `localhost`, no number address, no port,
   no user name, no names such as `.local`, `.lan` or `.internal`, and the name must not lead to a local address;
2. reads the link as `penjing add LINK` does, through an address check in Penjing itself: every connection, also
   after a redirect or to a feed the page names, goes only to a public address on port 443. So a link an agent was
   given cannot make Penjing reach this computer or your local network. It reads without your GitHub login, takes
   no page or feed over 5 MB, looks into an archive only up to 50 MB, and stops after 3 minutes;
3. suggests what installs into your home folder (an AppImage, a program, an archive), or the official signed
   repository of a vendor on Penjing's own list (its key is pinned, the card says so, and Install asks for your
   password). An app that comes only as a system package (`.rpm`, `.deb`) from anywhere else, which would be
   installed as administrator and may be unsigned, is refused: you can add it yourself with the **+** in Apps. The
   app gets no command in `~/.local/bin` whose name is a command already (`sudo`, `git`, anything on your PATH);
   a plain program that would be that command itself is refused. So is an app that is in Penjing's list already, and one
   that would get the name of an app Penjing knows by itself (it would take over that app's updates). Looking at a link starts no program;
4. keeps what it found on a short list (`~/.local/state/penjing/suggestions.json`, readable only by you, at most
   10, each for 14 days). A full list refuses a new one, and a link already waiting is refused, not replaced, so an
   agent can neither push yours out nor change a card while you look at it. An agent may try 20 suggestions a day.

Penjing's Apps shows each one as "Suggested by your agent": the link, where updates would come from and who
publishes it, as the source names them (a GitHub account, a web address), and a line that Penjing has not checked
who made it. **Install** asks you first, then saves the manifest exactly as it was when the card was made (a card
whose suggestion changed since is refused: look again) and installs the app (`penjing suggestions accept ID -y`).
The app's file is downloaded then, as for any app you add, and checked by the manifest's rules: against the
checksum its source publishes, where it publishes one. **Dismiss** takes it off the list. Both are yours: the
engine refuses them to an agent. The suggestion and your decision are in the history. On the command line:
`penjing suggestions`.

After Install, the app is like any other you added: Penjing checks its source for updates directly, not through
the address check, which is only for the agent's link.

A tool call that takes too long is stopped with an error, so a stuck call cannot hang the server: `suggest_app`
after about 3 minutes, a reading tool after 10. Changes (`update`, `clean`, `set`, `stop_app`, `set_source`) are
never stopped halfway, since that could leave the system worse.

## What an agent may not do

An agent can be talked into things by what it reads (a web page, a file, an issue). So the MCP server offers only
the tools above, and it runs every one of them as an agent (`PENJING_CALLER=agent`). The engine refuses these to
anything marked that way, so a tool cannot be steered into them:

- cleanup items that cannot be undone or are not ticked by default (the Trash, worktrees, unused packages, old
  kernels, containers with data);
- updating a source you switched off, or firmware;
- switching care plugins or the system's own packages off, and switching any source back on;
- the password setting, the waiting period for new versions, and turning update reminders on or off.

Not offered at all: adding or removing repositories, installing apps or tools, restoring a setup, moving files to
the Trash, clearing an app's cache, putting an app back to an older version, uninstalling an app (the engine refuses `uninstall` to an agent; only its dry run, the
plan, is allowed), and installing or dismissing a suggestion. Those stay in the window and the command line, where
you see exactly what happens. An agent may only suggest an app; installing it is yours.

**The MCP server is the gate, not the engine alone.** The mark is an environment value that the caller sets, so an
agent that can run shell commands can run `penjing` without it, and then it acts as you, like anything you could
type. The engine cannot tell the two apart. What binds such an agent is your own confirmation: with no terminal and
no `-y`, an update, a cleanup, stopping an app, moving files to the Trash or clearing a cache is refused ("there is
no terminal to ask on. Run it in a terminal, or add -y"), and an agent that adds `-y` is bound only by what its
client asks you before it runs a shell command. So: connect agents through `penjing mcp`, and keep your client's
prompts for shell commands switched on. Do not give an agent a shell that never asks and expect Penjing to stop it.

Arguments are checked against each tool's schema; anything unexpected is refused, not ignored. Every change an
agent makes is recorded in the history as "agent" (`penjing history`, or Preferences > History in the window).
