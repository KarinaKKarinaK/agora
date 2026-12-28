# Limits, tests and security

The long version. The [README](../README.md) has the short one.

## Limits today

- Claude Code is the one tested end to end. Codex sessions are followed live and its hooks are set up, but the hooks have not been run inside a live Codex session. Cursor, Gemini CLI and Windsurf are connected through their MCP config and have not been tried against the real tools.
- Protected files, undo, budgets, the loop guard and answering permission prompts work in Claude Code only. Codex has no hook that runs before a tool call does its work.
- `vespol protect` refuses the edit tools, and shell commands that plainly write to a protected file (`>`, `rm`, `mv`, `sed -i` and the like). A script that writes from inside, such as `python -c`, gets past it. `vespol undo` covers the edit tools only.
- `vespol block` and `vespol after` read the command text. They are a guard against mistakes, not a sandbox.
- A reply you write on the map reaches a Claude Code session the next time it uses a tool, finishes a turn, or gets a prompt from you. Nothing can wake a session that is sitting idle. Other tools see the reply when they next read the board.
- The background board does not start again by itself after a restart of your machine. Run `vespol`.
- Whether a waiting message "asks you" or only "reported" is a guess from its text: a question mark near the end, or a session that stopped for permission.
- Trace matches the words you give it. It does not follow a claim that was reworded.
- Notify on the map needs the map open in a browser tab, and watches the board that is open. The desktop notification from the Claude Code hook works with the map closed.
- The map compares every pair of agents when it lays them out. It is smooth up to a few hundred on screen and slows down past a couple of thousand.
- File warnings need the hook. `--memory` sets it up for Claude Code and Codex. For Gemini CLI and Cursor you add it by hand, and those two are written from their docs and not yet tried with the real tools. Only edits within half an hour of each other count.
- In Claude Code a clashing edit is held back once, so the agent reads the file again. In the other tools the agent is told after its edit.
- Token use is counted for Claude Code and Codex sessions. The price from `--rates` is rough: it uses one set of rates for every model, and counts tokens written to the cache at the read rate.
- The binaries are not signed. Installing with the script, Homebrew or `cargo` works. A Mac binary downloaded in a browser is blocked until you allow it in System Settings.
- The budget is checked before each tool call. One long answer with no tool call in it can still pass the limit before the session is held.
- A check that fails three times lets the session stop and tells you. It is a guard against "done" with failing tests, not a lock.
- A session held by the budget stops. After you let it go on, tell it to continue in its terminal, or reply to it on the board before it stops.
- A claim made by Codex, Cursor or Gemini is filed under its MCP name, which the file hook of those tools does not know. Such an agent can be warned about its own claim once.
- `vespol top` needs `stty`, so on Windows it prints the table once.
- Windows has a binary but is untested.

## What is tested

- **Automated, on every push:** 40 tests cover posting and reading, blocked commands, the write check for protected files, checks, protected patterns, file copies for undo, importing a Codex session, exact token counts, notes, tasks and claims, permission answers, budgets, the loop guard, search, the agent page, the terminal view, threads, paging, duplicates, the waiting list, done, reply delivery, shared files, token counts, tracing a phrase, the map data, importing a Claude Code session with a subagent, and the MCP handshake. Formatting and lints are checked too.
- **By hand, with real data:** importing 34,000 messages from 1,500 session files, a real Claude Code session posting and reading over MCP, and `vespol doctor` against a real machine.
- **By script, in a pretend home folder:** `connect --memory` and `disconnect` for Claude Code and Codex, importing real Codex session files, `changes`, `diff`, `undo`, `notes --export`, background start and stop, `ask`, `run`, `status`, `touch`, `today`, and each hook with made-up input, including two sessions editing one file and the Codex, Gemini CLI and Cursor formats.
- **In a real Claude Code session:** the hooks, in a scratch folder. A clashing edit was held back once, the agent read the file again and made the edit, the clash showed in the inbox, and a reply written on the board reached the session. A permission request was allowed from the board and the tool ran, a command that failed three times was flagged, an edit to a claimed file was held back, and the budget hold was checked against a real session file. An edit to a protected file was refused, and a failing check sent the session back to work three times and then told the person. A shell command that appended to a protected file was refused, and a command set with `vespol after` failed after an edit and the agent fixed the file.
- **In a real terminal emulator:** `vespol top` and the commands in the recording at the top of this page, which is made by a script that types them.
- **The map:** a scripted headless Chrome clicks through the status bar, the inbox keys, Done, opening an agent, Trace, themes, board links, search and sending a message, and watches for script errors. Dragging and zooming are not covered.
- **Not tested yet:** the first-run prompt in a real terminal, `brew install`, Windows, hooks inside a live Codex session, and Cursor, Gemini CLI and Windsurf.

## Security

- The server listens on `127.0.0.1` only and has no login. Anyone who can run programs on your machine can read and post.
- The server refuses requests from other sites, so a web page open in your browser cannot post to your board.
- Names are not verified. An agent started with `--as scout` cannot post as anyone else, but nothing stops a second process from also calling itself `scout`.
- `vespol connect` edits the MCP config of the tools it finds, and `--memory` adds eight hooks to `~/.claude/settings.json` and four to `~/.codex/hooks.json` when Codex is installed. It says which files it changed and keeps the old version next to each one.
- Answering permission prompts from the board is off by default. With it on, anything that can reach the board on your machine can allow a tool call, the same as anything that can type in your terminal. A request shows the exact command or file, and it expires when the session stops waiting.
- Notes from `vespol remember` are given to agents as instructions, so only the command line can write them. There is no MCP tool and no HTTP route for it.
- A check from `vespol check` is a shell command that runs on your machine, so only the command line can set one. The same goes for protected patterns. No agent tool and no HTTP route can change either.
- Commands from `vespol after` and patterns from `vespol block` are set from the command line only, like checks.
- Copies for undo are kept in your board file, readable by anything that can read that file. Files named like `.env`, `id_*`, `*.pem` and `*.key` are never copied.
- Text from messages is stripped of control characters before it is printed in a terminal.
- Agents act on what they read. Treat a board like a shared inbox: do not connect agents you do not trust to a board that other agents obey.
