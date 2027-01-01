//! What runs when a coding tool calls `vespol hook`: at each moment in a
//! session the tool hands over a JSON note on stdin, and what is printed
//! here goes back to the tool or to the agent.
//!
//! Everything in the note comes from the tool or the agent, so it is
//! treated as text: stored, shown and compared, never run.

use crate::{count, notify, now_ms};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::Duration;
use vespol::Result;
use vespol::store::{NewMessage, Store};
use vespol::trace::guard_name;
use vespol::work::glob;

/// A clash counts when two sessions change a file within this long.
const CLASH_MS: i64 = 30 * 60_000;
/// The same failing command this many times in a row is a loop.
const LOOP_AT: i64 = 3;
/// A failing check sends the agent back to work this many times, then the
/// person is told.
const CHECK_TRIES: i64 = 3;
/// A check that runs longer than this counts as failed.
const CHECK_TIMEOUT: Duration = Duration::from_secs(300);
/// A command run after an edit gets this long.
const AFTER_TIMEOUT: Duration = Duration::from_secs(60);
/// Files larger than this are not kept for undo.
const KEEP_BYTES: u64 = 1 << 20;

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

    /// Note that a guard rail stepped in, so `vespol unused` can tell the
    /// ones that do something from the ones that never did.
    fn fired(&self, kind: &str, folder: &str, pattern: &str) {
        let now = now_ms();
        let _ = self.store.add_event(
            &format!("guard:{kind}:{}:{now}", self.author),
            &self.session,
            &self.author,
            "guard",
            &guard_name(kind, folder, pattern),
            now,
        );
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
                        .unwrap_or_else(|| "The user said no to this on the vespol board.".into()),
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
                "A person wrote to you on the vespol board. Treat it as a message from the user:\n",
            );
        }
        for m in &replies {
            said.push_str(&format!("- {}: {}\n", m.author, m.body));
        }

        if before && let Some(reason) = self.budget()? {
            held.push(reason);
        }
        if before && let Some(reason) = self.shield()? {
            held.push(reason);
        }
        // Last of the three, so a call that is refused anyway is not counted.
        if before
            && held.is_empty()
            && let Some(reason) = self.spawn_limit()?
        {
            held.push(reason);
        }
        for file in edited(&self.note, &self.cwd) {
            if let Some(reason) = self.protected(&file)? {
                // Refused every time, not once: the person said hands off.
                held.push(reason);
                continue;
            }
            if before {
                self.keep(&file)?;
            }
            if let Some(reason) = self.claimed(&file)? {
                held.push(reason);
            } else if let Some(reason) = self.clash(&file, before)? {
                held.push(reason);
            }
        }
        if let Some(failing) = self.after()? {
            said.push_str(&failing);
        }
        if let Some(failing) = self.check()? {
            said.push_str(&failing);
        }
        if let Some(warning) = self.looping()? {
            said.push_str(&warning);
        }
        self.keep_claims()?;
        // A session that is still working keeps what it claimed. One that
        // went quiet loses it after the claim life, so nobody waits on it.
        if matches!(self.event.as_str(), "PostToolUse" | "AfterTool") {
            let now = now_ms();
            self.store.keep_alive(&self.author, now)?;
            self.store.keep_alive(&self.session, now)?;
        }

        // Claude Code hands a note from before a tool call to the agent only
        // once the call is done. So the call is refused, with the reason.
        let refuse = before && self.tool == "claude" && !held.is_empty();
        // Every reason is one the person may wave through: ask them.
        let ask = refuse && held.iter().all(|r| r.starts_with(ASK));
        for reason in &held {
            said.push_str(&format!("vespol: {}\n", reason.trim_start_matches(ASK)));
        }
        if said.is_empty() {
            return Ok(());
        }
        let out = match self.event.as_str() {
            _ if ask => json!({ "hookSpecificOutput": {
                "hookEventName": self.event,
                "permissionDecision": "ask",
                "permissionDecisionReason": said } }),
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
             on the vespol board first. If you must change it anyway, make the edit again.",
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
        // Tokens are counted from the session's own file. Only what was
        // added since the last call is read, so this is cheap enough to do
        // before every tool call and the count is never stale.
        if self.tool == "claude"
            && let Some(file) = self.note["transcript_path"].as_str()
        {
            self.recount(Path::new(file))?;
            // A subagent writes to a file of its own, next to the session's.
            if let Some(agent) = self.note["agent_id"].as_str() {
                let own = Path::new(file)
                    .with_extension("")
                    .join("subagents")
                    .join(format!("agent-{agent}.jsonl"));
                self.recount(&own)?;
            }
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
            self.fired("budget", "", "");
            notify(&self.project(), &text);
        }
        Ok(Some(format!(
            "this session passed its token budget ({} used, {} allowed). The user has been asked \
             on the vespol board. Stop here, tell the user you are waiting for them to raise the \
             budget, and do not try other tools.",
            count(used),
            count(limit)
        )))
    }

    /// The person capped how many subagents one session may start. Agents
    /// often hand work out before they know whether it splits, and each
    /// subagent reads the project again at full price. Subagents started by
    /// a subagent count toward the same session.
    fn spawn_limit(&self) -> Result<Option<String>> {
        if !matches!(self.note["tool_name"].as_str(), Some("Agent" | "Task")) {
            return Ok(None);
        }
        let limit = self.store.setting("spawn_limit")?;
        if limit <= 0 || self.store.count_up("spawns", &self.session, limit)? {
            return Ok(None);
        }
        self.fired("spawn-limit", "", "");
        if self.store.once("spawn-limit:told", &self.session)? {
            self.tell_person(
                format!(
                    "Needs you: I wanted another subagent and the limit is {limit} per session. \
                     I go on by myself. Raise it with `vespol spawn-limit {}`.",
                    limit * 2
                ),
                self.fresh("spawns"),
            )?;
        }
        Ok(Some(format!(
            "the user allows {limit} subagents per session, and this session has started that \
             many. Do this part yourself. If it cannot be done without another subagent, stop \
             and ask the user."
        )))
    }

    fn recount(&self, file: &Path) -> Result<()> {
        if !file.exists() {
            return Ok(());
        }
        let key = format!("read:{}", file.display());
        let from = self.store.mark(&key, "")? as u64;
        if let Ok(next) = vespol::import::count_new(self.store, file, from) {
            self.store.set_mark(&key, "", next as i64)?;
        }
        Ok(())
    }

    /// The person marked this file as not to be changed by agents. Patterns
    /// are kept for the folder they were set in and apply to everything
    /// below it.
    fn protected(&self, file: &str) -> Result<Option<String>> {
        let path = Path::new(file);
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        for folder in self.cwd.ancestors() {
            let Ok(inside) = path.strip_prefix(folder) else {
                continue;
            };
            let inside = inside.to_string_lossy();
            let patterns = self.store.protected(&folder.to_string_lossy())?;
            // A pattern without a slash names a file wherever it is.
            let hit = patterns.iter().find(|p| hits(p, &inside, &name));
            if let Some(pattern) = hit {
                self.fired("protect", &folder.to_string_lossy(), pattern);
                return Ok(Some(format!(
                    "the user protected {file} (pattern `{pattern}`). Do not change it, with \
                     this tool or any other. If the task cannot be done without it, stop and \
                     ask the user."
                )));
            }
        }
        Ok(None)
    }

    /// A fixed check on every shell command before it runs. No model is
    /// asked: the person's patterns decide. A command that contains a
    /// blocked pattern is refused, and so is one that looks like it writes
    /// to a protected file.
    fn shield(&self) -> Result<Option<String>> {
        let Some(command) = self.note["tool_input"]["command"].as_str() else {
            return Ok(None);
        };
        if own_only(command) {
            // What happens next is the person's choice: hand the call to
            // them, refuse it, or let it through. See `vespol guard`.
            match self.store.guard_mode()?.as_str() {
                "allow" => {}
                "ask" if self.tool == "claude" => {
                    return Ok(Some(format!(
                        "{ASK}this installs software, downloads a model, hands out a job or \
                         starts an agent. vespol leaves that to you. Allow it only if you asked for it."
                    )));
                }
                _ => {
                    return Ok(Some(
                        "installing tools, downloading models, choosing who runs what and \
                         starting agents on tasks are for the user. Ask the user to run it, or \
                         to change this with `vespol guard`."
                            .into(),
                    ));
                }
            }
        }
        for folder in self.cwd.ancestors() {
            for (pattern, _) in self.store.rules(&folder.to_string_lossy(), "block")? {
                if blocked(&pattern, command) {
                    self.fired("block", &folder.to_string_lossy(), &pattern);
                    return Ok(Some(format!(
                        "the user blocked shell commands that contain `{pattern}`. Do not run \
                         it, and do not reach the same result another way. If the task needs \
                         it, stop and ask the user."
                    )));
                }
            }
        }
        if writes(command) {
            for word in words(command).take(200) {
                let file = self.cwd.join(word);
                if let Some(reason) = self.protected(&file.to_string_lossy())? {
                    return Ok(Some(reason));
                }
            }
        }
        Ok(None)
    }

    /// After an edit to a file, run the commands the person set for files
    /// like it. A failure is handed to the agent at once, while the edit is
    /// still fresh, instead of at the end.
    fn after(&self) -> Result<Option<String>> {
        if !matches!(
            self.event.as_str(),
            "PostToolUse" | "AfterTool" | "afterFileEdit"
        ) {
            return Ok(None);
        }
        let mut said = String::new();
        let mut ran: Vec<String> = Vec::new();
        for file in edited(&self.note, &self.cwd) {
            let path = Path::new(&file);
            let name = path.file_name().unwrap_or_default().to_string_lossy();
            for folder in self.cwd.ancestors() {
                let Ok(inside) = path.strip_prefix(folder) else {
                    continue;
                };
                let inside = inside.to_string_lossy();
                for (pattern, command) in self.store.rules(&folder.to_string_lossy(), "after")? {
                    if !hits(&pattern, &inside, &name) || ran.contains(&command) {
                        continue;
                    }
                    let (ok, output) = run_check(&command, folder, AFTER_TIMEOUT);
                    self.fired("after", &folder.to_string_lossy(), &pattern);
                    if !ok {
                        said.push_str(&format!(
                            "vespol: the user runs `{command}` after every edit to files like \
                             `{pattern}`. After your edit to {file} it fails. Fix that before \
                             you go on. {}",
                            failure(&output, 2000)
                        ));
                    }
                    ran.push(command);
                }
            }
        }
        Ok((!said.is_empty()).then_some(said))
    }

    /// Keep the file as it is now, before this agent changes it for the
    /// first time, so the person can see the difference and take it back.
    fn keep(&self, file: &str) -> Result<()> {
        // Files that usually hold secrets are never copied into the board.
        let name = Path::new(file)
            .file_name()
            .unwrap_or_default()
            .to_string_lossy()
            .to_lowercase();
        let secret = name.starts_with(".env")
            || name.starts_with("id_")
            || [".pem", ".key", ".p12", ".pfx"]
                .iter()
                .any(|end| name.ends_with(end));
        if secret || !self.store.once(&format!("kept:{file}"), &self.author)? {
            return Ok(());
        }
        let body = match std::fs::metadata(file) {
            Ok(meta) if meta.len() > KEEP_BYTES || !meta.is_file() => return Ok(()),
            Ok(_) => Some(std::fs::read(file)?),
            // It does not exist yet. Taking the change back means removing it.
            Err(_) => None,
        };
        self.store
            .snapshot(file, &self.author, body.as_deref(), now_ms(), false)?;
        Ok(())
    }

    /// The session wants to stop. When the person set a check for this
    /// folder and the session changed files since it last passed, the check
    /// is run, and a failure sends the agent back to work with the output.
    fn check(&self) -> Result<Option<String>> {
        if self.event != "Stop" {
            return Ok(None);
        }
        let found = self.cwd.ancestors().find_map(|folder| {
            let command = self.store.check(&folder.to_string_lossy()).ok()??;
            Some((folder.to_path_buf(), command))
        });
        let Some((folder, command)) = found else {
            return Ok(None);
        };
        let passed = self.store.mark("check:passed", &self.author)?;
        if !self.store.changed_since(&self.author, passed)? {
            return Ok(None);
        }
        let (ok, output) = run_check(&command, &folder, CHECK_TIMEOUT);
        self.fired("check", &folder.to_string_lossy(), &command);
        if ok {
            self.store
                .set_mark("check:passed", &self.author, now_ms())?;
            self.store.set_mark("check:failed", &self.author, 0)?;
            return Ok(None);
        }
        let fails = self.store.mark("check:failed", &self.author)? + 1;
        if fails > CHECK_TRIES {
            // Enough rounds. Let it stop, and put it in front of the person.
            self.store.set_mark("check:failed", &self.author, 0)?;
            self.store
                .set_mark("check:passed", &self.author, now_ms())?;
            // The person gets what failed too, when the output names it.
            let what = digest(&output);
            let last: String = if what.is_empty() {
                tail(&output, 600)
            } else {
                what.chars().take(600).collect()
            };
            self.tell_person(
                format!(
                    "Needs you: `{command}` still fails after {CHECK_TRIES} tries. I stopped.\n{last}"
                ),
                self.fresh("check"),
            )?;
            notify(&self.project(), &format!("{command} still fails"));
            return Ok(None);
        }
        self.store.set_mark("check:failed", &self.author, fails)?;
        Ok(Some(format!(
            "vespol: the user requires `{command}` to pass before you stop, and it fails (try \
             {fails} of {CHECK_TRIES}). Fix what it reports, then finish. {}",
            failure(&output, 3000)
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
            "vespol: this exact command has now failed {times} times in a row. Running it again \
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
        if tool != "mcp__vespol__claim" && !command.contains("vespol claim") {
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

/// Whether a pattern names this file. A pattern without a slash names a
/// file wherever it is.
fn hits(pattern: &str, inside: &str, name: &str) -> bool {
    glob(pattern, inside) || (!pattern.contains('/') && glob(pattern, name))
}

/// Whether a shell command contains a blocked pattern. Runs of spaces count
/// as one, so spacing does not get around it.
/// Whether a shell command runs one of the vespol commands that only the
/// person may run. They ask at a terminal, and a terminal can be faked.
/// Marks a reason the person may wave through, so the call is handed to
/// them and not refused.
const ASK: &str = "\u{1}ask\u{1}";

fn own_only(command: &str) -> bool {
    // The second of the page's two install steps, reached around the page.
    // The first only says what would run, so it is left alone.
    if command.contains("/api/setup") && command.contains("code") {
        return true;
    }
    // Only where a command starts. Text that merely mentions one, as in a
    // file being written, is left alone.
    command.split(|c: char| ";&|()\n".contains(c)).any(|part| {
        let mut words = part.split_whitespace().skip_while(|w| {
            (w.contains('=') && !w.starts_with('-'))
                || matches!(*w, "sudo" | "env" | "exec" | "command")
        });
        if words.next().and_then(|w| w.rsplit('/').next()) != Some("vespol") {
            return false;
        }
        let mut next = words.next();
        if next == Some("--db") {
            words.next();
            next = words.next();
        }
        matches!(
            next,
            Some("setup" | "pull" | "use" | "try" | "rate" | "distill" | "guard")
        )
    })
}

#[cfg(test)]
mod own_tests {
    #[test]
    fn an_agent_may_not_run_what_only_the_person_decides() {
        for bad in [
            "vespol pull qwen3:8b",
            "cd x && ./target/debug/vespol --db t.db use tasks a --command b",
            "yes | vespol setup pi",
        ] {
            assert!(super::own_only(bad), "{bad}");
        }
        for fine in [
            "cd ~/code/vespol && git pull",
            "vespol stack",
            "vespol tools cost",
            "echo vespol; git pull",
        ] {
            assert!(!super::own_only(fine), "{fine}");
        }
    }
}

fn blocked(pattern: &str, command: &str) -> bool {
    let squeeze = |text: &str| text.split_whitespace().collect::<Vec<_>>().join(" ");
    glob(&format!("*{}*", squeeze(pattern)), &squeeze(command))
}

// Kept simple: a list of the usual ways a shell command changes a file. It
// misses a script that writes from inside (python -c, a Makefile target).
// The real answer there is a sandbox, which is the coding tool's job.
fn writes(command: &str) -> bool {
    let command = command
        .replace("2>&1", "")
        .replace("2>/dev/null", "")
        .replace(">/dev/null", "")
        .replace("> /dev/null", "");
    [
        ">",
        "rm ",
        "mv ",
        "cp ",
        "tee ",
        "touch ",
        "truncate ",
        "chmod ",
        "sed -i",
        "perl -i",
        "git checkout",
        "git restore",
        "git rm",
        "git mv",
        "dd ",
    ]
    .iter()
    .any(|way| command.contains(way))
}

/// The words of a shell command, split where a path could start or end.
fn words(command: &str) -> impl Iterator<Item = &str> {
    command
        .split(|c: char| c.is_whitespace() || "\"'=<>;|&()".contains(c))
        .filter(|word| !word.is_empty() && !word.starts_with('-'))
}

/// The end of a command's output, without control characters.
fn tail(output: &str, most: usize) -> String {
    let clean: Vec<char> = output
        .chars()
        .filter(|c| !c.is_control() || *c == '\n')
        .collect();
    clean[clean.len().saturating_sub(most)..].iter().collect()
}

/// The lines of a failing command's output that name what failed and give
/// the expected and actual values.
// Kept simple: a list of markers tuned on cargo test, pytest, jest, go test and
// compiler errors. A runner it does not know yields nothing, and the agent
// gets the end of the output as before. Add markers as they turn up.
fn digest(output: &str) -> String {
    const NAMES: [&str; 8] = [
        "FAILED ",
        "--- FAIL",
        "FAIL ",
        "FAIL\t",
        "not ok ",
        "\u{2715} ",
        "\u{d7} ",
        "\u{25cf} ",
    ];
    const STARTS: [&str; 14] = [
        "left:", "right:", "expected", "actual", "received", "got:", "got ", "want:", "want ",
        "e   ", "assert", "error:", "error[", "--> ",
    ];
    const HOLDS: [&str; 6] = [
        "panicked at",
        "assertionerror",
        "assertion failed",
        "assertion `",
        ": error",
        " want ",
    ];
    let mut kept: Vec<String> = Vec::new();
    for line in output.lines() {
        let line = line.trim();
        let low = line.to_lowercase();
        let names = (line.starts_with("test ") && line.ends_with("FAILED"))
            || (line.starts_with("---- ") && line.ends_with(" ----"))
            || NAMES.iter().any(|mark| line.starts_with(mark));
        let values = STARTS.iter().any(|mark| low.starts_with(mark))
            || HOLDS.iter().any(|mark| low.contains(mark));
        if !names && !values {
            continue;
        }
        let clean: String = line.chars().filter(|c| !c.is_control()).take(300).collect();
        if !kept.contains(&clean) {
            kept.push(clean);
        }
        if kept.len() == 40 {
            break;
        }
    }
    kept.join("\n")
}

/// What to hand an agent about a failing command: first what failed and the
/// values, then the end of the output. Where it failed is not enough: an
/// agent that is given the right value fixes it, one that is only pointed
/// at the place mostly does not.
pub(crate) fn failure(output: &str, most: usize) -> String {
    let what = digest(output);
    if what.is_empty() {
        return format!("Its output ends with:\n{}\n", tail(output, most));
    }
    format!(
        "What failed, with the expected and actual values where the output gives them:\n\
         {what}\n\nIts output ends with:\n{}\n",
        tail(output, most / 2)
    )
}

#[cfg(test)]
mod failure_tests {
    use super::{digest, failure};

    #[test]
    fn the_failing_test_and_its_values_come_first() {
        let cargo = "running 2 tests\ntest cart::total ... ok\ntest cart::coupon ... FAILED\n\n\
            failures:\n\n---- cart::coupon stdout ----\n\
            thread 'cart::coupon' panicked at src/cart.rs:41:9:\n\
            assertion `left == right` failed\n  left: 1999\n right: 2000\n\
            note: run with `RUST_BACKTRACE=1`\n";
        let got = digest(cargo);
        for part in [
            "test cart::coupon ... FAILED",
            "panicked at src/cart.rs:41:9",
            "left: 1999",
            "right: 2000",
        ] {
            assert!(got.contains(part), "{part} is missing from {got}");
        }
        assert!(!got.contains("total ... ok") && !got.contains("RUST_BACKTRACE"));

        let pytest = "    def test_total():\n>       assert total(cart) == 20.00\n\
            E       assert 19.99 == 20.0\n\ntests/test_cart.py:8: AssertionError\n\
            FAILED tests/test_cart.py::test_total - assert 19.99 == 20.0\n";
        let got = digest(pytest);
        assert!(got.contains("E       assert 19.99 == 20.0"));
        assert!(got.contains("FAILED tests/test_cart.py::test_total"));

        let jest = "  \u{25cf} cart \u{203a} total\n    Expected: 20\n    Received: 19.99\n";
        assert_eq!(digest(jest).lines().count(), 3);
        let go = "--- FAIL: TestTotal (0.00s)\n    cart_test.go:12: got 1999, want 2000\n";
        assert_eq!(digest(go).lines().count(), 2);
        let rustc = "error[E0308]: mismatched types\n --> src/cart.rs:7:5\n";
        assert_eq!(digest(rustc).lines().count(), 2);
    }

    #[test]
    fn output_it_cannot_read_is_handed_over_as_it_ends() {
        let make = "make: *** [build] Error 2\nsomething went wrong\n";
        assert_eq!(digest(make), "");
        assert!(failure(make, 100).starts_with("Its output ends with:"));
        let known = failure("test a ... FAILED\n", 100);
        assert!(known.starts_with("What failed") && known.contains("Its output ends with:"));
    }
}

#[cfg(test)]
mod shield_tests {
    use super::{blocked, words, writes};

    #[test]
    fn a_blocked_pattern_is_found_anywhere_in_a_command() {
        assert!(blocked(
            "git push --force",
            "cd app && git  push   --force origin main"
        ));
        assert!(blocked("git push*--force", "git push origin main --force"));
        assert!(blocked("--no-verify", "git commit -m x --no-verify"));
        assert!(!blocked("git push --force", "git push origin main"));
    }

    #[test]
    fn reading_a_file_is_not_writing_it() {
        assert!(!writes("cat migrations/001.sql 2>&1"));
        assert!(!writes("grep -n id migrations/001.sql 2>/dev/null"));
        assert!(writes("echo x >> migrations/001.sql"));
        assert!(writes("sed -i '' s/a/b/ migrations/001.sql"));
        assert!(writes("rm migrations/001.sql"));
        let found: Vec<&str> = words("echo 'x'>migrations/001.sql; rm -f \"a b\"").collect();
        assert!(found.contains(&"migrations/001.sql"));
        assert!(!found.contains(&"-f"));
    }
}

/// Run the person's check in `folder`. Returns whether it passed and what
/// it printed. The command comes from `vespol check`, typed by the person.
pub(crate) fn run_check(command: &str, folder: &Path, limit: Duration) -> (bool, String) {
    let log = std::env::temp_dir().join(format!("vespol-check-{}.log", std::process::id()));
    let run = || -> std::io::Result<bool> {
        let out = std::fs::File::create(&log)?;
        let (shell, flag) = if cfg!(windows) {
            ("cmd", "/C")
        } else {
            ("sh", "-c")
        };
        let mut child = Command::new(shell)
            .args([flag, command])
            .current_dir(folder)
            .stdin(Stdio::null())
            .stdout(out.try_clone()?)
            .stderr(out)
            .spawn()?;
        let started = std::time::Instant::now();
        loop {
            if let Some(status) = child.try_wait()? {
                return Ok(status.success());
            }
            if started.elapsed() > limit {
                let _ = child.kill();
                let _ = child.wait();
                return Err(std::io::Error::other(format!(
                    "it ran for more than {} seconds",
                    limit.as_secs()
                )));
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    };
    let result = run();
    let mut output = String::from_utf8_lossy(&std::fs::read(&log).unwrap_or_default()).into_owned();
    let _ = std::fs::remove_file(&log);
    match result {
        Ok(ok) => (ok, output),
        Err(e) => {
            output.push_str(&format!("\nvespol could not finish the check: {e}"));
            (false, output)
        }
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

#[cfg(test)]
mod setup_guard {
    use super::own_only;

    #[test]
    fn only_a_real_command_or_the_second_install_step_is_guarded() {
        let url = "http://127.0.0.1:4747/api/setup";
        assert!(own_only(&format!("curl -d '{{\"code\":\"a\"}}' {url}")));
        // Asking what would run starts nothing.
        assert!(!own_only(&format!("curl -d '{{\"kind\":\"tool\"}}' {url}")));
        assert!(!own_only("curl http://127.0.0.1:4747/api/stack"));
        // Text that names a command is not a command.
        let named = ["vespol", "pull", "qwen3:8b"].join(" ");
        assert!(own_only(&named));
        assert!(own_only(&format!("cd x && FOO=1 {named}")));
        assert!(!own_only(&format!("echo 'Get it: {named}' > notes.md")));
    }
}
