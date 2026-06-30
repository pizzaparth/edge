//! The local lab: serves the built site and keeps experiments on disk. Loopback only.

use std::fs;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use edge::lab::experiment::{read, valid_id};
use edge::lab::ledger::Entry;
use serde_json::{Value, json};
use tiny_http::{Header, Method, Request, Response, Server};

use crate::store::Store;

/// Largest experiment accepted, in bytes.
const LIMIT: u64 = 32 * 1024 * 1024;

pub struct Lab {
    pub site: PathBuf,
    pub store: Store,
}

/// Status, content type, and body.
type Reply = (u16, &'static str, Vec<u8>);

fn json(status: u16, value: &Value) -> Reply {
    (status, "application/json", value.to_string().into_bytes())
}

fn refuse(status: u16, message: &str) -> Reply {
    json(status, &json!({ "error": message }))
}

fn header<'a>(request: &'a Request, name: &'static str) -> Option<&'a str> {
    request.headers().iter().find(|h| h.field.equiv(name)).map(|h| h.value.as_str())
}

/// The text sent with a request, or the answer that refuses it.
fn body(request: &mut Request) -> Result<String, Reply> {
    let mut body = String::new();
    let mut reader = request.as_reader().take(LIMIT + 1);
    if reader.read_to_string(&mut body).is_err() {
        return Err(refuse(400, "The request could not be read."));
    }
    if body.len() as u64 > LIMIT {
        return Err(refuse(413, "The request is too large."));
    }
    Ok(body)
}

impl Lab {
    pub fn serve(&self, server: &Server) {
        for mut request in server.incoming_requests() {
            let (status, kind, body) = self.answer(&mut request);
            let field = |n: &str, v: &str| Header::from_bytes(n, v).expect("a valid header");
            let response = Response::from_data(body)
                .with_status_code(status)
                .with_header(field("content-type", kind))
                .with_header(field("cache-control", "no-store"))
                .with_header(field("x-content-type-options", "nosniff"));
            // The browser may have gone away, and then there is nobody to tell.
            let _ = request.respond(response);
        }
    }

    fn answer(&self, request: &mut Request) -> Reply {
        // A page on another site can reach localhost through a rebound domain name.
        let host = header(request, "host").unwrap_or("");
        let host = host.rsplit_once(':').map_or(host, |h| h.0);
        if !["localhost", "127.0.0.1"].contains(&host) {
            return refuse(403, "Unknown host.");
        }
        let url = request.url().to_string();
        let path = url.split(['?', '#']).next().unwrap_or("/");
        if let Some(rest) = path.strip_prefix("/api/") {
            return self.api(request, rest);
        }
        if *request.method() != Method::Get {
            return refuse(405, "Read only.");
        }
        self.file(path)
    }

    fn file(&self, path: &str) -> Reply {
        let relative = Path::new(path.trim_start_matches('/'));
        if !relative.components().all(|c| matches!(c, Component::Normal(_))) {
            return refuse(403, "Not allowed.");
        }
        let mut file = self.site.join(relative);
        if file.is_dir() {
            file.push("index.html");
        }
        let kind = match file.extension().and_then(|e| e.to_str()).unwrap_or("") {
            "html" => "text/html; charset=utf-8",
            "js" => "text/javascript; charset=utf-8",
            "css" => "text/css; charset=utf-8",
            "csv" => "text/csv; charset=utf-8",
            "json" => "application/json",
            "wasm" => "application/wasm",
            "svg" => "image/svg+xml",
            "png" => "image/png",
            "jpg" => "image/jpeg",
            "webp" => "image/webp",
            "woff2" => "font/woff2",
            _ => "application/octet-stream",
        };
        fs::read(&file).map_or_else(|_| refuse(404, "Not found."), |body| (200, kind, body))
    }

    fn api(&self, request: &mut Request, path: &str) -> Reply {
        let method = request.method().clone();
        // Browsers do not let other sites send this header without permission, which is never
        // given.
        if method != Method::Get && header(request, "x-edge") != Some("1") {
            return refuse(403, "Missing header.");
        }
        match (&method, path) {
            (Method::Get, "health") => {
                json(200, &json!({ "edge": true, "folder": self.store.folder }))
            }
            (Method::Get, "experiments") => {
                json(200, &serde_json::to_value(self.store.list()).expect("plain data"))
            }
            (Method::Get, "ledger") => {
                json(200, &serde_json::to_value(self.store.ledger()).expect("plain data"))
            }
            (Method::Post, "ledger") => self.log(request),
            (_, path) => match path.strip_prefix("experiments/").filter(|id| valid_id(id)) {
                Some(id) if method == Method::Put => self.save(request, id),
                Some(id) if method == Method::Delete => match self.store.remove(id) {
                    Ok(()) => json(200, &json!({ "removed": id })),
                    Err(e) => refuse(500, &e.to_string()),
                },
                _ => refuse(404, "Not found."),
            },
        }
    }

    fn log(&self, request: &mut Request) -> Reply {
        let body = match body(request) {
            Ok(body) => body,
            Err(reply) => return reply,
        };
        match serde_json::from_str::<Entry>(&body) {
            Err(_) => refuse(400, "This is not a line for the log."),
            Ok(entry) => match self.store.log(&entry) {
                Ok(()) => json(200, &json!({ "logged": entry.id })),
                Err(e) => refuse(500, &e.to_string()),
            },
        }
    }

    fn save(&self, request: &mut Request, id: &str) -> Reply {
        let body = match body(request) {
            Ok(body) => body,
            Err(reply) => return reply,
        };
        match read(&body) {
            Err(e) => refuse(400, &e.to_string()),
            Ok(e) if e.id != id => refuse(400, "The id does not match."),
            Ok(e) => match self.store.save(&e) {
                Ok(_) => json(200, &json!({ "saved": id })),
                Err(e) => refuse(500, &e.to_string()),
            },
        }
    }
}
