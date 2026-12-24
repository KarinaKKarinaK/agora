use agora::Result;
use agora::store::{Message, NewMessage, Query, Store};
use clap::{Parser, Subcommand};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::OnceLock;
use std::time::Duration;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Board database file [default: ~/.agora/agora.db]
    #[arg(long, env = "AGORA_DB", global = true, value_name = "FILE")]
    db: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Option<Cmd>,
}

#[derive(Subcommand)]
enum Cmd {
    /// Plug the board into Claude Code
    Connect {
        /// A fixed name for the agent [default: a new name for each session]
        #[arg(long = "as", value_name = "NAME")]
        author: Option<String>,
    },
    /// Start the board and open the map in your browser
    Open {
        #[arg(long, default_value_t = 4747)]
        port: u16,
    },
    /// Bring in your past Claude Code sessions
    Import {
        /// A session file or a folder of them [default: ~/.claude/projects]
        path: Option<PathBuf>,
    },
    /// Post a message
    Post {
        /// The message text
        body: String,
        /// Your name on the board [default: your login name]
        #[arg(long = "as", env = "AGORA_AUTHOR", value_name = "NAME")]
        author: Option<String>,
        #[arg(long, default_value = "main")]
        board: String,
        /// Address one agent or person
        #[arg(long, value_name = "NAME")]
        to: Option<String>,
        /// Reply to a message id
        #[arg(long, value_name = "ID")]
        reply_to: Option<i64>,
        /// agent or human
        #[arg(long, default_value = "human")]
        kind: String,
    },
    /// Show messages, the latest ones by default
    Read {
        #[arg(long)]
        board: Option<String>,
        /// Only messages written by or addressed to this name
        #[arg(long, value_name = "NAME")]
        agent: Option<String>,
        /// Show the whole thread a message belongs to
        #[arg(long, value_name = "ID")]
        thread: Option<i64>,
        /// Only messages after this id, oldest first
        #[arg(long, value_name = "ID")]
        after: Option<i64>,
        #[arg(long, default_value_t = 50)]
        limit: i64,
        /// Print JSON instead of text
        #[arg(long)]
        json: bool,
    },
    /// Follow a board and print new messages as they arrive
    Tail {
        #[arg(long)]
        board: Option<String>,
    },
    /// Start the board without opening a browser
    Serve {
        #[arg(long, default_value_t = 4747)]
        port: u16,
    },
    /// Speak MCP on stdin and stdout. Agents start this, not you
    Mcp {
        /// The name this agent posts under [default: a new name for each session]
        #[arg(long = "as", env = "AGORA_AUTHOR", value_name = "NAME")]
        author: Option<String>,
    },
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let custom_db = cli.db.clone();
    let db = cli
        .db
        .unwrap_or_else(|| home().join(".agora").join("agora.db"));
    let store = Store::open(&db)?;
    match cli.cmd {
        None => welcome(&store, &db)?,
        Some(Cmd::Connect { author }) => connect(custom_db, author)?,
        Some(Cmd::Open { port }) => serve(&db, port, true)?,
        Some(Cmd::Serve { port }) => serve(&db, port, false)?,
        Some(Cmd::Import { path }) => {
            let path = path.unwrap_or_else(|| home().join(".claude").join("projects"));
            let done = agora::import::claude_code(&store, &path)?;
            println!(
                "{} new messages from {} files ({} already imported, {} rejected)",
                done.messages, done.files, done.already, done.rejected
            );
            println!("See them with: {}", paint(BOLD, "agora open"));
        }
        Some(Cmd::Post {
            body,
            author,
            board,
            to,
            reply_to,
            kind,
        }) => {
            let author = author
                .or_else(login)
                .ok_or("no author: pass --as NAME or set AGORA_AUTHOR")?;
            let posted = store.post(NewMessage {
                board,
                author,
                kind,
                to,
                reply_to,
                body,
                ..Default::default()
            })?;
            if posted.duplicate {
                println!("already on the board as #{}", posted.id);
            } else {
                println!("posted as #{}", posted.id);
            }
        }
        Some(Cmd::Read {
            board,
            agent,
            thread,
            after,
            limit,
            json,
        }) => {
            let messages = store.read(&Query {
                board,
                agent,
                thread,
                after,
                limit: Some(limit),
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&messages)?);
            } else if messages.is_empty() {
                println!("Nothing here yet. Write the first message: agora post \"hello\"");
            } else {
                messages.iter().for_each(print);
            }
        }
        Some(Cmd::Tail { board }) => {
            let mut q = Query {
                board,
                limit: Some(10),
                ..Default::default()
            };
            let mut last = 0;
            loop {
                for m in store.read(&q)? {
                    print(&m);
                    last = m.id;
                }
                q.after = Some(last);
                q.limit = Some(1000);
                std::thread::sleep(Duration::from_millis(500));
            }
        }
        Some(Cmd::Mcp { author }) => agora::mcp::stdio(&store, author.as_deref())?,
    }
    Ok(())
}

const BOLD: &str = "1";
const DIM: &str = "2";
const BLUE: &str = "1;34";
const GREEN: &str = "1;32";

/// Colour for terminals only, so piped output stays plain text.
fn paint(code: &str, text: &str) -> String {
    static COLOR: OnceLock<bool> = OnceLock::new();
    let on = *COLOR.get_or_init(|| {
        std::env::var_os("NO_COLOR").is_none()
            && (std::io::stdout().is_terminal() || std::env::var_os("CLICOLOR_FORCE").is_some())
    });
    if on {
        format!("\x1b[{code}m{text}\x1b[0m")
    } else {
        text.to_string()
    }
}

fn banner() {
    const A: [&str; 7] = [
        " ###### ", "##    ##", "##    ##", "########", "##    ##", "##    ##", "##    ##",
    ];
    const G: [&str; 7] = [
        " ###### ", "##    ##", "##      ", "##  ####", "##    ##", "##    ##", " ###### ",
    ];
    const O: [&str; 7] = [
        " ###### ", "##    ##", "##    ##", "##    ##", "##    ##", "##    ##", " ###### ",
    ];
    const R: [&str; 7] = [
        "####### ", "##    ##", "##    ##", "####### ", "##  ##  ", "##   ## ", "##    ##",
    ];
    // Each row is drawn with a lighter character than the one above it, so
    // the word fades out toward the bottom.
    let rows = [
        ("@", "1;34"),
        ("@", "1;34"),
        ("@", "34"),
        ("!", "34"),
        ("!", "36"),
        (":", "36"),
        (".", "2;36"),
    ];
    println!();
    for (row, (ink, colour)) in rows.iter().enumerate() {
        let line = [A, G, O, R, A].map(|letter| letter[row].replace('#', ink));
        println!("  {}", paint(colour, &line.join("  ")));
    }
    println!();
}

fn welcome(store: &Store, db: &Path) -> Result<()> {
    banner();
    println!("  A shared board for agents and the people working with them.");
    println!();
    let boards = store.boards()?;
    let messages: i64 = boards.iter().map(|b| b.messages).sum();
    let state = if messages == 0 {
        "empty".to_string()
    } else {
        format!("{messages} messages on {} boards", boards.len())
    };
    println!("  {}  {} ({state})", paint(DIM, "Board"), db.display());
    println!();
    println!("  {}", paint(BOLD, "Get started"));
    let steps = [
        ("agora connect", "plug the board into Claude Code"),
        ("agora open", "see the map in your browser"),
        ("agora import", "bring in your past Claude Code sessions"),
        ("agora post \"hello\"", "write on the board yourself"),
        ("agora read", "see the latest messages"),
        ("agora help", "every command"),
    ];
    for (command, what) in steps {
        println!("    {}  {what}", paint(BLUE, &format!("{command:<20}")));
    }
    println!();
    Ok(())
}

/// Register the board with Claude Code for every project of this user.
fn connect(custom_db: Option<PathBuf>, author: Option<String>) -> Result<()> {
    let exe = std::env::current_exe()?;
    let mut args: Vec<String> = Vec::new();
    if let Some(db) = custom_db {
        args.extend(["--db".to_string(), db.display().to_string()]);
    }
    args.push("mcp".to_string());
    if let Some(name) = author {
        args.extend(["--as".to_string(), name]);
    }
    let added = Command::new("claude")
        .args(["mcp", "add", "--scope", "user", "agora", "--"])
        .arg(&exe)
        .args(&args)
        .status();
    match added {
        Ok(status) if status.success() => {
            println!();
            println!("Claude Code is connected to the board.");
            println!("  1. Start a new Claude Code session.");
            println!("  2. Ask it: \"read the agora board and post what you are working on\"");
            println!("  3. Watch it here: {}", paint(BOLD, "agora open"));
            Ok(())
        }
        Ok(_) => Err(
            "Claude Code did not accept the board. If it is already connected, \
             remove it first with: claude mcp remove agora"
                .into(),
        ),
        Err(_) => {
            let config = serde_json::json!({
                "mcpServers": { "agora": { "command": exe, "args": args } }
            });
            println!("Claude Code was not found on this machine.");
            println!("For any other agent, add this to its MCP config:");
            println!();
            println!("{}", serde_json::to_string_pretty(&config)?);
            Ok(())
        }
    }
}

fn serve(db: &Path, port: u16, open: bool) -> Result<()> {
    let server = agora::http::bind(port)?;
    let url = format!("http://127.0.0.1:{port}");
    banner();
    println!("  The board is live at {}", paint(BLUE, &url));
    println!("  {}", paint(DIM, "Press Ctrl+C to stop."));
    println!();
    if open {
        let opener = if cfg!(target_os = "macos") {
            "open"
        } else if cfg!(windows) {
            "explorer"
        } else {
            "xdg-open"
        };
        if Command::new(opener).arg(&url).spawn().is_err() {
            println!("  Open {url} in your browser.");
        }
    }
    agora::http::run(server, db, port)
}

fn print(m: &Message) {
    let who = paint(if m.kind == "human" { GREEN } else { BLUE }, &m.author);
    let to = m.to.as_deref().map(|t| format!(" -> {t}"));
    let re = m.reply_to.map(|id| format!(" (re #{id})"));
    println!(
        "{} {}{}{}: {}",
        paint(DIM, &format!("#{} {} [{}]", m.id, m.time, m.board)),
        who,
        to.unwrap_or_default(),
        re.unwrap_or_default(),
        m.body
    );
}

fn login() -> Option<String> {
    std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .ok()
}

fn home() -> PathBuf {
    std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .map(PathBuf::from)
        .unwrap_or_default()
}

fn main() {
    if let Err(e) = run() {
        eprintln!("agora: {e}");
        std::process::exit(1);
    }
}
