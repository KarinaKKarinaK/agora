//! Bring existing agent sessions onto the board.

use crate::Result;
use crate::store::{NewMessage, Store};
use serde_json::Value;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

#[derive(Debug, Default, PartialEq)]
pub struct Imported {
    pub files: usize,
    pub messages: usize,
    /// Records that were already on the board from an earlier import.
    pub already: usize,
    /// Records the board refused, for example a body over the size limit.
    pub rejected: usize,
}

// Kept simple: text a person never typed but that Claude Code stores as a user
// turn. A prefix list, tuned by looking at real sessions. Extend as needed.
const HARNESS_TEXT: [&str; 7] = [
    "<system-reminder>",
    "<command-",
    "<local-command-",
    "<task-notification>",
    "<bash-",
    "[Request interrupted",
    "Caveat: The messages below",
];

/// Import Claude Code session files (`~/.claude/projects`), one file or a
/// whole folder. Only the text people and agents wrote is kept: no tool
/// calls, tool results or thinking. Safe to run again; known records are
/// skipped.
///
/// Each session becomes an agent. The person talks to it, and it talks to
/// the subagents it started.
pub fn claude_code(store: &Store, path: &Path) -> Result<Imported> {
    if !path.exists() {
        return Err(format!("{} does not exist", path.display()).into());
    }
    let mut files = Vec::new();
    find_jsonl(path, &mut files)?;
    files.sort();

    let mut done = Imported::default();
    store.transaction(|| {
        for file in &files {
            done.files += 1;
            for line in BufReader::new(fs::File::open(file)?).lines() {
                let Ok(line) = line else { break };
                let Ok(record) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                let Some(message) = to_message(store, &record)? else {
                    continue;
                };
                match store.post(message) {
                    Ok(posted) if posted.duplicate => done.already += 1,
                    Ok(_) => done.messages += 1,
                    Err(_) => done.rejected += 1,
                }
            }
        }
        Ok(())
    })?;
    Ok(done)
}

fn find_jsonl(path: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            find_jsonl(&entry?.path(), out)?;
        }
    } else if path.extension().is_some_and(|e| e == "jsonl") {
        out.push(path.to_path_buf());
    }
    Ok(())
}

fn to_message(store: &Store, r: &Value) -> Result<Option<NewMessage>> {
    let role = r["type"].as_str().unwrap_or("");
    if !matches!(role, "user" | "assistant") || r["isMeta"] == true || r["isCompactSummary"] == true
    {
        return Ok(None);
    }
    let (Some(uuid), Some(session)) = (r["uuid"].as_str(), r["sessionId"].as_str()) else {
        return Ok(None);
    };
    let body = text(&r["message"]["content"]);
    if body.is_empty() {
        return Ok(None);
    }

    // In a subagent's file the "user" turns were written by the agent that
    // started it, not by a person.
    let session_agent = format!("claude-{}", short(session));
    let (agent, other, other_kind) = match r["agentId"].as_str() {
        Some(id) => (format!("subagent-{}", short(id)), session_agent, "agent"),
        None => (session_agent, "human".to_string(), "human"),
    };
    let (author, kind, to) = if role == "assistant" {
        (agent, "agent", other)
    } else {
        (other, other_kind, agent)
    };

    let project = r["cwd"]
        .as_str()
        .and_then(|cwd| Path::new(cwd).file_name())
        .map(|name| format!("claude-code/{}", name.to_string_lossy()));
    let ts = match r["timestamp"].as_str() {
        Some(iso) => store.iso_to_ms(iso)?,
        None => None,
    };
    Ok(Some(NewMessage {
        board: project.unwrap_or_else(|| "claude-code".into()),
        author,
        kind: kind.into(),
        to: Some(to),
        reply_to: None,
        body,
        ts,
        source: Some(format!("claude-code:{uuid}")),
    }))
}

/// The text of a turn: either a plain string or the text blocks of a list.
fn text(content: &Value) -> String {
    let parts: Vec<&str> = match content {
        Value::String(s) => vec![s.as_str()],
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .collect(),
        _ => Vec::new(),
    };
    parts
        .into_iter()
        .map(str::trim)
        .filter(|p| !p.is_empty() && !HARNESS_TEXT.iter().any(|h| p.starts_with(h)))
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn short(id: &str) -> String {
    id.chars().take(8).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Query;
    use serde_json::json;

    const SESSION: &str = "11111111-aaaa-bbbb-cccc-000000000000";

    fn record(uuid: &str, role: &str, content: Value) -> Value {
        json!({
            "type": role, "uuid": uuid, "sessionId": SESSION,
            "timestamp": "2026-01-02T03:04:05.000Z", "cwd": "/home/ada/demo",
            "message": { "role": role, "content": content },
        })
    }

    fn write(path: &Path, records: &[Value]) {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        let lines: Vec<String> = records.iter().map(Value::to_string).collect();
        fs::write(path, lines.join("\n") + "\nnot json\n").unwrap();
    }

    #[test]
    fn imports_a_session_and_its_subagent() {
        let dir = std::env::temp_dir().join(format!("agora-import-{}", std::process::id()));
        let mut meta = record("u3", "user", json!("hidden"));
        meta["isMeta"] = json!(true);
        write(
            &dir.join("demo").join(format!("{SESSION}.jsonl")),
            &[
                record("u1", "user", json!("Why is the build red?")),
                record(
                    "u2",
                    "assistant",
                    json!([
                        { "type": "thinking", "thinking": "hmm" },
                        { "type": "text", "text": "Looking into it." },
                        { "type": "tool_use", "id": "t1", "name": "Bash", "input": {} },
                    ]),
                ),
                meta,
                record(
                    "u4",
                    "user",
                    json!([{ "type": "tool_result", "tool_use_id": "t1", "content": "ok" }]),
                ),
                record(
                    "u5",
                    "user",
                    json!("<system-reminder>noise</system-reminder>"),
                ),
                json!({ "type": "ai-title", "title": "ignored" }),
            ],
        );
        let mut ask = record("s1", "user", json!("Find the failing test."));
        let mut answer = record("s2", "assistant", json!("test_parse fails on empty input."));
        for r in [&mut ask, &mut answer] {
            r["agentId"] = json!("abcdef0123456789");
            r["isSidechain"] = json!(true);
        }
        write(
            &dir.join("demo")
                .join(SESSION)
                .join("subagents")
                .join("agent-abcdef0123456789.jsonl"),
            &[ask, answer],
        );

        let s = Store::in_memory().unwrap();
        let first = claude_code(&s, &dir).unwrap();
        let again = claude_code(&s, &dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        let expect = Imported {
            files: 2,
            messages: 4,
            ..Default::default()
        };
        assert_eq!(first, expect);
        assert_eq!((again.messages, again.already), (0, 4));

        let edges: Vec<_> = s
            .graph(Some("claude-code/demo"))
            .unwrap()
            .edges
            .into_iter()
            .map(|e| (e.from, e.to))
            .collect();
        let pair = |a: &str, b: &str| (a.to_string(), b.to_string());
        assert_eq!(
            edges,
            [
                pair("claude-11111111", "human"),
                pair("claude-11111111", "subagent-abcdef01"),
                pair("human", "claude-11111111"),
                pair("subagent-abcdef01", "claude-11111111"),
            ]
        );
        let all = s.read(&Query::default()).unwrap();
        assert_eq!(all[0].time, "2026-01-02 03:04:05");
        assert!(all.iter().all(|m| !m.body.contains("noise")));
    }
}
