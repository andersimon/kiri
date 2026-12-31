//! The lines between one program that holds several conversations and the chats that sit in it. Nothing here touches a
//! process, so it is tried with saved lines.
//!
//! What the chats ask goes out under numbers given here, so two of them never clash, and each answer goes back to the one
//! that asked, under its own number. What the program says goes to the chat whose session it names, or whose helper's.
//! A line that names nobody's is dropped, never sent to all, and what the program asks of nobody is told no.

use std::collections::HashMap;

use serde_json::{Value, json};

use crate::motor::texto;

/// Which chat, among those of every program.
pub type Chat = u32;

const HELLO: &str = "initialize";
const NEW: &str = "session/new";
const LOAD: &str = "session/load";
const PROMPT: &str = "session/prompt";
const CLOSE: &str = "session/close";
const CANCEL: &str = "session/cancel";
const OF_A_HELPER: &str = "opencode/session/child_update";

/// What a line makes happen.
#[derive(Debug, Clone, PartialEq)]
pub enum Act {
    /// To be written to the program.
    Program(Value),
    /// To be heard by that chat.
    Chat(Chat, Value),
    /// The program did not open for that chat: it is to have one to itself, where what it said to open is said again
    /// (`takes`).
    Alone(Chat),
    /// A session for a chat that had already left is open only now: it has been closed, and what it started is there.
    Late(Chat),
    /// It says the person is not signed in. It may not hear of a sign-in that comes after, so nobody else sits in it.
    Retire,
}

#[derive(PartialEq)]
enum Kind {
    Hello,
    /// A session being opened: a new one, or the one named.
    Opens(Option<String>),
    Turn,
    Other,
}

struct Asked {
    chat: Chat,
    /// Its own number for it.
    theirs: Value,
    kind: Kind,
}

#[derive(Default)]
struct Seated {
    session: Option<String>,
    helpers: Vec<String>,
    /// What it has said to get its session open, until it is: to be said again to another program.
    opening: Option<Vec<Value>>,
}

/// The program is greeted once, and the answer is kept for those who sit down later.
struct Hello {
    params: Value,
    answer: Option<Value>,
    waiting: Vec<(Chat, Value)>,
}

#[derive(Default)]
pub struct Router {
    number: u64,
    seated: HashMap<Chat, Seated>,
    asked: HashMap<u64, Asked>,
    /// The chat of each session, and of each helper's.
    sessions: HashMap<String, Chat>,
    /// What the program has asked and no chat has answered: its number, and whom.
    wants: Vec<(Value, Chat)>,
    hello: Option<Hello>,
    /// The program is one chat's alone: a refusal goes to it, as there is nowhere else for it to go.
    of_one: bool,
}

impl Router {
    /// For a program that is one chat's alone.
    pub fn of_one() -> Self {
        Self { of_one: true, ..Self::default() }
    }

    /// The sessions that are that chat's, its helpers' among them.
    pub fn sessions_of(&self, chat: Chat) -> Vec<String> {
        self.sessions.iter().filter(|(_, whose)| **whose == chat).map(|(session, _)| session.clone()).collect()
    }

    pub fn sits(&mut self, chat: Chat) {
        self.seated.insert(chat, Seated { opening: Some(vec![]), ..Seated::default() });
    }

    /// Whether that chat is still opening its session.
    pub fn opening(&self, chat: Chat) -> bool {
        self.seated.get(&chat).is_some_and(|seated| seated.opening.is_some())
    }

    /// Whether a chat here is in that conversation.
    pub fn holds(&self, session: &str) -> bool {
        self.sessions.contains_key(session)
    }

    /// A line from a chat.
    pub fn from_chat(&mut self, chat: Chat, line: Value) -> Vec<Act> {
        if !self.seated.contains_key(&chat) {
            return vec![];
        }
        let method = line["method"].as_str().map(String::from);
        let id = line.get("id").filter(|id| !id.is_null()).cloned();
        let session = line["params"]["sessionId"].as_str().map(String::from);
        let anothers = session.as_ref().and_then(|named| self.sessions.get(named)).is_some_and(|whose| *whose != chat);
        match (method.as_deref(), id) {
            // The answer to something the program asked: only from whom it was asked.
            (None, Some(id)) => {
                let Some(at) = self.wants.iter().position(|(one, whom)| *one == id && *whom == chat) else { return vec![] };
                self.wants.remove(at);
                vec![Act::Program(line)]
            }
            (None, None) => vec![],
            (Some(_), None) if anothers => vec![],
            (Some(_), None) => vec![Act::Program(line)],
            (Some(method), Some(id)) => {
                if matches!(method, HELLO | NEW | LOAD)
                    && let Some(said) = self.seated.get_mut(&chat).and_then(|seated| seated.opening.as_mut())
                {
                    said.push(line.clone());
                }
                match method {
                    HELLO => self.greets(chat, id, line),
                    // Two chats are never in one conversation.
                    LOAD if anothers => vec![self.alone(chat)],
                    _ if anothers => vec![Act::Chat(chat, refusal(&id, "That conversation is another chat's"))],
                    LOAD => {
                        // Noted as it is asked for: what was said before comes ahead of the answer.
                        if let (Some(session), Some(seated)) = (&session, self.seated.get_mut(&chat)) {
                            self.sessions.insert(session.clone(), chat);
                            seated.session = Some(session.clone());
                        }
                        vec![self.ask(chat, id, line, Kind::Opens(session))]
                    }
                    NEW => vec![self.ask(chat, id, line, Kind::Opens(None))],
                    PROMPT => vec![self.ask(chat, id, line, Kind::Turn)],
                    _ => vec![self.ask(chat, id, line, Kind::Other)],
                }
            }
        }
    }

    /// A line from the program.
    pub fn from_program(&mut self, line: Value) -> Vec<Act> {
        match line["method"].as_str() {
            None => self.answered(line),
            Some(OF_A_HELPER) => self.of_a_helper(line),
            Some(_) => self.said(line),
        }
    }

    /// The chat closes: what it has under way is stopped and its conversations are closed. Nobody else's is touched.
    pub fn leaves(&mut self, chat: Chat) -> Vec<Act> {
        let waiting: Vec<Value> = self.wants.iter().filter(|(_, whom)| *whom == chat).map(|(id, _)| id.clone()).collect();
        let in_a_turn = self.asked.values().any(|asked| asked.chat == chat && asked.kind == Kind::Turn);
        let Some(seated) = self.forgets(chat) else { return vec![] };
        let cancelled = |id| json!({"jsonrpc": "2.0", "id": id, "result": {"outcome": {"outcome": "cancelled"}}});
        let mut acts: Vec<Act> = waiting.into_iter().map(|id| Act::Program(cancelled(id))).collect();
        let Some(session) = &seated.session else { return acts };
        if in_a_turn {
            acts.push(Act::Program(json!({"jsonrpc": "2.0", "method": CANCEL, "params": {"sessionId": session}})));
        }
        // Closing a session does not stop its helpers: each one's is closed too.
        acts.extend(seated.helpers.iter().chain([session]).map(|one| self.closes(chat, one)));
        acts
    }

    /// Takes out a chat that is going elsewhere, and gives what it has said to open its session.
    pub fn takes(&mut self, chat: Chat) -> Vec<Value> {
        self.forgets(chat).and_then(|seated| seated.opening).unwrap_or_default()
    }

    /// The program has ended: who had its session open in it, and who was still opening it.
    pub fn dies(&self) -> (Vec<Chat>, Vec<Chat>) {
        self.seated.keys().copied().partition(|chat| !self.opening(*chat))
    }

    fn ask(&mut self, chat: Chat, theirs: Value, mut line: Value, kind: Kind) -> Act {
        self.number += 1;
        line["id"] = json!(self.number);
        self.asked.insert(self.number, Asked { chat, theirs, kind });
        Act::Program(line)
    }

    fn closes(&mut self, chat: Chat, session: &str) -> Act {
        let line = json!({"jsonrpc": "2.0", "method": CLOSE, "params": {"sessionId": session}});
        self.ask(chat, Value::Null, line, Kind::Other)
    }

    fn greets(&mut self, chat: Chat, id: Value, line: Value) -> Vec<Act> {
        let params = line["params"].clone();
        match &mut self.hello {
            None => {
                self.hello = Some(Hello { params, answer: None, waiting: vec![] });
                vec![self.ask(chat, id, line, Kind::Hello)]
            }
            // It would be answered what another chat asked for.
            Some(hello) if hello.params != params => vec![self.alone(chat)],
            Some(hello) => match &hello.answer {
                Some(answer) => vec![Act::Chat(chat, answers(&id, answer))],
                None => {
                    hello.waiting.push((chat, id));
                    vec![]
                }
            },
        }
    }

    fn forgets(&mut self, chat: Chat) -> Option<Seated> {
        self.sessions.retain(|_, whose| *whose != chat);
        self.wants.retain(|(_, whom)| *whom != chat);
        if let Some(hello) = &mut self.hello {
            hello.waiting.retain(|(one, _)| *one != chat);
        }
        self.seated.remove(&chat)
    }

    /// It is to have a program to itself. It stays until it goes, so that what it says meanwhile is kept; the
    /// conversation it asked for is let go at once.
    fn alone(&mut self, chat: Chat) -> Act {
        self.sessions.retain(|_, whose| *whose != chat);
        Act::Alone(chat)
    }

    fn answered(&mut self, mut line: Value) -> Vec<Act> {
        let Some(asked) = line["id"].as_u64().and_then(|number| self.asked.remove(&number)) else { return vec![] };
        let here = self.seated.contains_key(&asked.chat);
        let failed = line.get("error").is_some();
        let mut acts = if signed_out(&line["error"]) { vec![Act::Retire] } else { vec![] };
        match asked.kind {
            Kind::Hello if failed && self.of_one => {
                self.hello = None;
                if here {
                    line["id"] = asked.theirs;
                    acts.push(Act::Chat(asked.chat, line));
                }
            }
            Kind::Hello => {
                let waiting = self.hello.as_mut().map(|hello| std::mem::take(&mut hello.waiting)).unwrap_or_default();
                if failed {
                    // Each tries with a program of its own, which is then what says what is wrong.
                    self.hello = None;
                    let all = here.then_some(asked.chat).into_iter().chain(waiting.into_iter().map(|(chat, _)| chat));
                    let all: Vec<Chat> = all.collect();
                    acts.extend(all.into_iter().map(|chat| self.alone(chat)));
                    return acts;
                }
                let answer = line["result"].clone();
                if let Some(hello) = &mut self.hello {
                    hello.answer = Some(answer.clone());
                }
                if here {
                    line["id"] = asked.theirs;
                    acts.push(Act::Chat(asked.chat, line));
                }
                acts.extend(waiting.into_iter().map(|(chat, id)| Act::Chat(chat, answers(&id, &answer))));
            }
            Kind::Opens(loads) => {
                let session = line["result"]["sessionId"].as_str().map(String::from).or(loads).filter(|_| !failed);
                if !here {
                    if let Some(session) = session {
                        acts.push(self.closes(asked.chat, &session));
                    }
                    acts.push(Act::Late(asked.chat));
                } else if failed && !self.of_one {
                    acts.push(self.alone(asked.chat));
                } else {
                    if let (Some(session), Some(seated)) = (session, self.seated.get_mut(&asked.chat)) {
                        self.sessions.insert(session.clone(), asked.chat);
                        seated.session = Some(session);
                        seated.opening = None;
                    }
                    line["id"] = asked.theirs;
                    acts.push(Act::Chat(asked.chat, line));
                }
            }
            Kind::Turn | Kind::Other => {
                if here {
                    line["id"] = asked.theirs;
                    acts.push(Act::Chat(asked.chat, line));
                }
            }
        }
        acts
    }

    /// What a helper does, or how it stands: for the chat it descends from. Its own session is that chat's from then on.
    fn of_a_helper(&mut self, line: Value) -> Vec<Act> {
        let params = &line["params"];
        let above = ["rootSessionId", "parentSessionId"];
        let Some(&chat) = above.iter().find_map(|one| self.sessions.get(texto(params, one))) else { return vec![] };
        let helper = texto(params, "childSessionId");
        if !helper.is_empty()
            && let Some(seated) = self.seated.get_mut(&chat)
            && !seated.helpers.iter().any(|one| one == helper)
        {
            seated.helpers.push(helper.into());
            self.sessions.insert(helper.into(), chat);
        }
        vec![Act::Chat(chat, line)]
    }

    /// Something it says or asks of its own accord.
    fn said(&mut self, line: Value) -> Vec<Act> {
        let params = &line["params"];
        let helper = &params["toolCall"]["_meta"]["opencode/child-session"];
        let named = [texto(params, "sessionId"), texto(helper, "id")];
        let whose = named.iter().find_map(|one| self.sessions.get(*one)).copied().or_else(|| {
            // It takes back something it has asked.
            self.wants.iter().find(|(id, _)| *id == params["requestId"]).map(|(_, chat)| *chat)
        });
        let id = line.get("id").filter(|id| !id.is_null()).cloned();
        match (whose, id) {
            (Some(chat), Some(id)) => {
                self.wants.push((id, chat));
                vec![Act::Chat(chat, line)]
            }
            (Some(chat), None) => vec![Act::Chat(chat, line)],
            (None, Some(id)) => vec![Act::Program(refusal(&id, "No chat is in that conversation"))],
            (None, None) => vec![],
        }
    }
}

fn answers(id: &Value, result: &Value) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "result": result})
}

fn refusal(id: &Value, why: &str) -> Value {
    json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32601, "message": why}})
}

/// The same that a chat takes for not being signed in (`acp.rs`).
fn signed_out(error: &Value) -> bool {
    error["code"] == -32000 || texto(error, "message").contains("uthenticat")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn request(id: u64, method: &str, params: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params})
    }

    fn result(id: u64, result: Value) -> Value {
        json!({"jsonrpc": "2.0", "id": id, "result": result})
    }

    fn hello(id: u64) -> Value {
        request(id, HELLO, json!({"protocolVersion": 1, "clientCapabilities": {"terminal": false}}))
    }

    fn update(session: &str, text: &str) -> Value {
        json!({"jsonrpc": "2.0", "method": "session/update", "params": {"sessionId": session,
            "update": {"sessionUpdate": "agent_message_chunk", "content": {"type": "text", "text": text}}}})
    }

    fn sent(acts: &[Act]) -> Vec<&Value> {
        acts.iter().filter_map(|act| if let Act::Program(line) = act { Some(line) } else { None }).collect()
    }

    /// Two chats greeted and each in its session, `ses_a` and `ses_b`, as kiri and OpenCode 2.6.7 say it.
    fn two() -> Router {
        let mut router = Router::default();
        for (chat, session) in [(1, "ses_a"), (2, "ses_b")] {
            router.sits(chat);
            let greeted = router.from_chat(chat, hello(1));
            if let Some(line) = sent(&greeted).first() {
                router.from_program(result(line["id"].as_u64().unwrap(), json!({"protocolVersion": 1})));
            }
            let opens = router.from_chat(chat, request(2, NEW, json!({"cwd": "C:\\x", "mcpServers": []})));
            let number = sent(&opens)[0]["id"].as_u64().unwrap();
            router.from_program(result(number, json!({"sessionId": session})));
        }
        router
    }

    #[test]
    fn it_is_greeted_once_and_each_gets_the_answer_under_its_own_number() {
        let mut router = Router::default();
        router.sits(1);
        router.sits(2);
        assert_eq!(router.from_chat(1, hello(1)), [Act::Program(hello(1))]);
        // The second sits down before the first has been answered: it waits.
        assert_eq!(router.from_chat(2, hello(7)), []);
        let answer = json!({"protocolVersion": 1, "agentCapabilities": {"loadSession": true}});
        assert_eq!(router.from_program(result(1, answer.clone())), [
            Act::Chat(1, result(1, answer.clone())),
            Act::Chat(2, result(7, answer.clone())),
        ]);
        router.sits(3);
        assert_eq!(router.from_chat(3, hello(1)), [Act::Chat(3, result(1, answer))]);
        // One that would greet it another way would be answered what it did not ask for.
        router.sits(4);
        let other = request(1, HELLO, json!({"protocolVersion": 1, "clientCapabilities": {"terminal": true}}));
        assert_eq!(router.from_chat(4, other.clone()), [Act::Alone(4)]);
        assert_eq!(router.takes(4), [other]);
    }

    #[test]
    fn two_chats_numbers_never_clash_and_each_hears_only_its_own_session() {
        let mut router = two();
        let prompt = |session: &str| request(3, PROMPT, json!({"sessionId": session, "prompt": []}));
        let (a, b) = (router.from_chat(1, prompt("ses_a")), router.from_chat(2, prompt("ses_b")));
        let (a, b) = (sent(&a)[0]["id"].as_u64().unwrap(), sent(&b)[0]["id"].as_u64().unwrap());
        assert_ne!(a, b);
        assert_eq!(router.from_program(update("ses_b", "for b")), [Act::Chat(2, update("ses_b", "for b"))]);
        assert_eq!(router.from_program(update("ses_a", "for a")), [Act::Chat(1, update("ses_a", "for a"))]);
        let done = json!({"stopReason": "end_turn"});
        assert_eq!(router.from_program(result(b, done.clone())), [Act::Chat(2, result(3, done.clone()))]);
        assert_eq!(router.from_program(result(a, done.clone())), [Act::Chat(1, result(3, done))]);
        assert_eq!(router.from_program(result(a, json!({}))), [], "answered already");
    }

    #[test]
    fn a_line_of_nobodys_is_dropped_and_what_nobody_can_answer_is_told_no() {
        let mut router = two();
        assert_eq!(router.from_program(update("ses_gone", "whose?")), []);
        assert_eq!(router.from_program(json!({"jsonrpc": "2.0", "method": "something/global", "params": {}})), []);
        let asks = request(9, "session/request_permission", json!({"sessionId": "ses_gone"}));
        let told = router.from_program(asks);
        assert!(matches!(&told[..], [Act::Program(line)] if line["id"] == 9 && line["error"]["code"] == -32601), "{told:?}");
        // Nor does one chat speak of another's.
        let cancel = json!({"jsonrpc": "2.0", "method": CANCEL, "params": {"sessionId": "ses_b"}});
        assert_eq!(router.from_chat(1, cancel.clone()), []);
        assert_eq!(router.from_chat(2, cancel.clone()), [Act::Program(cancel)]);
    }

    #[test]
    fn what_opencode_asks_goes_to_its_chat_and_only_that_one_answers_it() {
        let mut router = two();
        let asks = request(5, "session/request_permission", json!({"sessionId": "ses_b", "toolCall": {"toolCallId": "c1"}}));
        assert_eq!(router.from_program(asks.clone()), [Act::Chat(2, asks)]);
        let yes = result(5, json!({"outcome": {"outcome": "selected", "optionId": "once"}}));
        assert_eq!(router.from_chat(1, yes.clone()), [], "not asked of it");
        assert_eq!(router.from_chat(2, yes.clone()), [Act::Program(yes.clone())]);
        assert_eq!(router.from_chat(2, yes), [], "once");
    }

    #[test]
    fn what_is_loaded_is_told_before_the_answer_and_no_two_chats_load_one() {
        let mut router = two();
        router.sits(3);
        router.from_chat(3, hello(1));
        let load = request(2, LOAD, json!({"sessionId": "ses_old", "cwd": "C:\\x", "mcpServers": []}));
        let number = sent(&router.from_chat(3, load))[0]["id"].as_u64().unwrap();
        // The replay comes first, and there is no number in it to go by.
        assert_eq!(router.from_program(update("ses_old", "before")), [Act::Chat(3, update("ses_old", "before"))]);
        assert!(router.holds("ses_old"));
        let answer = json!({"configOptions": []});
        assert_eq!(router.from_program(result(number, answer.clone())), [Act::Chat(3, result(2, answer))]);
        router.sits(4);
        router.from_chat(4, hello(1));
        let load = request(2, LOAD, json!({"sessionId": "ses_old", "cwd": "C:\\y", "mcpServers": []}));
        let acts = router.from_chat(4, load.clone());
        assert_eq!(acts, [Act::Alone(4)]);
        assert_eq!(router.takes(4), [hello(1), load]);
    }

    #[test]
    fn a_helper_is_the_chats_that_has_its_parent() {
        let mut router = two();
        let stands = json!({"jsonrpc": "2.0", "method": OF_A_HELPER, "params": {"rootSessionId": "ses_b",
            "parentSessionId": "ses_b", "childSessionId": "ses_child", "type": "status", "status": "created"}});
        assert_eq!(router.from_program(stands.clone()), [Act::Chat(2, stands)]);
        assert_eq!(router.from_program(update("ses_child", "its own")), [Act::Chat(2, update("ses_child", "its own"))]);
        // What it asks, named either way.
        let asks = request(6, "session/request_permission", json!({"sessionId": "ses_unknown",
            "toolCall": {"_meta": {"opencode/child-session": {"id": "ses_child"}}}}));
        assert_eq!(router.from_program(asks.clone()), [Act::Chat(2, asks)]);
        let stop = router.from_chat(2, request(4, CLOSE, json!({"sessionId": "ses_child"})));
        assert_eq!(sent(&stop)[0]["params"]["sessionId"], "ses_child");
        let nobodys = json!({"jsonrpc": "2.0", "method": OF_A_HELPER, "params": {"parentSessionId": "ses_gone",
            "childSessionId": "ses_other", "type": "status", "status": "created"}});
        assert_eq!(router.from_program(nobodys), []);
    }

    #[test]
    fn leaving_stops_and_closes_what_is_its_own_and_nothing_else() {
        let mut router = two();
        router.from_program(json!({"jsonrpc": "2.0", "method": OF_A_HELPER, "params": {"rootSessionId": "ses_a",
            "childSessionId": "ses_child", "type": "status", "status": "running"}}));
        let turn = router.from_chat(1, request(3, PROMPT, json!({"sessionId": "ses_a", "prompt": []})));
        let turn = sent(&turn)[0]["id"].as_u64().unwrap();
        router.from_program(request(5, "session/request_permission", json!({"sessionId": "ses_a"})));
        let left = router.leaves(1);
        let said: Vec<(String, String)> = sent(&left)
            .iter()
            .map(|line| (texto(line, "method").into(), texto(&line["params"], "sessionId").into()))
            .collect();
        assert_eq!(said, [
            (String::new(), String::new()),
            (CANCEL.into(), "ses_a".into()),
            (CLOSE.into(), "ses_child".into()),
            (CLOSE.into(), "ses_a".into()),
        ]);
        assert_eq!(sent(&left)[0]["result"]["outcome"]["outcome"], "cancelled");
        assert_eq!(router.from_program(result(turn, json!({"stopReason": "cancelled"}))), [], "nobody to tell");
        assert_eq!(router.from_program(update("ses_a", "late")), []);
        assert_eq!(router.from_program(update("ses_b", "go on")), [Act::Chat(2, update("ses_b", "go on"))]);
        assert!(!router.holds("ses_a") && router.holds("ses_b"));
        assert_eq!(router.leaves(1), [], "once");
    }

    #[test]
    fn what_is_opened_for_one_that_has_left_is_closed() {
        let mut router = two();
        router.sits(3);
        router.from_chat(3, hello(1));
        let number = sent(&router.from_chat(3, request(2, NEW, json!({}))))[0]["id"].as_u64().unwrap();
        assert_eq!(router.leaves(3), [], "no session yet");
        let late = router.from_program(result(number, json!({"sessionId": "ses_late"})));
        assert_eq!(sent(&late)[0]["params"]["sessionId"], "ses_late");
        assert_eq!(late.last(), Some(&Act::Late(3)));
        assert!(!router.holds("ses_late"));
    }

    #[test]
    fn when_it_does_not_open_for_one_that_one_goes_to_a_program_of_its_own() {
        let mut router = two();
        router.sits(3);
        router.from_chat(3, hello(1));
        let new = request(2, NEW, json!({"cwd": "C:\\z"}));
        let number = sent(&router.from_chat(3, new.clone()))[0]["id"].as_u64().unwrap();
        let no = json!({"jsonrpc": "2.0", "id": number, "error": {"code": -32603, "message": "no"}});
        assert_eq!(router.from_program(no), [Act::Alone(3)]);
        assert_eq!(router.takes(3), [hello(1), new]);
        // Not signed in: it goes alone to hear it from a fresh one, and nobody else sits here.
        router.sits(4);
        router.from_chat(4, hello(1));
        let number = sent(&router.from_chat(4, request(2, NEW, json!({}))))[0]["id"].as_u64().unwrap();
        let no = json!({"jsonrpc": "2.0", "id": number, "error": {"code": -32000, "message": "Authentication required"}});
        assert_eq!(router.from_program(no).first(), Some(&Act::Retire));
        // A greeting that fails sends everyone who was waiting for it too.
        let mut router = Router::default();
        router.sits(1);
        router.sits(2);
        router.from_chat(1, hello(1));
        router.from_chat(2, hello(1));
        let no = json!({"jsonrpc": "2.0", "id": 1, "error": {"code": -32603, "message": "no"}});
        assert_eq!(router.from_program(no), [Act::Alone(1), Act::Alone(2)]);
        assert_eq!((router.takes(1), router.takes(2)), (vec![hello(1)], vec![hello(1)]));
    }

    #[test]
    fn in_a_program_of_its_own_a_refusal_goes_to_the_chat_under_its_number() {
        for method in [HELLO, NEW, LOAD] {
            let mut router = Router::of_one();
            router.sits(1);
            if method != HELLO {
                router.from_chat(1, hello(1));
                router.from_program(result(1, json!({"protocolVersion": 1})));
            }
            let asks = if method == HELLO { hello(9) } else { request(9, method, json!({"sessionId": "ses_x"})) };
            let number = sent(&router.from_chat(1, asks))[0]["id"].clone();
            let no = |id: Value| json!({"jsonrpc": "2.0", "id": id, "error": {"code": -32603, "message": "no"}});
            assert_eq!(router.from_program(no(number)), [Act::Chat(1, no(json!(9)))], "{method}");
        }
    }

    #[test]
    fn when_it_dies_each_is_named_by_whether_it_was_open() {
        let mut router = two();
        router.sits(3);
        router.from_chat(3, hello(1));
        let (mut open, opening) = router.dies();
        open.sort_unstable();
        assert_eq!((open, opening), (vec![1, 2], vec![3]));
        // What it says as it is found out is kept with the rest.
        let new = request(2, NEW, json!({}));
        router.from_chat(3, new.clone());
        assert_eq!(router.takes(3), [hello(1), new]);
    }
}
