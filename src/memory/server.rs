//! The two tools an AI has over the memory, as a program it talks to: `kiri.exe --memory …`, one line of JSON for each
//! message on its input and its output (MCP over stdio). kiri hands it to each AI when it opens it, so there is nothing
//! to set up. It opens no window, and ends when nobody is listening.
//!
//! What it says of its tools is the same in every chat, word for word: it goes at the start of everything the AI reads,
//! and a change there would make the provider read it all again.

use std::io::{BufRead, Write};
use std::path::{Path, PathBuf};

use serde_json::{Value, json};

use super::store::{BODY, FILES, keep};
use super::{Ask, Entry, Kind, NAME, Place, Store, one};
use crate::guardado;
use crate::motor::texto;

/// What kiri is opened with to be this instead of a window.
const FLAG: &str = "--memory";
/// The version of the protocol it answers with when it is asked for one it does not know.
const PROTOCOL: &str = "2025-06-18";
const KNOWN: [&str; 4] = ["2024-11-05", "2025-03-26", PROTOCOL, "2025-11-25"];
const SAVE: &str = "memory_save";
const SEARCH: &str = "memory_search";
/// How many notes it gives if it is not told, and the most.
const GIVES: usize = 3;
const MOST: usize = 10;

/// How an AI has to open it.
#[derive(Debug, Clone, PartialEq)]
pub struct Tools {
    pub program: String,
    pub args: Vec<String>,
}

impl Tools {
    /// For a chat that works in that folder. Nothing, if it is not known where kiri is.
    pub fn new(folder: &Path, ai: &str, chat: u64) -> Option<Self> {
        let program = std::env::current_exe().ok()?.to_str()?.to_string();
        // Its place goes too: what opens it may not pass on where kiri keeps its things.
        let (data, chat) = (std::path::absolute(guardado::sitio()).ok()?, chat.to_string());
        let args = [FLAG, folder.to_str()?, data.to_str()?, ai, &chat];
        Some(Self { program, args: args.map(String::from).to_vec() })
    }

    /// For Claude, as arguments. In one piece each: as they take several, they would swallow what comes after. They are
    /// allowed from the start: asking the person each time it remembers something would be worse than not having it.
    pub fn for_claude(&self) -> [String; 2] {
        let servers = json!({"mcpServers": {NAME: {"command": self.program, "args": self.args}}});
        [
            format!("--mcp-config={servers}"),
            format!("--allowedTools=mcp__{NAME}__{SAVE},mcp__{NAME}__{SEARCH}"),
        ]
    }

    /// For Codex, as the settings of a conversation.
    pub fn for_codex(&self) -> Value {
        let server = json!({"command": self.program, "args": self.args, "default_tools_approval_mode": "approve"});
        json!({format!("mcp_servers.{NAME}"): server})
    }

    /// For those that speak the common protocol.
    pub fn for_the_rest(&self) -> Value {
        json!([{"name": NAME, "command": self.program, "args": self.args, "env": []}])
    }
}

/// Who it works for, and where.
pub struct Desk {
    place: Place,
    ai: String,
    chat: String,
}

impl Desk {
    pub fn new(folder: &Path, data: &Path, ai: &str, chat: &str) -> Self {
        Self { place: Place::of(folder, data), ai: ai.into(), chat: chat.into() }
    }

    /// What it answers to one message. Nothing, to those that ask for nothing.
    pub fn answers(&self, message: &Value) -> Option<Value> {
        let id = message.get("id").filter(|id| !id.is_null())?;
        let result = match texto(message, "method") {
            "initialize" => {
                let asked = texto(&message["params"], "protocolVersion");
                Ok(json!({
                    "protocolVersion": if KNOWN.contains(&asked) { asked } else { PROTOCOL },
                    "capabilities": {"tools": {}},
                    "serverInfo": {"name": NAME, "title": "kiri's memory", "version": env!("CARGO_PKG_VERSION")},
                    "instructions": "The memory of this project. Every AI that works on it in kiri shares it, also from an \
                        isolated copy and at the same time as you. Keeping it up is part of your work: the person never \
                        has to ask for it. If you also have a memory of your own, what is about the project goes in this \
                        one, as the other AIs cannot read yours.",
                }))
            }
            "ping" => Ok(json!({})),
            "tools/list" => Ok(json!({"tools": tools()})),
            "tools/call" => {
                let input = &message["params"]["arguments"];
                let said = match texto(&message["params"], "name") {
                    SAVE => self.saves(input),
                    SEARCH => self.searches(input),
                    other => Err(anyhow::anyhow!("there is no tool called {other}")),
                };
                let (said, wrong) = said.map_or_else(|error| (format!("{error:#}"), true), |said| (said, false));
                Ok(json!({"content": [{"type": "text", "text": said}], "isError": wrong}))
            }
            _ => Err(json!({"code": -32601, "message": "kiri's memory does not do this"})),
        };
        Some(match result {
            Ok(result) => json!({"jsonrpc": "2.0", "id": id, "result": result}),
            Err(error) => json!({"jsonrpc": "2.0", "id": id, "error": error}),
        })
    }

    fn saves(&self, input: &Value) -> anyhow::Result<String> {
        let (topic, body) = (texto(input, "topic").trim(), texto(input, "body").trim());
        anyhow::ensure!(!topic.is_empty() && !body.is_empty(), "Nothing was saved: it needs a topic and a body.");
        let long = body.chars().count();
        anyhow::ensure!(long <= BODY, "Nothing was saved: the body has {long} letters and can have {BODY}. Keep what matters.");
        let entry = Entry {
            kind: Kind::Saved,
            topic: topic.into(),
            body: body.into(),
            files: crate::motor::textos(&input["touched_files"]),
            ai: self.ai.clone(),
            chat: self.chat.clone(),
        };
        let saved = keep(&self.place, &entry)?;
        let how = if saved.replaced { ", in the place of yours on the same topic" } else { "" };
        let out = match saved.left_out.is_empty() {
            true => String::new(),
            false => format!(" Not in the project, so left out: {}.", saved.left_out.join(", ")),
        };
        Ok(format!("Saved{how}.{out}"))
    }

    fn searches(&self, input: &Value) -> anyhow::Result<String> {
        let limit = input["limit"].as_u64().map_or(GIVES, |limit| (limit as usize).clamp(1, MOST));
        let ask = Ask { words: texto(input, "query"), limit, not_from: None, closely: false };
        let notes = match Store::existing(&self.place) {
            Some(store) => store.search(ask)?,
            None => vec![],
        };
        if notes.is_empty() {
            return Ok("Nothing noted about that.".into());
        }
        Ok(notes.iter().map(|note| one(note, None)).collect::<Vec<_>>().join("\n\n"))
    }
}

fn tools() -> Value {
    // For Claude: they are there from the start, without having to look for them first.
    let always = json!({"anthropic/alwaysLoad": true});
    json!([
        {
            "name": SAVE,
            "description": "Keep one thing about this project that the next AI will need. Do it on your own, without being \
                asked and without announcing it, as soon as you know it and before you end your answer: what the person \
                decides, wants or corrects, and why; a trap; how something really works; what was tried and failed. If in \
                doubt, save it. Not your progress, not what the code or its documents already say, never a key or a \
                password. If a note is wrong or no longer so, save how it is now. Saving the same topic again replaces \
                yours.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "topic": {"type": "string", "description": "What it is about, in one line, with the words someone would look for."},
                    "body": {"type": "string", "description": "What you found out, in a few lines."},
                    "touched_files": {"type": "array", "items": {"type": "string"}, "maxItems": FILES,
                        "description": "The files it is about: when they change, the note is marked as stale."},
                },
                "required": ["topic", "body"],
            },
            "annotations": {"readOnlyHint": false, "destructiveHint": false, "idempotentHint": true, "openWorldHint": false},
            "_meta": always,
        },
        {
            "name": SEARCH,
            "description": "Look for what other chats, earlier or working right now, have noted about this project. Worth \
                it before exploring something that may be known already. Notes can be wrong, and say when their files \
                have changed since.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "query": {"type": "string", "description": "A few words of what you look for. Empty, for the latest."},
                    "limit": {"type": "integer", "minimum": 1, "maximum": MOST, "default": GIVES},
                },
                "required": ["query"],
            },
            "annotations": {"readOnlyHint": true, "openWorldHint": false},
            "_meta": always,
        },
    ])
}

/// If kiri has been opened to be this, it is until there is nobody at the other end. `false`: it is to open its window.
pub fn runs() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|first| first != FLAG) {
        return false;
    }
    let [folder, data] = [(); 2].map(|()| args.next().map(PathBuf::from).unwrap_or_default());
    let [ai, chat] = [(); 2].map(|()| args.next().unwrap_or_default().to_string_lossy().into_owned());
    if !folder.as_os_str().is_empty() && !data.as_os_str().is_empty() {
        serves(&Desk::new(&folder, &data, &ai, &chat), std::io::stdin().lock(), std::io::stdout().lock());
    }
    true
}

pub fn serves(desk: &Desk, mut hears: impl BufRead, mut says: impl Write) {
    let mut line = vec![];
    while hears.read_until(b'\n', &mut line).is_ok_and(|read| read > 0) {
        let answer = match serde_json::from_slice::<Value>(&line) {
            Ok(message) => desk.answers(&message),
            Err(_) if line.trim_ascii().is_empty() => None,
            Err(_) => Some(json!({"jsonrpc": "2.0", "id": null, "error": {"code": -32700, "message": "that is not JSON"}})),
        };
        if let Some(answer) = answer
            && writeln!(says, "{answer}").and_then(|()| says.flush()).is_err()
        {
            return;
        }
        line.clear();
    }
}
