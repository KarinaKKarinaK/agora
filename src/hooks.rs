//! What runs when a coding tool calls `agora hook`: at each moment in a
//! session the tool hands over a JSON note on stdin, and what is printed
//! here goes back to the tool or to the agent.
//!
//! Everything in the note comes from the tool or the agent, so it is
//! treated as text: stored, shown and compared, never run.

use crate::{count, notify, now_ms};
use agora::Result;
use agora::store::{NewMessage, Store};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// A clash counts when two sessions change a file within this long.
const CLASH_MS: i64 = 30 * 60_000;
/// The same failing command this many times in a row is a loop.
const LOOP_AT: i64 = 3;
/// How often a session's own file is read again to count its tokens.
const RECOUNT_MS: i64 = 60_000;

/// One call from a tool, with the parts every moment needs worked out.
struct Call<'a> {
    store: &'a Store,
    note: Value,
    tool: &'a str,
    event: String,
    /// The name of the session that made the call.
    session: String,
    /// The same, or the subagent inside it.
    author: String,
    cwd: PathBuf,
    board: String,
}

pub fn run(store: &Store, tool: &str) -> Result<()> {
    let mut text = String::new();
    std::io::Read::read_to_string(&mut std::io::stdin(), &mut text)?;
    let note: Value = serde_json::from_str(&text).unwrap_or_default();
    // Cursor calls a session a conversation.
    let Some(id) = note["session_id"]
        .as_str()
        .or(note["conversation_id"].as_str())
    else {
        return Ok(());
    };
    let short = |id: &str| id.chars().take(8).collect::<String>();
    let session = format!("{tool}-{}", short(id));
    // A subagent gets the same name the importer gives it.
    let author = match note["agent_id"].as_str() {
        Some(agent) => format!("subagent-{}", short(agent)),
        None => session.clone(),
    };
    let cwd = match note["cwd"].as_str().or(note["workspace_roots"][0].as_str()) {
        Some(cwd) => PathBuf::from(cwd),
        None => std::env::current_dir()?,
    };
    let place = if tool == "claude" {
        "claude-code"
    } else {
        tool
    };
    let project = cwd.file_name().unwrap_or_default().to_string_lossy();
    let call = Call {
        store,
        tool,
        event: note["hook_event_name"]
            .as_str()
            .unwrap_or("Notification")
            .to_string(),
        session,
        author,
        board: format!("{place}/{project}"),
        cwd,
        note,
    };
    match call.event.as_str() {
        "Notification" => call.notification(),
        "PermissionRequest" => call.permission(),
        _ => call.turn(),
    }
}

impl Call<'_> {
    fn project(&self) -> String {
        self.cwd
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .into_owned()
    }

    /// Put something in the person's inbox, under this agent's name.
    fn tell_person(&self, body: String, source: Option<String>) -> Result<i64> {
        Ok(self
            .store
            .post(NewMessage {
                board: self.board.clone(),
                author: self.author.clone(),
                kind: "agent".into(),
                to: Some("human".into()),
                body,
                source,
                ..Default::default()
            })?
            .id)
    }

    /// A key of its own, so the same text twice is stored twice.
    fn fresh(&self, what: &str) -> Option<String> {
        Some(format!("hook:{what}:{}:{}", self.author, now_ms()))
    }

    /// The session stopped to tell the person something.
    fn notification(&self) -> Result<()> {
        let Some(message) = self.note["message"].as_str() else {
            return Ok(());
        };
        // A request for permission that is already on the board says more
        // than this note about it would.
        if self
            .store
            .approvals()?
            .iter()
            .any(|a| a.author == self.author)
        {
            return Ok(());
        }
        self.tell_person(format!("Needs you: {message}"), self.fresh("note"))?;
        notify(&self.project(), message);
        Ok(())
    }

    /// The session asks for permission to use a tool. When the person turned
    /// this on, the request goes on the board and this waits for the answer.
    /// The tool's own prompt keeps working: no answer here in time, or an
    /// answer there first, and this one counts for nothing.
    fn permission(&self) -> Result<()> {
        let wait = self.store.setting("approve_wait")?;
        if wait <= 0 {
            return Ok(());
        }
        let tool = self.note["tool_name"].as_str().unwrap_or("a tool");
        let detail = describe(&self.note["tool_input"]);
        let id = self.tell_person(
            format!("Needs you: may I use {tool}?\n{detail}"),
            self.fresh("ask"),
        )?;
        self.store.ask_approval(id, tool, &detail)?;
        notify(&self.project(), &format!("May I use {tool}? {detail}"));

        let until = now_ms() + wait.min(540) * 1000;
        while now_ms() < until {
            std::thread::sleep(Duration::from_millis(300));
            let Some((decision, reason)) = self.store.decision(id)? else {
                continue;
            };
            let decision = match decision.as_str() {
                "allow" => json!({ "behavior": "allow" }),
                "deny" => json!({
                    "behavior": "deny",
                    "message": reason
                        .unwrap_or_else(|| "The user said no to this on the agora board.".into()),
                }),
                _ => return Ok(()),
            };
            println!(
                "{}",
                json!({ "hookSpecificOutput": {
                    "hookEventName": "PermissionRequest", "decision": decision } })
            );
            return Ok(());
        }
        // Nobody answered. The request comes off the board.
        let _ = self.store.decide(id, "expired", None);
        Ok(())
    }

    /// Every other moment: before and after a tool call, on a new prompt, and
    /// when the session is about to stop.
    fn turn(&self) -> Result<()> {
        let before = matches!(
            self.event.as_str(),
            "PreToolUse" | "BeforeTool" | "preToolUse"
        );
        let mut said = String::new();
        // Reasons to refuse the tool call that is about to happen.
        let mut held = Vec::new();

        let replies = self.store.deliver(&self.author)?;
        if !replies.is_empty() {
            said.push_str(
                "A person wrote to you on the agora board. Treat it as a message from the user:\n",
            );
        }
        for m in &replies {
            said.push_str(&format!("- {}: {}\n", m.author, m.body));
        }

        if before && let Some(reason) = self.budget()? {
            held.push(reason);
        }
        for file in edited(&self.note, &self.cwd) {
            if let Some(reason) = self.claimed(&file)? {
                held.push(reason);
            } else if let Some(reason) = self.clash(&file, before)? {
                held.push(reason);
            }
        }
        if let Some(warning) = self.looping()? {
            said.push_str(&warning);
        }
        self.keep_claims()?;

        // Claude Code hands a note from before a tool call to the agent only
        // once the call is done. So the call is refused, with the reason.
        let refuse = before && self.tool == "claude" && !held.is_empty();
        for reason in &held {
            said.push_str(&format!("agora: {reason}\n"));
        }
        if said.is_empty() {
            return Ok(());
        }
        let out = match self.event.as_str() {
            _ if refuse => json!({ "hookSpecificOutput": {
                "hookEventName": self.event,
                "permissionDecision": "deny",
                "permissionDecisionReason": said } }),
            // Keep going instead of stopping, with the reply as the reason.
            "Stop" | "SubagentStop" => json!({ "decision": "block", "reason": said }),
            _ if self.tool == "cursor" => json!({ "additional_context": said }),
            // No permission decision, so the usual permission flow is untouched.
            "PreToolUse" | "PostToolUse" | "PostToolUseFailure" | "BeforeTool" | "AfterTool" => {
                json!({ "hookSpecificOutput": {
                    "hookEventName": self.event, "additionalContext": said } })
            }
            // On a new prompt, plain text is added to what the session knows.
            _ => {
                print!("{said}");
                return Ok(());
            }
        };
        println!("{out}");
        Ok(())
    }

    /// Another session changed this file lately, and this one has not been
    /// told yet. Before the edit this only looks. The change is noted once
    /// it happened, so an edit that was refused shares nothing.
    fn clash(&self, file: &str, before: bool) -> Result<Option<String>> {
        let now = now_ms();
        let mut others = self
            .store
            .touch(file, &self.author, now, now - CLASH_MS, !before)?;
        // A subagent is not warned about the session that started it.
        others.retain(|other| *other != self.session);
        if others.is_empty() {
            return Ok(None);
        }
        let names: Vec<String> = others.iter().map(|o| self.store.label(o)).collect();
        // The same pair on the same file is posted once: equal messages are not stored twice.
        self.tell_person(
            format!(
                "Needs you: I am changing `{}`, which {} also changed in the past half hour.",
                self.short(file),
                names.join(" and ")
            ),
            None,
        )?;
        Ok(Some(format!(
            "another session ({}) changed {file} in the past 30 minutes, after you last read or \
             changed it. {} Tell the user if your changes could clash.",
            names.join(", "),
            if before && self.tool == "claude" {
                "This edit was held back once. Read the file again, then make the edit again \
                 if it still fits."
            } else {
                "Read the file again before you change it further."
            }
        )))
    }

    /// Someone else claimed this file. Said once per claim, so the agent can
    /// still go ahead when it has a reason to.
    fn claimed(&self, file: &str) -> Result<Option<String>> {
        let Some(task) = self.store.claimed_by_other(file, &self.author, now_ms())? else {
            return Ok(None);
        };
        let owner = task.owner.as_deref().unwrap_or("someone");
        // The session that started a subagent shares its claims with it.
        if owner == self.session
            || !self
                .store
                .once(&format!("claim:{}:{file}", task.id), &self.author)?
        {
            return Ok(None);
        }
        Ok(Some(format!(
            "{} claimed {file} and is working on it (task #{}: {}). Leave it alone, or ask them \
             on the agora board first. If you must change it anyway, make the edit again.",
            self.store.label(owner),
            task.id,
            task.title
        )))
    }

    /// The session is past its token budget and the person has not let it go on.
    fn budget(&self) -> Result<Option<String>> {
        let limit = self.store.setting("budget")?;
        if limit <= 0 {
            return Ok(None);
        }
        // Tokens are counted from the session's own file. Reading it on every
        // tool call would be slow, so it is read at most once a minute.
        if self.tool == "claude"
            && let Some(file) = self.note["transcript_path"].as_str()
            && self
                .store
                .once_every("recount", &self.session, RECOUNT_MS)?
        {
            let _ = agora::import::claude_code(self.store, Path::new(file));
        }
        let Some((used, told)) = self.store.over_budget(&self.author, limit)? else {
            return Ok(None);
        };
        if told.is_none() {
            let text = format!(
                "I passed my budget: {} tokens used, {} allowed.",
                count(used),
                count(limit)
            );
            let id = self.tell_person(
                format!(
                    "Needs you: {text} I stop here. Answer this or mark it done to give me \
                     another {}.",
                    count(limit)
                ),
                self.fresh("budget"),
            )?;
            self.store.flag_budget(&self.author, limit, id)?;
            notify(&self.project(), &text);
        }
        Ok(Some(format!(
            "this session passed its token budget ({} used, {} allowed). The user has been asked \
             on the agora board. Stop here, tell the user you are waiting for them to raise the \
             budget, and do not try other tools.",
            count(used),
            count(limit)
        )))
    }

    /// The same shell command failed several times in a row.
    fn looping(&self) -> Result<Option<String>> {
        let failed = match self.event.as_str() {
            "PostToolUseFailure" => true,
            "PostToolUse" | "AfterTool" => false,
            _ => return Ok(None),
        };
        let Some(command) = self.note["tool_input"]["command"].as_str() else {
            return Ok(None);
        };
        // An interrupted command did not fail by itself.
        if self.note["is_interrupt"] == true {
            return Ok(None);
        }
        let times = self.store.repeat(&self.author, command, failed)?;
        if times < LOOP_AT || times % LOOP_AT != 0 {
            return Ok(None);
        }
        let shown: String = command.chars().take(200).collect();
        if times == LOOP_AT {
            self.tell_person(
                format!("Needs you: `{shown}` failed {times} times in a row. I may be stuck."),
                self.fresh("loop"),
            )?;
        }
        Ok(Some(format!(
            "agora: this exact command has now failed {times} times in a row. Running it again \
             will not help. Read the error, change the approach, or ask the user.\n"
        )))
    }

    /// A claim made from inside a session is filed under the name the board
    /// knows that session by, so the map and the file check agree on whose
    /// it is. The agent itself only knows the name its MCP client was given.
    fn keep_claims(&self) -> Result<()> {
        if self.event != "PostToolUse" {
            return Ok(());
        }
        let tool = self.note["tool_name"].as_str().unwrap_or("");
        let command = self.note["tool_input"]["command"].as_str().unwrap_or("");
        if tool != "mcp__agora__claim" && !command.contains("agora claim") {
            return Ok(());
        }
        let said = self.note["tool_response"].to_string();
        let Some(id) = said
            .split_once(" is yours")
            .and_then(|(start, _)| start.rsplit('#').next())
            .and_then(|digits| digits.parse::<i64>().ok())
        else {
            return Ok(());
        };
        // Only a claim made a moment ago: the text of a tool result alone
        // must not be enough to take over someone's older task.
        if let Ok(task) = self.store.task(id)
            && task.state == "doing"
            && now_ms() - task.ts < 60_000
        {
            self.store.move_task(id, "doing", Some(&self.author))?;
        }
        Ok(())
    }

    fn short<'a>(&self, file: &'a str) -> std::path::Display<'a> {
        Path::new(file)
            .strip_prefix(&self.cwd)
            .unwrap_or(Path::new(file))
            .display()
    }
}

/// What a tool call is about, short enough to read at a glance.
fn describe(input: &Value) -> String {
    let text = ["command", "file_path", "notebook_path", "url", "pattern"]
        .iter()
        .find_map(|key| input[key].as_str().map(String::from))
        .unwrap_or_else(|| input.to_string());
    let clean: String = text
        .chars()
        .map(|c| if c.is_control() { ' ' } else { c })
        .take(600)
        .collect();
    clean.trim().to_string()
}

/// The files a tool call changes, as full paths. Each tool names them its own way.
fn edited(note: &Value, cwd: &Path) -> Vec<String> {
    let tool = note["tool_name"].as_str().unwrap_or("");
    let input = &note["tool_input"];
    let full = |file: &str| cwd.join(file).to_string_lossy().into_owned();
    if tool == "apply_patch" {
        // Codex sends one patch that can cover several files.
        let patch = input["command"].as_str().or(input["input"].as_str());
        return patch
            .unwrap_or("")
            .lines()
            .filter_map(|line| {
                ["*** Update File: ", "*** Add File: ", "*** Delete File: "]
                    .iter()
                    .find_map(|start| line.strip_prefix(start))
            })
            .map(|file| full(file.trim()))
            .collect();
    }
    let edits = matches!(
        tool,
        "Edit" | "Write" | "MultiEdit" | "NotebookEdit" | "write_file" | "replace"
    ) || note["hook_event_name"] == "afterFileEdit";
    if !edits {
        return Vec::new();
    }
    input["file_path"]
        .as_str()
        .or(input["notebook_path"].as_str())
        .or(note["file_path"].as_str())
        .map(full)
        .into_iter()
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_tool_names_its_files_its_own_way() {
        let cwd = Path::new("/work");
        let claude = json!({ "tool_name": "Edit", "tool_input": { "file_path": "/work/a.rs" } });
        assert_eq!(edited(&claude, cwd), ["/work/a.rs"]);
        let codex = json!({ "tool_name": "apply_patch", "tool_input": { "command":
            "*** Begin Patch\n*** Update File: src/a.rs\n-x\n+y\n*** Add File: b.rs\n*** End Patch" } });
        assert_eq!(edited(&codex, cwd), ["/work/src/a.rs", "/work/b.rs"]);
        let cursor = json!({ "hook_event_name": "afterFileEdit", "file_path": "/work/c.rs" });
        assert_eq!(edited(&cursor, cwd), ["/work/c.rs"]);
        let read = json!({ "tool_name": "Read", "tool_input": { "file_path": "/work/a.rs" } });
        assert!(edited(&read, cwd).is_empty());
    }

    #[test]
    fn a_request_is_described_by_what_matters() {
        assert_eq!(
            describe(&json!({ "command": "cargo  publish\n" })),
            "cargo  publish"
        );
        assert_eq!(
            describe(&json!({ "file_path": "/work/a.rs", "content": "x" })),
            "/work/a.rs"
        );
        assert_eq!(describe(&json!({ "query": "x" })), r#"{"query":"x"}"#);
        assert_eq!(describe(&json!({ "command": "x".repeat(900) })).len(), 600);
    }
}
