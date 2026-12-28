//! The commands for notes, tasks, requests, budgets and search. Each one is
//! a thin layer over the store: read the arguments, call it, print.

use crate::{BOLD, DIM, GREEN, count, now_ms, paint};
use agora::Result;
use agora::store::{Query, Store};
use agora::work::{Claim, MARK, Task};
use std::path::Path;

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
    let sessions = format!("claude-code/{}", project()?);
    let known = store.boards()?.iter().any(|b| b.name == sessions);
    Ok(if known { sessions } else { "main".into() })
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

pub fn notes(store: &Store, everywhere: bool) -> Result<()> {
    let project = project()?;
    let notes = store.notes(if everywhere { None } else { Some(&project) })?;
    if notes.is_empty() {
        println!("No notes yet. Add one: agora remember \"we use pnpm, never npm\"");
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
        return Err(format!("there is no note {id}. List them: agora notes").into());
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
        println!("No tasks on {board}. Add one: agora task \"Fix the checkout total\"");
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
            println!("When you are done: agora finish {}", t.id);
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
                println!("Answering from here is off. Turn it on: agora approve --wait 60");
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
            println!("    agora approve {0}   or   agora deny {0}", a.id);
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
             on the map or from `agora approve`."
        );
        println!("Its own terminal keeps working as before. Needs: agora connect --memory");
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
        0 => println!("No budget. Set one: agora budget 5M"),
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
                     Needs: agora connect --memory"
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
    use super::tokens;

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
