<div align="center">

<img src="docs/banner.svg" width="100%" alt="vespol. One board for every agent you run. See what they are doing. Answer the ones waiting on you.">

<br/>

<p align="center">
  <a href="LICENSE"><img alt="License" src="https://img.shields.io/github/license/KarinaKKarinaK/vespol?style=flat-square&color=111111"></a>
  <a href="https://github.com/KarinaKKarinaK/vespol/releases/latest"><img alt="Latest version" src="https://img.shields.io/github/v/release/KarinaKKarinaK/vespol?style=flat-square&label=version&color=111111"></a>
  <a href="https://github.com/KarinaKKarinaK/vespol/actions/workflows/ci.yml"><img alt="CI" src="https://img.shields.io/github/actions/workflow/status/KarinaKKarinaK/vespol/ci.yml?style=flat-square&label=ci&color=111111"></a>
  <img alt="One Rust binary" src="https://img.shields.io/badge/one-Rust%20binary-111111?style=flat-square">
  <a href="#research"><img alt="20 papers cited" src="https://img.shields.io/badge/papers%20cited-20-8fe388?style=flat-square"></a>
</p>

<p align="center">
  <a href="#install"><b>Install</b></a>
  &nbsp;·&nbsp;
  <a href="#showcase"><b>Showcase</b></a>
  &nbsp;·&nbsp;
  <a href="#a-stack-that-improves-itself"><b>The loop</b></a>
  &nbsp;·&nbsp;
  <a href="#guard-rails"><b>Guard rails</b></a>
  &nbsp;·&nbsp;
  <a href="#local-models-next-to-paid-ones"><b>Local models</b></a>
  &nbsp;·&nbsp;
  <a href="#research"><b>Research</b></a>
  &nbsp;·&nbsp;
  <a href="docs/limits.md"><b>Limits</b></a>
</p>

</div>

**One board for every coding agent you run.** vespol shows what Claude Code, Codex, Pi and opencode sessions are doing, lets you answer the ones waiting on you, and adds the guard rails they do not ship with. It also moves work from paid models to local ones as the local ones get better at it. One binary, one SQLite file, no account, and your sessions stay on your machine. The name comes from the Polish *wespół*: together.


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


</div>

## Showcase

From the map that `vespol` opens. Every picture is the real page.

<table>
<tr>
<td width="50%" valign="top">
<img alt="The inbox: four agents waiting, two tagged Asks you, each with a reply box." src="docs/ui-inbox.jpg" width="100%">
<br><b>Inbox</b><br>
<sub>Who is waiting on you, and a box to answer them</sub>
</td>
<td width="50%" valign="top">
<img alt="The map with one agent chosen: its lines brighten and the chain back to the person lights up." src="docs/ui-map.jpg" width="100%">
<br><b>Map</b><br>
<sub>Who started whom, and who is stuck</sub>
</td>
</tr>
<tr>
<td width="50%" valign="top">
<img alt="The Stack tab in the light theme: who does which job, local models and tools." src="docs/theme-sand.jpg" width="100%">
<br><b>Stack</b><br>
<sub>Tools, local models and who does which job</sub>
</td>
<td width="50%" valign="top">
<img alt="An agent's page: token counts, tokens per hour, its task and its subagents." src="docs/ui-agent.jpg" width="100%">
<br><b>Agent page</b><br>
<sub>Tokens, model, tasks and subagents of one session</sub>
</td>
</tr>
</table>

## A stack that improves itself

Most setups pay a frontier model for everything, including the renames and the one-line fixes. vespol sets up a loop instead, out of parts you already have.

<img src="docs/loop.svg" width="100%" alt="The loop: agents work on one board, your check decides, a local model goes first and the paid one steps in on failure, what the paid model did becomes training examples, and your local model trains on them. Then round again.">

| Step | What happens | Command |
| --- | --- | --- |
| **Work** | Claude Code, Codex, Pi and opencode sessions land on one board, with tokens and the model each ran on. | `vespol` |
| **Check** | Your own test command says when work is done. A model never judges. | `vespol check "cargo test"` |
| **Escalate** | A free local model tries first. The paid one gets the task only when the check keeps failing, with the failing test and its values. | `vespol try 12` |
| **Distill** | What the paid model did, call by call, becomes training examples. Failed, looping and secret-holding ones are left out. | `vespol distill` |
| **Train** | A script next to the data fine-tunes your local model. You run it. | `sh train.sh` |

Then `vespol stack` keeps the score: how many checks each runner passed. That number tells you whether the local model earned a bigger share, so you are never guessing.

It is light on purpose. Six Rust crates, a server that listens on 127.0.0.1 only, and a page with no build step. It starts nothing you did not ask for.

## Why it works

Each part follows something that was measured, not a hunch.

<img src="docs/evidence.svg" width="100%" alt="Three findings. One owner per task cut runs with duplicate pull requests from 12 of 42 to 3. An agent told only where a number was wrong fixed 0 of 35 errors, 33 with the values, 35 with a diagnosis. A student trained on 100 solved examples solved 14.3 percent of SWE-bench Verified, and 40.2 percent with 5,016.">

These are the papers' numbers, not vespol's. vespol applies them to your own sessions and shows you your own score. Full list under [Research](#research).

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
| You cannot tell whether the subagents were worth it. | `vespol spawns` shows their share of tokens and time, and where they overlapped. |
| A session fans out into ten subagents for a one-line fix. | `vespol spawn-limit 3`. The fourth is refused. |
| Skills and rules pile up and nobody knows which ones do anything. | `vespol unused` lists what never fired in the past month. |
| Every new session needs the story so far. | It starts with your notes and where the last session stopped. |
| Codex does not know what Claude Code just did. | Both are on the same board. |
| You pay for tokens a free local model could have handled. | `vespol try 12` lets a local model go first. Your check decides, and the paid one gets it only on failure. |
| Nobody can say what runs where. | `vespol stack` shows your tools, your local models and who does which job. Change it there or on the map. |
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
| `vespol spawn-limit 3` | A session may start this many subagents. The next one is refused and the session does the work itself. |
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
Fix what it reports, then finish. What failed, with the expected and actual values where
the output gives them:
test cart::coupon ... FAILED
thread 'cart::coupon' panicked at src/cart.rs:41:9:
assertion `left == right` failed
left: 1999
right: 2000

Its output ends with: ...
```

The failing test and its two values come first, picked out of the output of cargo, pytest, jest, go test and compilers. A runner vespol does not know gets the end of its output, as before. The reason is in [the research](#the-research-behind-it): an agent told where the error is mostly leaves it, and one given the value fixes it.

After three failed tries the session may stop, and the failure lands in your inbox. All of this is set per folder, from the command line only. An agent cannot change its own rules.

### What only you decide

Installing a tool, downloading a model, handing out a job and starting an agent on a task are yours to decide. When an agent tries one of them, `vespol guard` says what happens:

| Mode | What happens |
| --- | --- |
| `ask` (default) | The call is handed to you in Claude Code, and runs only if you allow it. Other tools cannot ask, so there it is refused. |
| `refuse` | The call is stopped and the agent is told to ask you. |
| `allow` | The call runs. Your other guards still apply. |

Tightening the guard is free. Loosening it asks you at a terminal, so an agent cannot widen its own rights. Asking what an install would run is always allowed, because it starts nothing.

This follows the research on guarding agents, applied to one narrow case:

| In vespol | What the paper says |
| --- | --- |
| Guards are exact rules, never a model's opinion | AgentSpec writes each rule as a trigger, a check and an enforcement, and reports unsafe runs prevented in over 90% of its code agent cases at a cost of milliseconds. |
| `ask` hands the call to you | Handing the action to the user is one of AgentSpec's enforcements, next to stopping it. |
| Loosening needs you, tightening does not | Progent checks every tool call against a policy and lets an agent's rights shrink on their own, while any widening needs explicit approval. |
| The page can only pick from a fixed list | One of the patterns in "Design Patterns for Securing LLM Agents": the agent or page selects from actions set in advance and cannot write its own. |
| Message bodies are never instructions | AgentDojo shows that text returned by a tool can take over an agent. |

These are the papers' results, not a test of vespol. The guard matches commands by their text, so it is a speed bump for an agent that went wrong, not a wall against one that means harm.

## Did delegating pay off

Subagents are easy to start and hard to judge. These three read what your sessions already wrote to disk. No model is asked and nothing is run.

```console
$ vespol spawns
Fix the checkout total  today
  subagents  4 started, 61% of the tokens (212.0k of 347.5k)
  time       they worked 18m, the session itself 24m, and it waited on them for 11m
  early      2 started before any command had come back: Find the bug, Write a test
  same file  src/cart.rs was edited by Write a failing test and Fix rounding

1 session in the past 7 days: subagents took 61% of the tokens, 2 of 4 were started
before any command had come back, 1 file edited by more than one.
```

| Line | What it tells you |
| --- | --- |
| `subagents` | How much of the session's tokens went to the agents it started. |
| `time` | Time the subagents worked, time the session worked itself, and how long it sat waiting for one to come back. |
| `early` | Subagents started before the session had seen the result of a single command. It split the work before it knew what the work was. |
| `same file` | Two subagents edited one file, so their work overlapped. |

```console
$ vespol unused
Skills and commands: 226 installed, 7 used in the past 30 days.
  Used most: tdd 15, humanizer 2, brainstorming 1
  Never used (219): adapt, animate, audit, ...
Guard rails: 4 set, 1 never stepped in, counted over the past 12d.
  protect migrations/*  in ~/code/shop
Notes: 3 saved, 1 reached no session in the past 30 days.
    3  posts live in content/  (blog)

$ vespol claims 2h
A claim lapses when its owner does nothing for 2h.
  #6  Receipt shows the wrong tax line  Fix the checkout total  lapses in 1h 52m
```

| Command | What it does |
| --- | --- |
| `vespol spawns` | One block per session that started subagents. `--days`, `--limit`, `--json`. |
| `vespol spawn-limit 3` | The guard rail that goes with it. `off` removes it. |
| `vespol unused` | Skills and slash commands nobody called, guard rails that never stepped in, notes no session started with. `--days`, `--json`. |
| `vespol claims 2h` | How long a claim holds while its owner does nothing. Every tool call of the owner keeps it alive. A lapsed task is open again. |

An agent that asks for a task someone else holds is told what is still open. When nothing is, it is told to stand by and stop, so it does not redo work that is already being done.

### The research behind it

These features follow four papers from December 2026. vespol does not reproduce their experiments. It applies what they measured to your own sessions. Every paper is cited in full under [Research](#research).

| In vespol | What the paper measured |
| --- | --- |
| `vespol spawns`, `vespol spawn-limit` | Coding agents delegate whether or not it pays. Five systems that finished every task scored 26 to 61 out of 100 on choosing between working alone and splitting the work. One started a worker within seven seconds, before any test output, in all 75 of its runs. Asked to use subagents on a task with a single bug, one family of agents passed every run and paid 1.5 to 2.9 times as much. [Solo or Spawn](https://arxiv.org/abs/2612.41716), Yuan and Shi. |
| `vespol unused` | Changes to an agent's setup often do nothing. Of 140 changes that agents proposed to their own harness, 32 passed the test for keeping them. One that passed was reached in 1 of 45 runs, and the result scored lower on tasks held back for checking. [RSIBench](https://arxiv.org/abs/2612.41450), Zhang et al. |
| `vespol check` before a session stops | The same paper saw agents confirm their work and then break it while cleaning up, and fixed that by running the commands that matter again at the end. That is what `check` does. |
| Claims that lapse, and stand by | In swarms of coding agents, giving each piece of work one owner cut runs with duplicate pull requests from 12 of 42 to 3 of 42. Ownership, a vote to finish, a plan up front and standing by used about 62% fewer tokens at about the same success. [Decentralized Agent Swarms](https://arxiv.org/abs/2612.31265), Shi et al. |
| Values first in a failing check | Told where a number in a report was wrong, but not the right value, a writing agent fixed 0 of 35 errors. Given the computed values it fixed 33, and 35 with the diagnosis added. The study is about reports, not tests. vespol uses the same idea on test output. [From Flags to Fixes](https://arxiv.org/abs/2612.40515), Zhang et al. |

## Local models next to paid ones

A model that runs on your machine costs nothing per token. vespol puts it on the same board as Claude Code and Codex, counts its tokens as free, and lets you say who does what.

```console
$ vespol stack
Your stack

  Runs models    ollama      running
  Coding tools   pi          installed
                 codex       installed
                 claude      installed
                 opencode    not installed   vespol setup opencode

  Local models   qwen3-coder:30b     19 GB  30.5B Q4_K_M
                 llama3.2:3b        2.0 GB  3.2B Q4_K_M
  Models take 21 GB. 49 GB free on disk. 26 GB of memory.

  Who does what
    tasks     pi:ollama/qwen3-coder:30b    local, free
    escalate  claude                       paid
    helper    ollama:llama3.2:3b           local, free
    offload   ollama:llama3.2:3b           local, free

  Past 30 days: pi:ollama/qwen3-coder:30b passed the check on 7 of 11 tries.
```

<img src="docs/stack.gif" width="100%" alt="A terminal recording: vespol stack with tools, local models and who does which job, vespol cost with local models marked free, the task list and the choices for each job, and the list of MCP tools.">

The same view is on the map under **Stack**, where each job has a menu. `vespol setup` also lists tools that go well on top, such as OpenRouter, LiteLLM, mlx-lm, Unsloth, promptfoo, Langfuse, ccusage and Open WebUI, with how each meets vespol. Those are links only.

| Job | Who can take it | What it is |
| --- | --- | --- |
| `tasks` | Pi with any model, Claude Code, Codex, or your own command | The first try at a task. |
| `escalate` | the same | Gets the task when the first try fails. |
| `helper` | a model in Ollama | Titles for Pi and Codex sessions, a summary of where a session stopped, and sorting your inbox into questions and reports. |
| `offload` | a model in Ollama | Small jobs other agents hand over through the `offload` tool. |

The helper never decides a guard rail. Checks, protected files, blocked commands and budgets stay exact rules.

### Cheap first, paid on failure

```console
$ vespol check "python3 test_tax.py"
$ vespol use tasks pi:ollama/qwen3-coder:30b
$ vespol use escalate claude
$ vespol try 2
#2: pi:ollama/qwen3-coder:30b tries, 1 of 2
The check failed.
#2: pi:ollama/qwen3-coder:30b tries, 2 of 2
The check failed.
#2: claude tries, 1 of 1
#2 is done. pi:ollama/qwen3-coder:30b failed try 1. pi:ollama/qwen3-coder:30b failed try 2. claude passed the check on try 1.
```

The check you set for the folder is the judge, not a model. Each new try starts with the failing test and its values. When nobody passes, the task goes back to To do and the failure lands in your inbox. `vespol stack` keeps the score per runner, so you can see whether the local model is worth its turn.

### Installs and downloads ask twice

| Command | What it does |
| --- | --- |
| `vespol setup` | Lists Ollama, llama.cpp, Pi, opencode, aider, goose, Codex and Claude Code, with a link to each project. |
| `vespol setup pi` | Shows the install command from the project's own README, asks yes or no, then asks you to type the name. |
| `vespol pull` | Lists models to start from, with the size of each. |
| `vespol pull qwen3:8b` | Reads the size from Ollama's library first, shows it next to your free disk space, warns when the model is too big for your memory, and asks twice. Refuses when less than 5 GB would be left. |

In the terminal both need a person at a keyboard, so an agent cannot confirm for you. A project that only installs through a script piped into a shell is shown, not run.

### The Stack tab is a control board

The same things work from the map, under **Stack**:

- **Search** across tools, models and settings.
- **This machine:** the chip, cores, memory and free disk, and the largest listed model that runs well here. The rule of thumb is that a model needs about 1.3 times its file size in memory. Under half of your memory it runs well, under three quarters it is tight.
- **Install a tool or download a model.** The first click shows the exact command, and for a model its size next to your free disk. Then you type the name before it starts. Only the fixed install lines of the eight listed tools and models from Ollama's library can be started this way. The page cannot send a command of its own, and the guard covers an agent that calls the second step.
- **Another model:** type any name from Ollama's library and see its size before anything starts.
- **Who does what:** one menu per job.
- **Export settings:** how many days back, which teacher, and what to keep. "Save and count examples" reads your sessions and says how many examples you would get, without writing anything. `vespol distill` then uses what you saved.

With a helper model set, subagents also get a name from the job they were handed, so a row reads "Review HTTP Module for Security Vulnerabilities" where it used to read `subagent-a7958934`.

### Cost per model

```console
$ vespol rate 'claude-opus*' 15,1.5,75
$ vespol cost
      read     cached    written     about  model                  agent
      1.2M      18.4M     210.3k    $61.37  claude-opus-5          Fix the checkout total
     21.7k      31.1k        204      free  qwen3-coder:30b (loca  Rename the tax helper
```

vespol ships no prices, because they change. Set your own per model. A local model is always free.

### Less cost, less waiting

Five small things, each from a measured result. None of them asks a model to judge anything.

| In vespol | What it saves | Where it comes from |
| --- | --- | --- |
| **Cheap first, paid on failure.** `vespol try` starts with the local model and hands on only when your check fails. | Paid tokens for work a free model could do. | FrugalGPT's cascade matched the best single model at up to 98% less cost. |
| **Your check is the verifier.** The hand-on is decided by your tests, not by the small model's confidence in itself. | Wrong answers waved through. | AutoMix routes on a small model checking itself, notes that such checks are noisy, and still cut cost by over 50%. A real test is the less noisy signal. |
| **A runner unlikely to pass this task is skipped.** Each of its past tries counts by how many words its task title shares with the new one, so a model that fails migrations and passes typo fixes is judged on the right kind. Under a 20% chance, with five or more tries on record, the task goes straight to the next runner. `--all` gives it a try anyway. | The minutes a hopeless first try takes. | RouteLLM and Hybrid LLM send a request to the small or the large model by what is known beforehand: over 2 times cheaper, and up to 40% fewer calls to the large model. One of RouteLLM's routers weighs past results by how similar their prompt is to the new one. vespol does the same with shared words where they use embeddings. |
| **The same small job twice is answered once.** `offload` keeps answers for a week and returns a repeat at once. Spacing, the case of the job and a full stop at its end do not make it a new job. | A model call. On the test machine: 2.05 s the first time, 0.00 s the second. | Reusing a stored answer is one of the cost strategies FrugalGPT lists. |
| **Cache reuse and cache writes are shown.** `vespol cost` says what share of paid input came from the prompt cache, what share was written to it and what that came to, and counts long sessions that reused under half. | Full price paid again and again. | "Don't Break the Cache" measured cost and time-to-first-token falling in step with cache reuse, and found that dynamic content early in the prompt breaks it. |

Two smaller ones: the helper model stays loaded for 15 minutes after a job, so the next title or summary does not wait for it to load, and `vespol stack` shows what a try takes per runner, next to how often it passes.

The share of cache hits is not the whole bill. One study of an agent in production found 89.9% of prompt tokens served from cache, while cache writes, 9.3% of tokens, made up 54 to 68% of input spend. So vespol keeps writes apart and prices them: 1.25 times plain input for Anthropic models, which is its five-minute cache. Its one-hour cache costs 2 times, and the sessions do not say which was used, so the figure is a floor. On one laptop with 1,563 sessions, writes were 2% of input tokens and about 25% of what input cost, at a sample price of $3 per million read and $0.30 cached.

A repeat is matched closely on purpose. A looser match could hand back the answer to a different question, and nobody would see it.

### A local model that learns from the paid one

The paid model is the teacher and a small local one is the student. `vespol distill` reads your Claude Code sessions and writes a training set of what the teacher did: each request with its tool calls, their results and the final answer.

```console
$ vespol distill --days 30
826 examples from 36 sessions, about 1.7M tokens, in ~/.vespol/distill
Each is one request with its tool calls, their results and the final answer, as Pi would make the calls.
Of these, 1 show the second runner fixing what the first could not. Only those: --corrections
Left out: 11 stopped midway or ended on a failed command, 481 used a tool the student does not have, 66 were too long for a small model, 7 made the same call three times, 85 may hold a key or a password.
```

What it does with the findings of the studies below:

- **Only work that ended well.** An example that stopped midway or ended on a failed command is left out. `--all` keeps them.
- **The student's own tools.** Calls are rewritten the way Pi makes them (`read`, `edit`, `write`, `bash`, `grep`, `find`, `ls`), because Pi is what runs the student. A request that used anything else is left out.
- **No loops.** An example that makes the same call three times is left out, since repeating itself is the habit a student picks up most.
- **The teacher's fixes.** When `vespol try` hands a task from the local model to the paid one, that session is the teacher correcting the student. `--corrections` exports only those.
- **Whole sessions held out.** Every tenth session goes to `valid.jsonl` whole, so the student is tested on work it has not seen part of.
- **A teacher without terms.** `--teacher 'qwen3-coder*'` learns from a larger local model instead of a paid one.

vespol stops at the files. It writes `train.sh` with the commands for [mlx-lm](https://github.com/ml-explore/mlx-lm) next to the data and does not run it, so nothing is downloaded or trained without you. Nothing is uploaded. The filter for secrets is coarse: read the file first. **On or off.** Learning is off until you turn it on, and nothing is collected while it is off.

| Command | What it does |
| --- | --- |
| `vespol distill on` | While the board runs, the export is refreshed once a day. |
| `vespol distill off` | Stops that. An export you already made stays where it is. |
| `vespol distill status` | Says which it is, and the three steps: collect, train, give the student the first try. |
| `vespol distill` | One export now, whether it is on or off. |

The same switch is the first thing under **Learning** on the Stack tab, and `vespol stack` shows it with the size and age of the last export.

One real run, as a check of the data and not of the result: 120 steps of `mlx_lm.lora` on those examples with a 0.6B model took 78 seconds on a laptop, and the loss on held-back sessions fell from 2.32 to 1.41. A model that small, trained that briefly, did not come out usable. Start from a coder model of a few billion parameters and train for longer.

Check the terms of your paid plan before you train on its answers. Anthropic says [its terms do not allow using outputs to train models that compete with its own](https://support.claude.com/en/articles/12326764-can-i-use-my-outputs-to-train-an-ai-model), and other providers have rules of their own. `--teacher` with a local model avoids the question. A few hundred examples change habits, not skill: the study that got a 32B model to 40% on SWE-bench Verified used 5,016.

| In vespol | What the study found |
| --- | --- |
| Failed and unfinished work is left out. Loops are left out. | Training only on solved tasks beat a random sample. The student's main weakness was repeating itself: over a quarter of its runs held a repeated stretch of ten or more actions, against under 4% for its teacher. [SWE-smith](https://arxiv.org/abs/2504.21798) |
| `vespol try` and `--corrections` | The student acts first and the teacher corrects only where it goes wrong. [Student-Centered Distillation Narrows the Agentic Gap Between Small and Large LLMs](https://arxiv.org/abs/2509.14257) |
| What the agent did, not only what it answered | Small models fine-tuned on a larger agent's steps. [Distilling LLM Agent into Small Models with Retrieval and Code Tools](https://github.com/Nardien/agent-distillation), NeurIPS 2025 |
| Calls in the student's own vocabulary | A student takes on its teacher's set of actions, and its good runs look more like the teacher's than its bad ones. [Agent trajectories as programs](https://arxiv.org/abs/2606.16988) |

vespol does not reproduce these studies. It gives you the data and the scoreboard to try the idea on your own work.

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
<td width="33%"><img src="docs/theme-sand.jpg" alt="Sand theme, the light one, showing the Stack tab"><br><sub><b>Sand</b>, the light one</sub></td>
</tr>
</table>

### Permission prompts, in one place

`vespol approve --wait 60` turns it on. A session that needs permission puts the request in your inbox and waits that long. Its own terminal prompt keeps working, and the first answer counts.

<img src="docs/ui-approve.jpg" width="520" alt="The inbox with a permission request on top: a session asks to run cargo publish, with Allow and Deny next to Reply.">

From a terminal: `vespol approve 21`, or `vespol deny 21 "not before the audit"`. The agent reads your reason.

### Tasks and claims

Put work on the board and let agents take it. A second agent that tries is told who has it, and what is still open. A claim on a file holds back anyone else's edit once. A claim whose owner went quiet lapses: `vespol claims 2h` sets after how long.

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
| `vespol cost` | Tokens per agent and subagent, with the model. `vespol rate` sets a price per model. |
| `vespol spawns`, `vespol unused` | Whether the subagents paid off, and what is set up but never used. |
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
| Pi, opencode | add the config below | yes, with the model it ran on | yes | not yet | Pi through `vespol try` | not yet |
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

All agents on a machine share one file, `~/.vespol/vespol.db`. Only written text is kept, not tool output. Of a tool call vespol keeps that it happened and when, and a name: the file edited, the skill called, the task a subagent was given. 34,000 messages from 1,500 session files import in about 7 seconds.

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
| `vespol spawns`, `vespol spawn-limit 3` | What subagents cost and where they overlapped, and a cap on how many a session starts. |
| `vespol stack`, `vespol use ROLE RUNNER` | Your tools and local models, and who does which job. |
| `vespol setup`, `vespol pull` | Install a coding tool or download a local model. Both show what they do and ask twice. |
| `vespol try ID` | A local model tries a task first. The paid one gets it when the check keeps failing. |
| `vespol cost`, `vespol rate` | Tokens per agent with its model, and your own price per model. Local is free. |
| `vespol distill` | A training set of what your paid sessions did, call by call, for fine-tuning a local model. |
| `vespol tools` | What agents can do over MCP. With a name, call that tool yourself. |
| `vespol unused` | Skills, guard rails and notes that did nothing lately. |
| `vespol approve`, `vespol deny` | Answer permission prompts. |
| `vespol task`, `tasks`, `claim`, `finish`, `claims` | Shared tasks, and how long a claim holds. |
| `vespol issues`, `ci`, `pr` | GitHub: issues as tasks, workflow runs in your inbox, a note for the pull request. |
| `vespol search WORDS` | Full-text search over every past session. |
| `vespol ask`, `vespol run` | For scripts: ask a person, or report a failed command. |
| `vespol doctor`, `vespol disconnect` | Check the setup, or undo it. |

## Limits

- The guard rails need hooks, so they are for Claude Code, where `check`, `protect`, `block` and `undo` are tested in real sessions. Codex has the check and the after-edit command installed, not yet run live.
- `protect` and `block` read the command text. They catch mistakes. They are not a sandbox, and a script that writes from inside gets past them.
- A reply reaches a session the next time it does something. Nothing can wake an idle one.
- `vespol spawns` and `vespol unused` read Claude Code sessions. They show what happened, not what would have happened without the subagents.
- Local sessions are read from Pi and opencode. aider and goose can be installed through `vespol setup`, and their sessions are not read yet.
- `vespol try` starts agents that edit files without asking. A small local model often fails the check, which is what the second runner is for.
- `vespol distill` writes the training set and a script. vespol does not train a model, and a few hundred examples will not make a small model a strong one.
- `vespol setup`, `pull`, `try` and `use --command` ask at a terminal. An agent that fakes a terminal could answer, so the Claude Code hook also refuses those commands outright.
- `vespol pull` and the size lookup talk to Ollama's library. Everything else stays on your machine.
- `vespol issues`, `ci` and `pr` need `gh`, signed in. `ci` follows one workflow run, the newest on your branch.
- The binaries are not signed, and Windows is untested.

The full list, what is tested and how, and the security notes are in [docs/limits.md](docs/limits.md). The short version on security: the server listens on `127.0.0.1` only, nothing leaves your machine, and rules, notes and checks can only be set from the command line.

## Research

Every paper read while building vespol, and what came of it. Titles and authors were checked against arXiv on 1 January 2027.

**Built on**

- Xingdi Yuan et al. *Solo or Spawn: Do Coding Agents Delegate When It Pays Off?* 2026. [arXiv:2612.41716](https://arxiv.org/abs/2612.41716). Behind `vespol spawns` and `vespol spawn-limit`.
- Yuxuan Zhang et al. *RSIBench: Can AI Agents Improve Their Own Harnesses?* 2026. [arXiv:2612.41450](https://arxiv.org/abs/2612.41450). Behind `vespol unused` and running the check again before a session stops.
- Haizhou Shi et al. *Decentralized Agent Swarms: How Do Agents Communicate and Coordinate?* 2026. [arXiv:2612.31265](https://arxiv.org/abs/2612.31265). Behind claims that lapse and stand by.
- Xing Zhang et al. *From Flags to Fixes: What Should Verifiers Tell LLM Writing Agents?* 2026. [arXiv:2612.40515](https://arxiv.org/abs/2612.40515). Behind the values in a failing check, and in what `vespol try` hands on.
- John Yang et al. *SWE-smith: Scaling Data for Software Engineering Agents.* NeurIPS 2025. [arXiv:2504.21798](https://arxiv.org/abs/2504.21798). Behind keeping only work that ended well in `vespol distill`, and leaving loops out.
- Yuanjie Lyu et al. *Student-Centered Distillation Narrows the Agentic Gap Between Small and Large LLMs.* 2025. [arXiv:2509.14257](https://arxiv.org/abs/2509.14257). Behind local first in `vespol try`, and `--corrections`.
- Minki Kang et al. *Distilling LLM Agent into Small Models with Retrieval and Code Tools.* NeurIPS 2025. [arXiv:2505.17612](https://arxiv.org/abs/2505.17612). Behind exporting what the agent did, not only what it answered.
- Hamidah Oderinwale. *Agent trajectories as programs: fingerprinting and programming coding-agent behavior.* 2026. [arXiv:2606.16988](https://arxiv.org/abs/2606.16988). Behind rewriting calls into the student's own tools.

- Haoyu Wang et al. *AgentSpec: Customizable Runtime Enforcement for Safe and Reliable LLM Agents.* 2025. [arXiv:2503.18666](https://arxiv.org/abs/2503.18666). Behind guards as exact rules, and `ask` as a way to enforce one.
- Tianneng Shi et al. *Progent: Securing AI Agents with Privilege Control.* 2025. [arXiv:2504.11703](https://arxiv.org/abs/2504.11703). Behind loosening the guard only with your approval.
- Luca Beurer-Kellner et al. *Design Patterns for Securing LLM Agents against Prompt Injections.* 2025. [arXiv:2506.08837](https://arxiv.org/abs/2506.08837). Behind a page that can only pick from a fixed list of installs.
- Edoardo Debenedetti et al. *AgentDojo: A Dynamic Environment to Evaluate Prompt Injection Attacks and Defenses for LLM Agents.* 2024. [arXiv:2406.13352](https://arxiv.org/abs/2406.13352). Behind treating message bodies as text and never as instructions.

- Lingjiao Chen, Matei Zaharia, James Zou. *FrugalGPT: How to Use Large Language Models While Reducing Cost and Improving Performance.* 2023. [arXiv:2305.05176](https://arxiv.org/abs/2305.05176). Behind cheap first and paid on failure, and answering a repeated small job from the board.
- Pranjal Aggarwal et al. *AutoMix: Automatically Mixing Language Models.* 2023. [arXiv:2310.12963](https://arxiv.org/abs/2310.12963). Behind checking the small model's work before handing on, here with your own test.
- Isaac Ong et al. *RouteLLM: Learning to Route LLMs with Preference Data.* 2024. [arXiv:2406.18665](https://arxiv.org/abs/2406.18665). Behind skipping a runner by what is known before the try.
- Dujian Ding et al. *Hybrid LLM: Cost-Efficient and Quality-Aware Query Routing.* 2024. [arXiv:2404.14618](https://arxiv.org/abs/2404.14618). Behind the same skip.
- Elias Lumer et al. *Don't Break the Cache: An Evaluation of Prompt Caching for Long-Horizon Agentic Tasks.* 2026. [arXiv:2601.06007](https://arxiv.org/abs/2601.06007). Behind showing cache reuse in `vespol cost`.
- Bing Dai et al. *Frames: The Prompt Cache as a Third Category of Agent Context, Beside Memory and Skills.* 2026. [arXiv:2612.25352](https://arxiv.org/abs/2612.25352). Behind the warning that a hit rate alone does not show the bill.

**Read, not built on**

- Sihan Xu et al. *The Harness: One Agent Harness for Anything that Acts.* 2026. [arXiv:2612.39739](https://arxiv.org/abs/2612.39739). Where the work started. vespol is not a harness and does not replace one.
- Prime Intellect. *INTELLECT-4: Technical Report.* 2026. [arXiv:2612.35428](https://arxiv.org/abs/2612.35428). Its point that the harness around a model moves scores is why vespol records which tool and model ran each session.

vespol reproduces none of these experiments. Numbers quoted from them are theirs.

## Roadmap

- Train a student that is good enough to take the `tasks` job, and score it against the model it replaced.
- Read aider and goose sessions. Follow Cursor and Gemini CLI sessions.
- Run the Codex hooks live.
- Changes and undo on the map.
- A GitHub Action that posts the `vespol pr` note on every pull request.
- `vespol queue`: line up prompts and run them one after another.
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
