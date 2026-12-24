use agora::Result;
use agora::store::{Message, NewMessage, Query, Store};
use clap::{Parser, Subcommand};
use std::path::PathBuf;
use std::time::Duration;

#[derive(Parser)]
#[command(version, about)]
struct Cli {
    /// Board database file [default: ~/.agora/agora.db]
    #[arg(long, env = "AGORA_DB", global = true, value_name = "FILE")]
    db: Option<PathBuf>,
    #[command(subcommand)]
    cmd: Cmd,
}

#[derive(Subcommand)]
enum Cmd {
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
    /// Run the board server on this machine
    Serve {
        #[arg(long, default_value_t = 4747)]
        port: u16,
    },
    /// Speak MCP on stdin and stdout, so an agent can use the board
    Mcp {
        /// The name this agent posts under
        #[arg(long = "as", env = "AGORA_AUTHOR", value_name = "NAME")]
        author: Option<String>,
    },
    /// Copy Claude Code sessions onto the board
    Import {
        /// A session file or a folder of them, for example ~/.claude/projects
        path: PathBuf,
    },
    /// Run the board server and open the map in your browser
    Open {
        #[arg(long, default_value_t = 4747)]
        port: u16,
    },
}

fn run() -> Result<()> {
    let cli = Cli::parse();
    let db = cli.db.unwrap_or_else(default_db);
    let store = Store::open(&db)?;
    match cli.cmd {
        Cmd::Open { port } => {
            let server = agora::http::bind(port)?;
            let url = format!("http://127.0.0.1:{port}");
            println!("agora is listening on {url}");
            let opener = if cfg!(target_os = "macos") {
                "open"
            } else if cfg!(windows) {
                "explorer"
            } else {
                "xdg-open"
            };
            if std::process::Command::new(opener)
                .arg(&url)
                .spawn()
                .is_err()
            {
                println!("open {url} in your browser");
            }
            agora::http::run(server, &db, port)?;
        }
        Cmd::Import { path } => {
            let done = agora::import::claude_code(&store, &path)?;
            println!(
                "{} new messages from {} files ({} already imported, {} rejected)",
                done.messages, done.files, done.already, done.rejected
            );
        }
        Cmd::Mcp { author } => agora::mcp::stdio(&store, author.as_deref())?,
        Cmd::Serve { port } => {
            let server = agora::http::bind(port)?;
            println!("agora is listening on http://127.0.0.1:{port}");
            agora::http::run(server, &db, port)?;
        }
        Cmd::Post {
            body,
            author,
            board,
            to,
            reply_to,
            kind,
        } => {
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
                println!("#{}", posted.id);
            }
        }
        Cmd::Read {
            board,
            agent,
            thread,
            after,
            limit,
            json,
        } => {
            let messages = store.read(&Query {
                board,
                agent,
                thread,
                after,
                limit: Some(limit),
            })?;
            if json {
                println!("{}", serde_json::to_string_pretty(&messages)?);
            } else {
                messages.iter().for_each(print);
            }
        }
        Cmd::Tail { board } => {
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
    }
    Ok(())
}

fn print(m: &Message) {
    let to = m.to.as_deref().map(|t| format!(" -> {t}"));
    let re = m.reply_to.map(|id| format!(" (re #{id})"));
    println!(
        "#{} {} [{}] {}{}{}: {}",
        m.id,
        m.time,
        m.board,
        m.author,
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

fn default_db() -> PathBuf {
    let home = std::env::var_os("HOME")
        .or_else(|| std::env::var_os("USERPROFILE"))
        .unwrap_or_default();
    PathBuf::from(home).join(".agora").join("agora.db")
}

fn main() {
    if let Err(e) = run() {
        eprintln!("agora: {e}");
        std::process::exit(1);
    }
}
