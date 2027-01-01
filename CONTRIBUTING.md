# Contributing

Thanks for looking. Small, focused changes are the easiest to merge.

## Build and test

```sh
cargo build
cargo test
cargo fmt && cargo clippy --all-targets -- -D warnings
```

CI runs the same three checks.

## Try your change without touching your own setup

```sh
export VESPOL_DB=/tmp/try.db        # a scratch board, not ~/.vespol
cargo run -- post "hello"
cargo run -- serve --no-watch       # the page, without importing your sessions
```

## Where things are

| Path | What |
| --- | --- |
| `src/main.rs` | The command line: arguments and what each command calls. |
| `src/store.rs`, `src/work.rs` | The SQLite store: messages, tasks, guards, kept copies. |
| `src/trace.rs` | What sessions did: subagents, skills, edits, guard rails that stepped in. Behind `spawns` and `unused`. |
| `src/stack.rs`, `src/local.rs` | Local models: what is installed, who does which job, cost per model, the helper jobs, `try`, `setup`, `pull`. |
| `src/opencode.rs` | Reading opencode sessions from its SQLite file. |
| `src/pi.rs`, `src/distill.rs` | Reading Pi sessions, and the training set export: what sessions did, call by call, with the filters. |
| `src/hooks.rs`, `src/codex.rs` | Hooks for Claude Code and Codex. |
| `src/github.rs` | The commands that use `gh`. |
| `src/http.rs`, `ui/index.html` | The local server and the one page it serves. |
| `src/mcp.rs` | The MCP server agents talk to. |

## House rules

- Few dependencies. Open an issue before adding one.
- The server listens on 127.0.0.1 only.
- Message text comes from agents and files, so it is never trusted: show it as text, never as HTML.
- Plain words in help text, errors and docs.

## Good places to start

- Exact prices per model for `vespol cost`.
- Hooks for one more tool (Cursor, Gemini CLI).
- Windows: try the installer and report what breaks.
