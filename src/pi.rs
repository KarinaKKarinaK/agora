//! Bring Pi sessions onto the board, from `~/.pi/agent/sessions`.
//!
//! Pi writes one file per session, a line per record. Kept: what the person
//! and the agent said, the tokens each reply used, the model it ran on and
//! the files it edited. Thinking, tool calls and tool output are left out.
//! Pi is how most people run a local model as a coding agent, so this is
//! what puts local work next to paid work on the map.

use crate::Result;
use crate::import::{Imported, find_files};
use crate::store::{NewMessage, Store};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// The name a Pi session has on the board.
pub fn agent(session: &str) -> String {
    // Pi's ids start with the time, so the end is what tells two apart.
    let all: Vec<char> = session.chars().collect();
    let end: String = all[all.len().saturating_sub(8)..].iter().collect();
    format!("pi-{end}")
}

/// Import one session file or a folder of them. Safe to run again: known
/// records are skipped. `seen` remembers file sizes between calls.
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
    let mut done = Imported::default();
    store.transaction(|| {
        for file in &files {
            done.files += 1;
            session(store, file, &mut done)?;
        }
        Ok(())
    })?;
    Ok(done)
}

/// The text blocks of a message, joined.
fn text(content: &Value) -> String {
    match content {
        Value::String(s) => s.trim().to_string(),
        Value::Array(blocks) => blocks
            .iter()
            .filter(|b| b["type"] == "text")
            .filter_map(|b| b["text"].as_str())
            .map(str::trim)
            .filter(|t| !t.is_empty())
            .collect::<Vec<_>>()
            .join("\n\n"),
        _ => String::new(),
    }
}

fn session(store: &Store, file: &Path, done: &mut Imported) -> Result<()> {
    // Set by the first line of the file.
    let mut id = String::new();
    let mut cwd = PathBuf::new();
    let mut board = String::from("pi");
    let mut named = false;
    let mut model = String::new();
    for line in BufReader::new(fs::File::open(file)?).lines() {
        let Ok(line) = line else { break };
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        if record["type"] == "session" {
            id = record["id"].as_str().unwrap_or("").to_string();
            if let Some(folder) = record["cwd"].as_str() {
                cwd = PathBuf::from(folder);
                if let Some(project) = cwd.file_name() {
                    board = format!("pi/{}", project.to_string_lossy());
                }
            }
            continue;
        }
        let (Some(record_id), false) = (record["id"].as_str(), id.is_empty()) else {
            continue;
        };
        if record["type"] != "message" {
            continue;
        }
        let me = agent(&id);
        let message = &record["message"];
        let ts = match record["timestamp"].as_str() {
            Some(iso) => store.iso_to_ms(iso)?,
            None => None,
        };
        let role = message["role"].as_str().unwrap_or("");
        if role == "assistant" {
            let usage = &message["usage"];
            let n = |key: &str| usage[key].as_i64().unwrap_or(0);
            if usage.is_object() {
                store.add_usage(
                    &format!("pi:{id}:{record_id}"),
                    &me,
                    n("input") + n("cacheWrite"),
                    n("cacheRead"),
                    n("output"),
                    ts.unwrap_or(0),
                )?;
                store.add_cache_write(&format!("pi:{id}:{record_id}"), &me, n("cacheWrite"))?;
            }
            if let (Some(provider), Some(name)) =
                (message["provider"].as_str(), message["model"].as_str())
                && model != name
            {
                store.set_model(&me, provider, name)?;
                model = name.to_string();
            }
            for block in message["content"].as_array().into_iter().flatten() {
                let name = block["name"].as_str().unwrap_or("");
                if block["type"] != "toolCall" || !matches!(name, "edit" | "write") {
                    continue;
                }
                let args = &block["arguments"];
                if let Some(path) = args["path"].as_str().or(args["file_path"].as_str()) {
                    let full = cwd.join(path).to_string_lossy().into_owned();
                    let when = ts.unwrap_or(0);
                    store.touch(&full, &me, when, when, true)?;
                }
            }
        }
        let body = text(&message["content"]);
        let (author, kind, to) = match role {
            "user" => ("human", "human", me.as_str()),
            "assistant" => (me.as_str(), "agent", "human"),
            _ => continue,
        };
        if body.is_empty() {
            continue;
        }
        if role == "user" && !named {
            // A session is shown under the first thing it was asked.
            let ask: String = body.lines().next().unwrap_or("").chars().take(60).collect();
            store.suggest_label(&me, &ask)?;
            named = true;
        }
        let posted = store.post(NewMessage {
            board: board.clone(),
            author: author.to_string(),
            kind: kind.to_string(),
            to: Some(to.to_string()),
            body,
            ts,
            source: Some(format!("pi:{id}:{record_id}")),
            ..Default::default()
        });
        match posted {
            Ok(posted) if posted.duplicate => done.already += 1,
            Ok(_) => done.messages += 1,
            Err(_) => done.rejected += 1,
        }
    }
    store.set_label("human", "you")
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Query;
    use serde_json::json;

    #[test]
    fn a_pi_session_becomes_an_agent_with_its_model_tokens_and_files() {
        let dir = std::env::temp_dir().join(format!("vespol-pi-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let at = "2026-11-14T07:20:07.000Z";
        let said = |id: &str, message: Value| json!({ "type": "message", "id": id, "timestamp": at, "message": message });
        let lines = [
            json!({ "type": "session", "version": 3, "id": "01a1d8eb-897d", "timestamp": at,
                "cwd": "/home/ada/shop" }),
            json!({ "type": "model_change", "id": "m0", "provider": "ollama", "modelId": "gpt-oss-pi" }),
            said(
                "u1",
                json!({ "role": "user",
                "content": [{ "type": "text", "text": "Fix the checkout total.\nIt is off by a cent." }] }),
            ),
            said(
                "a1",
                json!({ "role": "assistant", "provider": "ollama", "model": "gpt-oss-pi",
                "usage": { "input": 1978, "output": 193, "cacheRead": 40, "cacheWrite": 2 },
                "content": [
                    { "type": "thinking", "thinking": "never shown" },
                    { "type": "toolCall", "id": "c1", "name": "edit", "arguments": { "path": "src/tax.rs" } },
                    { "type": "toolCall", "id": "c2", "name": "bash", "arguments": { "command": "never shown" } },
                ] }),
            ),
            said(
                "t1",
                json!({ "role": "toolResult", "toolName": "bash",
                "content": [{ "type": "text", "text": "never shown" }] }),
            ),
            said(
                "a2",
                json!({ "role": "assistant", "provider": "ollama", "model": "gpt-oss-pi",
                "usage": { "input": 2200, "output": 30, "cacheRead": 0, "cacheWrite": 0 },
                "content": [{ "type": "text", "text": "Tax is now rounded once, at the end." }] }),
            ),
        ];
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        fs::write(dir.join("2026-11-14_01a1d8eb.jsonl"), text.join("\n")).unwrap();

        let s = Store::in_memory().unwrap();
        let mut seen = HashMap::new();
        let done = sync(&s, &dir, &mut seen).unwrap();
        assert_eq!((done.files, done.messages), (1, 2));
        assert_eq!(sync(&s, &dir, &mut seen).unwrap().files, 0);
        assert_eq!(sync(&s, &dir, &mut HashMap::new()).unwrap().already, 2);
        fs::remove_dir_all(&dir).unwrap();

        let all = s.read(&Query::default()).unwrap();
        assert_eq!(all[0].board, "pi/shop");
        assert_eq!(all[1].author, "pi-8eb-897d");
        assert!(all.iter().all(|m| !m.body.contains("never shown")));
        assert_eq!(s.label("pi-8eb-897d"), "Fix the checkout total.");
        assert_eq!(
            s.model_of("pi-8eb-897d").unwrap(),
            Some(("ollama".into(), "gpt-oss-pi".into()))
        );
        let page = s.profile("pi-8eb-897d").unwrap();
        assert_eq!((page.fresh, page.cached, page.written), (4180, 40, 223));
        assert_eq!(page.files[0].0, "/home/ada/shop/src/tax.rs");
    }
}
