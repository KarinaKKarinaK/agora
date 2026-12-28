//! `vespol top`: your agents in the terminal, live. Who is working, who is
//! waiting, what each one last said, and keys to answer them.
//!
//! Kept simple: plain escape codes and `stty`, no terminal library. Where
//! there is no `stty` (Windows) or no terminal (a pipe), it prints the
//! table once and ends.

use crate::{count, login, now_ms, plain};
use std::io::{IsTerminal, Read, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};
use vespol::Result;
use vespol::store::{NewMessage, Query, Store};
use vespol::work::{Agent, Approval};

/// An agent that wrote this recently counts as working.
const WORKING_MS: i64 = 2 * 60_000;
const DAY_MS: i64 = 86_400_000;

/// What is on screen: the agents, and what some of them ask permission for.
struct View {
    agents: Vec<Agent>,
    asks: Vec<Approval>,
}

impl View {
    fn load(store: &Store) -> Result<Self> {
        let mut agents = store.agents(now_ms() - DAY_MS)?;
        let asks = store.approvals()?;
        let asking = |a: &Agent| asks.iter().any(|ask| ask.author == a.id);
        // Whoever needs the person comes first, then the latest to write.
        agents.sort_by_key(|a| (!asking(a), !a.waiting, -a.ts));
        Ok(Self { agents, asks })
    }

    fn ask(&self, agent: &Agent) -> Option<&Approval> {
        self.asks.iter().find(|ask| ask.author == agent.id)
    }
}

fn ago(ts: i64) -> String {
    let s = ((now_ms() - ts) / 1000).max(0);
    match s {
        0..60 => format!("{s}s"),
        60..3600 => format!("{}m", s / 60),
        3600..86_400 => format!("{}h", s / 3600),
        _ => format!("{}d", s / 86_400),
    }
}

/// Cut or pad to exactly `width` characters.
fn fit(text: &str, width: usize) -> String {
    let mut out: String = text.chars().take(width).collect();
    if text.chars().count() > width && width > 0 {
        out.pop();
        out.push('~');
    }
    let pad = width.saturating_sub(out.chars().count());
    out + &" ".repeat(pad)
}

/// The whole screen as lines, without colour codes when `color` is off.
fn frame(
    view: &View,
    selected: Option<usize>,
    width: usize,
    height: usize,
    color: bool,
) -> Vec<String> {
    let paint = |code: &str, text: String| {
        if color {
            format!("\x1b[{code}m{text}\x1b[0m")
        } else {
            text
        }
    };
    let waiting = view.agents.iter().filter(|a| a.waiting).count();
    let mut lines = vec![
        paint(
            "1",
            fit(
                &format!(
                    "vespol  {} agents in the past day, {} waiting for you, {} asking permission",
                    view.agents.len(),
                    waiting,
                    view.asks.len()
                ),
                width,
            ),
        ),
        paint(
            "2",
            fit(
                &format!(
                    "  {} {} {} {} {}",
                    fit("AGENT", 30),
                    fit("PROJECT", 16),
                    fit("TOKENS", 7),
                    fit("AGO", 4),
                    "LAST SAID"
                ),
                width,
            ),
        ),
    ];
    let room = height.saturating_sub(4).max(1);
    // Keep the selected row on screen.
    let first = selected.map_or(0, |at| at.saturating_sub(room - 1));
    for (i, a) in view.agents.iter().enumerate().skip(first).take(room) {
        let ask = view.ask(a);
        let (mark, code) = match (ask, a.waiting, now_ms() - a.ts < WORKING_MS) {
            (Some(_), _, _) => ("?", "1;33"),
            (_, true, _) => ("!", "1;32"),
            (_, _, true) => ("*", "36"),
            _ => (" ", "2"),
        };
        let last = match ask {
            Some(ask) => format!("May I use {}? {}", ask.tool, ask.detail),
            None => a.last.clone(),
        };
        let project = a.board.rsplit('/').next().unwrap_or(&a.board);
        let row = format!(
            "{mark} {} {} {} {} {}",
            fit(&plain(&a.label), 30),
            fit(&plain(project), 16),
            fit(
                &if a.tokens > 0 {
                    count(a.tokens)
                } else {
                    "-".into()
                },
                7
            ),
            fit(&ago(a.ts), 4),
            plain(&last).replace('\n', " ")
        );
        let row = fit(&row, width);
        lines.push(if Some(i) == selected {
            paint("7", row)
        } else {
            paint(code, row)
        });
    }
    if view.agents.is_empty() {
        lines.push("  No agent wrote anything in the past day.".into());
    }
    while lines.len() < height.saturating_sub(1) {
        lines.push(String::new());
    }
    lines.push(paint(
        "2",
        fit(
            "? asks  ! waits  * works    j/k move  enter read  r reply  a allow  x deny  \
             d done  q quit",
            width,
        ),
    ));
    lines
}

/// The terminal in key-by-key mode. Put back the way it was when dropped,
/// whichever way `top` ends.
struct Raw {
    saved: String,
}

fn stty(args: &[&str]) -> Option<String> {
    let out = Command::new("stty")
        .args(args)
        .stdin(Stdio::inherit())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    out.status
        .success()
        .then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

impl Raw {
    fn enter() -> Option<Self> {
        let saved = stty(&["-g"])?;
        // No line editing, no echo, and Ctrl+C arrives as a key so the
        // terminal is always restored. A read gives up after 0.2 seconds.
        stty(&["-icanon", "-echo", "-isig", "min", "0", "time", "2"])?;
        print!("\x1b[?1049h\x1b[?25l");
        Some(Self { saved })
    }

    /// Back to normal typing for a moment, to read one line.
    fn line(&self, prompt: &str) -> String {
        let _ = stty(&[&self.saved]);
        print!("\x1b[?25h\r\x1b[2K{prompt}");
        let _ = std::io::stdout().flush();
        let mut text = String::new();
        let _ = std::io::stdin().read_line(&mut text);
        let _ = stty(&["-icanon", "-echo", "-isig", "min", "0", "time", "2"]);
        print!("\x1b[?25l");
        text.trim().to_string()
    }
}

impl Drop for Raw {
    fn drop(&mut self) {
        let _ = stty(&[&self.saved]);
        print!("\x1b[?25h\x1b[?1049l");
        let _ = std::io::stdout().flush();
    }
}

fn size() -> (usize, usize) {
    let parsed = stty(&["size"]).and_then(|text| {
        let (rows, cols) = text.split_once(' ')?;
        Some((cols.parse().ok()?, rows.parse().ok()?))
    });
    // Some terminals report no size at all.
    parsed
        .filter(|(cols, rows)| *cols > 0 && *rows > 0)
        .unwrap_or((100, 30))
}

/// The message of `agent` that still waits for the person, if any.
fn waiting(store: &Store, agent: &Agent) -> Result<Option<i64>> {
    let open = store.read(&Query {
        agent: Some(agent.id.clone()),
        waiting: true,
        since: Some(now_ms() - 3 * DAY_MS),
        limit: Some(1000),
        ..Default::default()
    })?;
    Ok(open
        .iter()
        .rev()
        .find(|m| m.author == agent.id)
        .map(|m| m.id))
}

/// The last things an agent said and was told, the newest at the bottom.
fn conversation(store: &Store, agent: &Agent, width: usize, height: usize) -> Result<Vec<String>> {
    let messages = store.read(&Query {
        agent: Some(agent.id.clone()),
        limit: Some(30),
        ..Default::default()
    })?;
    let mut lines = Vec::new();
    for m in &messages {
        lines.push(format!(
            "\x1b[1m{}\x1b[0m \x1b[2m#{} {}\x1b[0m",
            plain(&store.label(&m.author)),
            m.id,
            ago(m.ts)
        ));
        for line in plain(&m.body).lines().take(12) {
            lines.push(format!(
                "  {}",
                fit(line, width.saturating_sub(2)).trim_end()
            ));
        }
    }
    let skip = lines.len().saturating_sub(height.saturating_sub(2));
    let mut shown: Vec<String> = lines.into_iter().skip(skip).collect();
    shown.push(String::new());
    shown.push("\x1b[2mAny key goes back.\x1b[0m".into());
    Ok(shown)
}

fn draw(lines: &[String]) {
    let mut out = String::from("\x1b[H");
    // No line break after the last line: on a full screen it would scroll
    // the first line away.
    for (n, line) in lines.iter().enumerate() {
        if n > 0 {
            out.push_str("\r\n");
        }
        out.push_str(line);
        out.push_str("\x1b[K");
    }
    out.push_str("\x1b[J");
    print!("{out}");
    let _ = std::io::stdout().flush();
}

pub fn run(store: &Store, once: bool) -> Result<()> {
    let live = !once && std::io::stdout().is_terminal() && std::io::stdin().is_terminal();
    let raw = if live { Raw::enter() } else { None };
    let Some(raw) = raw else {
        let view = View::load(store)?;
        let rows = view.agents.len() + 4;
        let color = std::io::stdout().is_terminal();
        for line in frame(&view, None, 120, rows, color) {
            println!("{}", line.trim_end());
        }
        return Ok(());
    };

    let mut view = View::load(store)?;
    let mut selected = 0usize;
    let mut version = String::new();
    let mut note = String::new();
    let mut drawn = Instant::now() - Duration::from_secs(60);
    let mut stdin = std::io::stdin();
    loop {
        // Fetch again only when the board changed. Redraw every second
        // anyway, so the ages keep counting.
        let now = store.version()?;
        if now != version || drawn.elapsed() >= Duration::from_secs(1) {
            if now != version {
                view = View::load(store)?;
                version = now;
            }
            selected = selected.min(view.agents.len().saturating_sub(1));
            let (width, height) = size();
            let mut lines = frame(&view, Some(selected), width, height, true);
            if !note.is_empty() && lines.len() >= 2 {
                let at = lines.len() - 2;
                lines[at] = format!("\x1b[1m{}\x1b[0m", fit(&note, width));
            }
            draw(&lines);
            drawn = Instant::now();
        }

        let mut keys = [0u8; 8];
        let n = stdin.read(&mut keys).unwrap_or(0);
        if n == 0 {
            continue;
        }
        note.clear();
        let agent = view.agents.get(selected);
        match &keys[..n] {
            // q, Escape, Ctrl+C, Ctrl+D.
            b"q" | [0x1b] | [0x03] | [0x04] => break,
            b"j" | b"\x1b[B" => selected = (selected + 1).min(view.agents.len().saturating_sub(1)),
            b"k" | b"\x1b[A" => selected = selected.saturating_sub(1),
            b"g" => selected = 0,
            b"a" | b"x" => {
                let allow = keys[0] == b'a';
                note = match agent.and_then(|a| view.ask(a)) {
                    Some(ask) => {
                        let reason = if allow {
                            None
                        } else {
                            Some(raw.line("Why not (enter for no reason): "))
                                .filter(|r| !r.is_empty())
                        };
                        match store.decide(
                            ask.id,
                            if allow { "allow" } else { "deny" },
                            reason.as_deref(),
                        ) {
                            Ok(()) if allow => format!("Allowed {} for {}.", ask.tool, ask.author),
                            Ok(()) => format!("Denied {} for {}.", ask.tool, ask.author),
                            Err(e) => e.to_string(),
                        }
                    }
                    None => "This agent is not asking for permission.".into(),
                };
            }
            b"d" => {
                note = match agent.map(|a| waiting(store, a)).transpose()?.flatten() {
                    Some(id) => {
                        store.handle(id)?;
                        format!("#{id} is off your list.")
                    }
                    None => "Nothing of this agent is waiting.".into(),
                };
            }
            b"r" => {
                if let Some(a) = agent {
                    let text = raw.line(&format!("To {}: ", plain(&a.label)));
                    note = if text.is_empty() {
                        "Nothing sent.".into()
                    } else {
                        let posted = store.post(NewMessage {
                            board: a.board.clone(),
                            author: login().unwrap_or_else(|| "human".into()),
                            kind: "human".into(),
                            to: Some(a.id.clone()),
                            reply_to: waiting(store, a)?,
                            body: text,
                            ..Default::default()
                        })?;
                        format!(
                            "Sent as #{}. The session gets it at its next step.",
                            posted.id
                        )
                    };
                }
            }
            b"\r" | b"\n" => {
                if let Some(a) = agent {
                    let (width, height) = size();
                    draw(&conversation(store, a, width, height)?);
                    while stdin.read(&mut keys).unwrap_or(0) == 0 {}
                }
            }
            _ => {}
        }
        // Show the result of a key at once.
        version.clear();
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn agent(id: &str, waiting: bool, last: &str) -> Agent {
        Agent {
            id: id.into(),
            label: id.into(),
            board: "claude-code/shop".into(),
            ts: now_ms(),
            last: last.into(),
            messages: 3,
            tokens: 1_200_000,
            waiting,
        }
    }

    #[test]
    fn the_frame_fits_the_screen_and_shows_who_asks() {
        let view = View {
            agents: vec![
                agent("scout", true, "Shall I fix it?"),
                agent("probe", false, "x"),
            ],
            asks: vec![Approval {
                id: 7,
                author: "probe".into(),
                board: "claude-code/shop".into(),
                tool: "Bash".into(),
                detail: "cargo publish \x1b[31m".into(),
                ts: 0,
            }],
        };
        let lines = frame(&view, Some(0), 100, 10, false);
        assert_eq!(lines.len(), 10);
        assert!(lines.iter().all(|line| line.chars().count() <= 100));
        assert!(lines[0].contains("2 agents") && lines[0].contains("1 asking permission"));
        assert!(lines[2].starts_with("! scout") && lines[2].contains("1.2M"));
        assert!(
            lines[3].starts_with("? probe") && lines[3].contains("May I use Bash? cargo publish")
        );
        // Escape codes in what an agent wrote never reach the terminal.
        assert!(!lines.join("").contains('\x1b'));
    }

    #[test]
    fn long_text_is_cut_to_the_column() {
        assert_eq!(fit("abcdef", 4), "abc~");
        assert_eq!(fit("ab", 4), "ab  ");
        assert_eq!(fit("abcd", 4), "abcd");
    }
}
