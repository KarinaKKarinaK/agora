//! Build a training set from the person's own paid sessions, so a local
//! model can be fine-tuned on how the paid one answered them: the paid
//! model is the teacher, the local one the student. vespol only writes the
//! file. Training is done by a tool made for it, and nothing is uploaded.
//!
//! Two kinds of example. [`steps`] reads the session files and keeps what
//! the agent did: the calls, their results and the answer. [`examples`]
//! reads the board and keeps questions and answers only.

use crate::Result;
use crate::stack::is_local;
use crate::store::{Query, Store};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

/// Text that looks like it holds a key or a password. An example with any
/// of these is left out whole. A coarse net: read the file before training.
const MARKS: [&str; 20] = [
    "passwd",
    "password\"",
    "password =",
    "token=",
    "aiza",
    "glpat-",
    "-----begin",
    "sk-ant-",
    "sk-proj-",
    "ghp_",
    "github_pat_",
    "akia",
    "xoxb-",
    "xoxp-",
    "bearer ey",
    "password=",
    "password:",
    "api_key",
    "apikey",
    "secret",
];
/// The most one side of an exchange may hold, in characters.
const MOST: usize = 8000;
/// Exchanges per example.
const EXCHANGES: usize = 3;

#[derive(Debug, Default, Serialize, PartialEq)]
pub struct Set {
    pub sessions: usize,
    pub examples: usize,
    /// Left out because they may hold a key or a password.
    pub held_back: usize,
    pub chars: usize,
    /// Left out: used a tool the student does not have.
    pub other_tools: usize,
    /// Left out: stopped midway, or ended on a failed command.
    pub failed: usize,
    /// Left out: made the same call three times.
    pub looped: usize,
    pub too_long: usize,
    /// Kept examples where the teacher took over from the student.
    pub corrections: usize,
}

pub fn secret(text: &str) -> bool {
    let low = text.to_lowercase();
    // An `sk-` key: at the start of a word, with a long run of key characters.
    let key = low.match_indices("sk-").any(|(i, _)| {
        !low[..i]
            .chars()
            .next_back()
            .is_some_and(|c| c.is_ascii_alphanumeric())
            && low[i + 3..]
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '-' || *c == '_')
                .count()
                >= 20
    });
    // A login inside an address, such as postgres://user:pass@host.
    let login = low.match_indices("://").any(|(i, _)| {
        let rest = &low[i + 3..];
        let end = rest
            .find(|c: char| c == '/' || c == '"' || c.is_whitespace())
            .unwrap_or(rest.len());
        rest[..end]
            .split_once('@')
            .is_some_and(|(who, _)| who.contains(':'))
    });
    key || login || MARKS.iter().any(|mark| low.contains(mark))
}

/// What `vespol distill` does when no flags are given. Set on the Stack
/// tab, kept on the board.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    /// On: the board refreshes the export once a day while it runs. Off:
    /// nothing is written unless you run `vespol distill` yourself.
    pub enabled: bool,
    pub days: i64,
    /// A model pattern such as `qwen3-coder*`. Empty means Claude Code.
    pub teacher: String,
    pub all: bool,
    pub corrections: bool,
    pub answers: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            enabled: false,
            days: 90,
            teacher: String::new(),
            all: false,
            corrections: false,
            answers: false,
        }
    }
}

impl Settings {
    pub fn options(&self, now: i64) -> steps::Options {
        steps::Options {
            since: now - self.days.clamp(1, 3650) * 86_400_000,
            teacher: (!self.teacher.is_empty()).then(|| self.teacher.clone()),
            all: self.all,
            corrections: self.corrections,
        }
    }
}

impl Store {
    pub fn distill_settings(&self) -> Result<Settings> {
        Ok(self
            .rules("", "distill")?
            .first()
            .and_then(|(_, saved)| serde_json::from_str(saved).ok())
            .unwrap_or_default())
    }

    pub fn set_distill_settings(&self, settings: &Settings) -> Result<()> {
        let ok = |c: char| c.is_ascii_alphanumeric() || "._:/-*".contains(c);
        if settings.teacher.len() > 80 || !settings.teacher.chars().all(ok) {
            return Err("the teacher is a model name or pattern, such as qwen3-coder*".into());
        }
        if !(1..=3650).contains(&settings.days) {
            return Err("days is between 1 and 3650".into());
        }
        self.add_rule("", "distill", "settings", &serde_json::to_string(settings)?)
    }
}

/// What an export with these settings would hold, without writing it.
pub fn count(store: &Store, settings: &Settings, now: i64) -> Result<Set> {
    let opt = settings.options(now);
    if settings.answers {
        return Ok(examples(store, opt.since)?.1);
    }
    let home = crate::stack::home();
    Ok(steps::examples(
        &home.join(".claude").join("projects"),
        &home.join(".pi").join("agent").join("sessions"),
        &opt,
    )?
    .1)
}

/// One chat example per few exchanges of each paid session since `since`,
/// in the `{"messages": [...]}` form fine-tuning tools read.
pub fn examples(store: &Store, since: i64) -> Result<(Vec<Value>, Set)> {
    let mut set = Set::default();
    let mut out = Vec::new();
    for agent in store.agents(since)? {
        // The teacher is a paid model. Sessions with no model on record
        // count only when their name says which tool ran them.
        let paid = match store.model_of(&agent.id)? {
            Some((provider, _)) => !is_local(&provider),
            None => agent.id.starts_with("claude-") || agent.id.starts_with("codex-"),
        };
        if !paid || agent.id.starts_with("subagent-") {
            continue;
        }
        let said = store.read(&Query {
            agent: Some(agent.id.clone()),
            after: Some(0),
            limit: Some(1000),
            ..Default::default()
        })?;
        let mut turns: Vec<(&str, String)> = Vec::new();
        for m in &said {
            let role = match (m.kind.as_str(), m.author == agent.id) {
                ("human", _) => "user",
                (_, true) => "assistant",
                _ => continue,
            };
            match turns.last_mut() {
                Some((last, text)) if *last == role => {
                    text.push_str("\n\n");
                    text.push_str(&m.body);
                }
                _ => turns.push((role, m.body.clone())),
            }
        }
        let mut pairs = Vec::new();
        for pair in turns.windows(2) {
            if pair[0].0 == "user" && pair[1].0 == "assistant" {
                let cut = |text: &str| text.chars().take(MOST).collect::<String>();
                pairs.push((cut(&pair[0].1), cut(&pair[1].1)));
            }
        }
        let mut kept = false;
        for group in pairs.chunks(EXCHANGES) {
            if group
                .iter()
                .any(|(ask, answer)| secret(ask) || secret(answer))
            {
                set.held_back += 1;
                continue;
            }
            let mut messages = Vec::new();
            for (ask, answer) in group {
                set.chars += ask.chars().count() + answer.chars().count();
                messages.push(json!({ "role": "user", "content": ask }));
                messages.push(json!({ "role": "assistant", "content": answer }));
            }
            out.push(json!({ "messages": messages }));
            set.examples += 1;
            kept = true;
        }
        set.sessions += usize::from(kept);
    }
    Ok((out, set))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::store::NewMessage;

    #[test]
    fn paid_sessions_become_examples_and_secrets_stay_out() {
        let s = Store::in_memory().unwrap();
        let say = |author: &str, kind: &str, to: &str, body: &str| {
            s.post(NewMessage {
                board: "claude-code/shop".into(),
                author: author.into(),
                kind: kind.into(),
                to: Some(to.into()),
                body: body.into(),
                ..Default::default()
            })
            .unwrap();
        };
        say(
            "human",
            "human",
            "claude-1",
            "Why is the total off by a cent?",
        );
        say("claude-1", "agent", "human", "Tax is rounded per line.");
        say("claude-1", "agent", "human", "Round once, at the end.");
        say(
            "human",
            "human",
            "claude-2",
            "Set API_KEY=abc in the env file",
        );
        say("claude-2", "agent", "human", "Done.");
        say("human", "human", "pi-1", "say ok");
        say("pi-1", "agent", "human", "ok");
        s.set_model("pi-1", "ollama", "qwen3:8b").unwrap();

        let (found, set) = examples(&s, 0).unwrap();
        assert_eq!((set.sessions, set.examples, set.held_back), (1, 1, 1));
        let messages = found[0]["messages"].as_array().unwrap();
        assert_eq!(messages.len(), 2);
        assert_eq!(
            messages[1]["content"],
            "Tax is rounded per line.\n\nRound once, at the end."
        );
        assert!(secret("-----BEGIN RSA PRIVATE KEY-----") && !secret("round the total"));
        for leak in [
            "postgres://ada:hunter2@db/shop",
            "key sk-abcdefghijklmnopqrstuvwx",
            "\"password\": \"x\"",
            "TOKEN=abc",
        ] {
            assert!(secret(leak), "{leak}");
        }
        for fine in [
            "task-12 is done",
            "see https://example.com/a@b",
            "the disk-full error",
        ] {
            assert!(!secret(fine), "{fine}");
        }
    }
}

/// What the agent did, not only what it answered: every request with the
/// tool calls, their results and the final answer, read from the session
/// files on disk. This is what the studies on small coding agents train on.
pub mod steps {
    use super::{Set, secret};
    use crate::Result;
    use crate::import::{HARNESS_TEXT, find_files};
    use crate::work::glob;
    use serde_json::{Value, json};
    use std::collections::{HashMap, HashSet};
    use std::io::{BufRead, BufReader};
    use std::path::Path;

    /// The most one example may hold, in characters. Longer ones do not fit
    /// the context a small model is trained with.
    const MOST: usize = 48_000;
    /// The same call this many times in one example is a loop, and a loop is
    /// the habit a student picks up most easily.
    const LOOP: usize = 3;
    /// Said by `vespol try` to the second runner. An example that starts
    /// with it is the teacher fixing what the student could not.
    const PASSED_ON: &str = "Another agent tried this first";

    #[derive(Default)]
    pub struct Options {
        pub since: i64,
        /// Only sessions whose model matches, such as `qwen3-coder*`. Without
        /// it, Claude Code sessions are the teacher.
        pub teacher: Option<String>,
        /// Keep examples that ended on a failed command too.
        pub all: bool,
        /// Only examples where the teacher took over from the student.
        pub corrections: bool,
    }

    enum Step {
        User(String),
        Say(String),
        Call(String, String, Value),
        Result(String, String, bool),
    }

    /// Long output keeps its start and its end, where errors are.
    fn clip(text: &str) -> String {
        let all: Vec<char> = text.chars().collect();
        if all.len() <= 3000 {
            return text.to_string();
        }
        let head: String = all[..2000].iter().collect();
        let tail: String = all[all.len() - 1000..].iter().collect();
        format!("{head}\n[{} characters left out]\n{tail}", all.len() - 3000)
    }

    fn texts(content: &Value) -> String {
        match content {
            Value::String(s) => s.clone(),
            Value::Array(blocks) => blocks
                .iter()
                .filter(|b| b["type"] == "text")
                .filter_map(|b| b["text"].as_str())
                .collect::<Vec<_>>()
                .join("\n"),
            _ => String::new(),
        }
    }

    /// A Claude Code tool call as the call Pi would make, since Pi is what
    /// runs the student. None for a tool Pi does not have.
    fn as_pi(name: &str, input: &Value) -> Option<(&'static str, Value)> {
        let path = input["file_path"].as_str().or(input["path"].as_str());
        let mut args = serde_json::Map::new();
        let mut put = |key: &str, value: &Value| {
            if !value.is_null() {
                args.insert(key.into(), value.clone());
            }
        };
        let tool = match name {
            "Read" => {
                put("path", &json!(path?));
                put("offset", &input["offset"]);
                put("limit", &input["limit"]);
                "read"
            }
            "Write" => {
                put("path", &json!(path?));
                put("content", &input["content"]);
                "write"
            }
            "Edit" => {
                put("path", &json!(path?));
                put(
                    "edits",
                    &json!([{ "oldText": input["old_string"], "newText": input["new_string"] }]),
                );
                "edit"
            }
            "MultiEdit" => {
                let edits: Vec<Value> = input["edits"]
                    .as_array()?
                    .iter()
                    .map(|e| json!({ "oldText": e["old_string"], "newText": e["new_string"] }))
                    .collect();
                put("path", &json!(path?));
                put("edits", &json!(edits));
                "edit"
            }
            "Bash" => {
                put("command", &input["command"]);
                "bash"
            }
            "Grep" => {
                put("pattern", &input["pattern"]);
                put("path", &input["path"]);
                put("glob", &input["glob"]);
                "grep"
            }
            "Glob" => {
                put("pattern", &input["pattern"]);
                put("path", &input["path"]);
                "find"
            }
            "LS" => {
                put("path", &input["path"]);
                "ls"
            }
            _ => return None,
        };
        Some((tool, Value::Object(args)))
    }

    /// The steps of one Claude Code session file, and the models it ran on.
    fn claude(file: &Path) -> Result<(Vec<Step>, HashSet<String>)> {
        let (mut steps, mut models) = (Vec::new(), HashSet::new());
        for line in BufReader::new(std::fs::File::open(file)?).lines() {
            let Ok(line) = line else { break };
            let Ok(r) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            if r["isMeta"] == true || r["isCompactSummary"] == true || r["isSidechain"] == true {
                continue;
            }
            let content = &r["message"]["content"];
            let typed = |text: &str| {
                let text = text.trim();
                (!text.is_empty() && !HARNESS_TEXT.iter().any(|p| text.starts_with(p)))
                    .then(|| text.to_string())
            };
            match r["type"].as_str() {
                Some("user") => match content {
                    Value::String(text) => steps.extend(typed(text).map(Step::User)),
                    Value::Array(blocks) => {
                        for b in blocks {
                            match b["type"].as_str() {
                                Some("tool_result") => steps.push(Step::Result(
                                    b["tool_use_id"].as_str().unwrap_or("").into(),
                                    clip(&texts(&b["content"])),
                                    b["is_error"] == true,
                                )),
                                Some("text") => steps.extend(
                                    typed(b["text"].as_str().unwrap_or("")).map(Step::User),
                                ),
                                _ => {}
                            }
                        }
                    }
                    _ => {}
                },
                Some("assistant") => {
                    if let Some(model) = r["message"]["model"].as_str() {
                        models.insert(model.to_string());
                    }
                    for b in content.as_array().into_iter().flatten() {
                        match b["type"].as_str() {
                            Some("text") => {
                                let text = b["text"].as_str().unwrap_or("").trim();
                                if !text.is_empty() {
                                    steps.push(Step::Say(text.to_string()));
                                }
                            }
                            Some("tool_use") => {
                                let id = b["id"].as_str().unwrap_or("").to_string();
                                let (name, args) =
                                    as_pi(b["name"].as_str().unwrap_or(""), &b["input"])
                                        .map_or((String::new(), Value::Null), |(n, a)| {
                                            (n.into(), a)
                                        });
                                steps.push(Step::Call(id, name, args));
                            }
                            _ => {}
                        }
                    }
                }
                _ => {}
            }
        }
        Ok((steps, models))
    }

    /// The steps of one Pi session file. Its calls are Pi's own already.
    fn pi(file: &Path) -> Result<(Vec<Step>, HashSet<String>)> {
        let (mut steps, mut models) = (Vec::new(), HashSet::new());
        for line in BufReader::new(std::fs::File::open(file)?).lines() {
            let Ok(line) = line else { break };
            let Ok(r) = serde_json::from_str::<Value>(&line) else {
                continue;
            };
            let m = &r["message"];
            match m["role"].as_str() {
                Some("user") => {
                    let text = texts(&m["content"]);
                    if !text.trim().is_empty() {
                        steps.push(Step::User(text.trim().to_string()));
                    }
                }
                Some("assistant") => {
                    if let Some(model) = m["model"].as_str() {
                        models.insert(model.to_string());
                    }
                    for b in m["content"].as_array().into_iter().flatten() {
                        match b["type"].as_str() {
                            Some("text") => {
                                let text = b["text"].as_str().unwrap_or("").trim();
                                if !text.is_empty() {
                                    steps.push(Step::Say(text.to_string()));
                                }
                            }
                            Some("toolCall") => steps.push(Step::Call(
                                b["id"].as_str().unwrap_or("").into(),
                                b["name"].as_str().unwrap_or("").into(),
                                b["arguments"].clone(),
                            )),
                            _ => {}
                        }
                    }
                }
                Some("toolResult") => steps.push(Step::Result(
                    m["toolCallId"].as_str().unwrap_or("").into(),
                    clip(&texts(&m["content"])),
                    m["isError"] == true,
                )),
                _ => {}
            }
        }
        Ok((steps, models))
    }

    /// The tools the student has, as fine-tuning tools want them listed.
    fn tools() -> Value {
        let tool = |name: &str, what: &str, props: Value, required: &[&str]| {
            json!({ "type": "function", "function": { "name": name, "description": what,
                "parameters": { "type": "object", "properties": props, "required": required } } })
        };
        let text = json!({ "type": "string" });
        let number = json!({ "type": "number" });
        json!([
            tool(
                "read",
                "Read a file.",
                json!({ "path": text, "offset": number, "limit": number }),
                &["path"]
            ),
            tool(
                "write",
                "Write a file, replacing what is there.",
                json!({ "path": text, "content": text }),
                &["path", "content"]
            ),
            tool(
                "edit",
                "Replace exact text in a file.",
                json!({ "path": text, "edits": { "type": "array",
                "items": { "type": "object", "properties": { "oldText": text, "newText": text } } } }),
                &["path", "edits"]
            ),
            tool(
                "bash",
                "Run a shell command.",
                json!({ "command": text, "timeout": number }),
                &["command"]
            ),
            tool(
                "grep",
                "Search file contents for a pattern.",
                json!({ "pattern": text, "path": text, "glob": text }),
                &["pattern"]
            ),
            tool(
                "find",
                "Find files by name pattern.",
                json!({ "pattern": text, "path": text }),
                &["pattern"]
            ),
            tool("ls", "List a folder.", json!({ "path": text }), &[]),
        ])
    }

    /// One request and everything up to its final answer, as a training
    /// example. Err names the reason it is left out.
    fn example(steps: &[Step], opt: &Options, set: &mut Set) -> Option<Value> {
        let Step::User(ask) = &steps[0] else {
            return None;
        };
        let mut messages = vec![json!({ "role": "user", "content": ask })];
        let mut said = String::new();
        let mut calls: Vec<Value> = Vec::new();
        let (mut asked, mut answered) = (HashSet::new(), HashSet::new());
        let mut names: HashMap<&str, &str> = HashMap::new();
        let mut repeats: HashMap<String, usize> = HashMap::new();
        let mut last_failed = false;
        let flush = |said: &mut String, calls: &mut Vec<Value>, messages: &mut Vec<Value>| {
            if calls.is_empty() && said.is_empty() {
                return;
            }
            let mut turn = json!({ "role": "assistant", "content": std::mem::take(said) });
            if !calls.is_empty() {
                turn["tool_calls"] = Value::Array(std::mem::take(calls));
            }
            messages.push(turn);
        };
        for step in &steps[1..] {
            match step {
                Step::User(_) => unreachable!("an example ends at the next request"),
                Step::Say(text) => {
                    if !said.is_empty() {
                        said.push_str("\n\n");
                    }
                    said.push_str(text);
                }
                Step::Call(id, name, args) => {
                    if name.is_empty() {
                        set.other_tools += 1;
                        return None;
                    }
                    let arguments = args.to_string();
                    let seen = repeats.entry(format!("{name} {arguments}")).or_default();
                    *seen += 1;
                    if *seen >= LOOP {
                        set.looped += 1;
                        return None;
                    }
                    asked.insert(id.as_str());
                    names.insert(id, name);
                    calls.push(json!({ "id": id, "type": "function",
                        "function": { "name": name, "arguments": arguments } }));
                }
                Step::Result(id, text, failed) => {
                    flush(&mut said, &mut calls, &mut messages);
                    answered.insert(id.as_str());
                    last_failed = *failed;
                    messages.push(json!({ "role": "tool", "tool_call_id": id,
                        "name": names.get(id.as_str()).copied().unwrap_or(""), "content": text }));
                }
            }
        }
        // It has to end with the agent's own words, after every call came back.
        let done = calls.is_empty() && !said.is_empty() && asked == answered;
        flush(&mut said, &mut calls, &mut messages);
        if asked.is_empty() {
            // Nothing was done, only said. The answers export covers those.
            return None;
        }
        if !done || (last_failed && !opt.all) {
            set.failed += 1;
            return None;
        }
        let whole = Value::Array(messages).to_string();
        if whole.chars().count() > MOST {
            set.too_long += 1;
            return None;
        }
        if secret(&whole) {
            set.held_back += 1;
            return None;
        }
        let fix = ask.contains(PASSED_ON);
        set.corrections += usize::from(fix);
        if opt.corrections && !fix {
            return None;
        }
        set.chars += whole.chars().count();
        set.examples += 1;
        Some(json!({ "messages": serde_json::from_str::<Value>(&whole).ok()?, "tools": tools() }))
    }

    /// Examples from the Claude Code and Pi session files under the two
    /// folders, each with the session it came from.
    pub fn examples(
        claude_dir: &Path,
        pi_dir: &Path,
        opt: &Options,
    ) -> Result<(Vec<(usize, Value)>, Set)> {
        let mut set = Set::default();
        let mut out = Vec::new();
        for (dir, is_pi) in [(claude_dir, false), (pi_dir, true)] {
            if !dir.exists() {
                continue;
            }
            let mut files = Vec::new();
            find_files(dir, &mut files)?;
            files.sort();
            for file in files {
                let fresh = std::fs::metadata(&file)
                    .and_then(|m| m.modified())
                    .ok()
                    .and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok())
                    .is_some_and(|d| d.as_millis() as i64 >= opt.since);
                // A subagent's file holds what another agent asked, not a person.
                if !fresh || file.components().any(|c| c.as_os_str() == "subagents") {
                    continue;
                }
                let (steps, models) = if is_pi { pi(&file)? } else { claude(&file)? };
                let teaches = match &opt.teacher {
                    Some(pattern) => models.iter().any(|m| glob(pattern, m)),
                    None => !is_pi,
                };
                if !teaches {
                    continue;
                }
                let starts: Vec<usize> = (0..steps.len())
                    .filter(|i| matches!(steps[*i], Step::User(_)))
                    .collect();
                let before = out.len();
                for (n, start) in starts.iter().enumerate() {
                    let end = starts.get(n + 1).copied().unwrap_or(steps.len());
                    if let Some(found) = example(&steps[*start..end], opt, &mut set) {
                        out.push((set.sessions, found));
                    }
                }
                set.sessions += usize::from(out.len() > before);
            }
        }
        Ok((out, set))
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn a_request_becomes_one_example_with_pi_calls_and_bad_ones_stay_out() {
            let dir = std::env::temp_dir().join(format!("vespol-steps-{}", std::process::id()));
            std::fs::create_dir_all(dir.join("subagents")).unwrap();
            let user =
                |content: Value| json!({ "type": "user", "message": { "content": content } });
            let agent = |content: Value| json!({ "type": "assistant", "message": { "model": "claude-opus-5", "content": content } });
            let call = |id: &str, name: &str, input: Value| {
                agent(json!([{ "type": "tool_use", "id": id, "name": name, "input": input }]))
            };
            let back = |id: &str, text: &str, bad: bool| {
                user(
                    json!([{ "type": "tool_result", "tool_use_id": id, "content": text, "is_error": bad }]),
                )
            };
            let say = |text: &str| {
                agent(
                    json!([{ "type": "thinking", "thinking": "never kept" }, { "type": "text", "text": text }]),
                )
            };
            let lines = [
                user(json!("<system-reminder>noise</system-reminder>")),
                user(json!("Fix the tax test")),
                call("a", "Read", json!({ "file_path": "tax.py" })),
                back("a", "def total(): ...", false),
                call(
                    "b",
                    "Edit",
                    json!({ "file_path": "tax.py", "old_string": "+ rate", "new_string": "* (1 + rate)" }),
                ),
                back("b", "ok", false),
                say("Tax is applied to the sum now."),
                user(json!("Run the tests")),
                call("c", "Bash", json!({ "command": "pytest" })),
                back("c", "1 failed", true),
                say("They fail."),
                user(json!("Look it up")),
                call("d", "WebFetch", json!({ "url": "https://example.com" })),
                back("d", "page", false),
                say("Found it."),
                user(json!("Set the key")),
                call("e", "Bash", json!({ "command": "export API_KEY=abc" })),
                back("e", "", false),
                say("Set."),
                user(json!("What is a cent?")),
                say("A hundredth."),
            ];
            let text: Vec<String> = lines.iter().map(Value::to_string).collect();
            std::fs::write(dir.join("s.jsonl"), text.join("\n")).unwrap();
            std::fs::write(dir.join("subagents").join("agent-1.jsonl"), text.join("\n")).unwrap();

            let none = dir.join("none");
            let (found, set) = examples(&dir, &none, &Options::default()).unwrap();
            assert_eq!(
                (
                    set.examples,
                    set.failed,
                    set.other_tools,
                    set.held_back,
                    set.sessions
                ),
                (1, 1, 1, 1, 1)
            );
            let messages = found[0].1["messages"].as_array().unwrap();
            let roles: Vec<&str> = messages
                .iter()
                .map(|m| m["role"].as_str().unwrap())
                .collect();
            assert_eq!(
                roles,
                [
                    "user",
                    "assistant",
                    "tool",
                    "assistant",
                    "tool",
                    "assistant"
                ]
            );
            let edit = &messages[3]["tool_calls"][0]["function"];
            assert_eq!(edit["name"], "edit");
            let args: Value = serde_json::from_str(edit["arguments"].as_str().unwrap()).unwrap();
            assert_eq!(
                args,
                json!({ "path": "tax.py", "edits": [{ "oldText": "+ rate", "newText": "* (1 + rate)" }] })
            );
            assert_eq!(messages[5]["content"], "Tax is applied to the sum now.");
            assert!(!found[0].1.to_string().contains("never kept"));
            assert_eq!(found[0].1["tools"].as_array().unwrap().len(), 7);

            // With --all the failed one is kept. A teacher that did not run here gives nothing.
            let all = Options {
                all: true,
                ..Default::default()
            };
            assert_eq!(examples(&dir, &none, &all).unwrap().1.examples, 2);
            let other = Options {
                teacher: Some("qwen*".into()),
                ..Default::default()
            };
            assert_eq!(examples(&dir, &none, &other).unwrap().1.examples, 0);
            std::fs::remove_dir_all(&dir).unwrap();
        }
    }
}
