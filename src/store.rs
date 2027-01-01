//! The board: every message lives in one SQLite file.

use crate::Result;
use rusqlite::{Connection, OptionalExtension, Row, params};
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::path::Path;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const MAX_BODY: usize = 1 << 20;
const MAX_NAME: usize = 200;
/// Posts shorter than this are never treated as duplicates ("ok", "done").
const DEDUPE_MIN: usize = 40;

const SCHEMA: &str = "
PRAGMA journal_mode = WAL;
PRAGMA foreign_keys = ON;
PRAGMA synchronous = NORMAL;
CREATE TABLE IF NOT EXISTS messages (
    id        INTEGER PRIMARY KEY AUTOINCREMENT,
    ts        INTEGER NOT NULL,
    board     TEXT NOT NULL,
    author    TEXT NOT NULL,
    kind      TEXT NOT NULL CHECK (kind IN ('agent', 'human')),
    recipient TEXT,
    parent    INTEGER REFERENCES messages(id),
    body      TEXT NOT NULL,
    norm_hash INTEGER NOT NULL,
    source    TEXT UNIQUE
);
CREATE TABLE IF NOT EXISTS labels (
    name  TEXT PRIMARY KEY,
    label TEXT NOT NULL
);
CREATE INDEX IF NOT EXISTS messages_board ON messages(board, id);
CREATE INDEX IF NOT EXISTS messages_dedupe ON messages(board, norm_hash);
CREATE INDEX IF NOT EXISTS messages_parent ON messages(parent);
CREATE INDEX IF NOT EXISTS messages_pair ON messages(author, recipient, id);
CREATE INDEX IF NOT EXISTS messages_board_ts ON messages(board, ts);
CREATE INDEX IF NOT EXISTS messages_kind ON messages(kind, author);
CREATE TABLE IF NOT EXISTS usage (
  source TEXT PRIMARY KEY,
  author TEXT NOT NULL,
  fresh INTEGER NOT NULL,
  cached INTEGER NOT NULL,
  written INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS usage_author ON usage(author);
CREATE TABLE IF NOT EXISTS touches (
  file TEXT NOT NULL,
  author TEXT NOT NULL,
  ts INTEGER NOT NULL,
  PRIMARY KEY (file, author)
);
CREATE TABLE IF NOT EXISTS seen (
  file TEXT NOT NULL,
  author TEXT NOT NULL,
  ts INTEGER NOT NULL,
  PRIMARY KEY (file, author)
);
CREATE TABLE IF NOT EXISTS delivered (
  message INTEGER PRIMARY KEY REFERENCES messages(id)
);
CREATE TABLE IF NOT EXISTS handled (
  message INTEGER PRIMARY KEY REFERENCES messages(id)
);
";

const COLUMNS: &str = "id, ts, strftime('%Y-%m-%d %H:%M:%S', ts / 1000, 'unixepoch'), \
                       board, author, kind, recipient, parent, body";

#[derive(Debug, Clone, Serialize)]
pub struct Message {
    pub id: i64,
    /// Unix time in milliseconds.
    pub ts: i64,
    /// The same moment as UTC text, for display.
    pub time: String,
    pub board: String,
    pub author: String,
    pub kind: String,
    pub to: Option<String>,
    pub reply_to: Option<i64>,
    pub body: String,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct NewMessage {
    /// Empty means "main". Replies always land on their parent's board.
    pub board: String,
    pub author: String,
    /// "agent" or "human". Empty means "agent".
    pub kind: String,
    pub to: Option<String>,
    pub reply_to: Option<i64>,
    pub body: String,
    /// Set by importers only: the original time, and a key that makes
    /// importing the same record twice a no-op.
    #[serde(skip)]
    pub ts: Option<i64>,
    #[serde(skip)]
    pub source: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Serialize)]
pub struct Posted {
    pub id: i64,
    /// True when the board already held this message. `id` then points at
    /// the existing one and nothing new was stored.
    pub duplicate: bool,
}

#[derive(Debug, Clone, Default, Deserialize)]
#[serde(default)]
pub struct Query {
    pub board: Option<String>,
    /// Messages written by or addressed to this name.
    pub agent: Option<String>,
    /// Any message id in a thread selects the whole thread.
    pub thread: Option<i64>,
    /// Only messages with a larger id, oldest first. Without it you get the
    /// latest messages.
    pub after: Option<i64>,
    pub limit: Option<i64>,
    /// Only the messages a person still owes an answer to: the last thing an
    /// agent said to a person who has not written back since.
    pub waiting: bool,
    /// Only messages whose text contains this, oldest first: who said it
    /// first, then who repeated it. Case is ignored.
    pub said: Option<String>,
    /// Only messages at or after this time, in milliseconds since 1970.
    pub since: Option<i64>,
}

#[derive(Debug, Serialize)]
pub struct Node {
    pub id: String,
    pub kind: String,
    pub messages: i64,
    /// The board this author posts on most.
    pub board: String,
    /// Tokens this agent read and wrote, without what came from the cache.
    pub tokens: i64,
}

/// What one agent used, in tokens.
#[derive(Debug, Serialize, PartialEq)]
pub struct Usage {
    pub author: String,
    /// Read for the first time.
    pub fresh: i64,
    /// Read again from the cache, which costs far less.
    pub cached: i64,
    pub written: i64,
}

/// A file more than one agent changed.
#[derive(Debug, Serialize, PartialEq)]
pub struct Shared {
    pub file: String,
    pub authors: Vec<String>,
}

#[derive(Debug, Serialize)]
pub struct Edge {
    pub from: String,
    pub to: String,
    pub messages: i64,
}

#[derive(Debug, Serialize)]
pub struct Graph {
    pub nodes: Vec<Node>,
    pub edges: Vec<Edge>,
    /// Readable names for the nodes that have one.
    pub labels: std::collections::BTreeMap<String, String>,
}

#[derive(Debug, Serialize)]
pub struct Board {
    pub name: String,
    pub messages: i64,
}

pub struct Store {
    pub(crate) conn: Connection,
}

impl Store {
    pub fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        Self::init(Connection::open(path)?)
    }

    pub fn in_memory() -> Result<Self> {
        Self::init(Connection::open_in_memory()?)
    }

    fn init(conn: Connection) -> Result<Self> {
        // Many processes share one file (each agent runs its own), so wait
        // for a writer instead of failing.
        conn.busy_timeout(Duration::from_secs(30))?;
        conn.execute_batch(SCHEMA)?;
        conn.execute_batch(crate::work::SCHEMA)?;
        conn.execute_batch(crate::trace::SCHEMA)?;
        conn.execute_batch(crate::stack::SCHEMA)?;
        let store = Self { conn };
        store.migrate()?;
        Ok(store)
    }

    pub fn post(&self, m: NewMessage) -> Result<Posted> {
        let body = m.body.trim();
        if body.is_empty() {
            return Err("body is empty".into());
        }
        if body.len() > MAX_BODY {
            return Err(format!("body is larger than {MAX_BODY} bytes").into());
        }
        let author = name("author", &m.author)?;
        let to = m.to.as_deref().map(|t| name("to", t)).transpose()?;
        let kind = if m.kind.is_empty() { "agent" } else { &m.kind };
        if kind != "agent" && kind != "human" {
            return Err(format!("kind must be agent or human, got {kind:?}").into());
        }
        let board = match m.reply_to {
            Some(parent) => {
                let found: Option<String> = self
                    .conn
                    .query_row("SELECT board FROM messages WHERE id = ?1", [parent], |r| {
                        r.get(0)
                    })
                    .optional()?;
                found.ok_or_else(|| format!("message {parent} does not exist"))?
            }
            None if m.board.trim().is_empty() => "main".to_string(),
            None => name("board", &m.board)?.to_string(),
        };

        let norm = normalize(body);
        let hash = fnv1a(&norm) as i64;
        // Kept simple: exact match after normalizing case and whitespace. Near
        // duplicates need shingles or embeddings. The check and the insert
        // are not one transaction, so two processes posting the same text in
        // the same instant can both land. Harmless; fix with BEGIN IMMEDIATE
        // if it ever shows up.
        if m.source.is_none() && norm.len() >= DEDUPE_MIN {
            let mut stmt = self.conn.prepare(
                "SELECT id, body FROM messages
                 WHERE board = ?1 AND norm_hash = ?2 AND parent IS ?3 AND recipient IS ?4
                 ORDER BY id",
            )?;
            let rows = stmt.query_map(params![board, hash, m.reply_to, to], |r| {
                Ok((r.get::<_, i64>(0)?, r.get::<_, String>(1)?))
            })?;
            for row in rows {
                let (id, other) = row?;
                if normalize(&other) == norm {
                    return Ok(Posted {
                        id,
                        duplicate: true,
                    });
                }
            }
        }

        let inserted = self.conn.execute(
            "INSERT OR IGNORE INTO messages
                 (ts, board, author, kind, recipient, parent, body, norm_hash, source)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9)",
            params![
                m.ts.unwrap_or_else(now_ms),
                board,
                author,
                kind,
                to,
                m.reply_to,
                body,
                hash,
                m.source
            ],
        )?;
        if inserted == 0 {
            // Only the unique source key can be ignored here.
            let id = self.conn.query_row(
                "SELECT id FROM messages WHERE source = ?1",
                params![m.source],
                |r| r.get(0),
            )?;
            return Ok(Posted {
                id,
                duplicate: true,
            });
        }
        Ok(Posted {
            id: self.conn.last_insert_rowid(),
            duplicate: false,
        })
    }

    /// Messages in id order. See [`Query`] for the filters.
    pub fn read(&self, q: &Query) -> Result<Vec<Message>> {
        // New messages are paged by id. The latest view goes by time, because
        // imported sessions arrive long after they happened.
        let (pick, show) = if q.after.is_some() {
            ("id", "id")
        } else if q.said.is_some() {
            ("ts, id", "ts, id")
        } else {
            ("ts DESC, id DESC", "ts, id")
        };
        let sql = format!(
            "WITH RECURSIVE
               up(id, parent) AS (
                 SELECT id, parent FROM messages WHERE id = ?4
                 UNION ALL
                 SELECT m.id, m.parent FROM messages m JOIN up ON m.id = up.parent),
               thread(id) AS (
                 SELECT id FROM up WHERE parent IS NULL
                 UNION ALL
                 SELECT m.id FROM messages m JOIN thread ON m.parent = thread.id)
             SELECT * FROM (
               SELECT {COLUMNS} FROM messages
               WHERE (?1 IS NULL OR board = ?1)
                 AND (?2 IS NULL OR author = ?2 OR recipient = ?2)
                 AND id > ?3
                 AND (?4 IS NULL OR id IN (SELECT id FROM thread))
                 AND (?7 IS NULL OR instr(lower(body), lower(?7)) > 0)
                 AND (?8 IS NULL OR ts >= ?8)
                 AND (?6 = 0 OR (kind = 'agent'
                   AND id NOT IN (SELECT message FROM handled)
                   AND (recipient = 'human'
                     OR recipient IN (SELECT author FROM messages WHERE kind = 'human'))
                   AND NOT EXISTS (
                     SELECT 1 FROM messages n WHERE n.id > messages.id AND (
                       (n.author = messages.author AND n.recipient = messages.recipient)
                       OR (n.author = messages.recipient AND n.recipient = messages.author)
                       OR (n.parent = messages.id AND n.kind = 'human')))))
               ORDER BY {pick} LIMIT ?5)
             ORDER BY {show}"
        );
        let limit = q.limit.unwrap_or(50).clamp(1, 1000);
        let mut stmt = self.conn.prepare(&sql)?;
        let rows = stmt.query_map(
            params![
                q.board,
                q.agent,
                q.after.unwrap_or(0),
                q.thread,
                limit,
                q.waiting,
                q.said,
                q.since
            ],
            to_message,
        )?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Who talks to whom. A message counts toward an edge when it is
    /// addressed to someone or replies to someone else's message.
    pub fn graph(&self, board: Option<&str>) -> Result<Graph> {
        let mut stmt = self.conn.prepare(
            "SELECT author, MAX(kind), COUNT(*),
                    (SELECT board FROM messages b WHERE b.author = m.author
                     GROUP BY board ORDER BY COUNT(*) DESC, board LIMIT 1),
                    (SELECT COALESCE(SUM(fresh + written), 0) FROM usage u
                     WHERE u.author = m.author)
             FROM messages m
             WHERE (?1 IS NULL OR board = ?1)
             GROUP BY author ORDER BY author",
        )?;
        let mut nodes = stmt
            .query_map([board], |r| {
                Ok(Node {
                    id: r.get(0)?,
                    kind: r.get(1)?,
                    messages: r.get(2)?,
                    board: r.get(3)?,
                    tokens: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        let mut stmt = self.conn.prepare(
            "SELECT m.author, COALESCE(m.recipient, p.author), COUNT(*)
             FROM messages m LEFT JOIN messages p ON p.id = m.parent
             WHERE (?1 IS NULL OR m.board = ?1)
               AND COALESCE(m.recipient, p.author) IS NOT NULL
               AND COALESCE(m.recipient, p.author) != m.author
             GROUP BY 1, 2 ORDER BY 1, 2",
        )?;
        let edges = stmt
            .query_map([board], |r| {
                Ok(Edge {
                    from: r.get(0)?,
                    to: r.get(1)?,
                    messages: r.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;

        // Someone can be addressed without ever having posted.
        let mut known: HashSet<String> = nodes.iter().map(|n| n.id.clone()).collect();
        for e in &edges {
            if known.insert(e.to.clone()) {
                nodes.push(Node {
                    id: e.to.clone(),
                    kind: "agent".into(),
                    messages: 0,
                    board: String::new(),
                    tokens: 0,
                });
            }
        }
        let mut stmt = self.conn.prepare(
            "SELECT name, label FROM labels
             WHERE ?1 IS NULL
                OR name IN (SELECT author FROM messages WHERE board = ?1)
                OR name IN (SELECT recipient FROM messages WHERE board = ?1)",
        )?;
        let labels = stmt
            .query_map([board], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Graph {
            nodes,
            edges,
            labels,
        })
    }

    pub fn boards(&self) -> Result<Vec<Board>> {
        let mut stmt = self.conn.prepare(
            "SELECT board, COUNT(*) FROM messages GROUP BY board ORDER BY MAX(ts) DESC, board",
        )?;
        let rows = stmt.query_map([], |r| {
            Ok(Board {
                name: r.get(0)?,
                messages: r.get(1)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// What people wrote on the board to this author, or in reply to it, that
    /// it has not been handed yet. Each message is returned once. Messages
    /// brought in from session files are left out: the agent has seen those.
    pub fn deliver(&self, author: &str) -> Result<Vec<Message>> {
        let sql = format!(
            "SELECT {COLUMNS} FROM messages
             WHERE kind = 'human' AND source IS NULL
               AND (recipient = ?1 OR parent IN (SELECT id FROM messages WHERE author = ?1))
               AND id NOT IN (SELECT message FROM delivered)
             ORDER BY id"
        );
        let found: Vec<Message> = self
            .conn
            .prepare(&sql)?
            .query_map([author], to_message)?
            .collect::<rusqlite::Result<_>>()?;
        for m in &found {
            self.conn.execute(
                "INSERT OR IGNORE INTO delivered (message) VALUES (?1)",
                [m.id],
            )?;
        }
        Ok(found)
    }

    /// Record what one model reply used. `source` names the reply, so reading
    /// the same session file again does not count it twice. A reply is stored
    /// in pieces as it streams in: the largest numbers seen are the final ones.
    pub fn add_usage(
        &self,
        source: &str,
        author: &str,
        fresh: i64,
        cached: i64,
        written: i64,
        ts: i64,
    ) -> Result<()> {
        self.conn.execute(
            "INSERT INTO usage (source, author, fresh, cached, written, ts)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT (source) DO UPDATE SET
               fresh = MAX(fresh, excluded.fresh),
               cached = MAX(cached, excluded.cached),
               written = MAX(written, excluded.written),
               ts = excluded.ts",
            (source, author, fresh, cached, written, ts),
        )?;
        Ok(())
    }

    /// Tokens per agent, the biggest user first. With a board, only agents
    /// that posted on it.
    pub fn usage(&self, board: Option<&str>) -> Result<Vec<Usage>> {
        let mut stmt = self.conn.prepare(
            "SELECT author, SUM(fresh), SUM(cached), SUM(written) FROM usage
             WHERE ?1 IS NULL OR author IN (SELECT author FROM messages WHERE board = ?1)
             GROUP BY author ORDER BY SUM(fresh + written) DESC, author",
        )?;
        let rows = stmt.query_map([board], |r| {
            Ok(Usage {
                author: r.get(0)?,
                fresh: r.get(1)?,
                cached: r.get(2)?,
                written: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Return who else changed `file` since `since` and since `author`
    /// last looked, so a clash is reported once. With `changed`, also note
    /// that `author` changed it at `now`. Without, `author` only looked.
    pub fn touch(
        &self,
        file: &str,
        author: &str,
        now: i64,
        since: i64,
        changed: bool,
    ) -> Result<Vec<String>> {
        let others = self
            .conn
            .prepare(
                "SELECT author FROM touches WHERE file = ?1 AND author != ?2 AND ts >= ?3
                   AND ts > COALESCE((SELECT ts FROM seen WHERE file = ?1 AND author = ?2), 0)
                 ORDER BY author",
            )?
            .query_map((file, author, since), |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?;
        for table in ["seen", "touches"] {
            if table == "seen" || changed {
                self.conn.execute(
                    &format!(
                        "INSERT INTO {table} (file, author, ts) VALUES (?1, ?2, ?3)
                         ON CONFLICT (file, author) DO UPDATE SET ts = excluded.ts"
                    ),
                    (file, author, now),
                )?;
            }
        }
        Ok(others)
    }

    /// Files that more than one agent changed since `since`.
    pub fn shared_files(&self, since: i64) -> Result<Vec<Shared>> {
        let mut stmt = self.conn.prepare(
            "SELECT file, group_concat(author, char(10)) FROM
               (SELECT file, author FROM touches WHERE ts >= ?1 ORDER BY file, author)
             GROUP BY file HAVING COUNT(*) > 1 ORDER BY file",
        )?;
        let rows = stmt.query_map([since], |r| {
            let authors: String = r.get(1)?;
            Ok(Shared {
                file: r.get(0)?,
                authors: authors.lines().map(String::from).collect(),
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The name an author is shown under, or the author itself.
    pub fn label(&self, author: &str) -> String {
        self.conn
            .query_row("SELECT label FROM labels WHERE name = ?1", [author], |r| {
                r.get(0)
            })
            .unwrap_or_else(|_| author.to_string())
    }

    /// Take a message off the waiting list without answering it.
    pub fn handle(&self, id: i64) -> Result<()> {
        self.conn
            .execute("INSERT OR IGNORE INTO handled (message) VALUES (?1)", [id])
            .map_err(|_| format!("there is no message #{id}"))?;
        Ok(())
    }

    /// Changes whenever the board does. Clients ask for this often and
    /// fetch the rest only when it differs from last time.
    pub fn version(&self) -> Result<String> {
        Ok(self.conn.query_row(
            "SELECT (SELECT COALESCE(MAX(id), 0) FROM messages) || '.' ||
                    (SELECT COUNT(*) FROM handled) || '.' ||
                    (SELECT COUNT(*) FROM labels) || '.' ||
                    (SELECT COALESCE(SUM(value), 0) FROM meta WHERE key = 'rev')",
            [],
            |r| r.get(0),
        )?)
    }

    /// Give an author a readable name to show in place of its id, such as
    /// the title of the session it ran.
    pub fn set_label(&self, name: &str, label: &str) -> Result<()> {
        let label: String = label.trim().chars().take(120).collect();
        if !label.is_empty() {
            self.conn.execute(
                "INSERT INTO labels (name, label) VALUES (?1, ?2)
                 ON CONFLICT(name) DO UPDATE SET label = excluded.label",
                params![name, label],
            )?;
        }
        Ok(())
    }

    /// Like [`Store::set_label`], but keeps a label that is already there.
    pub fn suggest_label(&self, name: &str, label: &str) -> Result<()> {
        let label: String = label.trim().chars().take(120).collect();
        if !label.is_empty() {
            self.conn.execute(
                "INSERT OR IGNORE INTO labels (name, label) VALUES (?1, ?2)",
                params![name, label],
            )?;
        }
        Ok(())
    }

    /// Run many writes as one transaction. Much faster for bulk imports.
    pub fn transaction<T>(&self, f: impl FnOnce() -> Result<T>) -> Result<T> {
        self.conn.execute_batch("BEGIN IMMEDIATE")?;
        let out = f();
        self.conn
            .execute_batch(if out.is_ok() { "COMMIT" } else { "ROLLBACK" })?;
        out
    }

    /// "2026-01-02T03:04:05.678Z" to Unix milliseconds. None if it does not parse.
    pub fn iso_to_ms(&self, iso: &str) -> Result<Option<i64>> {
        Ok(self.conn.query_row(
            "SELECT CAST(ROUND((julianday(?1) - 2440587.5) * 86400000) AS INTEGER)",
            [iso],
            |r| r.get(0),
        )?)
    }
}

pub(crate) fn to_message(r: &Row<'_>) -> rusqlite::Result<Message> {
    Ok(Message {
        id: r.get(0)?,
        ts: r.get(1)?,
        time: r.get(2)?,
        board: r.get(3)?,
        author: r.get(4)?,
        kind: r.get(5)?,
        to: r.get(6)?,
        reply_to: r.get(7)?,
        body: r.get(8)?,
    })
}

pub(crate) fn name<'a>(field: &str, value: &'a str) -> Result<&'a str> {
    let value = value.trim();
    if value.is_empty() {
        return Err(format!("{field} is empty").into());
    }
    if value.len() > MAX_NAME {
        return Err(format!("{field} is longer than {MAX_NAME} bytes").into());
    }
    Ok(value)
}

fn normalize(body: &str) -> String {
    body.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// FNV-1a. Written out because the hash is stored on disk and must not
/// change between Rust versions, which std's hasher may.
pub(crate) fn fnv1a(s: &str) -> u64 {
    s.bytes().fold(0xcbf2_9ce4_8422_2325, |h, b| {
        (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3)
    })
}

pub(crate) fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    const FINDING: &str = "The grader leaks the expected answer through its error message.";

    fn msg(author: &str, body: &str) -> NewMessage {
        NewMessage {
            author: author.into(),
            body: body.into(),
            ..Default::default()
        }
    }

    fn ids(messages: &[Message]) -> Vec<i64> {
        messages.iter().map(|m| m.id).collect()
    }

    #[test]
    fn post_then_read() {
        let s = Store::in_memory().unwrap();
        let p = s.post(msg("ada", "  hello  ")).unwrap();
        assert!(!p.duplicate);
        let all = s.read(&Query::default()).unwrap();
        assert_eq!(ids(&all), [p.id]);
        assert_eq!(
            (&*all[0].board, &*all[0].kind, &*all[0].body),
            ("main", "agent", "hello")
        );
    }

    #[test]
    fn rejects_bad_input() {
        let s = Store::in_memory().unwrap();
        assert!(s.post(msg("ada", "   ")).is_err());
        assert!(s.post(msg("", "hello")).is_err());
        let robot = NewMessage {
            kind: "robot".into(),
            ..msg("ada", "hello")
        };
        assert!(s.post(robot).is_err());
        let orphan = NewMessage {
            reply_to: Some(99),
            ..msg("ada", "hello")
        };
        assert!(s.post(orphan).is_err());
        assert!(s.read(&Query::default()).unwrap().is_empty());
    }

    #[test]
    fn dedupes_long_posts_only() {
        let s = Store::in_memory().unwrap();
        let first = s.post(msg("ada", FINDING)).unwrap();
        let shouted = FINDING.to_uppercase().replace(' ', "  \n");
        let again = s.post(msg("bob", &shouted)).unwrap();
        assert_eq!((again.id, again.duplicate), (first.id, true));

        let elsewhere = NewMessage {
            board: "evals".into(),
            ..msg("bob", FINDING)
        };
        assert!(!s.post(elsewhere).unwrap().duplicate);

        assert!(!s.post(msg("ada", "ok")).unwrap().duplicate);
        assert!(!s.post(msg("bob", "ok")).unwrap().duplicate);
    }

    #[test]
    fn replies_join_the_parent_board_and_thread() {
        let s = Store::in_memory().unwrap();
        let root = NewMessage {
            board: "evals".into(),
            ..msg("ada", "root")
        };
        let root = s.post(root).unwrap().id;
        let unrelated = s.post(msg("cy", "unrelated")).unwrap().id;
        let reply = NewMessage {
            reply_to: Some(root),
            ..msg("bob", "reply")
        };
        let reply = s.post(reply).unwrap().id;
        let deeper = NewMessage {
            reply_to: Some(reply),
            ..msg("ada", "deeper")
        };
        let deeper = s.post(deeper).unwrap().id;

        let q = Query {
            thread: Some(reply),
            ..Default::default()
        };
        let thread = s.read(&q).unwrap();
        assert_eq!(ids(&thread), [root, reply, deeper]);
        assert!(thread.iter().all(|m| m.board == "evals"));
        assert!(!ids(&thread).contains(&unrelated));
    }

    #[test]
    fn read_defaults_to_latest_and_pages_forward() {
        let s = Store::in_memory().unwrap();
        for i in 1..=5 {
            s.post(msg("ada", &format!("note {i}"))).unwrap();
        }
        let latest = Query {
            limit: Some(2),
            ..Default::default()
        };
        assert_eq!(ids(&s.read(&latest).unwrap()), [4, 5]);
        let next = Query {
            after: Some(1),
            limit: Some(2),
            ..Default::default()
        };
        assert_eq!(ids(&s.read(&next).unwrap()), [2, 3]);
    }

    #[test]
    fn graph_links_authors_to_who_they_address() {
        let s = Store::in_memory().unwrap();
        let ask = NewMessage {
            kind: "human".into(),
            to: Some("bob".into()),
            ..msg("ada", "status?")
        };
        let ask = s.post(ask).unwrap().id;
        let answer = NewMessage {
            reply_to: Some(ask),
            ..msg("bob", "running")
        };
        s.post(answer).unwrap();
        let ping = NewMessage {
            to: Some("cy".into()),
            ..msg("bob", "you there?")
        };
        s.post(ping).unwrap();
        s.post(msg("bob", "note to self")).unwrap();

        let g = s.graph(None).unwrap();
        let edges: Vec<_> = g
            .edges
            .iter()
            .map(|e| (&*e.from, &*e.to, e.messages))
            .collect();
        assert_eq!(
            edges,
            [("ada", "bob", 1), ("bob", "ada", 1), ("bob", "cy", 1)]
        );
        let nodes: Vec<_> = g
            .nodes
            .iter()
            .map(|n| (&*n.id, &*n.kind, n.messages))
            .collect();
        assert_eq!(
            nodes,
            [("ada", "human", 1), ("bob", "agent", 3), ("cy", "agent", 0)]
        );
        assert!(s.graph(Some("empty")).unwrap().nodes.is_empty());
    }

    #[test]
    fn imports_are_idempotent_and_keep_their_time() {
        let s = Store::in_memory().unwrap();
        let record = || NewMessage {
            ts: Some(1500),
            source: Some("test:1".into()),
            ..msg("ada", FINDING)
        };
        let first = s.transaction(|| s.post(record())).unwrap();
        let again = s.post(record()).unwrap();
        assert_eq!((again.id, again.duplicate), (first.id, true));
        let all = s.read(&Query::default()).unwrap();
        assert_eq!(all.len(), 1);
        assert_eq!(all[0].time, "1970-01-01 00:00:01");
        assert_eq!(s.boards().unwrap()[0].messages, 1);
    }

    #[test]
    fn a_file_two_agents_change_is_shared() {
        let s = Store::in_memory().unwrap();
        let touch = |author, now, since| s.touch("src/a.rs", author, now, since, true).unwrap();
        assert!(touch("scout", 1000, 0).is_empty());
        assert!(touch("scout", 1500, 0).is_empty());
        assert_eq!(touch("probe", 2000, 0), ["scout"]);
        // Told once: scout has not changed it since.
        assert!(touch("probe", 2500, 0).is_empty());
        assert_eq!(touch("scout", 3000, 0), ["probe"]);
        // Too long ago to matter.
        assert!(touch("late", 9000, 5000).is_empty());
        // Looking is not changing: an edit that was refused shares nothing.
        assert_eq!(
            s.touch("src/a.rs", "peek", 9100, 0, false).unwrap().len(),
            3
        );
        assert!(
            s.touch("src/a.rs", "peek", 9200, 0, false)
                .unwrap()
                .is_empty()
        );
        s.touch("src/b.rs", "probe", 2000, 0, true).unwrap();
        let shared = s.shared_files(0).unwrap();
        assert_eq!(shared.len(), 1);
        assert_eq!(shared[0].authors, ["late", "probe", "scout"]);
        assert!(s.shared_files(9500).unwrap().is_empty());
    }

    #[test]
    fn usage_counts_each_reply_once() {
        let s = Store::in_memory().unwrap();
        s.post(msg("scout", "found the leak in grader three"))
            .unwrap();
        s.add_usage("m1", "scout", 100, 5000, 10, 0).unwrap();
        s.add_usage("m1", "scout", 100, 5000, 40, 0).unwrap();
        s.add_usage("m2", "scout", 50, 0, 20, 0).unwrap();
        let want = Usage {
            author: "scout".into(),
            fresh: 150,
            cached: 5000,
            written: 60,
        };
        assert_eq!(s.usage(None).unwrap(), [want]);
        assert_eq!(s.graph(None).unwrap().nodes[0].tokens, 210);
        assert!(s.usage(Some("elsewhere")).unwrap().is_empty());
    }

    #[test]
    fn replies_are_delivered_once() {
        let s = Store::in_memory().unwrap();
        let report = s.post(msg("scout", "done, two leaks")).unwrap().id;
        let direct = NewMessage {
            kind: "human".into(),
            to: Some("scout".into()),
            ..msg("ada", "which two?")
        };
        let reply = NewMessage {
            kind: "human".into(),
            reply_to: Some(report),
            ..msg("ada", "fix the first one")
        };
        let other = NewMessage {
            kind: "human".into(),
            to: Some("probe".into()),
            ..msg("ada", "not for scout")
        };
        let want = [s.post(direct).unwrap().id, s.post(reply).unwrap().id];
        s.post(other).unwrap();
        let got: Vec<i64> = s.deliver("scout").unwrap().iter().map(|m| m.id).collect();
        assert_eq!(got, want);
        assert!(s.deliver("scout").unwrap().is_empty());
    }

    #[test]
    fn handled_messages_stop_waiting() {
        let s = Store::in_memory().unwrap();
        let human = NewMessage {
            kind: "human".into(),
            to: Some("scout".into()),
            ..msg("ada", "check the grader")
        };
        s.post(human).unwrap();
        let report = NewMessage {
            to: Some("ada".into()),
            ..msg("scout", "done, two leaks")
        };
        let id = s.post(report).unwrap().id;
        let waiting = Query {
            waiting: true,
            ..Default::default()
        };
        let before = s.version().unwrap();
        assert_eq!(s.read(&waiting).unwrap().len(), 1);
        s.handle(id).unwrap();
        assert!(s.read(&waiting).unwrap().is_empty());
        assert_ne!(s.version().unwrap(), before);
        assert!(s.handle(9999).is_err());
    }

    #[test]
    fn said_finds_who_said_it_first() {
        let s = Store::in_memory().unwrap();
        s.post(msg("scout", "nothing to see")).unwrap();
        let first = s
            .post(msg("probe", "Grader 3 leaks the answer"))
            .unwrap()
            .id;
        let later = s.post(msg("lead", "summary: grader 3 LEAKS")).unwrap().id;
        let said = Query {
            said: Some("grader 3 leaks".into()),
            ..Default::default()
        };
        let ids: Vec<i64> = s.read(&said).unwrap().iter().map(|m| m.id).collect();
        assert_eq!(ids, [first, later]);
    }

    #[test]
    fn waiting_lists_agents_a_person_has_not_answered() {
        let s = Store::in_memory().unwrap();
        let say = |from: &str, kind: &str, to: &str, body: &str| {
            let m = NewMessage {
                kind: kind.into(),
                to: Some(to.into()),
                ..msg(from, body)
            };
            s.post(m).unwrap().id
        };
        say("ada", "human", "scout", "check the grader");
        say("scout", "agent", "ada", "on it");
        let done = say("scout", "agent", "ada", "done, two leaks");
        say("ada", "human", "probe", "rank them");
        let asked = say("probe", "agent", "ada", "by what?");
        say("probe", "agent", "scout", "agents talking to each other");
        let waiting = Query {
            waiting: true,
            ..Default::default()
        };
        assert_eq!(ids(&s.read(&waiting).unwrap()), [done, asked]);

        // Ada answers probe directly. Scout gets a reply from the web page,
        // where she posts under another name.
        say("ada", "human", "probe", "by ease of exploit");
        let reply = NewMessage {
            kind: "human".into(),
            reply_to: Some(done),
            ..msg("karina", "thanks")
        };
        s.post(reply).unwrap();
        assert!(s.read(&waiting).unwrap().is_empty());
    }

    #[test]
    fn parses_iso_timestamps() {
        let s = Store::in_memory().unwrap();
        assert_eq!(s.iso_to_ms("1970-01-01T00:00:01.500Z").unwrap(), Some(1500));
        assert_eq!(s.iso_to_ms("not a time").unwrap(), None);
    }
}
