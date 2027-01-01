//! Bring existing agent sessions onto the board.

use crate::Result;
use crate::store::{NewMessage, Store};
use serde_json::Value;
use std::collections::HashMap;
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

// Kept simple: text a person never typed but that Claude Code stores as a
// user turn. A prefix list, tuned by looking at real sessions. Extend as
// needed.
pub(crate) const HARNESS_TEXT: [&str; 7] = [
    "<system-reminder>",
    "<command-",
    "<local-command-",
    "<task-notification>",
    "<bash-",
    "[Request interrupted",
    "Caveat: The messages below",
];

const HUMAN: &str = "human";

/// Import Claude Code session files (`~/.claude/projects`), one file or a
/// whole folder. Only the text people and agents wrote is kept: no tool
/// calls, tool results or thinking. Safe to run again; known records are
/// skipped.
///
/// Each session becomes an agent, shown under the title of the session. The
/// person talks to it, and it talks to the subagents it started, which are
/// shown under the task they were given.
pub fn claude_code(store: &Store, path: &Path) -> Result<Imported> {
    sync(store, path, &mut HashMap::new())
}

/// Count the tokens in what was added to a session file after `from` bytes,
/// and return where to start next time. Reading only the new part is cheap
/// enough to do before every tool call, which keeps a budget exact.
pub fn count_new(store: &Store, file: &Path, from: u64) -> Result<u64> {
    use std::io::{Read, Seek, SeekFrom};
    let mut f = fs::File::open(file)?;
    // A file that shrank was replaced. Start over.
    let from = if f.metadata()?.len() < from { 0 } else { from };
    f.seek(SeekFrom::Start(from))?;
    let mut added = Vec::new();
    f.read_to_end(&mut added)?;
    // A line still being written is left for next time.
    let whole = added.iter().rposition(|b| *b == b'\n').map_or(0, |i| i + 1);
    for line in added[..whole].split(|b| *b == b'\n') {
        if let Ok(record) = serde_json::from_slice::<Value>(line) {
            count_usage(store, &record)?;
        }
    }
    Ok(from + whole as u64)
}

/// Like [`claude_code`], for calling again and again while sessions are
/// running: files that have not grown since the last call are skipped.
/// `seen` remembers their sizes between calls.
pub fn sync(store: &Store, path: &Path, seen: &mut HashMap<PathBuf, u64>) -> Result<Imported> {
    if !path.exists() {
        return Err(format!("{} does not exist", path.display()).into());
    }
    let mut files = Vec::new();
    find_files(path, &mut files)?;
    files.sort();
    files.retain(|file| {
        let size = fs::metadata(file).map_or(0, |m| m.len());
        seen.insert(file.clone(), size) != Some(size)
    });
    // A session without a title is shown under the first thing it was asked.
    let mut first_ask: HashMap<String, String> = HashMap::new();

    let mut done = Imported::default();
    store.transaction(|| {
        for file in &files {
            if is_subagent_meta(file) {
                label_subagent(store, file)?;
                continue;
            }
            done.files += 1;
            // The tool calls of this file still waiting for their result.
            let mut calls: HashMap<String, &'static str> = HashMap::new();
            for line in BufReader::new(fs::File::open(file)?).lines() {
                let Ok(line) = line else { break };
                let Ok(record) = serde_json::from_str::<Value>(&line) else {
                    continue;
                };
                if record["type"] == "ai-title" {
                    // A session is retitled as it goes. The last one wins.
                    if let (Some(session), Some(title)) =
                        (record["sessionId"].as_str(), record["aiTitle"].as_str())
                    {
                        store.set_label(&session_agent(session), title)?;
                    }
                    continue;
                }
                count_usage(store, &record)?;
                note_events(store, &record, &mut calls)?;
                let Some(message) = to_message(store, &record)? else {
                    continue;
                };
                if message.kind == "human"
                    && let Some(agent) = &message.to
                {
                    let ask = message.body.lines().next().unwrap_or("");
                    first_ask
                        .entry(agent.clone())
                        .or_insert_with(|| ask.chars().take(60).collect());
                }
                match store.post(message) {
                    Ok(posted) if posted.duplicate => done.already += 1,
                    Ok(_) => done.messages += 1,
                    Err(_) => done.rejected += 1,
                }
            }
        }
        for (agent, ask) in &first_ask {
            store.suggest_label(agent, ask)?;
        }
        store.set_label(HUMAN, "you")
    })?;
    Ok(done)
}

fn session_agent(session: &str) -> String {
    format!("claude-{}", short(session))
}

fn subagent(id: &str) -> String {
    format!("subagent-{}", short(id))
}

fn is_subagent_meta(path: &Path) -> bool {
    path.to_string_lossy().ends_with(".meta.json")
}

pub fn find_files(path: &Path, out: &mut Vec<PathBuf>) -> Result<()> {
    if path.is_dir() {
        for entry in fs::read_dir(path)? {
            find_files(&entry?.path(), out)?;
        }
    } else if path.extension().is_some_and(|e| e == "jsonl") || is_subagent_meta(path) {
        out.push(path.to_path_buf());
    }
    Ok(())
}

/// `agent-<id>.meta.json` sits next to a subagent's session file and says
/// what the subagent was asked to do.
fn label_subagent(store: &Store, path: &Path) -> Result<()> {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    let Some(id) = file
        .strip_prefix("agent-")
        .and_then(|f| f.strip_suffix(".meta.json"))
    else {
        return Ok(());
    };
    let Ok(meta) = serde_json::from_str::<Value>(&fs::read_to_string(path)?) else {
        return Ok(());
    };
    let task = meta["description"].as_str().unwrap_or("").trim();
    let kind = meta["agentType"].as_str().unwrap_or("").trim();
    store.set_label(&subagent(id), if task.is_empty() { kind } else { task })
}

/// Each model reply says how many tokens it took. Keep that per agent.
fn count_usage(store: &Store, r: &Value) -> Result<()> {
    let usage = &r["message"]["usage"];
    let (Some(id), Some(session)) = (r["message"]["id"].as_str(), r["sessionId"].as_str()) else {
        return Ok(());
    };
    if r["type"] != "assistant" || !usage.is_object() {
        return Ok(());
    }
    let n = |key: &str| usage[key].as_i64().unwrap_or(0);
    let author = match r["agentId"].as_str() {
        Some(id) => subagent(id),
        None => session_agent(session),
    };
    let ts = match r["timestamp"].as_str() {
        Some(iso) => store.iso_to_ms(iso)?.unwrap_or(0),
        None => 0,
    };
    store.add_usage(
        id,
        &author,
        n("input_tokens") + n("cache_creation_input_tokens"),
        n("cache_read_input_tokens"),
        n("output_tokens"),
        ts,
    )?;
    store.add_cache_write(id, &author, n("cache_creation_input_tokens"))
}

/// Keep what a record says the session did, beyond its words: a subagent
/// started and came back, the first command result it saw, a file it
/// edited, a skill it called. No tool input or output is kept, only that
/// it happened, when, and the name.
fn note_events(store: &Store, r: &Value, calls: &mut HashMap<String, &'static str>) -> Result<()> {
    let role = r["type"].as_str().unwrap_or("");
    let Some(id) = r["sessionId"].as_str() else {
        return Ok(());
    };
    if !matches!(role, "user" | "assistant") {
        return Ok(());
    }
    let session = session_agent(id);
    let author = match r["agentId"].as_str() {
        Some(id) => subagent(id),
        None => session.clone(),
    };
    // (source, kind, name). Each kind that only matters once per agent has a
    // source made from the agent's name, so later ones are dropped.
    let mut found: Vec<(String, &str, String)> = Vec::new();
    let member = format!("member:{author}");
    if author != session && calls.insert(member.clone(), "member").is_none() {
        found.push((member, "member", String::new()));
    }
    // The model a reply came from, noted when it changes.
    if let Some(model) = r["message"]["model"].as_str()
        && role == "assistant"
        && !model.starts_with('<')
        && calls
            .insert(format!("model:{author}:{model}"), "model")
            .is_none()
    {
        store.set_model(&author, "anthropic", model)?;
    }
    let mut command = |text: &str| {
        let name = text.split_once("<command-name>")?.1;
        let name = name.split_once("</command-name>")?.0.trim();
        let uuid = r["uuid"].as_str()?;
        Some((
            format!("cmd:{uuid}"),
            "skill",
            name.trim_start_matches('/').to_string(),
        ))
    };
    match &r["message"]["content"] {
        Value::String(text) if role == "user" => found.extend(command(text)),
        Value::Array(blocks) => {
            for b in blocks {
                let input = &b["input"];
                let short = |text: &str| text.chars().take(80).collect::<String>();
                match (b["type"].as_str(), b["id"].as_str()) {
                    (Some("text"), _) if role == "user" => {
                        found.extend(b["text"].as_str().and_then(&mut command));
                    }
                    (Some("tool_use"), Some(call)) => match b["name"].as_str().unwrap_or("") {
                        "Agent" | "Task" => {
                            calls.insert(call.to_string(), "spawn");
                            let task = input["description"]
                                .as_str()
                                .or(input["subagent_type"].as_str())
                                .unwrap_or("a subagent");
                            found.push((call.to_string(), "spawn", short(task)));
                        }
                        "Skill" => {
                            let skill = input["skill"].as_str().or(input["command"].as_str());
                            if let Some(skill) = skill {
                                found.push((call.to_string(), "skill", short(skill)));
                            }
                        }
                        "Bash" => {
                            calls.insert(call.to_string(), "run");
                        }
                        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" => {
                            let file = input["file_path"]
                                .as_str()
                                .or(input["notebook_path"].as_str());
                            if let Some(file) = file {
                                found.push((
                                    format!("edit:{author}:{file}"),
                                    "edit",
                                    file.to_string(),
                                ));
                            }
                        }
                        _ => {}
                    },
                    (Some("tool_result"), _) => {
                        let call = b["tool_use_id"].as_str().unwrap_or("");
                        match calls.remove(call) {
                            Some("spawn") => {
                                found.push((format!("end:{call}"), "spawned", String::new()))
                            }
                            Some("run") => {
                                let first = format!("result:{author}");
                                if calls.insert(first.clone(), "result").is_none() {
                                    found.push((first, "result", String::new()));
                                }
                            }
                            _ => {}
                        }
                    }
                    _ => {}
                }
            }
        }
        _ => {}
    }
    if found.is_empty() {
        return Ok(());
    }
    let ts = match r["timestamp"].as_str() {
        Some(iso) => store.iso_to_ms(iso)?.unwrap_or(0),
        None => 0,
    };
    for (source, kind, name) in found {
        store.add_event(&source, &session, &author, kind, &name, ts)?;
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
    let (agent, other, other_kind) = match r["agentId"].as_str() {
        Some(id) => (subagent(id), session_agent(session), "agent"),
        None => (session_agent(session), HUMAN.to_string(), "human"),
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
        let dir = std::env::temp_dir().join(format!("vespol-import-{}", std::process::id()));
        let mut meta = record("u3", "user", json!("hidden"));
        meta["isMeta"] = json!(true);
        write(
            &dir.join("demo").join(format!("{SESSION}.jsonl")),
            &[
                json!({ "type": "ai-title", "aiTitle": "First guess", "sessionId": SESSION }),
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
                json!({ "type": "ai-title", "aiTitle": "Fix the red build", "sessionId": SESSION }),
            ],
        );
        let mut ask = record("s1", "user", json!("Find the failing test."));
        let usage = json!({ "input_tokens": 10, "cache_creation_input_tokens": 5,
            "cache_read_input_tokens": 900, "output_tokens": 7 });
        let mut answer = record("s2", "assistant", json!("test_parse fails on empty input."));
        answer["message"]["id"] = json!("msg_1");
        answer["message"]["usage"] = usage;
        for r in [&mut ask, &mut answer] {
            r["agentId"] = json!("abcdef0123456789");
            r["isSidechain"] = json!(true);
        }
        let subagents = dir.join("demo").join(SESSION).join("subagents");
        write(
            &subagents.join("agent-abcdef0123456789.jsonl"),
            &[ask, answer],
        );
        let about = json!({ "agentType": "general-purpose", "description": "Find failing test" });
        fs::write(
            subagents.join("agent-abcdef0123456789.meta.json"),
            about.to_string(),
        )
        .unwrap();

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

        let graph = s.graph(Some("claude-code/demo")).unwrap();
        let edges: Vec<_> = graph.edges.iter().map(|e| (&*e.from, &*e.to)).collect();
        assert_eq!(
            edges,
            [
                ("claude-11111111", "human"),
                ("claude-11111111", "subagent-abcdef01"),
                ("human", "claude-11111111"),
                ("subagent-abcdef01", "claude-11111111"),
            ]
        );
        let labels: Vec<_> = graph.labels.iter().map(|(k, v)| (&**k, &**v)).collect();
        assert_eq!(
            labels,
            [
                ("claude-11111111", "Fix the red build"),
                ("human", "you"),
                ("subagent-abcdef01", "Find failing test"),
            ]
        );
        assert!(s.graph(Some("elsewhere")).unwrap().labels.is_empty());

        let used = s.usage(None).unwrap();
        assert_eq!(
            (
                &*used[0].author,
                used[0].fresh,
                used[0].cached,
                used[0].written
            ),
            ("subagent-abcdef01", 15, 900, 7)
        );

        let all = s.read(&Query::default()).unwrap();
        assert_eq!(all[0].time, "2026-01-02 03:04:05");
        assert!(all.iter().all(|m| !m.body.contains("noise")));
    }

    #[test]
    fn what_a_session_did_is_kept_without_its_tool_output() {
        let dir = std::env::temp_dir().join(format!("vespol-events-{}", std::process::id()));
        let at = |uuid: &str, role: &str, time: &str, content: Value| {
            let mut r = record(uuid, role, content);
            r["timestamp"] = json!(format!("2026-01-02T03:{time}.000Z"));
            r
        };
        let call = |id: &str, name: &str, input: Value| json!([{ "type": "tool_use", "id": id, "name": name, "input": input }]);
        let back = |id: &str| json!([{ "type": "tool_result", "tool_use_id": id, "content": "secret output" }]);
        write(
            &dir.join("demo").join(format!("{SESSION}.jsonl")),
            &[
                at(
                    "e0",
                    "user",
                    "00:00",
                    json!("<command-name>/humanizer</command-name>"),
                ),
                at(
                    "e1",
                    "assistant",
                    "00:10",
                    call("a1", "Agent", json!({ "description": "Find the bug" })),
                ),
                at(
                    "e2",
                    "assistant",
                    "00:20",
                    call("b1", "Bash", json!({ "command": "cargo test" })),
                ),
                at("e3", "user", "00:30", back("b1")),
                at(
                    "e4",
                    "assistant",
                    "00:40",
                    call("s1", "Skill", json!({ "skill": "tdd" })),
                ),
                at(
                    "e5",
                    "assistant",
                    "00:50",
                    call("w1", "Edit", json!({ "file_path": "/w/a.rs" })),
                ),
                at(
                    "e6",
                    "assistant",
                    "00:55",
                    call("w2", "Edit", json!({ "file_path": "/w/a.rs" })),
                ),
                at(
                    "e7",
                    "assistant",
                    "01:00",
                    call("b2", "Bash", json!({ "command": "ls" })),
                ),
                at("e8", "user", "01:10", back("b2")),
                at("e9", "user", "02:10", back("a1")),
            ],
        );
        let s = Store::in_memory().unwrap();
        claude_code(&s, &dir).unwrap();
        claude_code(&s, &dir).unwrap();
        fs::remove_dir_all(&dir).unwrap();

        let got = &s.spawns(0, 10).unwrap()[0];
        assert_eq!((got.session.as_str(), got.spawned), ("claude-11111111", 1));
        // It was started 20 seconds before the first command came back.
        assert_eq!(got.early, ["Find the bug"]);
        assert_eq!(got.waited_ms, 120_000);
        let skills = s.counted("skill", 0).unwrap();
        assert_eq!((skills["humanizer"], skills["tdd"]), (1, 1));
        // One edit per file and agent, one first result, and no tool output.
        assert_eq!(s.counted("edit", 0).unwrap()["/w/a.rs"], 1);
        assert_eq!(s.counted("result", 0).unwrap()[""], 1);
        assert!(
            s.read(&Query::default())
                .unwrap()
                .iter()
                .all(|m| !m.body.contains("secret"))
        );
    }

    #[test]
    fn tokens_are_counted_from_only_what_was_added() {
        let file = std::env::temp_dir().join(format!("vespol-count-{}.jsonl", std::process::id()));
        let record = |id: &str, tokens: i64| {
            serde_json::json!({ "type": "assistant", "sessionId": "abcdefgh-1",
                "message": { "id": id, "usage": { "input_tokens": tokens, "output_tokens": 1 } } })
            .to_string()
        };
        let s = Store::in_memory().unwrap();
        // The second line is still being written: no newline yet.
        let half = record("m2", 20);
        fs::write(&file, format!("{}\n{}", record("m1", 10), &half[..30])).unwrap();
        let at = count_new(&s, &file, 0).unwrap();
        assert_eq!(s.used("claude-abcdefgh").unwrap(), 11);
        fs::write(&file, format!("{}\n{half}\n", record("m1", 10))).unwrap();
        let end = count_new(&s, &file, at).unwrap();
        assert_eq!(s.used("claude-abcdefgh").unwrap(), 32);
        assert_eq!(count_new(&s, &file, end).unwrap(), end);
        fs::remove_file(&file).unwrap();
    }
}
