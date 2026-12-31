//! The commands for notes, tasks, requests, budgets and search. Each one is
//! a thin layer over the store: read the arguments, call it, print.

use crate::{BOLD, DIM, GREEN, count, now_ms, paint};
use std::path::{Path, PathBuf};
use std::process::Command;
use vespol::Result;
use vespol::store::{Query, Store};
use vespol::work::{Claim, MARK, Snapshot, Task};

/// The name of the folder you are in. Notes and boards are kept per folder.
pub fn project() -> Result<String> {
    let cwd = std::env::current_dir()?;
    Ok(cwd
        .file_name()
        .ok_or("this folder has no name")?
        .to_string_lossy()
        .into_owned())
}

/// The board for the folder you are in: the one its Claude Code sessions
/// post on when there is one, so tasks show up next to them on the map.
pub fn here(store: &Store, board: Option<String>) -> Result<String> {
    if let Some(board) = board {
        return Ok(board);
    }
    let boards = store.boards()?;
    let project = project()?;
    let known = [format!("claude-code/{project}"), format!("codex/{project}")]
        .into_iter()
        .find(|name| boards.iter().any(|b| b.name == *name));
    Ok(known.unwrap_or_else(|| "main".into()))
}

fn day(ts: i64) -> String {
    let days = (now_ms() - ts) / 86_400_000;
    match days {
        0 => "today".into(),
        1 => "yesterday".into(),
        n => format!("{n} days ago"),
    }
}

pub fn search(
    store: &Store,
    words: &[String],
    board: Option<&str>,
    limit: i64,
    json: bool,
) -> Result<()> {
    let hits = store.search(&words.join(" "), board, limit)?;
    if json {
        println!("{}", serde_json::to_string(&hits)?);
        return Ok(());
    }
    if hits.is_empty() {
        println!("Nothing on the board has all of those words.");
    }
    for hit in hits {
        let m = &hit.message;
        println!(
            "{}  {}  {}",
            paint(BOLD, &format!("#{}", m.id)),
            paint(GREEN, &store.label(&m.author)),
            paint(DIM, &format!("{}  {}", &m.time[..10], m.board))
        );
        // The marks around each match become bold. Everything else is the
        // message's own text, with control characters taken out.
        let mut line = String::new();
        let clean = hit.snippet.split_whitespace().collect::<Vec<_>>().join(" ");
        for (i, part) in clean.split([MARK.0, MARK.1]).enumerate() {
            let part: String = part.chars().filter(|c| !c.is_control()).collect();
            line.push_str(&if i % 2 == 1 { paint(BOLD, &part) } else { part });
        }
        println!("    {line}");
    }
    Ok(())
}

pub fn remember(store: &Store, note: &str, everywhere: bool) -> Result<()> {
    let project = if everywhere { "*".into() } else { project()? };
    let id = store.remember(&project, note)?;
    let scope = if everywhere {
        "every project".to_string()
    } else {
        format!("the folder {project}")
    };
    println!("Saved as note {id}. New sessions in {scope} start with it.");
    Ok(())
}

/// The `count` newest folders under `dir`, three levels down: Codex keeps
/// its sessions as year/month/day.
pub fn latest(dir: &Path, count: usize) -> Result<Vec<PathBuf>> {
    let mut level = vec![dir.to_path_buf()];
    for _ in 0..3 {
        let mut next = Vec::new();
        for folder in &level {
            for entry in std::fs::read_dir(folder)? {
                let path = entry?.path();
                if path.is_dir() {
                    next.push(path);
                }
            }
        }
        level = next;
    }
    level.sort();
    Ok(level.into_iter().rev().take(count).collect())
}

const NOTES_START: &str = "<!-- vespol notes: start. Change them with `vespol remember` and `vespol forget`, then export again. -->";
const NOTES_END: &str = "<!-- vespol notes: end -->";

/// Write the notes into a file that tools read by themselves, such as
/// AGENTS.md. Only the part between the two marks is replaced.
fn export(file: &Path, notes: &[vespol::work::Note]) -> Result<()> {
    let mut block = format!("{NOTES_START}\n");
    for n in notes {
        block.push_str(&format!("- {}\n", n.body));
    }
    block.push_str(NOTES_END);
    let old = std::fs::read_to_string(file).unwrap_or_default();
    let new = match (old.find(NOTES_START), old.find(NOTES_END)) {
        (Some(start), Some(end)) if start < end => {
            format!("{}{block}{}", &old[..start], &old[end + NOTES_END.len()..])
        }
        _ if old.trim().is_empty() => format!("{block}\n"),
        _ => format!("{}\n\n{block}\n", old.trim_end()),
    };
    std::fs::write(file, new)?;
    let count = notes.len();
    let word = if count == 1 { "note" } else { "notes" };
    println!("Wrote {count} {word} into {}.", file.display());
    Ok(())
}

pub fn notes(store: &Store, everywhere: bool, file: Option<&Path>) -> Result<()> {
    let project = project()?;
    if let Some(file) = file {
        return export(file, &store.notes(Some(&project))?);
    }
    let notes = store.notes(if everywhere { None } else { Some(&project) })?;
    if notes.is_empty() {
        println!("No notes yet. Add one: vespol remember \"we use pnpm, never npm\"");
    }
    for n in notes {
        let scope = if n.project == "*" {
            "every project"
        } else {
            &n.project
        };
        println!(
            "{}  {}  {}",
            paint(BOLD, &format!("{:>3}", n.id)),
            n.body,
            paint(DIM, &format!("({scope}, {})", day(n.ts)))
        );
    }
    Ok(())
}

pub fn forget(store: &Store, id: i64) -> Result<()> {
    if !store.forget(id)? {
        return Err(format!("there is no note {id}. List them: vespol notes").into());
    }
    println!("Note {id} is gone.");
    Ok(())
}

fn task_line(store: &Store, t: &Task) -> String {
    let owner = match &t.owner {
        Some(owner) if t.state != "todo" => format!("  {}", paint(GREEN, &store.label(owner))),
        _ => String::new(),
    };
    format!("{}  {}{owner}", paint(BOLD, &format!("#{}", t.id)), t.title)
}

pub fn tasks(store: &Store, board: Option<String>, everywhere: bool, json: bool) -> Result<()> {
    let board = here(store, board)?;
    let tasks = store.tasks(if everywhere { None } else { Some(&board) })?;
    if json {
        println!("{}", serde_json::to_string(&tasks)?);
        return Ok(());
    }
    if tasks.is_empty() {
        println!("No tasks on {board}. Add one: vespol task \"Fix the checkout total\"");
    }
    for (state, title) in [("doing", "Doing"), ("todo", "To do"), ("done", "Done")] {
        let group: Vec<&Task> = tasks.iter().filter(|t| t.state == state).collect();
        if group.is_empty() {
            continue;
        }
        println!("{}", paint(DIM, title));
        for t in group {
            println!("  {}", task_line(store, t));
        }
    }
    Ok(())
}

pub fn add_task(store: &Store, title: &str, board: Option<String>) -> Result<()> {
    let task = store.add_task(&here(store, board)?, title)?;
    println!("Added #{} to {}.", task.id, task.board);
    Ok(())
}

/// Claim a task by id or title, or a file by its path. Exits with 1 when
/// someone else has it, so a script can tell.
pub fn claim(store: &Store, what: &str, owner: &str, board: Option<String>) -> Result<()> {
    // A path that exists is a claim on that file.
    let file = Path::new(what)
        .exists()
        .then(|| std::path::absolute(what))
        .transpose()?
        .map(|p| p.to_string_lossy().into_owned());
    let board = here(store, board)?;
    match store.claim(what, owner, &board, file.as_deref(), now_ms())? {
        Claim::Yours(t) => {
            println!("#{} is yours: {}", t.id, t.title);
            if t.file.is_some() {
                println!("Another session that tries to change this file is told you have it.");
            }
            println!("When you are done: vespol finish {}", t.id);
        }
        Claim::Taken(t) if t.state == "done" => {
            return Err(format!("#{} is already done: {}", t.id, t.title).into());
        }
        Claim::Taken(t) => {
            let owner = t.owner.as_deref().unwrap_or("someone");
            return Err(format!(
                "#{} is taken by {} since {}: {}",
                t.id,
                store.label(owner),
                day(t.ts),
                t.title
            )
            .into());
        }
    }
    Ok(())
}

pub fn move_task(store: &Store, id: i64, state: &str) -> Result<()> {
    let t = store.move_task(id, state, None)?;
    match state {
        "done" => println!("#{} is done: {}", t.id, t.title),
        _ => println!("#{} is open again: {}", t.id, t.title),
    }
    Ok(())
}

/// List what waits for an answer, or answer one.
pub fn approve(store: &Store, id: Option<i64>, decision: &str, reason: Option<&str>) -> Result<()> {
    let Some(id) = id else {
        let open = store.approvals()?;
        if open.is_empty() {
            println!("No session is waiting for permission.");
            if store.setting("approve_wait")? == 0 {
                println!("Answering from here is off. Turn it on: vespol approve --wait 60");
            }
        }
        for a in open {
            println!(
                "{}  {}  {}",
                paint(BOLD, &format!("#{}", a.id)),
                paint(GREEN, &store.label(&a.author)),
                paint(DIM, &a.board)
            );
            let detail: String = a.detail.chars().filter(|c| !c.is_control()).collect();
            println!("    {}: {detail}", a.tool);
            println!("    vespol approve {0}   or   vespol deny {0}", a.id);
        }
        return Ok(());
    };
    store.decide(id, decision, reason)?;
    println!(
        "#{id}: {}.",
        if decision == "allow" {
            "allowed"
        } else {
            "denied"
        }
    );
    Ok(())
}

/// How long a session waits for an answer from the board before it falls
/// back to asking in its own terminal. Zero turns answering from here off.
pub fn approve_wait(store: &Store, seconds: i64) -> Result<()> {
    if !(0..=540).contains(&seconds) {
        return Err("--wait takes 0 to 540 seconds".into());
    }
    store.set_setting("approve_wait", seconds)?;
    if seconds == 0 {
        println!("Off. Sessions ask for permission in their own terminal only.");
    } else {
        println!(
            "On. A session that needs permission waits up to {seconds} seconds for your answer \
             on the map or from `vespol approve`."
        );
        println!("Its own terminal keeps working as before. Needs: vespol connect --memory");
    }
    Ok(())
}

/// The folder guards are kept for: the one you are in.
fn folder() -> Result<String> {
    Ok(std::env::current_dir()?.to_string_lossy().into_owned())
}

pub fn check(store: &Store, command: Option<&str>, off: bool) -> Result<()> {
    let folder = folder()?;
    if off {
        store.set_check(&folder, None)?;
    } else if let Some(command) = command {
        store.set_check(&folder, Some(command))?;
    }
    match store.check(&folder)? {
        Some(command) => {
            println!("Sessions in this folder must pass `{command}` before they stop.");
            println!(
                "{}",
                paint(
                    DIM,
                    "It runs when a session that changed files wants to stop. A failure sends \
                     it back to work, three times at most. Needs: vespol connect --memory"
                )
            );
        }
        None => println!("No check for this folder. Set one: vespol check \"cargo test\""),
    }
    Ok(())
}

pub fn protect(store: &Store, pattern: Option<&str>) -> Result<()> {
    let folder = folder()?;
    if let Some(pattern) = pattern {
        store.protect(&folder, pattern.trim_start_matches("./"))?;
    }
    let patterns = store.protected(&folder)?;
    if patterns.is_empty() {
        println!("Nothing is protected here. Try: vespol protect \"migrations/*\"");
        return Ok(());
    }
    println!("Agents are kept from changing these, in this folder and below:");
    for p in patterns {
        println!("  {p}");
    }
    println!(
        "{}",
        paint(
            DIM,
            "This stops the edit tools. A shell command can still change a file."
        )
    );
    Ok(())
}

/// Shell commands that are refused when `vespol block --defaults` is used.
const BLOCK_DEFAULTS: [&str; 7] = [
    "git push*--force",
    "git push* -f",
    "git reset --hard",
    "git clean -",
    "--no-verify",
    "rm -rf ~",
    "rm -rf $HOME",
];

pub fn block(store: &Store, pattern: Option<&str>, defaults: bool) -> Result<()> {
    let folder = folder()?;
    if defaults {
        for pattern in BLOCK_DEFAULTS {
            store.add_rule(&folder, "block", pattern, "")?;
        }
    }
    if let Some(pattern) = pattern {
        store.add_rule(&folder, "block", pattern.trim(), "")?;
    }
    let rules = store.rules(&folder, "block")?;
    if rules.is_empty() {
        println!("No shell command is blocked here. Try: vespol block \"git push --force\"");
        println!("Or start from a short list of destructive ones: vespol block --defaults");
        return Ok(());
    }
    println!("Agents are refused shell commands that contain any of these, here and below:");
    for (pattern, _) in rules {
        println!("  {pattern}");
    }
    println!(
        "{}",
        paint(
            DIM,
            "Checked before the command runs, in Claude Code. `*` stands for anything."
        )
    );
    Ok(())
}

pub fn unblock(store: &Store, pattern: &str) -> Result<()> {
    if !store.drop_rule(&folder()?, "block", pattern.trim())? {
        return Err(format!("{pattern:?} is not blocked here. List them: vespol block").into());
    }
    println!("{pattern} can be run again.");
    Ok(())
}

pub fn after(store: &Store, pattern: Option<&str>, command: Option<&str>, off: bool) -> Result<()> {
    let folder = folder()?;
    match (pattern, command) {
        (Some(pattern), _) if off => {
            if !store.drop_rule(&folder, "after", pattern)? {
                return Err(format!("nothing runs after edits to {pattern:?} here").into());
            }
        }
        (Some(pattern), Some(command)) => store.add_rule(&folder, "after", pattern, command)?,
        (Some(_), None) => {
            return Err("give the command too: vespol after \"*.rs\" \"cargo check\"".into());
        }
        (None, _) => {}
    }
    let rules = store.rules(&folder, "after")?;
    if rules.is_empty() {
        println!("Nothing runs after edits here. Try: vespol after \"*.rs\" \"cargo check\"");
        return Ok(());
    }
    println!("After an agent edits a matching file, here and below:");
    for (pattern, command) in rules {
        println!("  {pattern}  {}", paint(DIM, &command));
    }
    println!(
        "{}",
        paint(
            DIM,
            "A failure goes straight back to the agent. Each run gets a minute at most."
        )
    );
    Ok(())
}

pub fn unprotect(store: &Store, pattern: &str) -> Result<()> {
    if !store.unprotect(&folder()?, pattern.trim_start_matches("./"))? {
        return Err(format!("{pattern} is not protected here. List them: vespol protect").into());
    }
    println!("{pattern} can be changed again.");
    Ok(())
}

/// An agent by its id or by the name it is shown under.
fn agent_named(store: &Store, kept: &[Snapshot], name: &str) -> Result<String> {
    kept.iter()
        .map(|k| &k.author)
        .find(|id| *id == name || store.label(id).eq_ignore_ascii_case(name))
        .cloned()
        .ok_or_else(|| format!("no agent called {name:?} changed anything lately").into())
}

/// Lines added and removed, counted without regard to order. Close enough
/// to tell a small change from a large one.
pub fn size_of_change(old: &[u8], new: &[u8]) -> (usize, usize) {
    let mut lines: std::collections::HashMap<&[u8], i64> = Default::default();
    for line in new.split(|b| *b == b'\n') {
        *lines.entry(line).or_default() += 1;
    }
    for line in old.split(|b| *b == b'\n') {
        *lines.entry(line).or_default() -= 1;
    }
    let added = lines.values().filter(|n| **n > 0).sum::<i64>();
    let removed = -lines.values().filter(|n| **n < 0).sum::<i64>();
    (added as usize, removed as usize)
}

pub fn changes(store: &Store, agent: Option<&str>) -> Result<()> {
    let kept = store.snapshots(None, None, now_ms() - 7 * 86_400_000)?;
    let only = agent
        .map(|name| agent_named(store, &kept, name))
        .transpose()?;
    let kept: Vec<&Snapshot> = kept
        .iter()
        .filter(|k| k.author != "undo" && only.as_ref().is_none_or(|id| *id == k.author))
        .collect();
    if kept.is_empty() {
        println!("No agent changed a file in the past week, as far as vespol saw.");
        println!(
            "{}",
            paint(
                DIM,
                "Copies are kept for Claude Code edits. Needs: vespol connect --memory"
            )
        );
        return Ok(());
    }
    let cwd = std::env::current_dir()?;
    let mut authors: Vec<&String> = kept.iter().map(|k| &k.author).collect();
    authors.dedup();
    authors.sort();
    authors.dedup();
    for author in authors {
        println!("{}", paint(GREEN, &plain_line(&store.label(author))));
        for k in kept.iter().filter(|k| &k.author == author) {
            let path = Path::new(&k.file);
            let shown = path.strip_prefix(&cwd).unwrap_or(path).display();
            let what = match (&k.body, std::fs::read(path)) {
                (None, Ok(_)) => "new file".to_string(),
                (None, Err(_)) => "made, then removed".to_string(),
                (Some(_), Err(_)) => "removed".to_string(),
                (Some(old), Ok(new)) if *old == new => "back to how it was".to_string(),
                (Some(old), Ok(new)) => {
                    let (added, removed) = size_of_change(old, &new);
                    format!("+{added} -{removed}")
                }
            };
            println!(
                "  {shown}  {}",
                paint(DIM, &format!("{what}, first changed {}", day(k.ts)))
            );
        }
    }
    println!(
        "{}",
        paint(
            DIM,
            "See one: vespol diff FILE    Take one back: vespol undo FILE"
        )
    );
    Ok(())
}

pub fn plain_line(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).collect()
}

/// The copy of `file` kept before an agent first changed it. With several
/// agents, the one named, or else the earliest: that is the file before any
/// of them touched it.
fn kept_copy(store: &Store, file: &Path, agent: Option<&str>) -> Result<(PathBuf, Snapshot)> {
    let path = std::path::absolute(file)?;
    let mut kept = store.snapshots(Some(&path.to_string_lossy()), None, 0)?;
    let wanted = agent
        .map(|name| agent_named(store, &kept, name))
        .transpose()?;
    kept.retain(|k| match &wanted {
        Some(id) => k.author == *id,
        None => k.author != "undo",
    });
    let found = kept.into_iter().next_back().ok_or_else(|| {
        format!(
            "vespol has no earlier copy of {}. It keeps one when a Claude Code session first \
             changes a file.",
            file.display()
        )
    })?;
    Ok((path, found))
}

pub fn diff(store: &Store, file: &Path, agent: Option<&str>) -> Result<()> {
    let (path, kept) = kept_copy(store, file, agent)?;
    let before = std::env::temp_dir().join(format!("vespol-before-{}", std::process::id()));
    std::fs::write(&before, kept.body.as_deref().unwrap_or_default())?;
    println!(
        "{}",
        paint(
            DIM,
            &format!(
                "{} since {} first changed it, {}",
                file.display(),
                plain_line(&store.label(&kept.author)),
                day(kept.ts)
            )
        )
    );
    // git draws a better diff and works outside a repository too.
    let shown = Command::new("git")
        .args(["--no-pager", "diff", "--no-index", "--"])
        .arg(&before)
        .arg(&path)
        .status()
        .or_else(|_| {
            Command::new("diff")
                .arg("-u")
                .arg(&before)
                .arg(&path)
                .status()
        });
    let _ = std::fs::remove_file(&before);
    match shown {
        Ok(status) if status.code() == Some(0) => println!("No difference: the file is as it was."),
        Ok(_) => {}
        Err(_) => return Err("neither git nor diff is installed to show the difference".into()),
    }
    Ok(())
}

pub fn undo(store: &Store, file: &Path, agent: Option<&str>) -> Result<()> {
    let (path, kept) = kept_copy(store, file, agent)?;
    let key = path.to_string_lossy();
    // What is there now is kept too, so an undo can itself be taken back.
    let now = std::fs::read(&path).ok();
    store.snapshot(&key, "undo", now.as_deref(), now_ms(), true)?;
    match &kept.body {
        Some(body) => std::fs::write(&path, body)?,
        None => {
            if now.is_some() {
                std::fs::remove_file(&path)?;
            }
        }
    }
    let who = plain_line(&store.label(&kept.author));
    match (&kept.body, kept.author.as_str()) {
        (_, "undo") => println!("{} is back to how it was before the undo.", file.display()),
        (Some(_), _) => println!(
            "{} is back to how it was before {who} changed it.",
            file.display()
        ),
        (None, _) => println!(
            "{} did not exist before {who} made it. Removed.",
            file.display()
        ),
    }
    if kept.author != "undo" {
        println!(
            "Changed your mind? vespol undo {} --agent undo",
            file.display()
        );
    }
    Ok(())
}

/// "5M", "250k" or a plain number, as tokens.
fn tokens(text: &str) -> Result<i64> {
    let text = text.trim().to_lowercase();
    let (number, scale) = match text.chars().last() {
        Some('m') => (&text[..text.len() - 1], 1e6),
        Some('k') => (&text[..text.len() - 1], 1e3),
        _ => (text.as_str(), 1.0),
    };
    let n: f64 = number
        .parse()
        .map_err(|_| format!("{text:?} is not a number of tokens. Try 5M, 250k or off"))?;
    if !(0.0..1e15).contains(&n) {
        return Err("a budget cannot be negative".into());
    }
    Ok((n * scale) as i64)
}

pub fn budget(store: &Store, limit: Option<&str>) -> Result<()> {
    if let Some(limit) = limit {
        let n = if limit == "off" { 0 } else { tokens(limit)? };
        store.set_setting("budget", n)?;
    }
    match store.setting("budget")? {
        0 => println!("No budget. Set one: vespol budget 5M"),
        n => {
            println!(
                "Each session is held when it passes {} tokens, and again after every {} more.",
                count(n),
                count(n)
            );
            println!("It lands in your inbox. Answer it or mark it done to let it go on.");
            println!(
                "{}",
                paint(
                    DIM,
                    "Counts tokens read and written, not what came from the cache. \
                     Needs: vespol connect --memory"
                )
            );
        }
    }
    Ok(())
}

/// The past day as text to paste into a chat.
pub fn standup(store: &Store, days: i64) -> Result<()> {
    let since = now_ms() - days.clamp(1, 60) * 86_400_000;
    let agents = store.agents(since)?;
    let mut boards: Vec<&str> = agents.iter().map(|a| a.board.as_str()).collect();
    boards.sort_unstable();
    boards.dedup();
    if agents.is_empty() {
        println!("No agent wrote anything in that time.");
        return Ok(());
    }
    println!(
        "Standup, past {}",
        if days == 1 {
            "day".to_string()
        } else {
            format!("{days} days")
        }
    );
    for board in boards {
        let name = board.rsplit('/').next().unwrap_or(board);
        println!("\n{name}");
        // Subagents are part of the session that started them.
        for a in agents
            .iter()
            .filter(|a| a.board == board && !a.id.starts_with("subagent-"))
        {
            let files = store.profile(&a.id)?.files;
            let changed = files.iter().filter(|(_, ts)| *ts >= since).count();
            let mut facts = vec![format!(
                "{} {}",
                a.messages,
                if a.messages == 1 {
                    "message"
                } else {
                    "messages"
                }
            )];
            if changed > 0 {
                facts.push(format!("{changed} files changed"));
            }
            if a.tokens > 0 {
                facts.push(format!("{} tokens", count(a.tokens)));
            }
            if a.waiting {
                facts.push("waiting for me".into());
            }
            println!("- {} ({})", a.label, facts.join(", "));
        }
        let done: Vec<Task> = store
            .tasks(Some(board))?
            .into_iter()
            .filter(|t| t.state == "done" && t.ts >= since)
            .collect();
        for t in done {
            println!("- Done: {}", t.title);
        }
    }
    let waiting = store.read(&Query {
        waiting: true,
        since: Some(since),
        limit: Some(1000),
        ..Default::default()
    })?;
    if !waiting.is_empty() {
        println!("\nWaiting for me: {}", waiting.len());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{size_of_change, tokens};

    #[test]
    fn a_change_is_sized_by_its_lines() {
        assert_eq!(size_of_change(b"a\nb\nc", b"a\nB\nc\nd"), (2, 1));
        assert_eq!(size_of_change(b"same", b"same"), (0, 0));
        assert_eq!(size_of_change(b"", b"x\ny"), (2, 1));
    }

    #[test]
    fn budgets_read_the_way_people_write_them() {
        assert_eq!(tokens("5M").unwrap(), 5_000_000);
        assert_eq!(tokens("2.5m").unwrap(), 2_500_000);
        assert_eq!(tokens("250k").unwrap(), 250_000);
        assert_eq!(tokens(" 1200 ").unwrap(), 1200);
        assert!(tokens("lots").is_err());
        assert!(tokens("-5M").is_err());
        assert!(tokens("M").is_err());
    }
}
