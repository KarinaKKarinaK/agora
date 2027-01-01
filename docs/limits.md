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
- `vespol spawns` and `vespol unused` read Claude Code sessions only. The first run reads every session once, which takes a few minutes on a long history. After that only sessions changed inside the window are read.
- `vespol spawns` describes what happened. It cannot say what the same task would have cost without subagents. Time worked is the sum of gaps between model replies shorter than five minutes, so a tool that runs longer than that is not counted. "Before any command had come back" looks at shell commands only: a session that read files first still counts as early.
- A subagent that runs in the background hands control back at once, so the session does not count as waiting on it.
- `vespol unused` knows that a skill was called or its slash command typed. It cannot tell whether a line in `CLAUDE.md` or a note was followed. Guard rails are counted from the version that added this, and one that never stepped in may still be the one you want.
- `vespol spawn-limit` counts per session and is enforced in Claude Code, where a tool call can be refused before it runs. Two subagents started in the same instant are both counted.
- A claim is kept alive by the tool calls of the session that owns it, which needs the hook. A claim made by a person or a script lapses after the claim life unless it is claimed again.
- The failing test and its values are picked out of a check's output by a list of markers for cargo, pytest, jest, go test and compiler errors. Other runners get the end of the output only.
- `vespol top` needs `stty`, so on Windows it prints the table once.
- Windows has a binary but is untested.

- Local sessions come from Pi and opencode. opencode is read from its own database, in the layout version 2.7 writes. An agent is priced at the model it used last.
- `vespol try` runs Pi as it is, Claude Code with `--permission-mode acceptEdits` and Codex with `-s workspace-write`. They edit files in the folder without asking. Look at `vespol changes` before you keep the result.
- `vespol setup` runs the install command a project gives in its README. vespol has not checked what it installs.
- The helper and `offload` use a small model. Its titles, summaries and answers can be wrong, and they are marked as written by it.
- `vespol distill` judges an example by how it ended: it is kept when every call came back, the last one did not fail and the agent had the last word. That is not the same as the work being right. Each example stands alone, so a request that leaned on an earlier one in the session is missing that context. Its filter for secrets looks for known marks, logins inside addresses and `sk-` keys, and misses others.
- The questions before `setup`, `pull`, `try` and `use --command` need a terminal, and a program can fake one. The Claude Code hook refuses those commands for agents, which covers sessions with hooks on and nothing else.
- vespol talks to Ollama on this machine only. An `OLLAMA_HOST` that points elsewhere is refused.
- `vespol try` stops an agent after 30 minutes and ends what it started, found through `pgrep`. A process that detached itself can run on.
- The map has three themes: Graphite, Navy and Sand, the light one. A saved Copper choice falls back to Graphite.

## What is tested

- **Automated, on every push:** 66 tests cover reading an opencode database, the export of what sessions did (calls rewritten for Pi, failed, looping and secret-holding examples left out), commands only the person may run, reading Pi sessions, jobs and prices per model, model names that are safe to pass on, how each runner is started, the training set export, every read-only MCP tool, posting and reading, what a session did (subagents started and back, the first command result, edits, skills), the delegation report, the subagent limit, guard rails and notes that did nothing, claims that lapse and standing by, what is picked out of a failing check, blocked commands, the write check for protected files, checks, protected patterns, file copies for undo, importing a Codex session, exact token counts, notes, tasks and claims, permission answers, budgets, the loop guard, search, the agent page, the terminal view, threads, paging, duplicates, the waiting list, done, reply delivery, shared files, token counts, tracing a phrase, the map data, importing a Claude Code session with a subagent, and the MCP handshake. Formatting and lints are checked too.
- **By hand, with real data:** importing 34,000 messages from 1,500 session files, a real Claude Code session posting and reading over MCP, and `vespol doctor` against a real machine.
- **By script, in a pretend home folder:** `connect --memory` and `disconnect` for Claude Code and Codex, importing real Codex session files, `changes`, `diff`, `undo`, `notes --export`, background start and stop, `ask`, `run`, `status`, `touch`, `today`, and each hook with made-up input, including two sessions editing one file and the Codex, Gemini CLI and Cursor formats.
- **In a real Claude Code session:** the hooks, in a scratch folder. A clashing edit was held back once, the agent read the file again and made the edit, the clash showed in the inbox, and a reply written on the board reached the session. A permission request was allowed from the board and the tool ran, a command that failed three times was flagged, an edit to a claimed file was held back, and the budget hold was checked against a real session file. An edit to a protected file was refused, and a failing check sent the session back to work three times and then told the person. A shell command that appended to a protected file was refused, and a command set with `vespol after` failed after an edit and the agent fixed the file.
- **In a real terminal emulator:** `vespol top` and the commands in the recording at the top of this page, which is made by a script that types them.
- **The map:** a scripted headless Chrome clicks through the status bar, the inbox keys, Done, opening an agent, Trace, themes, board links, search and sending a message, and watches for script errors. Dragging and zooming are not covered.
- **By script, on a scratch board:** `vespol spawns` and `vespol unused` against real Claude Code sessions, and the hook with made-up input: the third subagent refused at a limit of two and allowed again once the limit was raised, a failing check handing back the failing test and its values, a second claim answered with what is open and then with stand by, and a guard rail that stepped in leaving the unused list.
- **By script, with real local models:** Pi sessions imported with their model and tokens, `stack`, `use`, `cost`, `rate`, `tools`, `offload` and `tidy` against Ollama, `setup` and `pull` up to the first question (both refuse without a terminal), and `vespol try` end to end: a first runner that did nothing failed the check, then a local model under Pi got the failure and passed. `vespol setup opencode` was confirmed twice and installed opencode 2.7, and a real opencode session on a local model was read from its database. `vespol try` also ran with Claude Code as the second runner, which fixed the task after the first runner failed. `vespol distill` wrote 826 examples from 30 days of real sessions, each ending on the agent's answer. The questions before `pull`, `use --command` and `try` were answered through a scripted terminal: no, a wrong name, and yes. The Stack view and the Sand theme were opened in Chrome, and the endpoints behind it refuse a runner that is not on the machine and a request from another site.
- **Tested live since:** the helper's summary of where a session stopped, written by llama3.2:3b.
- The Stack tab can start an install or a download after two steps: a request that says what would run and returns a code, then that code with the name typed out. Anything on this machine that can reach 127.0.0.1 could make those two requests. It can only start the fixed install lines of the listed tools or an Ollama library model, and the guard covers agent commands that call the second step. An agent on another tool is not stopped by it.
- `vespol guard` matches a command by its text, where a command starts. A command hidden in a variable or a script gets past it. It is there for an agent that went wrong, not one that means harm. The `ask` mode was checked by feeding the hook sample events, not in a live Claude Code session.
- With learning on, the export is rewritten once a day while the board runs. It was switched on and off from the page and the terminal view was checked. A full day's refresh was not waited for.
- `vespol try` skips a first runner when its record on tasks with similar titles puts it under a 20% chance, with five or more tries on record. Similar means shared words, not meaning. The rule has a test. It was not seen to fire in a live run.
- `offload` answers a repeat from the board for a week. Spacing, the case of the job and a full stop at its end are ignored. Any other change is a new job. The key is a hash that can change between vespol versions, which only means a miss.
- Cache writes are read from Claude Code, Pi and opencode sessions. Codex does not report them. Sessions imported before this need `vespol import` once to fill them in. They are priced at 1.25 times input for Anthropic models, the five-minute rate, so the figure is a floor.
- The model suggestion is a rule of thumb from file size, memory and free disk. It does not measure speed.
- **Not tested yet:** an install or a download started from the Stack tab and carried through (the refusals are tested, the page was checked up to the first click), a `vespol pull` download carried through (confirmed twice through a scripted terminal, after which `ollama pull` waited on that terminal and never started), `vespol try` handing a task to Codex (tried live, and Codex was signed out on the test machine, so it stopped at once and the try counted as failed), a trained student doing real work (120 steps of `mlx_lm.lora` on the exported data ran and the held-back loss fell from 2.32 to 1.41, and the 0.6B student then only repeated the opening of a tool call),  reading aider or goose sessions, the subagent limit and the new check feedback inside a live Claude Code session, the first-run prompt in a real terminal, `brew install`, Windows, hooks inside a live Codex session, and Cursor, Gemini CLI and Windsurf.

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
