//! Bring Codex sessions onto the board, from `~/.codex/sessions`.
//!
//! Codex writes one file per session, a line per event. Only what a person
//! and the agent said is kept, with the tokens the session used and the
//! files its patches changed. Instructions, reasoning, tool calls and tool
//! output are left out.

use crate::Result;
use crate::import::{Imported, find_files};
use crate::store::{NewMessage, Store};
use serde_json::Value;
use std::collections::HashMap;
use std::fs;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};

/// The name a Codex session has on the board. The hook uses the same one.
pub fn agent(session: &str) -> String {
    format!("codex-{}", session.chars().take(8).collect::<String>())
}

/// Import one session file or a folder of them. Safe to run again: known
/// records are skipped. `seen` remembers file sizes between calls, so a
/// file that has not grown is not read again.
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

fn session(store: &Store, file: &Path, done: &mut Imported) -> Result<()> {
    // Set by the first line of the file.
    let mut id = String::new();
    let mut board = String::from("codex");
    let mut named = false;
    for (n, line) in BufReader::new(fs::File::open(file)?).lines().enumerate() {
        let Ok(line) = line else { break };
        let Ok(record) = serde_json::from_str::<Value>(&line) else {
            continue;
        };
        let payload = &record["payload"];
        if record["type"] == "session_meta" {
            id = payload["id"].as_str().unwrap_or("").to_string();
            if let Some(project) = payload["cwd"]
                .as_str()
                .and_then(|c| Path::new(c).file_name())
            {
                board = format!("codex/{}", project.to_string_lossy());
            }
            continue;
        }
        if let (Some(model), "turn_context", false) = (
            payload["model"].as_str(),
            record["type"].as_str().unwrap_or(""),
            id.is_empty(),
        ) {
            store.set_model(&agent(&id), "openai", model)?;
            continue;
        }
        if id.is_empty() || record["type"] != "event_msg" {
            continue;
        }
        let me = agent(&id);
        let ts = match record["timestamp"].as_str() {
            Some(iso) => store.iso_to_ms(iso)?,
            None => None,
        };
        let said = |author: &str, kind: &str, to: &str, body: &str| NewMessage {
            board: board.clone(),
            author: author.to_string(),
            kind: kind.to_string(),
            to: Some(to.to_string()),
            body: body.to_string(),
            ts,
            // The file only grows, so a line number names a record for good.
            source: Some(format!("codex:{id}:{n}")),
            ..Default::default()
        };
        let message = match payload["type"].as_str().unwrap_or("") {
            "user_message" => {
                let body = payload["message"].as_str().unwrap_or("");
                if !named && !body.trim().is_empty() {
                    // A session is shown under the first thing it was asked.
                    let ask: String = body.lines().next().unwrap_or("").chars().take(60).collect();
                    store.suggest_label(&me, &ask)?;
                    named = true;
                }
                said("human", "human", &me, body)
            }
            "agent_message" => said(
                &me,
                "agent",
                "human",
                payload["message"].as_str().unwrap_or(""),
            ),
            "token_count" => {
                // A running total for the whole session, so one row holds it.
                let total = &payload["info"]["total_token_usage"];
                let n = |key: &str| total[key].as_i64().unwrap_or(0);
                if total.is_object() {
                    store.add_usage(
                        &format!("codex:{id}"),
                        &me,
                        (n("input_tokens") - n("cached_input_tokens")).max(0),
                        n("cached_input_tokens"),
                        n("output_tokens"),
                        ts.unwrap_or(0),
                    )?;
                }
                continue;
            }
            "patch_apply_end" if payload["success"] == true => {
                let when = ts.unwrap_or(0);
                for path in payload["changes"].as_object().into_iter().flatten() {
                    store.touch(path.0, &me, when, when, true)?;
                }
                continue;
            }
            _ => continue,
        };
        if message.body.trim().is_empty() {
            continue;
        }
        match store.post(message) {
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
    fn a_codex_session_becomes_an_agent_with_tokens_and_files() {
        let dir = std::env::temp_dir().join(format!("vespol-codex-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let file = dir.join("rollout-2026-01-02T03-04-05-0199aaaa-bbbb.jsonl");
        let at = "2026-01-02T03:04:05.000Z";
        let lines = [
            json!({ "timestamp": at, "type": "session_meta", "payload": {
                "id": "0199aaaa-bbbb", "cwd": "/home/ada/shop",
                "base_instructions": { "text": "never shown" } } }),
            json!({ "timestamp": at, "type": "response_item", "payload": {
                "type": "message", "role": "developer", "content": [{ "text": "never shown" }] } }),
            json!({ "timestamp": at, "type": "event_msg", "payload": {
                "type": "user_message", "message": "Fix the checkout total.\nIt is off by a cent." } }),
            json!({ "timestamp": at, "type": "event_msg", "payload": {
                "type": "token_count", "info": { "total_token_usage": {
                    "input_tokens": 1000, "cached_input_tokens": 600, "output_tokens": 50 } } } }),
            json!({ "timestamp": at, "type": "event_msg", "payload": {
                "type": "patch_apply_end", "success": true,
                "changes": { "/home/ada/shop/src/tax.rs": { "type": "update" } } } }),
            json!({ "timestamp": at, "type": "event_msg", "payload": {
                "type": "token_count", "info": { "total_token_usage": {
                    "input_tokens": 2500, "cached_input_tokens": 1800, "output_tokens": 90 } } } }),
            json!({ "timestamp": at, "type": "event_msg", "payload": {
                "type": "agent_message", "message": "Tax is now rounded once, at the end." } }),
        ];
        let text: Vec<String> = lines.iter().map(Value::to_string).collect();
        fs::write(&file, text.join("\n")).unwrap();

        let s = Store::in_memory().unwrap();
        let mut seen = HashMap::new();
        let done = sync(&s, &dir, &mut seen).unwrap();
        assert_eq!((done.files, done.messages), (1, 2));
        // Nothing new the second time, and an unchanged file is not read at all.
        assert_eq!(sync(&s, &dir, &mut seen).unwrap().files, 0);
        assert_eq!(sync(&s, &dir, &mut HashMap::new()).unwrap().already, 2);

        let all = s.read(&Query::default()).unwrap();
        assert_eq!(all[0].board, "codex/shop");
        assert_eq!(
            (all[0].author.as_str(), all[0].kind.as_str()),
            ("human", "human")
        );
        assert_eq!(all[1].author, "codex-0199aaaa");
        assert!(all.iter().all(|m| !m.body.contains("never shown")));
        assert_eq!(s.label("codex-0199aaaa"), "Fix the checkout total.");

        let page = s.profile("codex-0199aaaa").unwrap();
        assert_eq!((page.fresh, page.cached, page.written), (700, 1800, 90));
        assert_eq!(page.files[0].0, "/home/ada/shop/src/tax.rs");
        fs::remove_dir_all(&dir).unwrap();
    }
}
