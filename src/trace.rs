//! What sessions did, beyond what they wrote: the subagents they started,
//! the skills they called, the files they edited and the guard rails that
//! stepped in. Enough to say whether delegating paid off, and what is set
//! up but never used.

use crate::Result;
use crate::store::Store;
use crate::work::Note;
use rusqlite::params;
use serde::Serialize;
use std::collections::HashMap;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS events (
  source TEXT PRIMARY KEY,
  session TEXT NOT NULL,
  author TEXT NOT NULL,
  kind TEXT NOT NULL,
  name TEXT NOT NULL,
  ts INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS events_session ON events(session, kind);
CREATE INDEX IF NOT EXISTS events_kind ON events(kind, ts);
";

// Kept simple: time worked is the sum of gaps between model replies that are
// shorter than this. A tool that runs longer is not counted. Use the
// timestamps of tool calls and results if that ever matters.
const IDLE_MS: i64 = 5 * 60_000;

/// One session that started subagents, and what came of it.
#[derive(Debug, Serialize, PartialEq)]
pub struct Spawns {
    pub session: String,
    pub label: String,
    /// When it started its first subagent.
    pub started: i64,
    pub spawned: i64,
    /// The tasks of the subagents it started before any command of its own
    /// had come back.
    pub early: Vec<String>,
    /// Tokens read and written, without the cache.
    pub own_tokens: i64,
    pub sub_tokens: i64,
    /// Time worked by the session itself, and by its subagents added up.
    pub own_ms: i64,
    pub sub_ms: i64,
    /// How long the session sat waiting for a subagent to come back.
    pub waited_ms: i64,
    /// Files that more than one subagent edited, with who did.
    pub shared: Vec<(String, Vec<String>)>,
}

/// A guard rail the person set, in any folder.
#[derive(Debug, Serialize, PartialEq)]
pub struct Guard {
    /// "check", "protect", "block", "after", "budget" or "spawn-limit".
    pub kind: String,
    pub folder: String,
    pub pattern: String,
    /// How many times it stepped in since `since`.
    pub fired: i64,
}

/// The name a guard rail's events are filed under.
pub fn guard_name(kind: &str, folder: &str, pattern: &str) -> String {
    format!("{kind}\t{folder}\t{pattern}")
}

/// The time covered by a set of spans, counting overlaps once.
fn covered(mut spans: Vec<(i64, i64)>) -> i64 {
    spans.sort_unstable();
    let (mut total, mut upto) = (0, i64::MIN);
    for (from, to) in spans {
        let from = from.max(upto);
        if to > from {
            total += to - from;
            upto = to;
        }
    }
    total
}

impl Store {
    /// Keep one thing a session did. `source` names it, so reading the same
    /// session file again stores nothing new.
    pub fn add_event(
        &self,
        source: &str,
        session: &str,
        author: &str,
        kind: &str,
        name: &str,
        ts: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO events (source, session, author, kind, name, ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            params![source, session, author, kind, name, ts],
        )?;
        Ok(())
    }

    /// Count up a number kept for `what` and `author`, unless it already
    /// reached `limit`. One statement decides, so calls made at the same
    /// moment cannot both get the last place.
    pub fn count_up(&self, what: &str, author: &str, limit: i64) -> Result<bool> {
        if limit < 1 {
            return Ok(false);
        }
        Ok(self.conn.execute(
            "INSERT INTO seen (file, author, ts) VALUES (?1, ?2, 1)
             ON CONFLICT (file, author) DO UPDATE SET ts = ts + 1 WHERE ts < ?3",
            params![what, author, limit],
        )? > 0)
    }

    /// Time an agent worked: see [`IDLE_MS`].
    fn worked(&self, author: &str) -> Result<i64> {
        let at: Vec<i64> = self
            .conn
            .prepare("SELECT ts FROM usage WHERE author = ?1 AND ts > 0 ORDER BY ts")?
            .query_map([author], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(at
            .windows(2)
            .map(|pair| pair[1] - pair[0])
            .filter(|gap| *gap < IDLE_MS)
            .sum())
    }

    /// The sessions that started a subagent since `since`, the latest first.
    pub fn spawns(&self, since: i64, limit: usize) -> Result<Vec<Spawns>> {
        let sessions: Vec<(String, i64, i64)> = self
            .conn
            .prepare(
                "SELECT session, MIN(ts), COUNT(*) FROM events
                 WHERE kind = 'spawn' AND ts >= ?1
                 GROUP BY session ORDER BY MAX(ts) DESC LIMIT ?2",
            )?
            .query_map(params![since, limit as i64], |r| {
                Ok((r.get(0)?, r.get(1)?, r.get(2)?))
            })?
            .collect::<rusqlite::Result<_>>()?;
        sessions
            .into_iter()
            .map(|(session, started, spawned)| self.spawns_of(session, started, spawned))
            .collect()
    }

    fn spawns_of(&self, session: String, started: i64, spawned: i64) -> Result<Spawns> {
        // Only the subagents the session started itself: what a subagent
        // started is that subagent's doing.
        let own: Vec<(String, String, i64)> = self
            .conn
            .prepare(
                "SELECT source, name, ts FROM events
                 WHERE session = ?1 AND author = ?1 AND kind = 'spawn' ORDER BY ts",
            )?
            .query_map([&session], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let ends: HashMap<String, i64> = self
            .conn
            .prepare("SELECT source, ts FROM events WHERE session = ?1 AND kind = 'spawned'")?
            .query_map([&session], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let first_result: Option<i64> = self.conn.query_row(
            "SELECT MIN(ts) FROM events WHERE session = ?1 AND author = ?1 AND kind = 'result'",
            [&session],
            |r| r.get(0),
        )?;
        let early = own
            .iter()
            .filter(|(_, _, ts)| first_result.is_none_or(|first| *ts < first))
            .map(|(_, name, _)| name.clone())
            .collect();
        let waits = own
            .iter()
            .filter_map(|(source, _, ts)| Some((*ts, *ends.get(&format!("end:{source}"))?)))
            .collect();

        let members: Vec<String> = self
            .conn
            .prepare(
                "SELECT author FROM events WHERE session = ?1 AND kind = 'member' ORDER BY author",
            )?
            .query_map([&session], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        let (mut sub_tokens, mut sub_ms) = (0, 0);
        for member in &members {
            sub_tokens += self.used(member)?;
            sub_ms += self.worked(member)?;
        }

        let shared = self
            .conn
            .prepare(
                "SELECT name, group_concat(author, char(10)) FROM
                   (SELECT name, author FROM events
                    WHERE session = ?1 AND kind = 'edit' AND author != ?1 ORDER BY name, author)
                 GROUP BY name HAVING COUNT(*) > 1 ORDER BY name LIMIT 20",
            )?
            .query_map([&session], |r| {
                let authors: String = r.get(1)?;
                Ok((r.get(0)?, authors.lines().map(String::from).collect()))
            })?
            .collect::<rusqlite::Result<_>>()?;

        Ok(Spawns {
            label: self.label(&session),
            started,
            spawned,
            early,
            own_tokens: self.used(&session)?,
            sub_tokens,
            own_ms: self.worked(&session)?,
            sub_ms,
            waited_ms: covered(waits),
            shared,
            session,
        })
    }

    /// How often each name of one kind of event came up since `since`.
    pub fn counted(&self, kind: &str, since: i64) -> Result<HashMap<String, i64>> {
        Ok(self
            .conn
            .prepare(
                "SELECT name, COUNT(*) FROM events WHERE kind = ?1 AND ts >= ?2 GROUP BY name",
            )?
            .query_map(params![kind, since], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// Every guard rail set in any folder, with how often it stepped in
    /// since `since`.
    pub fn guards(&self, since: i64) -> Result<Vec<Guard>> {
        let mut found: Vec<(String, String, String)> = self
            .conn
            .prepare(
                "SELECT 'check', folder, command FROM checks
                 UNION ALL SELECT 'protect', folder, pattern FROM protected
                 UNION ALL SELECT kind, folder, pattern FROM rules
                 ORDER BY 2, 1, 3",
            )?
            .query_map([], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))?
            .collect::<rusqlite::Result<_>>()?;
        for (kind, key) in [("budget", "budget"), ("spawn-limit", "spawn_limit")] {
            if self.setting(key)? > 0 {
                found.push((kind.into(), String::new(), String::new()));
            }
        }
        let fired = self.counted("guard", since)?;
        Ok(found
            .into_iter()
            .map(|(kind, folder, pattern)| Guard {
                fired: *fired
                    .get(&guard_name(&kind, &folder, &pattern))
                    .unwrap_or(&0),
                kind,
                folder,
                pattern,
            })
            .collect())
    }

    /// Notes that no session started with since `since`: nothing was
    /// written in their project in that time.
    pub fn idle_notes(&self, since: i64) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project, body, ts FROM notes n
             WHERE NOT EXISTS (SELECT 1 FROM messages m WHERE m.ts >= ?1
               AND (n.project = '*' OR m.board = 'claude-code/' || n.project
                 OR m.board = 'codex/' || n.project))
             ORDER BY id",
        )?;
        let rows = stmt.query_map([since], |r| {
            Ok(Note {
                id: r.get(0)?,
                project: r.get(1)?,
                body: r.get(2)?,
                ts: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewMessage;

    const MIN: i64 = 60_000;

    #[test]
    fn overlapping_waits_count_once() {
        assert_eq!(covered(vec![(0, 10), (5, 20), (30, 40)]), 30);
        assert_eq!(covered(vec![(5, 6), (0, 10)]), 10);
        assert_eq!(covered(Vec::new()), 0);
    }

    #[test]
    fn a_session_is_judged_by_what_its_subagents_did() {
        let s = Store::in_memory().unwrap();
        let add = |source: &str, author: &str, kind: &str, name: &str, ts: i64| {
            s.add_event(source, "claude-1", author, kind, name, ts)
                .unwrap()
        };
        // Two subagents before any command came back, one after.
        add("t1", "claude-1", "spawn", "Find the bug", 10 * MIN);
        add("t2", "claude-1", "spawn", "Write a test", 10 * MIN);
        add("result:claude-1", "claude-1", "result", "", 12 * MIN);
        add("t3", "claude-1", "spawn", "Fix rounding", 20 * MIN);
        // The first two ran side by side, so their waits overlap.
        add("end:t1", "claude-1", "spawned", "", 14 * MIN);
        add("end:t2", "claude-1", "spawned", "", 16 * MIN);
        add("end:t3", "claude-1", "spawned", "", 21 * MIN);
        // Read again: nothing is stored twice.
        add("t3", "claude-1", "spawn", "Fix rounding", 20 * MIN);
        for (agent, file) in [("subagent-a", "/w/cart.rs"), ("subagent-b", "/w/cart.rs")] {
            add(&format!("member:{agent}"), agent, "member", "", 10 * MIN);
            add(
                &format!("edit:{agent}:{file}"),
                agent,
                "edit",
                file,
                11 * MIN,
            );
        }
        add(
            "edit:subagent-a:/w/tax.rs",
            "subagent-a",
            "edit",
            "/w/tax.rs",
            11 * MIN,
        );
        add(
            "edit:claude-1:/w/cart.rs",
            "claude-1",
            "edit",
            "/w/cart.rs",
            30 * MIN,
        );
        // A subagent's own subagent is not the session's choice.
        add("t9", "subagent-a", "spawn", "Dig deeper", 11 * MIN);

        s.add_usage("m1", "claude-1", 100, 0, 0, 10 * MIN).unwrap();
        s.add_usage("m2", "claude-1", 100, 0, 0, 12 * MIN).unwrap();
        // A gap this long is not work.
        s.add_usage("m3", "claude-1", 100, 0, 0, 40 * MIN).unwrap();
        s.add_usage("m4", "subagent-a", 500, 9000, 0, 10 * MIN)
            .unwrap();
        s.add_usage("m5", "subagent-a", 100, 0, 0, 13 * MIN)
            .unwrap();
        s.add_usage("m6", "subagent-b", 100, 0, 0, 11 * MIN)
            .unwrap();

        let all = s.spawns(0, 10).unwrap();
        assert_eq!(all.len(), 1);
        let got = &all[0];
        assert_eq!((got.started, got.spawned), (10 * MIN, 4));
        assert_eq!(got.early, ["Find the bug", "Write a test"]);
        assert_eq!((got.own_tokens, got.sub_tokens), (300, 700));
        assert_eq!((got.own_ms, got.sub_ms), (2 * MIN, 3 * MIN));
        assert_eq!(got.waited_ms, 7 * MIN);
        let both = vec!["subagent-a".to_string(), "subagent-b".to_string()];
        assert_eq!(got.shared, [("/w/cart.rs".to_string(), both)]);
        assert!(s.spawns(25 * MIN, 10).unwrap().is_empty());
    }

    #[test]
    fn a_session_with_no_command_result_started_everything_early() {
        let s = Store::in_memory().unwrap();
        s.add_event("t1", "claude-2", "claude-2", "spawn", "Look around", 5)
            .unwrap();
        assert_eq!(s.spawns(0, 10).unwrap()[0].early, ["Look around"]);
    }

    #[test]
    fn a_count_stops_at_its_limit() {
        let s = Store::in_memory().unwrap();
        assert!(s.count_up("spawns", "claude-1", 2).unwrap());
        assert!(s.count_up("spawns", "claude-1", 2).unwrap());
        assert!(!s.count_up("spawns", "claude-1", 2).unwrap());
        // A raised limit lets it go on, and each session counts for itself.
        assert!(s.count_up("spawns", "claude-1", 3).unwrap());
        assert!(s.count_up("spawns", "claude-2", 1).unwrap());
        assert!(!s.count_up("spawns", "claude-3", 0).unwrap());
    }

    #[test]
    fn guard_rails_and_notes_that_did_nothing_are_found() {
        let s = Store::in_memory().unwrap();
        s.set_check("/w/shop", Some("cargo test")).unwrap();
        s.protect("/w/shop", "migrations/*").unwrap();
        s.add_rule("/w/shop", "block", "git push --force", "")
            .unwrap();
        s.set_setting("budget", 5_000_000).unwrap();
        let name = guard_name("block", "/w/shop", "git push --force");
        s.add_event("g1", "claude-1", "claude-1", "guard", &name, 100)
            .unwrap();
        s.add_event("g2", "claude-1", "claude-1", "guard", &name, 200)
            .unwrap();
        let fired: Vec<(String, i64)> = s
            .guards(0)
            .unwrap()
            .into_iter()
            .map(|g| (g.kind, g.fired))
            .collect();
        let want = [("block", 2), ("check", 0), ("protect", 0), ("budget", 0)];
        assert_eq!(fired, want.map(|(kind, n)| (kind.to_string(), n)));
        // Before the window, it did not fire.
        assert!(s.guards(150).unwrap().iter().all(|g| g.fired < 2));

        s.remember("shop", "we use pnpm").unwrap();
        s.remember("blog", "posts live in content/").unwrap();
        s.post(NewMessage {
            board: "claude-code/shop".into(),
            author: "claude-1".into(),
            body: "Done.".into(),
            ts: Some(1000),
            ..Default::default()
        })
        .unwrap();
        let idle: Vec<String> = s
            .idle_notes(500)
            .unwrap()
            .into_iter()
            .map(|n| n.project)
            .collect();
        assert_eq!(idle, ["blog"]);
        assert_eq!(s.idle_notes(2000).unwrap().len(), 2);
    }
}
