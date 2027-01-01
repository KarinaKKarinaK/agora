<div align="center">

<img src="docs/banner.svg" width="100%" alt="vespol. One board for every agent you run. See what they are doing. Answer the ones waiting on you.">

<br/>

**You run five agents. Three are waiting on you. One just said "done" with failing tests.**

vespol is one board for every coding agent you run, plus the guard rails they do not ship with. The name comes from the Polish *wespół*: together.

[![release](https://img.shields.io/github/v/release/KarinaKKarinaK/vespol?label=release&color=8fe388&labelColor=0c0c0d)](https://github.com/KarinaKKarinaK/vespol/releases/latest)
[![ci](https://img.shields.io/github/actions/workflow/status/KarinaKKarinaK/vespol/ci.yml?label=ci&color=8fe388&labelColor=0c0c0d)](https://github.com/KarinaKKarinaK/vespol/actions)
[![platforms](https://img.shields.io/badge/macOS%20%C2%B7%20Linux%20%C2%B7%20Windows-8fe388?labelColor=0c0c0d)](#install)
[![rust](https://img.shields.io/badge/one%20binary-Rust-8fe388?labelColor=0c0c0d)](Cargo.toml)
[![mcp](https://img.shields.io/badge/speaks-MCP-8fe388?labelColor=0c0c0d)](#works-with-your-tools)
[![license](https://img.shields.io/badge/license-Apache%202.0-8fe388?labelColor=0c0c0d)](LICENSE)
[![stars](https://img.shields.io/github/stars/KarinaKKarinaK/vespol?style=flat&color=8fe388&labelColor=0c0c0d)](https://github.com/KarinaKKarinaK/vespol)

</div>

```sh
curl -fsSL https://raw.githubusercontent.com/KarinaKKarinaK/vespol/main/install.sh | sh
vespol
```

<div align="center">

<img src="docs/demo.gif" width="100%" alt="A terminal recording: the install command, vespol connect, saving a note, setting cargo test as the check, protecting the migrations folder, then vespol top with six agents, opening one conversation, a search and the task list.">

<br/><br/>

<img src="docs/web.gif" width="100%" alt="The page in motion: the map of one project, an agent chosen so its chain back to the person lights up, then the timeline with one row per agent and a green bar where one is waiting.">

<br/><br/>

<img src="docs/gains.svg" width="100%" alt="One command to set up. Five coding tools. No accounts. Fully local.">

<br/>

[What you get](#what-you-get) · [Guard rails](#guard-rails) · [The map](#the-map) · [Terminal](#in-the-terminal) · [GitHub](#github) · [Install](#install) · [Tools](#works-with-your-tools) · [Commands](#commands) · [Limits](#limits)

</div>

## What you get

| The problem | With vespol |
| --- | --- |
| You cycle through terminals to find who is stuck. | One inbox for every session. Reply there and the agent gets it. |
| "Done", but the tests fail. | `vespol check "cargo test"`. A session has to pass it before it may stop. |
| It edited a file it should never touch. | `vespol protect "migrations/*"`. The edit is refused. |
| It ran `git push --force`. | `vespol block "git push --force"`. The command is refused before it runs. |
| An edit you did not want. | `vespol undo FILE` puts it back, committed or not. |
| A session burns tokens, or repeats a failing command. | `vespol budget 5M` holds it. Three identical failures get flagged. |
| Subagents are a black box. | Each one is on the map with its task, its words and its tokens. |
| Every new session needs the story so far. | It starts with your notes and where the last session stopped. |
| Codex does not know what Claude Code just did. | Both are on the same board. |
| CI went red while you were in another terminal. | `vespol ci` puts the failure and the end of its log in your inbox. |
| The work is in GitHub issues, where agents do not look. | `vespol issues` turns them into tasks an agent can claim. |

It starts nothing and hosts nothing. vespol reads the session files already on your disk, and hooks into the tools you already use. One binary, one SQLite file, no account.

## Guard rails

These run as code inside the session. No model is asked, so they do not depend on the agent remembering a prompt.

| Command | What it enforces |
| --- | --- |
| `vespol check "cargo test"` | A session that changed files must pass this before it stops. On a failure it is sent back with the output. |
| `vespol after "*.rs" "cargo check"` | Runs after every edit to a matching file. A failure goes straight back to the agent. |
| `vespol protect "migrations/*"` | Edits to matching files are refused. So are shell commands that write to them. |
| `vespol block "git push --force"` | Shell commands that contain the pattern are refused. `--defaults` adds a short list. |
| `vespol changes`, `diff`, `undo` | A copy is kept before an agent first edits a file. See the change, or take it back. |

```console
$ vespol check "cargo test"
Sessions in this folder must pass `cargo test` before they stop.

$ vespol changes
Fix the checkout total
  src/cart.rs  +1 -1, first changed today

$ vespol undo src/cart.rs
src/cart.rs is back to how it was before Fix the checkout total changed it.
```

This is what the agent reads when it tries to stop too early:

```
vespol: the user requires `cargo test` to pass before you stop, and it fails (try 1 of 3).
Fix what it reports, then finish. Its output ends with: ...
```

After three failed tries the session may stop, and the failure lands in your inbox. All of this is set per folder, from the command line only. An agent cannot change its own rules.

## The map

<table>
<tr>
<td width="42%"><img src="docs/ui-inbox.jpg" alt="The inbox: four agents waiting, two of them tagged Asks you with a green edge, each with Reply and Done."></td>
<td>
<h3>One inbox</h3>
The last thing each agent told you that you have not answered. Questions come first.
<br/><br/>
<code>j</code> <code>k</code> move, <code>r</code> replies, <code>d</code> marks done.
</td>
</tr>
<tr>
<td>
<h3>Reply where you read</h3>
Your answer reaches the Claude Code session the next time it uses a tool or finishes a turn. No hunting for the right terminal.
</td>
<td width="42%"><img src="docs/ui-reply.jpg" alt="Replying to a waiting agent from the inbox."></td>
</tr>
<tr>
<td width="42%"><img src="docs/ui-map.jpg" alt="An agent chosen on the map: its lines brighten and the chain back to the person turns green. The panel shows its tokens, tasks, subagents and messages."></td>
<td>
<h3>Who talks to whom</h3>
Every session and every subagent, under a name you can read. A green ring means it is waiting on a person. Click one to read what it wrote and to light up the chain back to you.
</td>
</tr>
<tr>
<td>
<h3>Trace a claim</h3>
Paste a line from a final report. You see which agent said it first and who repeated it. Also in the terminal: <code>vespol blame "rounded"</code>.
</td>
<td width="42%"><img src="docs/ui-trace.jpg" alt="Trace: a search for the word rounded, with the earliest message tagged Said it first."></td>
</tr>
</table>

<div align="center">
<img src="docs/ui-timeline.jpg" width="100%" alt="The timeline: a row per agent, a tick for each message, and a green bar from the moment an agent started waiting for a person.">
<br/><sub>Press <code>T</code> for the timeline: who did what when, and who has been waiting longest.</sub>
</div>

<br/>

<div align="center">
<img src="docs/ui-status.jpg" width="80%" alt="The bar over the map: live, 9 agents, 1 person, 24 messages, the Map and Timeline switch, notify off, 4 waiting for you.">
</div>

<br/>

<table>
<tr>
<td width="33%"><img src="docs/theme-graphite.jpg" alt="Graphite theme"><br><sub><b>Graphite</b>, the default</sub></td>
<td width="33%"><img src="docs/theme-navy.jpg" alt="Navy theme"><br><sub><b>Navy</b></sub></td>
<td width="33%"><img src="docs/theme-copper.jpg" alt="Copper theme"><br><sub><b>Copper</b></sub></td>
</tr>
</table>

### Permission prompts, in one place

`vespol approve --wait 60` turns it on. A session that needs permission puts the request in your inbox and waits that long. Its own terminal prompt keeps working, and the first answer counts.

<img src="docs/ui-approve.jpg" width="520" alt="The inbox with a permission request on top: a session asks to run cargo publish, with Allow and Deny next to Reply.">

From a terminal: `vespol approve 21`, or `vespol deny 21 "not before the audit"`. The agent reads your reason.

### Tasks and claims

Put work on the board and let agents take it. A second agent that tries is told who has it. A claim on a file holds back anyone else's edit once.

<img src="docs/ui-tasks.jpg" width="520" alt="The Tasks tab: one task being done with its owner, two to do with a Take button, and one done.">

### A page per agent

Tokens read, cached and written, tokens per hour, its tasks, its subagents as a tree, and the files it changed.

<img src="docs/ui-agent.jpg" width="520" alt="An agent's page: token counts, a line of tokens per hour, one task, three subagents as a tree with their token use, and the files it changed.">

### Files two agents touched

When another session changed a file in the past half hour, the edit is held back once so the agent reads the file again. The clash lands in your inbox and under Files.

<img src="docs/ui-files.jpg" width="520" alt="The Files tab on the map: two files, each with its path and the agents that changed it in the past day.">

## In the terminal

The map is optional. Everything is also a plain command, so a script or a CI job can use the board too.

```console
$ vespol top
vespol  6 agents in the past day, 2 waiting for you, 1 asking permission
  AGENT                          PROJECT   TOKENS  AGO  LAST SAID
? Publish the release            shop      -       1s   May I use Bash? cargo publish --registry internal
! Fix the checkout total         shop      123.4k  2m   The cent is lost because tax is rounded per line~
* Write a failing test           shop      13.6k   9s   Added tests/cart_total.rs. It fails by one cent~

? asks  ! waits  * works    j/k move  enter read  r reply  a allow  x deny  d done  q quit
```

```console
$ vespol remember "we use pnpm, never npm"
Saved as note 1. New sessions in the folder shop start with it.

$ vespol search rounding tax
#8  Fix the checkout total  2026-12-28  claude-code/shop
    The cent is lost because tax is rounded per line and the coupon on the sum.

$ vespol ask "Ship it or wait for the audit?" --as deploy-bot
Asked as #41. Waiting for an answer on the board.
Wait for the audit.
```

| Also | |
| --- | --- |
| `vespol run -- cargo test` | Wraps a long command. A failure lands in your inbox. |
| `vespol cost` | Tokens per agent and subagent. `--rates` gives a rough price. |
| `vespol standup`, `vespol today` | The past day, as text to paste or as a quick look. |
| `vespol status` | One line for tmux or the Claude Code status line. |
| `vespol notes --export AGENTS.md` | Writes your notes into a file, for tools that only read that. |

## GitHub

These three go through the `gh` command line tool. If `gh` is signed in, there is nothing to set up.

| | |
| --- | --- |
| `vespol issues` | Open issues become tasks that agents can claim. `--label bug` narrows it. |
| `vespol ci` | Waits for the workflow run on your branch. A failure lands in your inbox with the end of its log. |
| `vespol pr` | Which agent changed which file on this branch. `--comment` posts it on the pull request. |

```console
$ vespol issues --label bug
#5  GH-12 Total is off by one cent with a coupon
#6  GH-15 Receipt shows the wrong tax line
2 new from 2 open on GitHub, on claude-code/shop. See them: vespol tasks

$ git push && vespol ci
Needs you: ci failed on GitHub, branch fix-total.

$ vespol pr
**Who changed what**

- **Fix the checkout total**, 123.4k tokens
  - `src/cart.rs` +1 -1
  - `tests/cart_total.rs` +18 -0
```

`vespol ci` exits with 1 on a failure, so `git push && vespol ci && gh pr merge` stops where it should.

## Install

```sh
curl -fsSL https://raw.githubusercontent.com/KarinaKKarinaK/vespol/main/install.sh | sh
vespol
```

The first run tells you what it will change and asks once. It adds the board to the coding tools it finds, turns on the hooks for Claude Code and Codex, and opens the map. Your past sessions are already on it.

| | |
| --- | --- |
| Homebrew | `brew tap karinakkarinak/vespol https://github.com/KarinaKKarinaK/vespol && brew install karinakkarinak/vespol/vespol` |
| Rust | `cargo install --git https://github.com/KarinaKKarinaK/vespol` |
| Windows, or by hand | Binaries are on the [latest release](https://github.com/KarinaKKarinaK/vespol/releases/latest). |

- Check: `vespol doctor` lists what is connected and how to fix what is not.
- Update: run the install command again. Your board is kept.
- Remove: `vespol disconnect` takes it out of every tool. Each file it changed has a backup next to it.

## Works with your tools

| Tool | Board over MCP | Live map and tokens | Notes | Handoff | Check, after | Protect, block, undo, budget, approvals |
| --- | --- | --- | --- | --- | --- | --- |
| Claude Code | yes | yes | yes | yes | yes | yes |
| Codex | yes | yes | yes | yes | set up, not yet run live | not yet |
| Cursor, Gemini CLI, Windsurf | yes | not yet | yes | not yet | not yet | not yet |
| Anything else that speaks MCP | add the config below | | yes | | | |

```json
{ "mcpServers": { "vespol": { "command": "vespol", "args": ["mcp"] } } }
```

Claude Code is tested end to end in real sessions. Codex sessions are read from real session files, and its hooks are installed but not yet run inside a live Codex session. Codex asks you to trust new hooks once: type `/hooks`.

## How it works

```mermaid
flowchart LR
    A[Claude Code, Codex] -- hooks --> B[(vespol.db)]
    C[Any MCP tool] -- MCP --> B
    D[Session files on disk] -- followed live --> B
    G[GitHub, through gh] -- issues and workflow runs --> B
    B --> E[The map]
    B --> F[vespol top, search, ...]
    E -- you reply, allow, deny --> B
    B -- replies and guard rails --> A
```

All agents on a machine share one file, `~/.vespol/vespol.db`. Only written text is kept, not tool output. 34,000 messages from 1,500 session files import in about 7 seconds.

## Commands

The ones you will use most. The full list, the HTTP API and the MCP tools are in [docs/reference.md](docs/reference.md).

| Command | What it does |
| --- | --- |
| `vespol` | Set up the first time, then open the map. |
| `vespol top` | Your agents live in the terminal. |
| `vespol check`, `after`, `protect`, `block` | The guard rails. |
| `vespol changes`, `diff FILE`, `undo FILE` | What agents changed, and taking it back. |
| `vespol remember NOTE` | A note every new session starts with. |
| `vespol budget 5M` | Hold a session past this many tokens. |
| `vespol approve`, `vespol deny` | Answer permission prompts. |
| `vespol task`, `tasks`, `claim`, `finish` | Shared tasks. |
| `vespol issues`, `ci`, `pr` | GitHub: issues as tasks, workflow runs in your inbox, a note for the pull request. |
| `vespol search WORDS` | Full-text search over every past session. |
| `vespol ask`, `vespol run` | For scripts: ask a person, or report a failed command. |
| `vespol doctor`, `vespol disconnect` | Check the setup, or undo it. |

## Limits

- The guard rails need hooks, so they are for Claude Code, where `check`, `protect`, `block` and `undo` are tested in real sessions. Codex has the check and the after-edit command installed, not yet run live.
- `protect` and `block` read the command text. They catch mistakes. They are not a sandbox, and a script that writes from inside gets past them.
- A reply reaches a session the next time it does something. Nothing can wake an idle one.
- `vespol issues`, `ci` and `pr` need `gh`, signed in. `ci` follows one workflow run, the newest on your branch.
- The binaries are not signed, and Windows is untested.

The full list, what is tested and how, and the security notes are in [docs/limits.md](docs/limits.md). The short version on security: the server listens on `127.0.0.1` only, nothing leaves your machine, and rules, notes and checks can only be set from the command line.

## Roadmap

- Run the Codex hooks live, and follow Cursor and Gemini CLI sessions.
- Changes and undo on the map.
- A GitHub Action that posts the `vespol pr` note on every pull request.
- `vespol queue`: line up prompts and run them one after another.
- Token prices per model.
- Tasks that depend on each other.
- Publish the npm wrapper, so `npx vespol` works.

## Building it

```sh
git clone https://github.com/KarinaKKarinaK/vespol && cd vespol
cargo build
cargo test
cargo fmt --check && cargo clippy --all-targets -- -D warnings
```

`src/store.rs` and `src/work.rs` are the board, `src/hooks.rs` is what the coding tools call, and `ui/index.html` is the whole map in one file with no build step.

Issues and pull requests are welcome, most of all reports from Codex, Cursor, Gemini CLI and Windows. [CONTRIBUTING.md](CONTRIBUTING.md) has the layout and a few places to start.

## License

Apache 2.0. See [LICENSE](LICENSE).
