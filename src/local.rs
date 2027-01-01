//! Commands for the person's own stack: what is installed, which models are
//! on this machine, who does which job, and the cheap-first way of working
//! through a task. Installs and downloads happen here and nowhere else, and
//! only after the person said yes twice at a terminal.

use crate::{BOLD, DIM, GREEN, count, now_ms, paint};
use std::io::{IsTerminal, Write};
use std::path::Path;
use std::process::Command;
use std::time::{Duration, Instant};
use vespol::Result;
use vespol::stack::{self, CATALOGUE, MODELS, ROLES, Role, size};
use vespol::store::{NewMessage, Store};

const DAY: i64 = 86_400_000;
/// Room left on the disk after a download, at the least.
const SPARE: u64 = 5_000_000_000;
/// How long one agent may work on one try.
const TRY_LIMIT: Duration = Duration::from_secs(30 * 60);

fn line() -> Result<String> {
    let mut text = String::new();
    std::io::stdout().flush()?;
    std::io::stdin().read_line(&mut text)?;
    Ok(text.trim().to_string())
}

/// Ask twice: a yes, then the name typed out. Only a person at a terminal
/// can answer, so an agent that runs this command cannot confirm for them.
fn twice(question: &str, word: &str) -> Result<bool> {
    if !sure(question)? {
        return Ok(false);
    }
    print!("To confirm, type {}: ", paint(BOLD, word));
    Ok(line()? == word)
}

/// One yes or no, from a person at a terminal.
fn sure(question: &str) -> Result<bool> {
    if !std::io::stdin().is_terminal() || !std::io::stdout().is_terminal() {
        return Err(
            "this asks you before it does anything, so it needs you at a terminal. Run it yourself"
                .into(),
        );
    }
    print!("{question} [y/N] ");
    Ok(matches!(line()?.to_lowercase().as_str(), "y" | "yes"))
}

pub fn show(store: &Store, json: bool) -> Result<()> {
    let s = store.stack()?;
    let tries = store.tries(now_ms() - 30 * DAY)?;
    if json {
        let mut all = serde_json::to_value(&s)?;
        all["tries"] = serde_json::to_value(&tries)?;
        println!("{all}");
        return Ok(());
    }
    let facts: Vec<String> = [
        s.chip.clone(),
        (s.cores > 0).then(|| format!("{} cores", s.cores)),
        s.memory.map(|m| format!("{} memory", size(m))),
        s.disk_free.map(|f| format!("{} free", size(f))),
    ]
    .into_iter()
    .flatten()
    .collect();
    println!();
    println!(
        "{} {}  {}",
        paint(CYAN, "▍"),
        paint(BOLD, "Your stack"),
        paint(DIM, &facts.join(" · "))
    );

    head("Tools");
    for t in &s.tools {
        let (mark, state) = match (t.installed, t.running) {
            (true, Some(true)) => (dot(GREEN), paint(GREEN, "running")),
            (true, Some(false)) => (dot(YELLOW), paint(YELLOW, "not running")),
            (true, None) => (dot(GREEN), "installed".to_string()),
            (false, _) => (paint(DIM, "○"), paint(DIM, "not installed")),
        };
        let hint = if t.installed {
            String::new()
        } else {
            paint(DIM, &format!("vespol setup {}", t.name))
        };
        println!(
            "  {mark} {:<11} {} {hint}",
            t.name,
            pad(&state, "not installed".len())
        );
    }

    head("Local models");
    if s.models.is_empty() {
        println!("  None yet. See what fits: {}", paint(BOLD, "vespol pull"));
    }
    let best = s.suggested.iter().find(|f| f.best).map(|f| f.name.clone());
    let width = s
        .models
        .iter()
        .map(|m| m.name.len())
        .max()
        .unwrap_or(0)
        .min(44);
    for m in &s.models {
        // The same rule of thumb as the suggestion: 1.3 times the file.
        let share = s.memory.map(|all| m.bytes as f64 * 1.3 / all as f64);
        let (code, word) = match share {
            Some(x) if x <= 0.5 => (GREEN, "runs well"),
            Some(x) if x <= 0.75 => (YELLOW, "tight"),
            Some(_) => (RED, "too big"),
            None => (DIM, ""),
        };
        let star = if best.as_deref() == Some(m.name.as_str()) {
            paint(GREEN, "  best fit")
        } else {
            String::new()
        };
        println!(
            "  {:<width$} {:>7}  {} {}{star}",
            if m.name.len() > width {
                format!("{}\u{2026}", &m.name[..width - 1])
            } else {
                m.name.clone()
            },
            size(m.bytes),
            bar(share.unwrap_or(0.0), code),
            paint(code, word),
        );
    }
    if let Some(best) = s.suggested.iter().find(|f| f.best && !f.here) {
        println!(
            "  {}",
            paint(
                DIM,
                &format!(
                    "The largest listed model that runs well here: {}. Get it: vespol pull {}",
                    best.name, best.name
                )
            )
        );
    }
    println!(
        "  {}",
        paint(DIM, "The bar is the share of memory a model needs.")
    );

    head("Who does what");
    for r in &s.roles {
        let who = match (&r.runner, r.local) {
            (Some(runner), Some(true)) => {
                format!(
                    "{runner:<30} {} {}",
                    dot(GREEN),
                    paint(GREEN, "local, free")
                )
            }
            (Some(runner), _) => format!("{runner:<30} {} {}", dot(YELLOW), paint(YELLOW, "paid")),
            (None, _) => paint(DIM, "not set"),
        };
        println!("  {:<9} {who}", paint(BOLD, &format!("{:<9}", r.role)));
        println!("  {:<9} {}", "", paint(DIM, &r.what));
    }
    println!("  {}", paint(DIM, "Change it: vespol use ROLE RUNNER"));

    head("Learning");
    let learn = store.distill_settings()?;
    let (examples, last) = (
        store.mark("distill", "examples")?,
        store.mark("distill", "last")?,
    );
    if learn.enabled {
        println!(
            "  {} {}  The export is refreshed once a day while the board runs.",
            dot(GREEN),
            paint(GREEN, "on")
        );
    } else {
        println!(
            "  {} {}  Nothing is collected. Turn it on: {}",
            paint(DIM, "○"),
            paint(DIM, "off"),
            paint(BOLD, "vespol distill on")
        );
    }
    if last > 0 {
        let hours = (now_ms() - last) / 3_600_000;
        let when = if hours < 1 {
            "under an hour ago".into()
        } else {
            format!("{hours} h ago")
        };
        println!("  {examples} examples in the last export, {when}.");
        if examples > 0 {
            println!(
                "  {}",
                paint(DIM, "Train on them: sh ~/.vespol/distill/train.sh")
            );
        }
    }

    head("Guard");
    let (code, what) = match store.guard_mode()?.as_str() {
        "allow" => (
            RED,
            "Agents may install, download, hand out jobs and start agents.",
        ),
        "refuse" => (
            GREEN,
            "An agent that tries to install, download or start agents is refused.",
        ),
        _ => (
            YELLOW,
            "An agent that tries to install, download or start agents is handed to you.",
        ),
    };
    println!("  {} {what}", paint(code, &store.guard_mode()?));
    println!(
        "  {}",
        paint(DIM, "Change it: vespol guard ask, refuse or allow")
    );

    if !tries.is_empty() {
        head("Score, past 30 days");
    }
    for t in &tries {
        let all = t.passed + t.failed;
        let share = if all > 0 {
            t.passed as f64 / all as f64
        } else {
            0.0
        };
        println!(
            "  {:<30} {} {} of {} checks passed{}",
            t.runner,
            bar(share, GREEN),
            t.passed,
            all,
            if t.seconds > 0 {
                paint(DIM, &format!(", {} s a try", t.seconds))
            } else {
                String::new()
            }
        );
    }
    println!();
    println!(
        "  {}",
        paint(DIM, "The same board with buttons: vespol open, then Stack.")
    );
    Ok(())
}

const CYAN: &str = "1;36";
const YELLOW: &str = "33";
const RED: &str = "31";

/// A section title.
fn head(title: &str) {
    println!();
    println!("{} {}", paint(CYAN, "▍"), paint(BOLD, title));
}

fn dot(code: &str) -> String {
    paint(code, "●")
}

/// Ten cells, filled by a share from 0 to 1.
fn bar(share: f64, code: &str) -> String {
    let full = (share.clamp(0.0, 1.0) * 10.0).round() as usize;
    format!(
        "{}{}",
        paint(code, &"█".repeat(full)),
        paint(DIM, &"░".repeat(10 - full))
    )
}

/// Pad painted text by what shows, not by its colour codes.
fn pad(text: &str, width: usize) -> String {
    let mut shown = 0;
    let mut inside = false;
    for c in text.chars() {
        match (inside, c) {
            (false, '\x1b') => inside = true,
            (true, 'm') => inside = false,
            (false, _) => shown += 1,
            _ => {}
        }
    }
    format!("{text}{}", " ".repeat(width.saturating_sub(shown)))
}

/// Turn the daily export on or off, or say where it stands.
pub fn learning(store: &Store, state: &str) -> Result<()> {
    let mut saved = store.distill_settings()?;
    match state {
        "on" => saved.enabled = true,
        "off" => saved.enabled = false,
        "status" => {}
        _ => return Err("say on, off or status. For one export now, run it without a word".into()),
    }
    store.set_distill_settings(&saved)?;
    let last = store.mark("distill", "last")?;
    if saved.enabled {
        println!("{} Learning is {}.", dot(GREEN), paint(GREEN, "on"));
        println!(
            "  While the board runs, your sessions from the past {} days are exported once a day",
            saved.days
        );
        println!(
            "  to ~/.vespol/distill. Nothing leaves this machine, and nothing is trained for you."
        );
    } else {
        println!("{} Learning is {}.", paint(DIM, "○"), paint(BOLD, "off"));
        println!("  Nothing is collected. An export you already made stays where it is.");
    }
    if last > 0 {
        println!(
            "  The last export holds {} examples.",
            store.mark("distill", "examples")?
        );
    }
    println!();
    println!("  {}", paint(BOLD, "The three steps"));
    println!("  1  vespol distill on            collect, once a day");
    println!("  2  sh ~/.vespol/distill/train.sh    train a student, when you choose");
    println!("  3  vespol use tasks ollama:NAME     give the student the first try");
    println!(
        "  {}",
        paint(
            DIM,
            "What is kept and how far back: vespol open, then Stack. Off again: vespol distill off"
        )
    );
    Ok(())
}

/// What happens when an agent tries what only the person decides.
pub fn guard(store: &Store, mode: Option<&str>) -> Result<()> {
    let now = store.guard_mode()?;
    let rank = |m: &str| ["refuse", "ask", "allow"].iter().position(|x| *x == m);
    if let Some(mode) = mode {
        let (Some(new), Some(old)) = (rank(mode), rank(&now)) else {
            return Err("the guard is ask, refuse or allow".into());
        };
        // Tightening is free. Loosening is yours to confirm, at a terminal.
        if new > old && !sure(&format!("Loosen the guard from {now} to {mode}?"))? {
            println!("Nothing changed.");
            return Ok(());
        }
        store.set_guard_mode(mode)?;
    }
    let now = store.guard_mode()?;
    println!(
        "{}",
        paint(
            BOLD,
            "When an agent tries to install, download, hand out jobs or start agents"
        )
    );
    for (name, code, what) in [
        (
            "ask",
            YELLOW,
            "The call is handed to you, and runs only if you allow it. Claude Code only: other tools are refused.",
        ),
        (
            "refuse",
            GREEN,
            "The call is stopped, and the agent is told to ask you.",
        ),
        (
            "allow",
            RED,
            "The call runs. Your other guards still apply.",
        ),
    ] {
        let mark = if name == now {
            dot(code)
        } else {
            paint(DIM, "○")
        };
        println!(
            "  {mark} {} {what}",
            paint(if name == now { code } else { DIM }, &format!("{name:<7}"))
        );
    }
    println!(
        "  {}",
        paint(DIM, "Change it: vespol guard ask, refuse or allow")
    );
    Ok(())
}

pub fn setup(name: Option<&str>) -> Result<()> {
    let Some(name) = name else {
        println!("{}", paint(BOLD, "What vespol can help you set up"));
        println!();
        for k in &CATALOGUE {
            let state = if stack::on_path(k.program) {
                paint(GREEN, "installed")
            } else {
                "not installed".into()
            };
            println!("  {:<10} {state:<24} {}", k.name, k.what);
            println!("  {:<10} {}", "", paint(DIM, k.repo));
        }
        println!();
        println!(
            "Install one: {}. It shows the command and asks twice.",
            paint(BOLD, "vespol setup NAME")
        );
        println!();
        println!("{}", paint(BOLD, "Goes well on top"));
        println!(
            "{}",
            paint(DIM, "Links only. vespol installs none of these.")
        );
        println!();
        for (name, what, link, how) in stack::EXTRAS {
            println!("  {} {what}", paint(BOLD, &format!("{name:<11}")));
            println!("  {:<11} {how}.", "");
            println!("  {:<11} {}", "", paint(DIM, link));
        }
        return Ok(());
    };
    let known = CATALOGUE
        .iter()
        .find(|k| k.name == name)
        .ok_or_else(|| format!("vespol does not know {name:?}. See the list: vespol setup"))?;
    if stack::on_path(known.program) {
        println!("{} is already installed.", known.name);
        return Ok(());
    }
    println!("{}: {}", paint(BOLD, known.name), known.what);
    println!("Its project: {}", known.repo);
    if known.install.is_empty() {
        println!(
            "Its project installs it with a script. vespol does not run scripts from the web for you."
        );
        println!("Read it first, then run it yourself:");
        println!("  {}", known.by_hand);
        return Ok(());
    }
    let program = known.install.split_whitespace().next().unwrap_or("");
    if !stack::on_path(program) {
        println!("This needs {program}, which is not on this machine. The command would be:");
        println!("  {}", known.install);
        return Ok(());
    }
    println!("The command its project gives, and what vespol would run:");
    println!("  {}", paint(BOLD, known.install));
    println!("It installs software on this machine from outside. vespol has not checked it.");
    if !twice("Run it?", known.name)? {
        println!("Nothing was installed.");
        return Ok(());
    }
    // The command is one of the fixed lines above, never something typed in.
    let status = Command::new("sh").args(["-c", known.install]).status()?;
    if !status.success() {
        return Err(format!("the install of {} did not finish", known.name).into());
    }
    println!(
        "{} is installed. See your stack: {}",
        known.name,
        paint(BOLD, "vespol stack")
    );
    Ok(())
}

pub fn pull(model: Option<&str>) -> Result<()> {
    let free = stack::disk_free();
    let Some(model) = model else {
        let have = stack::local_models();
        println!("{}", paint(BOLD, "Models to start from"));
        println!();
        for (name, what, _) in MODELS {
            let state = match have.iter().find(|m| m.name == name) {
                Some(m) => paint(GREEN, &format!("here, {}", size(m.bytes))),
                None => match stack::download_size(name) {
                    Ok(bytes) => format!("{} to download", size(bytes)),
                    Err(_) => "size not known right now".into(),
                },
            };
            println!("  {name:<18} {state:<28} {what}");
        }
        println!();
        if let Some(free) = free {
            println!("You have {} free.", size(free));
        }
        println!(
            "Get one: {}. Any name from Ollama's library works.",
            paint(BOLD, "vespol pull NAME")
        );
        println!("It tells you the size and asks twice before it downloads.");
        return Ok(());
    };
    let name = stack::model_name(model)?;
    if !stack::on_path("ollama") {
        return Err(
            "Ollama is not installed. It is what downloads and runs the model: vespol setup ollama"
                .into(),
        );
    }
    stack::ollama("/api/version", None, Duration::from_secs(2))?;
    if stack::local_models().iter().any(|m| m.name == name) {
        println!("{name} is already on this machine.");
        return Ok(());
    }
    let bytes = stack::download_size(name)?;
    let free =
        free.ok_or("vespol could not read how much room the disk has, so it will not download")?;
    println!(
        "{} is a download of {}.",
        paint(BOLD, name),
        paint(BOLD, &size(bytes))
    );
    if bytes + SPARE > free {
        return Err(format!(
            "you have {} free, and that would leave less than {}. Nothing was downloaded",
            size(free),
            size(SPARE)
        )
        .into());
    }
    println!(
        "You have {} free. After it: about {}.",
        size(free),
        size(free - bytes)
    );
    if let Some(memory) = stack::memory()
        && bytes as f64 > memory as f64 * 0.7
    {
        println!(
            "This machine has {} of memory. A model this size will run slowly here, if at all.",
            size(memory)
        );
    }
    println!(
        "It comes from Ollama's library and is stored by Ollama. Remove it later: ollama rm {name}"
    );
    if !twice("Download it?", name)? {
        println!("Nothing was downloaded.");
        return Ok(());
    }
    let status = Command::new("ollama").args(["pull", name]).status()?;
    if !status.success() {
        return Err(format!("the download of {name} did not finish").into());
    }
    println!(
        "{name} is here. Give it a job: {}",
        paint(BOLD, &format!("vespol use helper ollama:{name}"))
    );
    Ok(())
}

pub fn use_role(
    store: &Store,
    role: Option<&str>,
    runner: Option<&str>,
    command: Option<&str>,
    off: bool,
) -> Result<()> {
    let Some(role) = role else {
        let found = stack::runners(&stack::local_models());
        println!(
            "{}",
            paint(BOLD, "Jobs, and what on this machine can take each")
        );
        for (name, what) in ROLES {
            let now = store
                .role(name)?
                .map_or("not set".to_string(), |r| r.runner);
            println!();
            println!("  {}  {what}. Now: {now}", paint(BOLD, name));
            for r in found.iter().filter(|r| r.roles.iter().any(|x| x == name)) {
                println!(
                    "    vespol use {name} {}{}",
                    r.id,
                    if r.local {
                        paint(DIM, "   local, free")
                    } else {
                        String::new()
                    }
                );
            }
        }
        println!();
        println!(
            "{}",
            paint(
                DIM,
                "Your own agent: vespol use tasks NAME --command 'your command'. It gets the task in $VESPOL_PROMPT."
            )
        );
        return Ok(());
    };
    if off {
        let was = store.drop_role(role)?;
        println!(
            "{}",
            if was {
                format!("Nobody has {role} now.")
            } else {
                format!("{role} was not set.")
            }
        );
        return Ok(());
    }
    let runner =
        runner.ok_or("say who takes it: vespol use ROLE RUNNER. See the choices: vespol use")?;
    match command {
        Some(command) => {
            // A command that runs on this machine later is the person's to set.
            println!(
                "{role} would go to a command of your own, run through sh when a task is tried:"
            );
            println!("  {command}");
            if !twice("Set it?", runner)? {
                println!("Nothing was changed.");
                return Ok(());
            }
            store.set_role(role, runner, command)?
        }
        None => store.pick_role(role, runner)?,
    }
    let free = if stack::is_local(runner) {
        " It runs on this machine, so its tokens are free."
    } else {
        ""
    };
    println!("{role} now goes to {runner}.{free}");
    Ok(())
}

fn three(text: &str) -> Result<[f64; 3]> {
    let parsed: Vec<f64> = text
        .split(',')
        .filter_map(|n| n.trim().parse().ok())
        .collect();
    match parsed[..] {
        [a, b, c] if a >= 0.0 && b >= 0.0 && c >= 0.0 => Ok([a, b, c]),
        _ => Err("a price is three numbers, dollars per million tokens read, cached and written, such as 3,0.3,15".into()),
    }
}

pub fn rate(store: &Store, pattern: Option<&str>, rates: Option<&str>, off: bool) -> Result<()> {
    match (pattern, rates) {
        (Some(pattern), _) if off => {
            let was = store.drop_rule("", "rate", pattern)?;
            println!(
                "{}",
                if was {
                    format!("No price for {pattern} now.")
                } else {
                    format!("{pattern} had no price.")
                }
            );
        }
        (Some(pattern), Some(rates)) => {
            let [a, b, c] = three(rates)?;
            store.drop_rule("", "rate", pattern)?;
            store.add_rule("", "rate", pattern, &format!("{a},{b},{c}"))?;
            println!(
                "Models matching {pattern} are priced at ${a} read, ${b} cached and ${c} written per million tokens."
            );
        }
        _ => {
            let set = store.rules("", "rate")?;
            if set.is_empty() {
                println!(
                    "No prices set. vespol ships none, because they change: look yours up and set it."
                );
                println!(
                    "  vespol rate 'MODEL*' READ,CACHED,WRITTEN     dollars per million tokens"
                );
            }
            for (pattern, rates) in set {
                println!("  {pattern:<28} {rates}");
            }
            println!(
                "{}",
                paint(
                    DIM,
                    "A model that runs on this machine is always priced at zero."
                )
            );
        }
    }
    Ok(())
}

pub fn cost(store: &Store, board: Option<&str>, limit: usize, rates: Option<&str>) -> Result<()> {
    let fallback = rates.map(three).transpose()?;
    let costs = store.costs(board, fallback)?;
    if costs.is_empty() {
        println!("No token counts yet. They come from your sessions: vespol import");
        return Ok(());
    }
    let priced = costs.iter().any(|c| c.dollars.is_some_and(|d| d > 0.0));
    let price = |dollars: Option<f64>, local: bool| match dollars {
        _ if !priced => String::new(),
        _ if local => format!(" {:>9}", "free"),
        Some(d) => format!(" {:>9}", format!("${d:.2}")),
        None => format!(" {:>9}", "-"),
    };
    let about = if priced { "     about" } else { "" };
    println!(
        "{}",
        paint(
            DIM,
            &format!(
                "{:>10} {:>10} {:>10}{about}  {:<22} agent",
                "read", "cached", "written", "model"
            )
        )
    );
    for c in costs.iter().take(limit) {
        let model = match (&c.model, c.local) {
            (Some(m), true) => format!("{m} (local)"),
            (Some(m), false) => m.clone(),
            (None, _) => String::new(),
        };
        let model: String = model.chars().take(22).collect();
        println!(
            "{:>10} {:>10} {:>10}{}  {model:<22} {}",
            count(c.fresh),
            count(c.cached),
            count(c.written),
            price(c.dollars, c.local),
            c.label
        );
    }
    if costs.len() > 1 {
        let sum = |f: fn(&stack::Cost) -> i64| costs.iter().map(f).sum::<i64>();
        let dollars: f64 = costs.iter().filter_map(|c| c.dollars).sum();
        println!(
            "{:>10} {:>10} {:>10}{}  {:<22} {}",
            count(sum(|c| c.fresh)),
            count(sum(|c| c.cached)),
            count(sum(|c| c.written)),
            price(Some(dollars), false),
            "",
            paint(BOLD, &format!("all {} agents", costs.len()))
        );
    }
    let local: i64 = costs
        .iter()
        .filter(|c| c.local)
        .map(|c| c.fresh + c.cached + c.written)
        .sum();
    if local > 0 {
        println!(
            "{}",
            paint(
                DIM,
                &format!("{} tokens ran on this machine, for free.", count(local))
            )
        );
    }
    let paid = || costs.iter().filter(|c| !c.local);
    let (read, cached): (i64, i64) = paid().fold((0, 0), |(r, c), x| (r + x.fresh, c + x.cached));
    if read + cached > 100_000 {
        println!(
            "{}",
            paint(
                DIM,
                &format!(
                    "{}% of what paid models read came from their prompt cache, which is billed at a fraction.",
                    cached * 100 / (read + cached)
                )
            )
        );
        // Writes to the cache are a small share of tokens and can be a large
        // share of the bill, so they are shown apart.
        let wrote: i64 = paid().map(|c| c.cache_written).sum();
        if wrote > 0 {
            let spend: f64 = paid().filter_map(|c| c.input_dollars).sum();
            let writes: f64 = paid().filter_map(|c| c.write_dollars).sum();
            let of_spend = if spend > 0.0 {
                format!(
                    " and about {:.0}% of what input cost",
                    writes * 100.0 / spend
                )
            } else {
                String::new()
            };
            println!(
                "{}",
                paint(
                    DIM,
                    &format!(
                        "Writes to the cache were {}% of paid input tokens{of_spend}.",
                        wrote * 100 / (read + cached)
                    )
                )
            );
        }
        // A long session that reuses little pays full price again and again.
        let cold = paid()
            .filter(|c| c.fresh + c.cached > 200_000 && c.cached * 2 < c.fresh + c.cached)
            .count();
        if cold > 0 {
            println!(
                "{}",
                paint(
                    DIM,
                    &format!(
                        "{cold} long {} reused under half of it. Changing the model, the tools or the start of the prompt mid-session resets the cache.",
                        if cold == 1 { "session" } else { "sessions" }
                    )
                )
            );
        }
    }
    if priced && costs.iter().any(|c| c.dollars.is_none()) {
        println!(
            "{}",
            paint(
                DIM,
                "A dash means no price is set for that model: vespol rate"
            )
        );
    } else if !priced {
        println!("{}", paint(DIM, "Add rough prices per model: vespol rate"));
    }
    if costs.iter().any(|c| c.author.starts_with("subagent-")) {
        println!("{}", paint(DIM, "Did the subagents pay off? vespol spawns"));
    }
    Ok(())
}

/// The MCP tools, from a terminal: list them, or call one the way an agent
/// would and print what it gets back.
pub fn tools(store: &Store, name: Option<&str>, args: Option<&str>) -> Result<()> {
    let all = vespol::mcp::tools();
    let Some(name) = name else {
        println!(
            "{}",
            paint(BOLD, "What an agent can do on the board, through MCP")
        );
        println!();
        for t in all.as_array().into_iter().flatten() {
            let what = t["description"].as_str().unwrap_or("");
            let first = what.split_inclusive(". ").next().unwrap_or(what).trim();
            let takes: Vec<&str> = t["inputSchema"]["properties"]
                .as_object()
                .into_iter()
                .flatten()
                .map(|(k, _)| k.as_str())
                .collect();
            println!(
                "  {:<9} {first}",
                paint(BOLD, &format!("{:<9}", t["name"].as_str().unwrap_or("")))
            );
            if !takes.is_empty() {
                println!(
                    "  {:<9} {}",
                    "",
                    paint(DIM, &format!("takes: {}", takes.join(", ")))
                );
            }
        }
        println!();
        println!(
            "Try one the way an agent would: {}",
            paint(BOLD, "vespol tools agents '{\"days\": 2}'")
        );
        println!(
            "{}",
            paint(
                DIM,
                "Guard rails, approvals, installs and downloads are not here. Those are yours."
            )
        );
        return Ok(());
    };
    let arguments: serde_json::Value = match args {
        Some(text) => {
            serde_json::from_str(text).map_err(|e| format!("the arguments are not JSON: {e}"))?
        }
        None => serde_json::json!({}),
    };
    let author = crate::login().unwrap_or_else(|| "human".into());
    let reply = vespol::mcp::call(
        store,
        Some(&author),
        &serde_json::json!({ "name": name, "arguments": arguments }),
    );
    let text = reply["content"][0]["text"].as_str().unwrap_or("");
    if reply["isError"] == true {
        return Err(text.to_string().into());
    }
    // JSON is easier to read spread out. Text is printed as it is.
    match serde_json::from_str::<serde_json::Value>(text) {
        Ok(value) if value.is_array() || value.is_object() => {
            println!("{}", serde_json::to_string_pretty(&value)?)
        }
        _ => println!("{text}"),
    }
    Ok(())
}

pub fn tidy(store: &Store) -> Result<()> {
    let Some(model) = store.role_model("helper")? else {
        return Err(
            "no local model has the helper job. Set one: vespol use helper ollama:MODEL".into(),
        );
    };
    println!("Asking {model}. This can take a minute.");
    let done = stack::help(store, now_ms(), 12)?;
    println!(
        "Sorted {} waiting messages, titled {} sessions, summed up {} sessions.",
        done.sorted, done.titled, done.summed
    );
    Ok(())
}

/// Teacher and student: write what the teacher's sessions did as a
/// training set for a local model. vespol stops there. It does not train.
pub fn distill(
    store: &Store,
    out: &Path,
    answers: bool,
    opt: vespol::distill::steps::Options,
    quiet: bool,
) -> Result<()> {
    let home = crate::home();
    let (examples, set) = if answers {
        let (found, set) = vespol::distill::examples(store, opt.since)?;
        // Every tenth example is kept apart, to test the student on.
        (found.into_iter().enumerate().collect::<Vec<_>>(), set)
    } else {
        vespol::distill::steps::examples(
            &home.join(".claude").join("projects"),
            &home.join(".pi").join("agent").join("sessions"),
            &opt,
        )?
    };
    let left_out = [
        (set.failed, "stopped midway or ended on a failed command"),
        (set.other_tools, "used a tool the student does not have"),
        (set.too_long, "were too long for a small model"),
        (set.looped, "made the same call three times"),
        (set.held_back, "may hold a key or a password"),
    ];
    store.set_mark("distill", "examples", examples.len() as i64)?;
    store.set_mark("distill", "last", now_ms())?;
    if examples.is_empty() && quiet {
        return Ok(());
    }
    if examples.is_empty() {
        println!("Nothing to learn from in that time.");
        for (n, why) in left_out.iter().filter(|(n, _)| *n > 0) {
            println!("  {n} {why}");
        }
        return Ok(());
    }
    std::fs::create_dir_all(out)?;
    let (mut train, mut valid) = (String::new(), String::new());
    for (group, example) in &examples {
        // Every tenth session is kept apart whole, so the student is tested
        // on work it has not seen a part of.
        let file = if group % 10 == 9 {
            &mut valid
        } else {
            &mut train
        };
        file.push_str(&example.to_string());
        file.push('\n');
    }
    std::fs::write(out.join("train.jsonl"), train)?;
    std::fs::write(out.join("valid.jsonl"), valid)?;
    std::fs::write(
        out.join("train.sh"),
        TRAIN.replace("DATA", &out.to_string_lossy()),
    )?;
    if quiet {
        return Ok(());
    }
    println!(
        "{} examples from {} sessions, about {} tokens, in {}",
        set.examples,
        set.sessions,
        count((set.chars / 4) as i64),
        out.display()
    );
    if answers {
        println!(
            "Questions and answers only. Without --answers you get what the agent did, call by call."
        );
    } else {
        println!(
            "Each is one request with its tool calls, their results and the final answer, as Pi would make the calls."
        );
        if set.corrections > 0 {
            println!(
                "Of these, {} show the second runner fixing what the first could not. Only those: --corrections",
                set.corrections
            );
        }
    }
    let gone: usize = left_out.iter().map(|(n, _)| n).sum();
    if gone > 0 {
        println!(
            "{}",
            paint(
                DIM,
                &format!(
                    "Left out: {}.",
                    left_out
                        .iter()
                        .filter(|(n, _)| *n > 0)
                        .map(|(n, why)| format!("{n} {why}"))
                        .collect::<Vec<_>>()
                        .join(", ")
                )
            )
        );
    }
    if set.examples < 500 {
        println!(
            "{}",
            paint(
                DIM,
                "That is few. The studies that moved a small coding model used thousands. Expect a change in habits, not in skill."
            )
        );
    }
    println!();
    println!("{}", paint(BOLD, "Before you train"));
    println!(
        "  Read the file. The filter for secrets is coarse, and a model can repeat what it was trained on."
    );
    if opt.teacher.is_none() {
        println!(
            "  Check the terms of your paid plan. Some do not allow training a model on their answers."
        );
        println!("  A larger local model can be the teacher instead: --teacher 'qwen3-coder*'");
    }
    println!();
    println!("{}", paint(BOLD, "Then"));
    println!(
        "  1. Read and run {}. It holds the training commands. vespol does not run them.",
        out.join("train.sh").display()
    );
    println!("  2. Let the new model try tasks first: vespol use tasks pi:ollama/NAME");
    println!(
        "  3. vespol stack shows how many checks it passes, next to the model you had before."
    );
    Ok(())
}

/// Written next to the data. A person reads it, fills in the model and runs it.
const TRAIN: &str = r#"#!/bin/sh
# Fine-tune a small model on the examples in this folder, on a Mac, with mlx-lm.
# vespol wrote this file and does not run it. Read it, set BASE, then: sh train.sh
# Flags change between versions: check `mlx_lm.lora --help` first.
set -e
BASE="${BASE:?set BASE to a model in MLX form, the student to train}"
DATA="DATA"

# 1. Train low-rank adapters. The base model is downloaded if it is not here
#    yet, which can be several GB.
mlx_lm.lora --model "$BASE" --train --data "$DATA" --iters 600 --adapter-path "$DATA/adapters"

# 2. Merge the adapters into the model.
mlx_lm.fuse --model "$BASE" --adapter-path "$DATA/adapters" --save-path "$DATA/fused"

# 3. Turn the result into a GGUF file with llama.cpp's convert_hf_to_gguf.py,
#    write a Modelfile with one line, `FROM ./student.gguf`, and then:
#      ollama create my-student -f Modelfile
#      vespol use tasks pi:ollama/my-student
echo "Trained. Convert $DATA/fused to GGUF, then: ollama create my-student -f Modelfile"
"#;

/// The command that has this runner work on `prompt`, without asking.
fn agent(role: &Role, prompt: &str) -> Result<Command> {
    let runner = role.runner.as_str();
    let mut command;
    if !role.command.is_empty() {
        // Typed by the person with `vespol use --command`. The task goes in
        // through the environment, so its text is never part of the script.
        command = Command::new("sh");
        command
            .args(["-c", &role.command])
            .env("VESPOL_PROMPT", prompt);
    } else if let Some((provider, model)) =
        runner.strip_prefix("pi:").and_then(|m| m.split_once('/'))
    {
        command = Command::new("pi");
        command.args(["-p", "--provider", provider, "--model", model, prompt]);
    } else if runner == "claude" {
        command = Command::new("claude");
        command.args(["-p", "--permission-mode", "acceptEdits", prompt]);
    } else if runner == "codex" {
        command = Command::new("codex");
        command.args(["exec", "-s", "workspace-write", prompt]);
    } else {
        return Err(format!("vespol does not know how to start {runner}. Give it a command: vespol use tasks {runner} --command '...'").into());
    }
    Ok(command)
}

/// Let the runner work, for at most [`TRY_LIMIT`]. True if it ran to the end.
fn work(role: &Role, prompt: &str, folder: &Path) -> Result<bool> {
    let mut child = agent(role, prompt)?
        .current_dir(folder)
        .stdin(std::process::Stdio::null())
        .spawn()
        .map_err(|e| format!("could not start {}: {e}", role.runner))?;
    let started = Instant::now();
    loop {
        if child.try_wait()?.is_some() {
            return Ok(true);
        }
        if started.elapsed() > TRY_LIMIT {
            end_children(child.id());
            let _ = child.kill();
            let _ = child.wait();
            return Ok(false);
        }
        std::thread::sleep(Duration::from_millis(300));
    }
}

/// End everything a process started, the deepest first, so an agent that
/// ran out of time does not keep changing files through its own children.
/// Kept simple: asks `pgrep` who the children are. Unix only.
fn end_children(pid: u32) {
    let Ok(out) = Command::new("pgrep")
        .args(["-P", &pid.to_string()])
        .output()
    else {
        return;
    };
    for child in String::from_utf8_lossy(&out.stdout).split_whitespace() {
        if let Ok(child) = child.parse::<u32>() {
            end_children(child);
            let _ = Command::new("kill").arg(child.to_string()).status();
        }
    }
}

/// What the agent is told. The task title was written by a person or an
/// agent on the board, so it is given as the task and nothing more.
pub fn brief(title: &str, check: &str, failed: &str, passed_on: bool) -> String {
    let mut text = format!(
        "Do this task in the current folder:\n{title}\n\nYou are done when this command passes: {check}\nChange only what the task needs. Do not change the check or the tests to make them pass."
    );
    if passed_on {
        text.push_str("\n\nAnother agent tried this first and could not get the check to pass. Its changes are still in the folder: look at them, keep what is right and fix the rest.");
    }
    if !failed.is_empty() {
        text.push_str(&format!(
            "\n\nThe check failed after the last try.\n{failed}"
        ));
    }
    text
}

/// Cheap first, paid on failure: the runner with the `tasks` job tries, the
/// folder's check decides, and after `tries` failures the `escalate` runner
/// gets the task with the failing test and its values attached.
pub fn try_task(store: &Store, id: i64, tries: u32, every: bool) -> Result<()> {
    let task = store.task(id)?;
    if task.state == "done" {
        return Err(format!("#{id} is already done").into());
    }
    let folder = std::env::current_dir()?;
    let check = store.check(&folder.to_string_lossy())?.ok_or(
        "set a check for this folder first, so vespol can tell when the task is done: vespol check \"cargo test\"",
    )?;
    let first = store
        .role("tasks")?
        .ok_or("say who tries tasks first: vespol use tasks RUNNER. See the choices: vespol use")?;
    let mut plan = vec![(first, tries.clamp(1, 5))];
    if let Some(second) = store.role("escalate")? {
        plan.push((second, 1));
    }
    let say = |body: String| {
        store.post(NewMessage {
            board: task.board.clone(),
            author: "vespol".into(),
            kind: "agent".into(),
            to: Some("human".into()),
            body,
            ..Default::default()
        })
    };
    // The title came from the board, where agents write too. The person
    // sees it, and who gets it, before anything starts.
    for (role, _) in &plan {
        agent(role, "")?;
    }
    // Codex stops at once outside a git repository, which would read as a
    // failed check.
    let in_git = || {
        Command::new("git")
            .args(["rev-parse", "--git-dir"])
            .output()
            .is_ok_and(|o| o.status.success())
    };
    if plan.iter().any(|(role, _)| role.runner == "codex") && !in_git() {
        return Err("codex only works inside a git repository. Run `git init` here, or give the job to another runner with `vespol use`".into());
    }
    let runners: Vec<&str> = plan.iter().map(|(role, _)| role.runner.as_str()).collect();
    println!("Task #{id}, as it stands on the board:");
    println!("  {}", paint(BOLD, &task.title));
    println!("It goes to {}, judged by: {check}", runners.join(", then "));
    println!("They change files in {} without asking.", folder.display());
    if !sure("Start?")? {
        println!("Not started.");
        return Ok(());
    }
    let mut failed = String::new();
    let mut story = Vec::new();
    for (step, (role, times)) in plan.iter().enumerate() {
        // A first runner that rarely passes costs time and gains nothing,
        // so the task goes straight to the next one. Its record decides.
        if !every
            && step + 1 < plan.len()
            && let Some((chance, all)) = store.chance(&role.runner, &task.title)?
            && chance < stack::SKIP_UNDER
        {
            let chance = (chance * 100.0).round();
            println!(
                "{}",
                paint(
                    DIM,
                    &format!(
                        "Skipping {}: about {chance}% likely to pass, going by its last {all} tries on tasks like this. Give it a try anyway: --all",
                        role.runner
                    )
                )
            );
            story.push(format!(
                "{} was skipped, at about {chance}% likely to pass by its record on tasks like this",
                role.runner
            ));
            continue;
        }
        for n in 1..=*times {
            println!(
                "{}",
                paint(
                    BOLD,
                    &format!("#{id}: {} tries, {n} of {times}", role.runner)
                )
            );
            store.move_task(id, "doing", Some(&role.runner))?;
            let prompt = brief(&task.title, &check, &failed, step > 0);
            let started = std::time::Instant::now();
            let finished = match work(role, &prompt, &folder) {
                Ok(finished) => finished,
                Err(e) => {
                    store.move_task(id, "todo", None)?;
                    return Err(e);
                }
            };
            let (passed, output) =
                crate::hooks::run_check(&check, &folder, Duration::from_secs(600));
            store.add_try(
                id,
                &role.runner,
                passed,
                started.elapsed().as_millis() as i64,
                now_ms(),
            )?;
            if passed {
                store.move_task(id, "done", Some(&role.runner))?;
                story.push(format!("{} passed the check on try {n}", role.runner));
                say(format!(
                    "Task #{id} is done: {}.\n{}\nLook at the changes before you keep them: vespol changes",
                    task.title,
                    story.join(". ")
                ))?;
                println!(
                    "{}",
                    paint(GREEN, &format!("#{id} is done. {}.", story.join(". ")))
                );
                return Ok(());
            }
            failed = crate::hooks::failure(&output, 30);
            story.push(format!(
                "{} failed try {n}{}",
                role.runner,
                if finished { "" } else { ", out of time" }
            ));
            println!("The check failed.");
        }
    }
    store.move_task(id, "todo", None)?;
    say(format!(
        "Needs you: nobody got task #{id} to pass its check: {}.\n{}.\n\n{failed}",
        task.title,
        story.join(". ")
    ))?;
    Err(format!(
        "#{id} is back under to do. {}. It is in your inbox with the failing output",
        story.join(". ")
    )
    .into())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_runner_is_started_without_a_shell_reading_the_task() {
        let role = |runner: &str, command: &str| Role {
            role: "tasks".into(),
            runner: runner.into(),
            command: command.into(),
        };
        let nasty = "fix it; rm -rf ~ $(id)";
        let pi = agent(&role("pi:ollama/gpt-oss-pi", ""), nasty).unwrap();
        let args: Vec<_> = pi
            .get_args()
            .map(|a| a.to_string_lossy().into_owned())
            .collect();
        assert_eq!(
            args,
            ["-p", "--provider", "ollama", "--model", "gpt-oss-pi", nasty]
        );
        assert_eq!(
            agent(&role("claude", ""), nasty).unwrap().get_program(),
            "claude"
        );
        assert_eq!(
            agent(&role("codex", ""), nasty)
                .unwrap()
                .get_args()
                .last()
                .unwrap(),
            nasty
        );
        // A person's own command gets the task through the environment.
        let own = agent(&role("mine", "./agent.sh"), nasty).unwrap();
        assert!(own.get_args().all(|a| a != nasty));
        assert!(
            own.get_envs()
                .any(|(k, v)| k == "VESPOL_PROMPT" && v.unwrap() == nasty)
        );
        assert!(agent(&role("someone", ""), nasty).is_err());
    }

    #[test]
    fn the_second_runner_is_told_what_failed() {
        let first = brief("Fix the tax test", "cargo test", "", false);
        assert!(
            first.contains("Fix the tax test")
                && first.contains("cargo test")
                && !first.contains("Another agent")
        );
        let later = brief("Fix the tax test", "cargo test", "left: 1\nright: 2", true);
        assert!(later.contains("Another agent tried this first") && later.contains("left: 1"));
        assert!(three("3,0.3,15").is_ok() && three("3,x").is_err() && three("-1,0,0").is_err());
    }
}
