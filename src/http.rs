//! The HTTP API. Local only: it listens on 127.0.0.1 and has no auth.

use crate::Result;
use crate::store::{NewMessage, Query, Store};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::io::Read;
use std::path::Path;
use std::sync::Arc;
use tiny_http::{Header, Method, Request, Response, Server};

// Kept simple: a fixed pool of blocking workers, each with its own SQLite
// connection. Plenty for a local board. Move to an async server when the UI
// needs push updates instead of polling.
const WORKERS: usize = 4;
const MAX_REQUEST: u64 = 2 << 20;
const JSON: &str = "application/json";

/// Status, content type, body.
type Reply = (u16, &'static str, String);

pub fn bind(port: u16) -> Result<Server> {
    Server::http(("127.0.0.1", port))
        .map_err(|e| format!("cannot listen on port {port}: {e}").into())
}

pub fn run(server: Server, db: &Path, port: u16) -> Result<()> {
    let server = Arc::new(server);
    let workers = (0..WORKERS)
        .map(|_| {
            let server = Arc::clone(&server);
            let store = Store::open(db)?;
            Ok(std::thread::spawn(move || {
                for mut req in server.incoming_requests() {
                    // The page's font is the one reply that is not text.
                    if req.url() == "/geist.woff2" {
                        let font = &include_bytes!("../ui/geist.woff2")[..];
                        let kind =
                            Header::from_bytes("Content-Type", "font/woff2").expect("valid header");
                        let _ = req.respond(Response::from_data(font).with_header(kind));
                        continue;
                    }
                    let (status, content_type, body) = route(&store, &mut req, port);
                    let header =
                        Header::from_bytes("Content-Type", content_type).expect("valid header");
                    let response = Response::from_string(body)
                        .with_status_code(status)
                        .with_header(header);
                    let _ = req.respond(response);
                }
            }))
        })
        .collect::<Result<Vec<_>>>()?;
    for worker in workers {
        let _ = worker.join();
    }
    Ok(())
}

fn route(store: &Store, req: &mut Request, port: u16) -> Reply {
    if !is_local(req, port) {
        return error(403, "requests must come from this machine");
    }
    let method = req.method().clone();
    let url = req.url().to_string();
    let (path, query) = url.split_once('?').unwrap_or((&url, ""));
    let result = match (&method, path) {
        (Method::Get, "/api/messages") => parse_query(query)
            .and_then(|q| store.read(&q))
            .and_then(json),
        (Method::Post, "/api/messages") => json_body::<NewMessage>(req)
            .and_then(|m| store.post(m))
            .and_then(json),
        (Method::Get, "/api/graph") => parse_query(query)
            .and_then(|q| store.graph(q.board.as_deref()))
            .and_then(json),
        (Method::Get, "/api/boards") => store.boards().and_then(json),
        (Method::Get, "/api/files") => {
            let now = std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .map_or(0, |d| d.as_millis() as i64);
            store.shared_files(now - 86_400_000).and_then(json)
        }
        (Method::Get, "/api/tasks") => store.tasks(param(query, "board").as_deref()).and_then(json),
        (Method::Post, "/api/tasks") => json_body::<serde_json::Value>(req)
            .and_then(|v| match (v["id"].as_i64(), v["title"].as_str()) {
                (Some(id), _) => {
                    store.move_task(id, v["state"].as_str().unwrap_or(""), v["owner"].as_str())
                }
                (None, Some(title)) => store.add_task(v["board"].as_str().unwrap_or("main"), title),
                (None, None) => Err("title or id is required".into()),
            })
            .and_then(json),
        (Method::Get, "/api/approvals") => store.approvals().and_then(json),
        (Method::Post, "/api/approvals") => json_body::<serde_json::Value>(req)
            .and_then(|v| match v["id"].as_i64() {
                Some(id) => store.decide(
                    id,
                    // Giving up on a request is for the session that made it.
                    match v["decision"].as_str() {
                        Some("allow") => "allow",
                        Some("deny") => "deny",
                        _ => "",
                    },
                    v["reason"].as_str().filter(|r| !r.trim().is_empty()),
                ),
                None => Err("id is required".into()),
            })
            .and_then(|()| json(serde_json::json!({ "ok": true }))),
        (Method::Get, "/api/agent") => match param(query, "id") {
            Some(id) => about(store, &id).and_then(json),
            None => Err("id is required".into()),
        },
        (Method::Get, "/api/stack") => stack(store).and_then(json),
        // The page may hand a job to something that is already on this
        // machine, by name. It cannot write a command.
        (Method::Post, "/api/stack") => json_body::<serde_json::Value>(req)
            .and_then(|v| {
                store.pick_role(
                    v["role"].as_str().unwrap_or(""),
                    v["runner"].as_str().unwrap_or(""),
                )
            })
            .and_then(|()| json(serde_json::json!({ "ok": true }))),
        (Method::Get, "/api/size") => match param(query, "model") {
            Some(model) => crate::stack::download_size(&model).and_then(|bytes| {
                json(serde_json::json!({ "bytes": bytes, "free": crate::stack::disk_free() }))
            }),
            None => Err("model is required".into()),
        },
        // An install or a download from the page takes two requests: one
        // that says what would run and hands back a code, and one with that
        // code and the name typed out. Only fixed lines from the catalogue
        // and Ollama library models can be asked for.
        (Method::Post, "/api/setup") => {
            json_body::<serde_json::Value>(req).and_then(|v| match v["code"].as_str() {
                Some(code) => crate::stack::start(code, v["typed"].as_str().unwrap_or(""))
                    .and_then(|()| json(serde_json::json!({ "ok": true }))),
                None => crate::stack::plan(
                    v["kind"].as_str().unwrap_or(""),
                    v["name"].as_str().unwrap_or(""),
                )
                .and_then(json),
            })
        }
        (Method::Get, "/api/distill") => store.distill_settings().and_then(json),
        (Method::Post, "/api/distill") => json_body::<serde_json::Value>(req).and_then(|v| {
            let settings: crate::distill::Settings = serde_json::from_value(v["settings"].clone())?;
            store.set_distill_settings(&settings)?;
            if v["count"] == true {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_or(0, |d| d.as_millis() as i64);
                return json(crate::distill::count(store, &settings, now)?);
            }
            json(serde_json::json!({ "ok": true }))
        }),
        (Method::Get, "/api/sorted") => store.sorted().and_then(json),
        (Method::Get, "/api/search") => store
            .search(
                &param(query, "q").unwrap_or_default(),
                param(query, "board").as_deref(),
                50,
            )
            .and_then(json),
        (Method::Get, "/api/version") => store.version().and_then(json),
        (Method::Post, "/api/handled") => json_body::<serde_json::Value>(req)
            .and_then(|v| match v["id"].as_i64() {
                Some(id) => store.handle(id),
                None => Err("id is required".into()),
            })
            .and_then(|()| json(serde_json::json!({ "ok": true }))),
        (Method::Get, "/") => {
            let page = include_str!("../ui/index.html");
            return (200, "text/html; charset=utf-8", page.to_string());
        }
        (Method::Post, "/mcp") => {
            return match json_body::<serde_json::Value>(req) {
                // A small job can run for minutes, and this server has four
                // workers. It is for clients that run `vespol mcp` themselves.
                Ok(request) if request["params"]["name"] == "offload" => error(
                    400,
                    "offload is not served over HTTP. Use it through `vespol mcp`",
                ),
                Ok(request) => match crate::mcp::handle(store, None, &request) {
                    Some(reply) => (200, JSON, reply.to_string()),
                    // A notification: accepted, nothing to say back.
                    None => (202, JSON, String::new()),
                },
                Err(e) => error(400, &e.to_string()),
            };
        }
        (Method::Get, "/mcp") => return error(405, "this server does not open event streams"),
        _ => return error(404, "not found"),
    };
    match result {
        Ok(body) => (200, JSON, body),
        Err(e) => error(400, &e.to_string()),
    }
}

/// An agent's page, with the model it runs on and where it stopped.
fn about(store: &Store, id: &str) -> Result<serde_json::Value> {
    let mut page = serde_json::to_value(store.profile(id)?)?;
    if let Some((provider, model)) = store.model_of(id)? {
        page["local"] = crate::stack::is_local(&provider).into();
        page["model"] = model.into();
    }
    if let Some((_, summary)) = store.handoff(id)?
        && !summary.is_empty()
    {
        page["handoff"] = summary.into();
    }
    Ok(page)
}

/// The stack, with how the cheap-first tries went and what agents can call.
fn stack(store: &Store) -> Result<serde_json::Value> {
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_millis() as i64);
    let mut stack = serde_json::to_value(store.stack()?)?;
    stack["tries"] = serde_json::to_value(store.tries(now - 30 * 86_400_000)?)?;
    stack["jobs"] = serde_json::to_value(crate::stack::jobs())?;
    stack["distill"] = serde_json::to_value(store.distill_settings()?)?;
    stack["learning"] = serde_json::json!({
        "examples": store.mark("distill", "examples")?,
        "last": store.mark("distill", "last")?,
    });
    stack["guard"] = store.guard_mode()?.into();
    stack["costs"] = serde_json::to_value(store.costs(None, None)?)?;
    stack["mcp"] = crate::mcp::tools()
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| serde_json::json!([t["name"], t["description"]]))
        .collect();
    Ok(stack)
}

/// The board trusts whoever can reach it, and agents act on what they read
/// there. So a web page open in the user's browser must not be able to post.
/// Checking Host stops DNS rebinding; checking Origin stops cross-site
/// requests. `json_body` also insists on a JSON content type, which browsers
/// will not send across sites without a preflight we never answer.
fn is_local(req: &Request, port: u16) -> bool {
    let hosts = [format!("127.0.0.1:{port}"), format!("localhost:{port}")];
    let host_ok = header(req, "Host").is_some_and(|h| hosts.iter().any(|ok| ok == h));
    let origin_ok = header(req, "Origin")
        .is_none_or(|o| hosts.iter().any(|ok| o.strip_prefix("http://") == Some(ok)));
    // A page on another site can still make the browser send a plain GET.
    // Browsers say where a request came from. Only the page itself may
    // call the API.
    let api = req.url().starts_with("/api") || req.url().starts_with("/mcp");
    let site_ok =
        !api || header(req, "Sec-Fetch-Site").is_none_or(|s| s == "same-origin" || s == "none");
    host_ok && origin_ok && site_ok
}

fn header<'a>(req: &'a Request, name: &'static str) -> Option<&'a str> {
    req.headers()
        .iter()
        .find(|h| h.field.equiv(name))
        .map(|h| h.value.as_str())
}

/// One value from the query string. Empty counts as not given.
fn param(query: &str, key: &str) -> Option<String> {
    form_urlencoded::parse(query.as_bytes())
        .find(|(k, v)| k == key && !v.is_empty())
        .map(|(_, v)| v.into_owned())
}

fn parse_query(query: &str) -> Result<Query> {
    let mut q = Query::default();
    for (key, value) in form_urlencoded::parse(query.as_bytes()) {
        if value.is_empty() {
            continue;
        }
        match &*key {
            "board" => q.board = Some(value.into_owned()),
            "said" => q.said = Some(value.into_owned()),
            "agent" => q.agent = Some(value.into_owned()),
            "thread" => q.thread = Some(value.parse()?),
            "after" => q.after = Some(value.parse()?),
            "since" => q.since = Some(value.parse()?),
            "limit" => q.limit = Some(value.parse()?),
            "waiting" => q.waiting = value == "1" || value == "true",
            _ => {}
        }
    }
    Ok(q)
}

fn json_body<T: DeserializeOwned>(req: &mut Request) -> Result<T> {
    if !header(req, "Content-Type").is_some_and(|c| c.starts_with(JSON)) {
        return Err("Content-Type must be application/json".into());
    }
    let mut text = String::new();
    req.as_reader()
        .take(MAX_REQUEST)
        .read_to_string(&mut text)?;
    Ok(serde_json::from_str(&text)?)
}

fn json<T: Serialize>(value: T) -> Result<String> {
    Ok(serde_json::to_string(&value)?)
}

fn error(status: u16, message: &str) -> Reply {
    let body = serde_json::json!({ "error": message });
    (status, JSON, body.to_string())
}
