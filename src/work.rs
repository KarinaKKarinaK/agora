//! What sits on top of the messages: notes every session starts with, tasks
//! agents claim, permission requests answered from the board, token budgets,
//! search, and a summary of each agent.

use crate::Result;
use crate::store::{Message, Store, fnv1a, name, now_ms, to_message};
use rusqlite::{OptionalExtension, params};
use serde::Serialize;

pub(crate) const SCHEMA: &str = "
CREATE TABLE IF NOT EXISTS meta (
  key TEXT PRIMARY KEY,
  value INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS notes (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  project TEXT NOT NULL,
  body TEXT NOT NULL,
  ts INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS tasks (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  board TEXT NOT NULL,
  title TEXT NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('todo', 'doing', 'done')),
  owner TEXT,
  file TEXT,
  ts INTEGER NOT NULL
);
CREATE INDEX IF NOT EXISTS tasks_file ON tasks(file) WHERE file IS NOT NULL;
CREATE TABLE IF NOT EXISTS approvals (
  message INTEGER PRIMARY KEY REFERENCES messages(id),
  tool TEXT NOT NULL,
  detail TEXT NOT NULL,
  decision TEXT CHECK (decision IN ('allow', 'deny', 'expired')),
  reason TEXT
);
CREATE TABLE IF NOT EXISTS budgets (
  author TEXT PRIMARY KEY,
  upto INTEGER NOT NULL,
  message INTEGER
);
CREATE TABLE IF NOT EXISTS repeats (
  author TEXT PRIMARY KEY,
  command INTEGER NOT NULL,
  count INTEGER NOT NULL
);
CREATE TABLE IF NOT EXISTS checks (
  folder TEXT PRIMARY KEY,
  command TEXT NOT NULL
);
CREATE TABLE IF NOT EXISTS protected (
  folder TEXT NOT NULL,
  pattern TEXT NOT NULL,
  PRIMARY KEY (folder, pattern)
);
CREATE TABLE IF NOT EXISTS rules (
  folder TEXT NOT NULL,
  kind TEXT NOT NULL,
  pattern TEXT NOT NULL,
  command TEXT NOT NULL DEFAULT '',
  PRIMARY KEY (folder, kind, pattern)
);
CREATE TABLE IF NOT EXISTS snapshots (
  file TEXT NOT NULL,
  author TEXT NOT NULL,
  ts INTEGER NOT NULL,
  body BLOB,
  PRIMARY KEY (file, author)
);
CREATE VIRTUAL TABLE IF NOT EXISTS messages_fts
  USING fts5(body, content='messages', content_rowid='id');
CREATE TRIGGER IF NOT EXISTS messages_fts_add AFTER INSERT ON messages BEGIN
  INSERT INTO messages_fts(rowid, body) VALUES (new.id, new.body);
END;
";

const MAX_TITLE: usize = 300;
const MAX_NOTE: usize = 2000;
/// A claim nobody touched for this long no longer blocks anyone: the session
/// that made it is most likely gone. `vespol claims` sets another length.
pub const CLAIM_LIFE_MS: i64 = 24 * 3_600_000;
/// Marks around the words a search matched, for the caller to style.
pub const MARK: (char, char) = ('\u{1}', '\u{2}');

/// Snapshots older than this are dropped.
const SNAPSHOT_LIFE_MS: i64 = 14 * CLAIM_LIFE_MS;

/// A file as it was before an agent first changed it.
#[derive(Debug, Serialize, PartialEq)]
pub struct Snapshot {
    pub file: String,
    pub author: String,
    pub ts: i64,
    /// None when the file did not exist yet.
    #[serde(skip)]
    pub body: Option<Vec<u8>>,
}

/// Whether `text` matches `pattern`, where `*` stands for any run of
/// characters, slashes included.
pub fn glob(pattern: &str, text: &str) -> bool {
    let Some((first, rest)) = pattern.split_once('*') else {
        return pattern == text;
    };
    let Some(mut text) = text.strip_prefix(first) else {
        return false;
    };
    let mut parts: Vec<&str> = rest.split('*').collect();
    let last = parts.pop().unwrap_or("");
    for part in parts {
        match text.find(part) {
            Some(at) => text = &text[at + part.len()..],
            None => return false,
        }
    }
    text.ends_with(last)
}

/// A note every new session in a project starts with.
#[derive(Debug, Serialize, PartialEq)]
pub struct Note {
    pub id: i64,
    /// The folder name, or "*" for every project.
    pub project: String,
    pub body: String,
    pub ts: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct Task {
    pub id: i64,
    pub board: String,
    pub title: String,
    /// "todo", "doing" or "done".
    pub state: String,
    pub owner: Option<String>,
    /// Set when the task is a claim on one file.
    pub file: Option<String>,
    pub ts: i64,
}

/// What came of trying to claim a task.
#[derive(Debug, PartialEq)]
pub enum Claim {
    Yours(Task),
    /// Someone else is on it.
    Taken(Task),
}

/// A session asking for permission to use a tool, not yet answered.
#[derive(Debug, Serialize)]
pub struct Approval {
    /// The id of the message that carries the request.
    pub id: i64,
    pub author: String,
    pub board: String,
    pub tool: String,
    pub detail: String,
    pub ts: i64,
}

#[derive(Debug, Serialize)]
pub struct Hit {
    #[serde(flatten)]
    pub message: Message,
    /// The part of the text that matched, with [`MARK`] around the words.
    pub snippet: String,
}

/// One agent at a glance.
#[derive(Debug, Serialize)]
pub struct Agent {
    pub id: String,
    pub label: String,
    pub board: String,
    /// When it last wrote, and the first line of what it wrote.
    pub ts: i64,
    pub last: String,
    pub messages: i64,
    pub tokens: i64,
    pub waiting: bool,
}

#[derive(Debug, Serialize)]
pub struct Child {
    pub id: String,
    pub parent: String,
    pub depth: i64,
    pub tokens: i64,
    pub messages: i64,
}

/// Everything about one agent, for its page on the map.
#[derive(Debug, Serialize)]
pub struct Profile {
    pub fresh: i64,
    pub cached: i64,
    pub written: i64,
    /// Tokens per hour: the start of the hour, and what was used in it.
    pub series: Vec<(i64, i64)>,
    /// Files it changed, the latest first.
    pub files: Vec<(String, i64)>,
    /// The subagents it started, and the ones those started.
    pub children: Vec<Child>,
    pub tasks: Vec<Task>,
}

fn to_task(r: &rusqlite::Row<'_>) -> rusqlite::Result<Task> {
    Ok(Task {
        id: r.get(0)?,
        board: r.get(1)?,
        title: r.get(2)?,
        state: r.get(3)?,
        owner: r.get(4)?,
        file: r.get(5)?,
        ts: r.get(6)?,
    })
}

const TASK: &str = "id, board, title, state, owner, file, ts";

fn text(field: &str, value: &str, max: usize) -> Result<String> {
    let value = value.split_whitespace().collect::<Vec<_>>().join(" ");
    if value.is_empty() {
        return Err(format!("{field} is empty").into());
    }
    if value.len() > max {
        return Err(format!("{field} is longer than {max} bytes").into());
    }
    Ok(value)
}

impl Store {
    /// Bring an older board file up to date. Cheap when there is nothing to do.
    pub(crate) fn migrate(&self) -> Result<()> {
        let has_ts: bool = self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM pragma_table_info('usage') WHERE name = 'ts')",
            [],
            |r| r.get(0),
        )?;
        if !has_ts {
            // Another process may have added it in the same instant.
            let _ = self
                .conn
                .execute_batch("ALTER TABLE usage ADD COLUMN ts INTEGER NOT NULL DEFAULT 0");
        }
        // Messages stored before search existed are indexed once.
        let unindexed: bool = self.conn.query_row(
            "SELECT NOT EXISTS (SELECT 1 FROM messages_fts_docsize)
                AND EXISTS (SELECT 1 FROM messages)",
            [],
            |r| r.get(0),
        )?;
        if unindexed {
            self.conn
                .execute_batch("INSERT INTO messages_fts(messages_fts) VALUES ('rebuild')")?;
        }
        // Guard rails are counted from the first run that can count them, so
        // "never stepped in" can say since when.
        self.conn.execute(
            "INSERT OR IGNORE INTO meta (key, value) VALUES ('guards_from', ?1)",
            [now_ms()],
        )?;
        Ok(())
    }

    /// Make [`Store::version`] change, so open maps fetch again.
    fn bump(&self) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES ('rev', 1)
             ON CONFLICT (key) DO UPDATE SET value = value + 1",
            [],
        )?;
        Ok(())
    }

    /// A number the person set, such as the token budget. Zero when unset.
    pub fn setting(&self, key: &str) -> Result<i64> {
        Ok(self
            .conn
            .query_row("SELECT value FROM meta WHERE key = ?1", [key], |r| r.get(0))
            .optional()?
            .unwrap_or(0))
    }

    pub fn set_setting(&self, key: &str, value: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO meta (key, value) VALUES (?1, ?2)
             ON CONFLICT (key) DO UPDATE SET value = excluded.value",
            params![key, value],
        )?;
        Ok(())
    }

    // Notes.

    /// Save a note for one project, or for every project with "*".
    pub fn remember(&self, project: &str, body: &str) -> Result<i64> {
        let body = text("note", body, MAX_NOTE)?;
        self.conn.execute(
            "INSERT INTO notes (project, body, ts) VALUES (?1, ?2, ?3)",
            params![name("project", project)?, body, now_ms()],
        )?;
        Ok(self.conn.last_insert_rowid())
    }

    /// The notes a session in `project` starts with: its own and the ones
    /// for every project. Without a project, all notes.
    pub fn notes(&self, project: Option<&str>) -> Result<Vec<Note>> {
        let mut stmt = self.conn.prepare(
            "SELECT id, project, body, ts FROM notes
             WHERE ?1 IS NULL OR project = ?1 OR project = '*' ORDER BY id",
        )?;
        let rows = stmt.query_map([project], |r| {
            Ok(Note {
                id: r.get(0)?,
                project: r.get(1)?,
                body: r.get(2)?,
                ts: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Delete a note. False when there was none with that id.
    pub fn forget(&self, id: i64) -> Result<bool> {
        Ok(self.conn.execute("DELETE FROM notes WHERE id = ?1", [id])? > 0)
    }

    // Guards a person sets for a folder: a check to pass, files to leave alone.

    /// The command a session in `folder` must pass before it may stop.
    /// None removes it.
    pub fn set_check(&self, folder: &str, command: Option<&str>) -> Result<()> {
        match command {
            Some(command) => self.conn.execute(
                "INSERT INTO checks (folder, command) VALUES (?1, ?2)
                 ON CONFLICT (folder) DO UPDATE SET command = excluded.command",
                params![folder, text("command", command, MAX_NOTE)?],
            )?,
            None => self
                .conn
                .execute("DELETE FROM checks WHERE folder = ?1", [folder])?,
        };
        Ok(())
    }

    pub fn check(&self, folder: &str) -> Result<Option<String>> {
        Ok(self
            .conn
            .query_row(
                "SELECT command FROM checks WHERE folder = ?1",
                [folder],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn protect(&self, folder: &str, pattern: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO protected (folder, pattern) VALUES (?1, ?2)",
            params![folder, text("pattern", pattern, MAX_TITLE)?],
        )?;
        Ok(())
    }

    /// False when the pattern was not protected.
    pub fn unprotect(&self, folder: &str, pattern: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM protected WHERE folder = ?1 AND pattern = ?2",
            params![folder, pattern],
        )? > 0)
    }

    pub fn protected(&self, folder: &str) -> Result<Vec<String>> {
        Ok(self
            .conn
            .prepare("SELECT pattern FROM protected WHERE folder = ?1 ORDER BY pattern")?
            .query_map([folder], |r| r.get(0))?
            .collect::<rusqlite::Result<_>>()?)
    }

    /// A rule for a folder. `kind` is "block" (a shell command to refuse)
    /// or "after" (a command to run after an edit to a matching file).
    pub fn add_rule(&self, folder: &str, kind: &str, pattern: &str, command: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR REPLACE INTO rules (folder, kind, pattern, command) VALUES (?1, ?2, ?3, ?4)",
            params![
                folder,
                kind,
                text("pattern", pattern, MAX_TITLE)?,
                if command.is_empty() {
                    String::new()
                } else {
                    text("command", command, MAX_NOTE)?
                }
            ],
        )?;
        Ok(())
    }

    /// False when there was no such rule.
    pub fn drop_rule(&self, folder: &str, kind: &str, pattern: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "DELETE FROM rules WHERE folder = ?1 AND kind = ?2 AND pattern = ?3",
            params![folder, kind, pattern],
        )? > 0)
    }

    /// The rules of one kind for a folder, as (pattern, command).
    pub fn rules(&self, folder: &str, kind: &str) -> Result<Vec<(String, String)>> {
        Ok(self
            .conn
            .prepare(
                "SELECT pattern, command FROM rules WHERE folder = ?1 AND kind = ?2
                 ORDER BY pattern",
            )?
            .query_map([folder, kind], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?)
    }

    // Snapshots: a file as it was before an agent first changed it.

    /// Keep `body` as what `file` held before `author` touched it. Only the
    /// first call for a file and author stores anything, unless `replace`.
    pub fn snapshot(
        &self,
        file: &str,
        author: &str,
        body: Option<&[u8]>,
        now: i64,
        replace: bool,
    ) -> Result<bool> {
        let how = if replace { "REPLACE" } else { "IGNORE" };
        let stored = self.conn.execute(
            &format!(
                "INSERT OR {how} INTO snapshots (file, author, ts, body) VALUES (?1, ?2, ?3, ?4)"
            ),
            params![file, author, now, body],
        )? > 0;
        if stored {
            self.conn.execute(
                "DELETE FROM snapshots WHERE ts < ?1",
                [now - SNAPSHOT_LIFE_MS],
            )?;
        }
        Ok(stored)
    }

    /// Snapshots taken since `since`, the latest first. With a file, only
    /// that file. With an author, only that agent.
    pub fn snapshots(
        &self,
        file: Option<&str>,
        author: Option<&str>,
        since: i64,
    ) -> Result<Vec<Snapshot>> {
        let mut stmt = self.conn.prepare(
            "SELECT file, author, ts, body FROM snapshots
             WHERE (?1 IS NULL OR file = ?1) AND (?2 IS NULL OR author = ?2) AND ts >= ?3
             ORDER BY ts DESC, file",
        )?;
        let rows = stmt.query_map(params![file, author, since], |r| {
            Ok(Snapshot {
                file: r.get(0)?,
                author: r.get(1)?,
                ts: r.get(2)?,
                body: r.get(3)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Whether `author` changed any file after `since`.
    pub fn changed_since(&self, author: &str, since: i64) -> Result<bool> {
        Ok(self.conn.query_row(
            "SELECT EXISTS (SELECT 1 FROM touches WHERE author = ?1 AND ts > ?2)",
            params![author, since],
            |r| r.get(0),
        )?)
    }

    // A number kept per thing and agent, such as how far a file was read.

    pub fn mark(&self, what: &str, author: &str) -> Result<i64> {
        Ok(self
            .conn
            .query_row(
                "SELECT ts FROM seen WHERE file = ?1 AND author = ?2",
                [what, author],
                |r| r.get(0),
            )
            .optional()?
            .unwrap_or(0))
    }

    pub fn set_mark(&self, what: &str, author: &str, value: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO seen (file, author, ts) VALUES (?1, ?2, ?3)
             ON CONFLICT (file, author) DO UPDATE SET ts = excluded.ts",
            params![what, author, value],
        )?;
        Ok(())
    }

    // Tasks and claims.

    pub fn add_task(&self, board: &str, title: &str) -> Result<Task> {
        let title = text("title", title, MAX_TITLE)?;
        self.conn.execute(
            "INSERT INTO tasks (board, title, state, ts) VALUES (?1, ?2, 'todo', ?3)",
            params![name("board", board)?, title, now_ms()],
        )?;
        // Read before the bump, which can insert a row of its own.
        let id = self.conn.last_insert_rowid();
        self.bump()?;
        self.task(id)
    }

    pub fn task(&self, id: i64) -> Result<Task> {
        self.conn
            .query_row(
                &format!("SELECT {TASK} FROM tasks WHERE id = ?1"),
                [id],
                to_task,
            )
            .optional()?
            .ok_or_else(|| format!("there is no task #{id}").into())
    }

    /// How long a claim holds without its owner doing anything.
    pub fn claim_life(&self) -> i64 {
        match self.setting("claim_life") {
            Ok(ms) if ms > 0 => ms,
            _ => CLAIM_LIFE_MS,
        }
    }

    /// Give back the tasks whose owner did nothing for a whole claim life,
    /// so they show as open and someone else takes them.
    pub fn lapse(&self, now: i64) -> Result<usize> {
        let lapsed = self.conn.execute(
            "UPDATE tasks SET state = 'todo', owner = NULL WHERE state = 'doing' AND ts < ?1",
            [now - self.claim_life()],
        )?;
        if lapsed > 0 {
            self.bump()?;
        }
        Ok(lapsed)
    }

    /// The owner is still at work: its claims start their life again.
    pub fn keep_alive(&self, owner: &str, now: i64) -> Result<()> {
        self.conn.execute(
            "UPDATE tasks SET ts = ?2 WHERE owner = ?1 AND state = 'doing'",
            params![owner, now],
        )?;
        Ok(())
    }

    /// What to tell an agent that wanted a task someone else has: the tasks
    /// still open on the board, or to stand by when there are none. An agent
    /// with nothing to claim that starts anyway redoes someone's work.
    pub fn next_up(&self, board: &str) -> Result<String> {
        let open: Vec<String> = self
            .tasks(Some(board))?
            .iter()
            .filter(|t| t.state == "todo")
            .take(8)
            .map(|t| format!("#{} {}", t.id, t.title))
            .collect();
        Ok(if open.is_empty() {
            "Nothing else is open on this board. Stand by: do not start on work someone else \
             holds. Say that you are free and stop, or ask the owner on the board whether they \
             want help."
                .into()
        } else {
            format!(
                "Still open on this board: {}. Claim one of those instead.",
                open.join(", ")
            )
        })
    }

    /// Open tasks, and the ones finished in the past week. Oldest first.
    pub fn tasks(&self, board: Option<&str>) -> Result<Vec<Task>> {
        self.lapse(now_ms())?;
        let mut stmt = self.conn.prepare(&format!(
            "SELECT {TASK} FROM tasks
             WHERE (?1 IS NULL OR board = ?1) AND (state != 'done' OR ts >= ?2)
             ORDER BY id"
        ))?;
        let rows = stmt.query_map(params![board, now_ms() - 7 * CLAIM_LIFE_MS], to_task)?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Take a task for `owner`. `what` is a task id or a title: a title that
    /// matches no open task on the board makes a new one. `file` ties the
    /// claim to one file, so an edit to it by someone else is held back.
    pub fn claim(
        &self,
        what: &str,
        owner: &str,
        board: &str,
        file: Option<&str>,
        now: i64,
    ) -> Result<Claim> {
        let owner = name("owner", owner)?;
        let id = match what.trim().trim_start_matches('#').parse::<i64>() {
            Ok(id) => self.task(id)?.id,
            Err(_) => {
                let title = text("title", what, MAX_TITLE)?;
                let board = name("board", board)?;
                let found: Option<i64> = self
                    .conn
                    .query_row(
                        "SELECT id FROM tasks WHERE board = ?1 AND state != 'done'
                           AND (lower(title) = lower(?2) OR (?3 IS NOT NULL AND file = ?3))
                         ORDER BY id LIMIT 1",
                        params![board, title, file],
                        |r| r.get(0),
                    )
                    .optional()?;
                match found {
                    Some(id) => id,
                    None => {
                        self.conn.execute(
                            "INSERT INTO tasks (board, title, state, file, ts)
                             VALUES (?1, ?2, 'todo', ?3, ?4)",
                            params![board, title, file, now],
                        )?;
                        self.conn.last_insert_rowid()
                    }
                }
            }
        };
        // One statement decides, so two agents claiming at once cannot both win.
        let won = self.conn.execute(
            "UPDATE tasks SET state = 'doing', owner = ?2, ts = ?3
             WHERE id = ?1 AND state != 'done'
               AND (state = 'todo' OR owner IS NULL OR owner = ?2 OR ts < ?4)",
            params![id, owner, now, now - self.claim_life()],
        )?;
        let task = self.task(id)?;
        if won == 0 {
            return Ok(Claim::Taken(task));
        }
        self.bump()?;
        Ok(Claim::Yours(task))
    }

    /// Move a task to another state. Back to "todo" lets go of it.
    pub fn move_task(&self, id: i64, state: &str, owner: Option<&str>) -> Result<Task> {
        if !matches!(state, "todo" | "doing" | "done") {
            return Err(format!("state must be todo, doing or done, got {state:?}").into());
        }
        let owner = owner.map(|o| name("owner", o)).transpose()?;
        let changed = self.conn.execute(
            "UPDATE tasks SET state = ?2, ts = ?4,
               owner = CASE WHEN ?2 = 'todo' THEN NULL ELSE COALESCE(?3, owner) END
             WHERE id = ?1",
            params![id, state, owner, now_ms()],
        )?;
        if changed == 0 {
            return Err(format!("there is no task #{id}").into());
        }
        self.bump()?;
        self.task(id)
    }

    /// The live claim on `file` held by someone other than `author`.
    pub fn claimed_by_other(&self, file: &str, author: &str, now: i64) -> Result<Option<Task>> {
        Ok(self
            .conn
            .query_row(
                &format!(
                    "SELECT {TASK} FROM tasks
                     WHERE file = ?1 AND state = 'doing' AND owner != ?2 AND ts >= ?3
                     ORDER BY id LIMIT 1"
                ),
                params![file, author, now - self.claim_life()],
                to_task,
            )
            .optional()?)
    }

    // Permission requests.

    /// Note that the message `id` asks for permission to use `tool`.
    pub fn ask_approval(&self, id: i64, tool: &str, detail: &str) -> Result<()> {
        self.conn.execute(
            "INSERT OR IGNORE INTO approvals (message, tool, detail) VALUES (?1, ?2, ?3)",
            params![id, tool, detail],
        )?;
        self.bump()
    }

    /// Requests nobody has answered yet, the oldest first.
    pub fn approvals(&self) -> Result<Vec<Approval>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.id, m.author, m.board, a.tool, a.detail, m.ts
             FROM approvals a JOIN messages m ON m.id = a.message
             WHERE a.decision IS NULL AND m.ts >= ?1 ORDER BY m.id",
        )?;
        // A session waits ten minutes at most. An older request was answered
        // in its own terminal, or the session is gone.
        let rows = stmt.query_map([now_ms() - 600_000], |r| {
            Ok(Approval {
                id: r.get(0)?,
                author: r.get(1)?,
                board: r.get(2)?,
                tool: r.get(3)?,
                detail: r.get(4)?,
                ts: r.get(5)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Answer a request with "allow" or "deny". Only an open request can be
    /// answered, and only once. "expired" is for the session that gave up
    /// waiting.
    pub fn decide(&self, id: i64, decision: &str, reason: Option<&str>) -> Result<()> {
        if !matches!(decision, "allow" | "deny" | "expired") {
            return Err(format!("decision must be allow or deny, got {decision:?}").into());
        }
        let reason = reason.map(|r| r.chars().take(500).collect::<String>());
        let changed = self.conn.execute(
            "UPDATE approvals SET decision = ?2, reason = ?3
             WHERE message = ?1 AND decision IS NULL",
            params![id, decision, reason],
        )?;
        if changed == 0 {
            return Err(format!("request #{id} is not waiting for an answer").into());
        }
        self.handle(id)?;
        self.bump()
    }

    /// The answer to a request and the reason given, once there is one.
    pub fn decision(&self, id: i64) -> Result<Option<(String, Option<String>)>> {
        Ok(self
            .conn
            .query_row(
                "SELECT decision, reason FROM approvals
                 WHERE message = ?1 AND decision IS NOT NULL",
                [id],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?)
    }

    // Budgets and loops.

    /// Tokens an agent read and wrote, without what came from the cache.
    pub fn used(&self, author: &str) -> Result<i64> {
        Ok(self.conn.query_row(
            "SELECT COALESCE(SUM(fresh + written), 0) FROM usage WHERE author = ?1",
            [author],
            |r| r.get(0),
        )?)
    }

    /// Whether `author` is past its budget of `limit` tokens. Returns what it
    /// used, and the message that told the person if one was posted. Once the
    /// person answers that message or marks it done, the agent gets another
    /// `limit` tokens.
    pub fn over_budget(&self, author: &str, limit: i64) -> Result<Option<(i64, Option<i64>)>> {
        let used = self.used(author)?;
        let held: Option<(i64, Option<i64>)> = self
            .conn
            .query_row(
                "SELECT upto, message FROM budgets WHERE author = ?1",
                [author],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()?;
        let (upto, message) = held.unwrap_or((limit, None));
        if used <= upto {
            return Ok(None);
        }
        if let Some(id) = message {
            let released: bool = self.conn.query_row(
                "SELECT EXISTS (SELECT 1 FROM handled WHERE message = ?1)
                     OR EXISTS (SELECT 1 FROM messages WHERE parent = ?1 AND kind = 'human')",
                [id],
                |r| r.get(0),
            )?;
            if released {
                self.hold(author, used + limit, None)?;
                return Ok(None);
            }
        }
        Ok(Some((used, message)))
    }

    /// Note which message told the person that `author` is past its budget.
    pub fn flag_budget(&self, author: &str, limit: i64, message: i64) -> Result<()> {
        self.conn.execute(
            "INSERT INTO budgets (author, upto, message) VALUES (?1, ?2, ?3)
             ON CONFLICT (author) DO UPDATE SET message = excluded.message",
            params![author, limit, message],
        )?;
        Ok(())
    }

    /// True the first time it is asked about `what` for `author`, false after.
    pub fn once(&self, what: &str, author: &str) -> Result<bool> {
        Ok(self.conn.execute(
            "INSERT OR IGNORE INTO seen (file, author, ts) VALUES (?1, ?2, ?3)",
            params![what, author, now_ms()],
        )? > 0)
    }

    /// True at most once per `every` milliseconds for `what` and `author`.
    pub fn once_every(&self, what: &str, author: &str, every: i64) -> Result<bool> {
        Ok(self.conn.execute(
            "INSERT INTO seen (file, author, ts) VALUES (?1, ?2, ?3)
             ON CONFLICT (file, author) DO UPDATE SET ts = excluded.ts
             WHERE excluded.ts - seen.ts >= ?4",
            params![what, author, now_ms(), every],
        )? > 0)
    }

    /// Remember where an agent's budget ends and which message said so.
    fn hold(&self, author: &str, upto: i64, message: Option<i64>) -> Result<()> {
        self.conn.execute(
            "INSERT INTO budgets (author, upto, message) VALUES (?1, ?2, ?3)
             ON CONFLICT (author) DO UPDATE SET upto = excluded.upto, message = excluded.message",
            params![author, upto, message],
        )?;
        Ok(())
    }

    /// Count how many times in a row `author` ran `command` and it failed.
    /// A success, or a different command, starts the count again.
    pub fn repeat(&self, author: &str, command: &str, failed: bool) -> Result<i64> {
        if !failed {
            self.conn
                .execute("DELETE FROM repeats WHERE author = ?1", [author])?;
            return Ok(0);
        }
        Ok(self.conn.query_row(
            "INSERT INTO repeats (author, command, count) VALUES (?1, ?2, 1)
             ON CONFLICT (author) DO UPDATE SET
               count = CASE WHEN command = excluded.command THEN count + 1 ELSE 1 END,
               command = excluded.command
             RETURNING count",
            params![author, fnv1a(command) as i64],
            |r| r.get(0),
        )?)
    }

    // Search and summaries.

    /// Messages that contain every word of `words`, the best match first.
    pub fn search(&self, words: &str, board: Option<&str>, limit: i64) -> Result<Vec<Hit>> {
        // Each word is quoted, so nothing the caller types is read as search syntax.
        let query = words
            .split_whitespace()
            .map(|word| format!("\"{}\"", word.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" ");
        if query.is_empty() {
            return Err("nothing to search for".into());
        }
        let mut stmt = self.conn.prepare(
            "SELECT m.id, m.ts, strftime('%Y-%m-%d %H:%M:%S', m.ts / 1000, 'unixepoch'),
                    m.board, m.author, m.kind, m.recipient, m.parent, m.body,
                    snippet(messages_fts, 0, char(1), char(2), ' ... ', 18)
             FROM messages_fts JOIN messages m ON m.id = messages_fts.rowid
             WHERE messages_fts MATCH ?1 AND (?2 IS NULL OR m.board = ?2)
             ORDER BY rank, m.ts DESC LIMIT ?3",
        )?;
        let rows = stmt.query_map(params![query, board, limit.clamp(1, 200)], |r| {
            Ok(Hit {
                message: to_message(r)?,
                snippet: r.get(9)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// The agents that wrote since `since`, the latest first.
    pub fn agents(&self, since: i64) -> Result<Vec<Agent>> {
        let mut stmt = self.conn.prepare(
            "SELECT m.author, MAX(m.ts), COUNT(*),
                    (SELECT board || char(10) || body FROM messages b
                     WHERE b.author = m.author AND b.kind = 'agent'
                     ORDER BY b.ts DESC, b.id DESC LIMIT 1),
                    (SELECT COALESCE(SUM(fresh + written), 0) FROM usage u
                     WHERE u.author = m.author),
                    COALESCE((SELECT label FROM labels WHERE name = m.author), m.author),
                    EXISTS (SELECT 1 FROM messages w
                     WHERE w.author = m.author AND w.kind = 'agent' AND w.ts >= ?1
                       AND w.id NOT IN (SELECT message FROM handled)
                       AND (w.recipient = 'human'
                         OR w.recipient IN (SELECT author FROM messages WHERE kind = 'human'))
                       AND NOT EXISTS (SELECT 1 FROM messages n WHERE n.id > w.id AND (
                         (n.author = w.author AND n.recipient = w.recipient)
                         OR (n.author = w.recipient AND n.recipient = w.author)
                         OR (n.parent = w.id AND n.kind = 'human'))))
             FROM messages m WHERE m.kind = 'agent' AND m.ts >= ?1
             GROUP BY m.author ORDER BY MAX(m.ts) DESC LIMIT 500",
        )?;
        let rows = stmt.query_map([since], |r| {
            let last: String = r.get(3)?;
            let (board, body) = last.split_once('\n').unwrap_or(("", &last));
            Ok(Agent {
                id: r.get(0)?,
                ts: r.get(1)?,
                messages: r.get(2)?,
                board: board.to_string(),
                last: body
                    .lines()
                    .next()
                    .unwrap_or("")
                    .chars()
                    .take(200)
                    .collect(),
                tokens: r.get(4)?,
                label: r.get(5)?,
                waiting: r.get(6)?,
            })
        })?;
        Ok(rows.collect::<rusqlite::Result<_>>()?)
    }

    /// Everything about one agent: what it used, changed, started and holds.
    pub fn profile(&self, author: &str) -> Result<Profile> {
        let (fresh, cached, written) = self.conn.query_row(
            "SELECT COALESCE(SUM(fresh), 0), COALESCE(SUM(cached), 0), COALESCE(SUM(written), 0)
             FROM usage WHERE author = ?1",
            [author],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )?;
        let series = self
            .conn
            .prepare(
                "SELECT * FROM (
                   SELECT ts / 3600000 * 3600000 AS hour, SUM(fresh + written) FROM usage
                   WHERE author = ?1 AND ts > 0 GROUP BY hour ORDER BY hour DESC LIMIT 72)
                 ORDER BY hour",
            )?
            .query_map([author], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        let files = self
            .conn
            .prepare("SELECT file, ts FROM touches WHERE author = ?1 ORDER BY ts DESC LIMIT 50")?
            .query_map([author], |r| Ok((r.get(0)?, r.get(1)?)))?
            .collect::<rusqlite::Result<_>>()?;
        // A subagent answers the one that started it, so the same name comes
        // back further down. Each one counts where it first appears.
        let found: Vec<Child> = self
            .conn
            .prepare(
                "WITH RECURSIVE kids(id, parent, depth) AS (
                   SELECT DISTINCT recipient, author, 1 FROM messages
                   WHERE author = ?1 AND recipient LIKE 'subagent-%'
                   UNION
                   SELECT DISTINCT m.recipient, m.author, kids.depth + 1
                   FROM messages m JOIN kids ON m.author = kids.id
                   WHERE m.recipient LIKE 'subagent-%' AND kids.depth < 4)
                 SELECT id, parent, MIN(depth),
                   (SELECT COALESCE(SUM(fresh + written), 0) FROM usage WHERE author = kids.id),
                   (SELECT COUNT(*) FROM messages WHERE author = kids.id)
                 FROM kids WHERE id != ?1 GROUP BY id ORDER BY 4 DESC, id LIMIT 200",
            )?
            .query_map([author], |r| {
                Ok(Child {
                    id: r.get(0)?,
                    parent: r.get(1)?,
                    depth: r.get(2)?,
                    tokens: r.get(3)?,
                    messages: r.get(4)?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?;
        // As a tree: each one right under the one that started it.
        let mut children = Vec::with_capacity(found.len());
        let mut next = vec![author.to_string()];
        let mut left = found;
        while let Some(parent) = next.pop() {
            let (mine, rest): (Vec<Child>, Vec<Child>) =
                left.into_iter().partition(|c| c.parent == parent);
            left = rest;
            next.extend(mine.iter().map(|c| c.id.clone()));
            let at = children
                .iter()
                .position(|c: &Child| c.id == parent)
                .map_or(children.len(), |i| i + 1);
            children.splice(at..at, mine);
        }
        let tasks = self
            .conn
            .prepare(&format!(
                "SELECT {TASK} FROM tasks WHERE owner = ?1 AND state = 'doing' ORDER BY id"
            ))?
            .query_map([author], to_task)?
            .collect::<rusqlite::Result<_>>()?;
        Ok(Profile {
            fresh,
            cached,
            written,
            series,
            files,
            children,
            tasks,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewMessage;

    fn say(s: &Store, author: &str, to: Option<&str>, body: &str) -> i64 {
        s.post(NewMessage {
            author: author.into(),
            to: to.map(String::from),
            body: body.into(),
            ..Default::default()
        })
        .unwrap()
        .id
    }

    #[test]
    fn a_star_stands_for_anything() {
        assert!(glob("migrations/*", "migrations/0042_tokens.sql"));
        assert!(glob("*.lock", "Cargo.lock"));
        assert!(glob("src/*/secret.rs", "src/a/b/secret.rs"));
        assert!(glob(".env*", ".env.local"));
        assert!(glob("*", "anything/at/all"));
        assert!(glob("Cargo.toml", "Cargo.toml"));
        assert!(!glob("Cargo.toml", "Cargo.toml.bak"));
        assert!(!glob("migrations/*", "src/migrations.rs"));
        assert!(!glob("*.lock", "lock.rs"));
        assert!(!glob("a*b*c", "acb"));
    }

    #[test]
    fn guards_are_kept_per_folder() {
        let s = Store::in_memory().unwrap();
        s.set_check("/work/shop", Some("cargo  test")).unwrap();
        assert_eq!(
            s.check("/work/shop").unwrap().as_deref(),
            Some("cargo test")
        );
        assert_eq!(s.check("/work/blog").unwrap(), None);
        s.set_check("/work/shop", None).unwrap();
        assert_eq!(s.check("/work/shop").unwrap(), None);

        s.protect("/work/shop", "migrations/*").unwrap();
        s.protect("/work/shop", "migrations/*").unwrap();
        assert_eq!(s.protected("/work/shop").unwrap(), ["migrations/*"]);
        s.add_rule("/work/shop", "block", "git push --force", "")
            .unwrap();
        s.add_rule("/work/shop", "after", "*.rs", "cargo check")
            .unwrap();
        s.add_rule("/work/shop", "after", "*.rs", "cargo clippy")
            .unwrap();
        assert_eq!(
            s.rules("/work/shop", "block").unwrap()[0].0,
            "git push --force"
        );
        assert_eq!(
            s.rules("/work/shop", "after").unwrap(),
            [("*.rs".to_string(), "cargo clippy".to_string())]
        );
        assert!(s.drop_rule("/work/shop", "after", "*.rs").unwrap());
        assert!(!s.drop_rule("/work/shop", "after", "*.rs").unwrap());
        assert!(s.unprotect("/work/shop", "migrations/*").unwrap());
        assert!(!s.unprotect("/work/shop", "migrations/*").unwrap());
    }

    #[test]
    fn the_first_version_of_a_file_is_the_one_kept() {
        let s = Store::in_memory().unwrap();
        let day = CLAIM_LIFE_MS;
        assert!(
            s.snapshot("/a.rs", "scout", Some(b"one"), 20 * day, false)
                .unwrap()
        );
        assert!(
            !s.snapshot("/a.rs", "scout", Some(b"two"), 20 * day + 1, false)
                .unwrap()
        );
        // A file that did not exist is remembered as such.
        s.snapshot("/new.rs", "scout", None, 20 * day + 2, false)
            .unwrap();
        let kept = s.snapshots(None, Some("scout"), 0).unwrap();
        assert_eq!(kept.len(), 2);
        assert_eq!(kept[0].body, None);
        assert_eq!(kept[1].body.as_deref(), Some(&b"one"[..]));
        assert!(
            s.snapshot("/a.rs", "scout", Some(b"two"), 20 * day + 3, true)
                .unwrap()
        );
        assert_eq!(
            s.snapshots(Some("/a.rs"), None, 0).unwrap()[0]
                .body
                .as_deref(),
            Some(&b"two"[..])
        );
        // Old ones go when a new one is stored.
        s.snapshot("/b.rs", "probe", Some(b"x"), 40 * day, false)
            .unwrap();
        assert_eq!(s.snapshots(None, None, 0).unwrap().len(), 1);
        assert_eq!(
            (
                s.mark("read:/t", "scout").unwrap(),
                s.set_mark("read:/t", "scout", 7).unwrap()
            ),
            (0, ())
        );
        assert_eq!(s.mark("read:/t", "scout").unwrap(), 7);
    }

    #[test]
    fn notes_reach_their_project_and_every_project() {
        let s = Store::in_memory().unwrap();
        let shop = s.remember("shop", "  we use pnpm,\n never npm ").unwrap();
        s.remember("*", "write tests first").unwrap();
        s.remember("blog", "posts live in content/").unwrap();
        let got = s.notes(Some("shop")).unwrap();
        assert_eq!(got.len(), 2);
        assert_eq!(got[0].body, "we use pnpm, never npm");
        assert_eq!(s.notes(None).unwrap().len(), 3);
        assert!(s.forget(shop).unwrap());
        assert!(!s.forget(shop).unwrap());
        assert!(s.remember("shop", "   ").is_err());
    }

    #[test]
    fn a_task_has_one_owner_at_a_time() {
        let s = Store::in_memory().unwrap();
        let task = s.add_task("shop", "Fix the checkout total").unwrap();
        assert_eq!(task.state, "todo");
        // By title, whatever the case, or by id.
        let Claim::Yours(mine) = s
            .claim("fix the checkout total", "scout", "shop", None, 1000)
            .unwrap()
        else {
            panic!("an open task can be claimed")
        };
        assert_eq!((mine.id, mine.owner.as_deref()), (task.id, Some("scout")));
        let again = s
            .claim(&format!("#{}", task.id), "probe", "shop", None, 2000)
            .unwrap();
        assert!(matches!(again, Claim::Taken(t) if t.owner.as_deref() == Some("scout")));
        // The owner can claim again, which keeps the claim alive.
        assert!(matches!(
            s.claim("1", "scout", "shop", None, 3000).unwrap(),
            Claim::Yours(_)
        ));
        // A claim nobody touched for a day is up for grabs.
        let later = 3000 + CLAIM_LIFE_MS + 1;
        assert!(matches!(
            s.claim("1", "probe", "shop", None, later).unwrap(),
            Claim::Yours(_)
        ));
        // Done tasks stay done.
        s.move_task(task.id, "done", None).unwrap();
        assert!(matches!(
            s.claim("1", "scout", "shop", None, later).unwrap(),
            Claim::Taken(_)
        ));
        assert!(s.move_task(99, "done", None).is_err());
        assert!(s.move_task(task.id, "gone", None).is_err());
    }

    #[test]
    fn a_claim_lapses_unless_its_owner_keeps_working() {
        let s = Store::in_memory().unwrap();
        s.set_setting("claim_life", 2 * 3_600_000).unwrap();
        let hour = 3_600_000;
        let now = now_ms();
        let first = s.add_task("shop", "Fix the checkout total").unwrap().id;
        let second = s.add_task("shop", "Write the receipt test").unwrap().id;
        s.claim("1", "scout", "shop", None, now).unwrap();
        s.claim("2", "probe", "shop", None, now).unwrap();
        // Everything is taken: a third agent is told to stand by.
        assert!(matches!(
            s.claim("1", "late", "shop", None, now).unwrap(),
            Claim::Taken(_)
        ));
        assert!(s.next_up("shop").unwrap().contains("Stand by"));
        // Three hours on, scout is still at work and probe went quiet.
        s.keep_alive("scout", now + 2 * hour).unwrap();
        assert_eq!(s.lapse(now + 3 * hour).unwrap(), 1);
        assert_eq!(s.task(first).unwrap().owner.as_deref(), Some("scout"));
        let freed = s.task(second).unwrap();
        assert_eq!((freed.state.as_str(), freed.owner), ("todo", None));
        let next = s.next_up("shop").unwrap();
        assert!(next.contains("#2 Write the receipt test") && !next.contains("Stand by"));
        assert!(matches!(
            s.claim("2", "late", "shop", None, now + 3 * hour).unwrap(),
            Claim::Yours(_)
        ));
    }

    #[test]
    fn a_claim_on_a_file_is_seen_by_others_only() {
        let s = Store::in_memory().unwrap();
        let file = Some("/work/src/a.rs");
        s.claim("src/a.rs", "scout", "shop", file, 1000).unwrap();
        assert!(
            s.claimed_by_other("/work/src/a.rs", "scout", 2000)
                .unwrap()
                .is_none()
        );
        let held = s
            .claimed_by_other("/work/src/a.rs", "probe", 2000)
            .unwrap()
            .unwrap();
        assert_eq!(held.owner.as_deref(), Some("scout"));
        // Letting go frees the file.
        s.move_task(held.id, "todo", None).unwrap();
        assert!(
            s.claimed_by_other("/work/src/a.rs", "probe", 2000)
                .unwrap()
                .is_none()
        );
        assert_eq!(s.task(held.id).unwrap().owner, None);
    }

    #[test]
    fn a_request_is_answered_once() {
        let s = Store::in_memory().unwrap();
        let id = say(
            &s,
            "scout",
            Some("human"),
            "Needs you: may I run cargo publish?",
        );
        s.ask_approval(id, "Bash", "cargo publish").unwrap();
        assert_eq!(s.approvals().unwrap()[0].detail, "cargo publish");
        assert_eq!(s.decision(id).unwrap(), None);
        assert!(s.decide(id, "maybe", None).is_err());
        s.decide(id, "deny", Some("not on a Friday")).unwrap();
        assert_eq!(
            s.decision(id).unwrap(),
            Some(("deny".into(), Some("not on a Friday".into())))
        );
        assert!(s.approvals().unwrap().is_empty());
        // The answer stands, and a message that asked for nothing has none.
        assert!(s.decide(id, "allow", None).is_err());
        assert!(s.decide(id + 1, "allow", None).is_err());
    }

    #[test]
    fn a_budget_holds_until_the_person_lets_go() {
        let s = Store::in_memory().unwrap();
        s.add_usage("m1", "scout", 600, 9000, 300, 0).unwrap();
        assert_eq!(s.over_budget("scout", 1000).unwrap(), None);
        s.add_usage("m2", "scout", 200, 0, 0, 0).unwrap();
        assert_eq!(s.over_budget("scout", 1000).unwrap(), Some((1100, None)));
        let id = say(&s, "scout", Some("human"), "Needs you: I passed my budget.");
        s.flag_budget("scout", 1000, id).unwrap();
        assert!(s.once("claim:1:/a.rs", "scout").unwrap());
        assert!(!s.once("claim:1:/a.rs", "scout").unwrap());
        assert!(s.once_every("recount", "scout", 60_000).unwrap());
        assert!(!s.once_every("recount", "scout", 60_000).unwrap());
        assert!(s.once_every("recount", "scout", 0).unwrap());
        assert_eq!(
            s.over_budget("scout", 1000).unwrap(),
            Some((1100, Some(id)))
        );
        s.handle(id).unwrap();
        // Another full budget from here.
        assert_eq!(s.over_budget("scout", 1000).unwrap(), None);
        s.add_usage("m3", "scout", 999, 0, 0, 0).unwrap();
        assert_eq!(s.over_budget("scout", 1000).unwrap(), None);
        s.add_usage("m4", "scout", 2, 0, 0, 0).unwrap();
        assert_eq!(s.over_budget("scout", 1000).unwrap(), Some((2101, None)));
    }

    #[test]
    fn only_the_same_failure_in_a_row_counts() {
        let s = Store::in_memory().unwrap();
        assert_eq!(s.repeat("scout", "cargo test", true).unwrap(), 1);
        assert_eq!(s.repeat("scout", "cargo test", true).unwrap(), 2);
        assert_eq!(s.repeat("probe", "cargo test", true).unwrap(), 1);
        assert_eq!(s.repeat("scout", "cargo build", true).unwrap(), 1);
        assert_eq!(s.repeat("scout", "cargo build", true).unwrap(), 2);
        assert_eq!(s.repeat("scout", "cargo build", false).unwrap(), 0);
        assert_eq!(s.repeat("scout", "cargo build", true).unwrap(), 1);
    }

    #[test]
    fn search_finds_every_word_and_ignores_syntax() {
        let s = Store::in_memory().unwrap();
        say(
            &s,
            "scout",
            None,
            "The leak is in grader three, in the retry loop.",
        );
        say(&s, "probe", None, "Grader two is clean. No leak there.");
        say(&s, "probe", None, "Unrelated note about the build cache.");
        let hits = s.search("leak grader", None, 10).unwrap();
        assert_eq!(hits.len(), 2);
        assert!(hits[0].snippet.contains(MARK.0));
        assert_eq!(s.search("retry leak", None, 10).unwrap().len(), 1);
        // Quotes, stars and operators are searched for as written.
        assert!(s.search("\"leak* OR (", None, 10).unwrap().is_empty());
        assert!(s.search("AND", None, 10).unwrap().is_empty());
        assert!(s.search("   ", None, 10).is_err());
        assert_eq!(s.search("leak", Some("elsewhere"), 10).unwrap().len(), 0);
    }

    #[test]
    fn an_agent_at_a_glance() {
        let s = Store::in_memory().unwrap();
        say(&s, "human", Some("scout"), "Find the leak.");
        say(&s, "scout", Some("subagent-1"), "Check grader three.");
        say(
            &s,
            "subagent-1",
            Some("scout"),
            "It leaks in the retry loop.",
        );
        say(
            &s,
            "scout",
            Some("human"),
            "Found it. Shall I fix it?\nDetails follow.",
        );
        s.add_usage("m1", "scout", 100, 0, 20, 7_200_000).unwrap();
        s.add_usage("m2", "subagent-1", 40, 0, 2, 7_300_000)
            .unwrap();
        s.touch("/work/a.rs", "scout", 5000, 0, true).unwrap();

        let agents = s.agents(0).unwrap();
        let scout = agents.iter().find(|a| a.id == "scout").unwrap();
        assert_eq!(scout.last, "Found it. Shall I fix it?");
        assert_eq!((scout.tokens, scout.waiting), (120, true));
        assert!(
            !agents
                .iter()
                .find(|a| a.id == "subagent-1")
                .unwrap()
                .waiting
        );

        let page = s.profile("scout").unwrap();
        assert_eq!(page.series, [(7_200_000, 120)]);
        assert_eq!(page.files, [("/work/a.rs".to_string(), 5000)]);
        assert_eq!(page.children.len(), 1);
        assert_eq!(
            (page.children[0].id.as_str(), page.children[0].tokens),
            ("subagent-1", 42)
        );

        // A subagent of a subagent sits under it, and answers do not loop back.
        say(&s, "scout", Some("subagent-9"), "Write the test.");
        say(
            &s,
            "subagent-1",
            Some("subagent-2"),
            "Check the tax module.",
        );
        say(&s, "subagent-2", Some("subagent-1"), "It rounds per line.");
        let tree: Vec<(String, i64)> = s
            .profile("scout")
            .unwrap()
            .children
            .into_iter()
            .map(|c| (c.id, c.depth))
            .collect();
        let want = [("subagent-1", 1), ("subagent-2", 2), ("subagent-9", 1)];
        assert_eq!(tree, want.map(|(id, depth)| (id.to_string(), depth)));
    }
}
