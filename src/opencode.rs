//! Bring opencode sessions onto the board, from its own database at
//! `~/.local/share/opencode/opencode.db`.
//!
//! opencode keeps sessions in SQLite. It is opened read only. Kept: what
//! the person and the agent said, the tokens each reply used, the model and
//! the files it wrote. Reasoning, tool calls and tool output are left out.
//! The layout is the one opencode 2.7 writes.

use crate::Result;
use crate::import::Imported;
use crate::store::{NewMessage, Store};
use rusqlite::{Connection, OpenFlags};
use serde_json::Value;
use std::path::Path;

/// The name an opencode session has on the board.
pub fn agent(session: &str) -> String {
    let all: Vec<char> = session.chars().collect();
    let end: String = all[all.len().saturating_sub(8)..].iter().collect();
    format!("opencode-{end}")
}

/// Import what changed since `since`, a time in milliseconds that is moved
/// forward to the newest change read. Safe to run again.
pub fn sync(store: &Store, db: &Path, since: &mut i64) -> Result<Imported> {
    if !db.exists() {
        return Err(format!("{} does not exist", db.display()).into());
    }
    let theirs = Connection::open_with_flags(db, OpenFlags::SQLITE_OPEN_READ_ONLY)?;
    let mut done = Imported::default();
    let mut newest = *since;
    let sessions: Vec<(String, String, Option<String>, i64)> = theirs
        .prepare(
            "SELECT id, directory, title, time_updated FROM session_v2
             WHERE time_updated > ?1 ORDER BY time_updated",
        )?
        .query_map([*since], |r| {
            Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?))
        })?
        .collect::<rusqlite::Result<_>>()?;
    store.transaction(|| {
        for (id, directory, title, updated) in &sessions {
            done.files += 1;
            newest = newest.max(*updated);
            let me = agent(id);
            let board = match Path::new(directory).file_name() {
                Some(project) => format!("opencode/{}", project.to_string_lossy()),
                None => "opencode".into(),
            };
            if let Some(title) = title {
                store.suggest_label(&me, title)?;
            }
            let messages: Vec<(String, String, i64, String)> = theirs
                .prepare(
                    "SELECT id, type, time_created, data FROM session_message
                     WHERE session_id = ?1 ORDER BY seq",
                )?
                .query_map([id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))?
                .collect::<rusqlite::Result<_>>()?;
            for (message, kind, ts, data) in messages {
                let data: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
                let mut body = String::new();
                let (author, role, to) = match kind.as_str() {
                    "user" => {
                        body = data["text"].as_str().unwrap_or("").trim().to_string();
                        ("human", "human", me.as_str())
                    }
                    "assistant" => {
                        let n = |v: &Value| v.as_i64().unwrap_or(0);
                        let tokens = &data["tokens"];
                        if tokens.is_object() {
                            store.add_usage(
                                &format!("opencode:{message}"),
                                &me,
                                n(&tokens["input"]) + n(&tokens["cache"]["write"]),
                                n(&tokens["cache"]["read"]),
                                n(&tokens["output"]),
                                ts,
                            )?;
                            store.add_cache_write(
                                &format!("opencode:{message}"),
                                &me,
                                n(&tokens["cache"]["write"]),
                            )?;
                        }
                        if let (Some(provider), Some(model)) = (
                            data["model"]["providerID"].as_str(),
                            data["model"]["id"].as_str(),
                        ) {
                            store.set_model(&me, provider, model)?;
                        }
                        let parts: Vec<(String, String)> = theirs
                            .prepare(
                                "SELECT type, data FROM session_part
                                 WHERE message_id = ?1 ORDER BY ordinal",
                            )?
                            .query_map([&message], |r| Ok((r.get(0)?, r.get(1)?)))?
                            .collect::<rusqlite::Result<_>>()?;
                        for (part, data) in parts {
                            let data: Value = serde_json::from_str(&data).unwrap_or(Value::Null);
                            if part == "text" {
                                if !body.is_empty() {
                                    body.push_str("\n\n");
                                }
                                body.push_str(data["text"].as_str().unwrap_or("").trim());
                            }
                            let input = &data["state"]["input"];
                            let path = input["path"].as_str().or(input["filePath"].as_str());
                            if let (true, Some(path)) = (
                                matches!(data["name"].as_str(), Some("write" | "edit")),
                                path,
                            ) {
                                let full = Path::new(directory).join(path);
                                store.touch(&full.to_string_lossy(), &me, ts, ts, true)?;
                            }
                        }
                        (me.as_str(), "agent", "human")
                    }
                    _ => continue,
                };
                if body.is_empty() {
                    continue;
                }
                let posted = store.post(NewMessage {
                    board: board.clone(),
                    author: author.into(),
                    kind: role.into(),
                    to: Some(to.into()),
                    body,
                    ts: Some(ts),
                    source: Some(format!("opencode:{message}")),
                    ..Default::default()
                });
                match posted {
                    Ok(posted) if posted.duplicate => done.already += 1,
                    Ok(_) => done.messages += 1,
                    Err(_) => done.rejected += 1,
                }
            }
        }
        store.set_label("human", "you")
    })?;
    *since = newest;
    Ok(done)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::Query;
    use serde_json::json;

    #[test]
    fn an_opencode_session_becomes_an_agent_with_its_model_tokens_and_files() {
        let file = std::env::temp_dir().join(format!("vespol-opencode-{}.db", std::process::id()));
        let _ = std::fs::remove_file(&file);
        let theirs = Connection::open(&file).unwrap();
        theirs
            .execute_batch(
                "CREATE TABLE session_v2 (id TEXT, directory TEXT, title TEXT, time_updated INTEGER);
                 CREATE TABLE session_message (id TEXT, session_id TEXT, type TEXT, seq INTEGER, time_created INTEGER, data TEXT);
                 CREATE TABLE session_part (message_id TEXT, ordinal INTEGER, type TEXT, data TEXT);
                 INSERT INTO session_v2 VALUES ('ses_d2e8INetiJOQ', '/home/ada/shop', 'Fix the add bug', 50);",
            )
            .unwrap();
        let message = |id: &str, kind: &str, seq: i64, data: Value| {
            theirs
                .execute(
                    "INSERT INTO session_message VALUES (?1, 'ses_d2e8INetiJOQ', ?2, ?3, ?4, ?5)",
                    rusqlite::params![id, kind, seq, 1_798_810_594_933_i64 + seq, data.to_string()],
                )
                .unwrap();
        };
        let part = |id: &str, n: i64, kind: &str, data: Value| {
            theirs
                .execute(
                    "INSERT INTO session_part VALUES (?1, ?2, ?3, ?4)",
                    rusqlite::params![id, n, kind, data.to_string()],
                )
                .unwrap();
        };
        message("m1", "user", 1, json!({ "text": "Fix the bug in calc.py" }));
        message(
            "m2",
            "assistant",
            2,
            json!({ "model": { "id": "qwen3:8b", "providerID": "ollama" },
            "tokens": { "input": 2046, "output": 378, "cache": { "read": 4, "write": 1 } } }),
        );
        part("m2", 0, "reasoning", json!({ "text": "never shown" }));
        part(
            "m2",
            1,
            "tool",
            json!({ "name": "write", "state": { "input": { "path": "calc.py", "content": "never shown" } } }),
        );
        part(
            "m2",
            2,
            "text",
            json!({ "text": "Fixed: add returns the sum." }),
        );
        message("m3", "idle", 3, json!({ "outcome": "succeeded" }));

        let s = Store::in_memory().unwrap();
        let mut since = 0;
        let done = sync(&s, &file, &mut since).unwrap();
        assert_eq!((done.files, done.messages, since), (1, 2, 50));
        // Nothing changed, so nothing is read the second time.
        assert_eq!(sync(&s, &file, &mut since).unwrap().files, 0);
        assert_eq!(sync(&s, &file, &mut 0).unwrap().already, 2);
        drop(theirs);
        std::fs::remove_file(&file).unwrap();

        let all = s.read(&Query::default()).unwrap();
        assert_eq!(
            (all[0].board.as_str(), all[1].author.as_str()),
            ("opencode/shop", "opencode-INetiJOQ")
        );
        assert!(all.iter().all(|m| !m.body.contains("never shown")));
        assert_eq!(s.label("opencode-INetiJOQ"), "Fix the add bug");
        assert_eq!(
            s.model_of("opencode-INetiJOQ").unwrap(),
            Some(("ollama".into(), "qwen3:8b".into()))
        );
        let page = s.profile("opencode-INetiJOQ").unwrap();
        assert_eq!((page.fresh, page.cached, page.written), (2047, 4, 378));
        assert_eq!(page.files[0].0, "/home/ada/shop/calc.py");
    }
}
