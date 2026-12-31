//! GitHub, by way of the `gh` command line tool: open issues become tasks,
//! a workflow run reports to the board, and a pull request gets a note on
//! which agent changed what.

use crate::commands::{here, plain_line, size_of_change};
use crate::{count, now_ms};
use std::io::Write;
use std::path::Path;
use std::process::{Command, Stdio};
use vespol::Result;
use vespol::store::{NewMessage, Store};

fn gh(args: &[&str]) -> Result<String> {
    let out = Command::new("gh")
        .args(args)
        .output()
        .map_err(|_| "this needs the GitHub command line tool, gh: https://cli.github.com")?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).trim().into());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// The task title for an issue. The `GH-12` at the front is how a second
/// run knows the issue is already on the board.
fn issue_title(number: i64, title: &str) -> String {
    format!("GH-{number} {}", plain_line(title))
}

/// Add every open issue that is not a task yet. A task finished more than
/// a week ago comes back if its issue is still open.
pub fn issues(store: &Store, board: Option<String>, label: Option<&str>) -> Result<()> {
    let board = here(store, board)?;
    let mut args = vec![
        "issue",
        "list",
        "--state",
        "open",
        "--limit",
        "100",
        "--json",
        "number,title",
    ];
    if let Some(label) = label {
        args.extend(["--label", label]);
    }
    let found: Vec<serde_json::Value> = serde_json::from_str(&gh(&args)?)?;
    let tasks = store.tasks(Some(&board))?;
    let mut added = 0;
    for issue in &found {
        let number = issue["number"].as_i64().unwrap_or(0);
        let prefix = format!("GH-{number} ");
        if tasks.iter().any(|t| t.title.starts_with(&prefix)) {
            continue;
        }
        let title = issue_title(number, issue["title"].as_str().unwrap_or(""));
        let task = store.add_task(&board, &title)?;
        println!("#{}  {}", task.id, task.title);
        added += 1;
    }
    println!(
        "{added} new from {} open on GitHub, on {board}. See them: vespol tasks",
        found.len()
    );
    Ok(())
}

/// The last lines of a failed run's log, without the job, step and time
/// that `gh` puts in front of each one.
fn log_tail(log: &str, lines: usize) -> String {
    let all: Vec<&str> = log
        .lines()
        .map(|l| l.rsplit('\t').next().unwrap_or(l))
        // The time stamp ends at the first space.
        .map(|l| l.split_once(' ').map_or(l, |(_, rest)| rest))
        .filter(|l| !l.trim().is_empty())
        .collect();
    all[all.len().saturating_sub(lines)..].join("\n")
}

/// Wait for the newest workflow run on this branch and put the outcome on
/// the board. A failure is addressed to you, with the end of its log.
/// Returns the exit code: 0 when the run passed.
// Kept simple: one run, the newest. A push that starts several workflows
// needs one call per workflow, or a loop over `gh run list` here.
pub fn ci(store: &Store, board: Option<String>) -> Result<i32> {
    let branch = git(&["branch", "--show-current"]).ok_or("this is not a git checkout")?;
    let runs: Vec<serde_json::Value> = serde_json::from_str(&gh(&[
        "run",
        "list",
        "--branch",
        &branch,
        "--limit",
        "1",
        "--json",
        "databaseId,workflowName,url",
    ])?)?;
    let run = runs
        .first()
        .ok_or_else(|| format!("no workflow has run on {branch} yet"))?;
    let id = run["databaseId"].to_string();
    let name = plain_line(run["workflowName"].as_str().unwrap_or("workflow"));
    let url = run["url"].as_str().unwrap_or("");
    let passed = Command::new("gh")
        .args(["run", "watch", &id, "--exit-status"])
        .status()?
        .success();
    let body = if passed {
        format!("GitHub: {name} passed on {branch}. {url}")
    } else {
        let log = gh(&["run", "view", &id, "--log-failed"]).unwrap_or_default();
        format!(
            "Needs you: {name} failed on GitHub, branch {branch}. {url}\n\n{}",
            log_tail(&log, 15)
        )
    };
    store.post(NewMessage {
        board: here(store, board)?,
        author: "github".into(),
        kind: "agent".into(),
        to: (!passed).then(|| "human".to_string()),
        body,
        source: Some(format!("ci:{id}:{}", now_ms())),
        ..Default::default()
    })?;
    Ok(if passed { 0 } else { 1 })
}

/// Which agent changed which file on this branch, as Markdown. Printed, or
/// with `comment` posted on the branch's pull request.
pub fn pr(store: &Store, comment: bool) -> Result<()> {
    let root = git(&["rev-parse", "--show-toplevel"]).ok_or("this is not a git checkout")?;
    let base = gh(&[
        "pr",
        "view",
        "--json",
        "baseRefName",
        "--jq",
        ".baseRefName",
    ])
    .map_or("main".into(), |b| b.trim().to_string());
    // Files this branch changed. Without a base to compare with, every
    // file under the checkout counts.
    let on_branch = git(&["diff", "--name-only", &format!("origin/{base}...HEAD")]);
    let kept = store.snapshots(None, None, now_ms() - 30 * 86_400_000)?;
    let mut by_agent: Vec<(String, Vec<String>)> = Vec::new();
    for k in kept.iter().filter(|k| k.author != "undo") {
        let Ok(file) = Path::new(&k.file).strip_prefix(&root) else {
            continue;
        };
        let file = file.to_string_lossy();
        if on_branch
            .as_ref()
            .is_some_and(|names| !names.lines().any(|n| n == file))
        {
            continue;
        }
        let new = std::fs::read(&k.file).unwrap_or_default();
        let old = k.body.clone().unwrap_or_default();
        if old == new {
            continue;
        }
        let (added, removed) = size_of_change(&old, &new);
        let line = format!("  - `{file}` +{added} -{removed}");
        match by_agent.iter_mut().find(|(a, _)| *a == k.author) {
            Some((_, lines)) => lines.push(line),
            None => by_agent.push((k.author.clone(), vec![line])),
        }
    }
    if by_agent.is_empty() {
        println!("No agent changed a file on this branch, as far as vespol saw.");
        return Ok(());
    }
    let mut text = String::from("**Who changed what**\n\n");
    for (agent, lines) in &by_agent {
        let used = match store.used(agent)? {
            0 => String::new(),
            n => format!(", {} tokens", count(n)),
        };
        text += &format!(
            "- **{}**{used}\n{}\n",
            plain_line(&store.label(agent)),
            lines.join("\n")
        );
    }
    text += "\nFrom the copies [vespol](https://github.com/KarinaKKarinaK/vespol) keeps before an agent's first edit.\n";
    if !comment {
        print!("{text}");
        return Ok(());
    }
    let mut child = Command::new("gh")
        .args(["pr", "comment", "--body-file", "-"])
        .stdin(Stdio::piped())
        .spawn()
        .map_err(|_| "this needs the GitHub command line tool, gh: https://cli.github.com")?;
    child
        .stdin
        .take()
        .ok_or("could not write to gh")?
        .write_all(text.as_bytes())?;
    if !child.wait()?.success() {
        return Err("gh could not post the comment".into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn log_tail_drops_the_prefix_and_keeps_the_end() {
        let log = "build\tRun tests\t2026-12-31T10:00:00.1Z one\n\
                   build\tRun tests\t2026-12-31T10:00:01.1Z \n\
                   build\tRun tests\t2026-12-31T10:00:02.1Z error: two failed\n";
        assert_eq!(log_tail(log, 1), "error: two failed");
        assert_eq!(log_tail(log, 9), "one\nerror: two failed");
    }

    #[test]
    fn issue_titles_lose_control_characters() {
        assert_eq!(
            issue_title(12, "Fix\u{1b}[31m login"),
            "GH-12 Fix[31m login"
        );
    }
}
