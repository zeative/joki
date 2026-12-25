//! One task is one conversation. The model keeps what it saw and what it decided, so every step only
//! has to tell it what is new. That is what makes it answer within a second, and what keeps it from
//! forgetting the window it has just left.

use crate::agent::Prompt;
use crate::settings::Wire;
use serde_json::{json, Value};
use std::sync::{Arc, Mutex, MutexGuard};

/// The parts of a reply that are complete, exactly as the provider wrote them.
pub type Reply = Arc<Mutex<Vec<Value>>>;

fn lock(r: &Mutex<Vec<Value>>) -> MutexGuard<'_, Vec<Value>> {
    r.lock().unwrap_or_else(|e| e.into_inner())
}

/// The conversation so far, in the format of the provider.
#[derive(Default)]
pub struct Thread {
    talk: u64,
    turns: u32,
    said: Vec<Value>,
    reply: Reply,
    /// The last request only said what was new.
    pub going: bool,
}

impl Thread {
    /// Goes on with this conversation, or starts a new one. `true`: it goes on, and the model only
    /// has to hear what is new.
    pub(crate) fn turn_to(&mut self, wire: Wire, p: &Prompt, remembers: bool) -> bool {
        let same = remembers && self.talk == p.place.talk && self.turns == p.place.turn;
        // What still arrives of the old reply goes nowhere.
        let old = std::mem::take(&mut self.reply);
        let reply = std::mem::take(&mut *lock(&old));
        let going = same && self.turns > 0 && reply.iter().any(|r| is_call(wire, r));
        match going {
            true => self.hear(wire, reply),
            false => {
                self.said.clear();
                self.talk = p.place.talk;
            }
        }
        self.turns = p.place.turn + 1;
        self.going = going;
        going
    }

    /// Where the reply to the request that is being made has to be written down.
    pub fn reply(&self) -> Reply {
        self.reply.clone()
    }

    pub(crate) fn say(&mut self, v: Value) {
        self.said.push(v);
    }

    pub(crate) fn said(&self) -> &[Value] {
        &self.said
    }

    /// The reply becomes a part of the conversation. Every call needs an answer, and what became of
    /// them is told together in the message after it.
    fn hear(&mut self, wire: Wire, reply: Vec<Value>) {
        const SEEN: &str = "see below";
        match wire {
            Wire::Messages => {
                let calls: Vec<Value> = reply
                    .iter()
                    .filter(|r| is_call(wire, r))
                    .map(|r| json!({"type": "tool_result", "tool_use_id": r["id"], "content": SEEN}))
                    .collect();
                self.said.push(json!({"role": "assistant", "content": reply}));
                self.said.push(json!({"role": "user", "content": calls}));
            }
            Wire::Responses => {
                let calls: Vec<Value> = reply
                    .iter()
                    .filter(|r| is_call(wire, r))
                    .map(|r| json!({"type": "function_call_output", "call_id": r["call_id"], "output": SEEN}))
                    .collect();
                self.said.extend(reply);
                self.said.extend(calls);
            }
            _ => {
                let calls: Vec<Value> = reply
                    .iter()
                    .flat_map(|r| r["tool_calls"].as_array().cloned().unwrap_or_default())
                    .map(|c| json!({"role": "tool", "tool_call_id": c["id"], "content": SEEN}))
                    .collect();
                self.said.extend(reply);
                self.said.extend(calls);
            }
        }
    }
}

fn is_call(wire: Wire, r: &Value) -> bool {
    match wire {
        Wire::Messages => r["type"] == "tool_use",
        Wire::Responses => r["type"] == "function_call",
        _ => r["tool_calls"].as_array().is_some_and(|c| !c.is_empty()),
    }
}

/// Puts the pieces of a streamed reply together again.
#[derive(Default)]
pub(crate) struct Pieces {
    open: Vec<(u64, Value, String)>,
    pub whole: Vec<Value>,
}

impl Pieces {
    pub fn push(&mut self, wire: Wire, v: &Value) {
        match wire {
            Wire::Messages => self.block(v),
            Wire::Responses if v["type"] == "response.output_item.done" => {
                let mut item = v["item"].clone();
                match item["type"].as_str() {
                    // Nothing is kept at the provider, so an item cannot be found by its number.
                    Some("function_call") => {
                        if let Some(o) = item.as_object_mut() {
                            o.retain(|k, _| ["type", "call_id", "name", "arguments"].contains(&k.as_str()));
                        }
                        self.whole.push(item);
                    }
                    Some("reasoning") if item["encrypted_content"].is_string() => {
                        self.whole.push(item);
                    }
                    _ => {}
                }
            }
            Wire::Chat => self.call(&v["choices"][0]["delta"]),
            _ => {}
        }
    }

    fn block(&mut self, v: &Value) {
        let index = v["index"].as_u64().unwrap_or(0);
        match v["type"].as_str() {
            Some("content_block_start") => {
                self.open
                    .push((index, v["content_block"].clone(), String::new()));
            }
            Some("content_block_delta") => {
                let Some((_, block, input)) = self.open.iter_mut().find(|o| o.0 == index) else {
                    return;
                };
                let d = &v["delta"];
                for key in ["text", "thinking", "signature"] {
                    if let Some(more) = d[key].as_str() {
                        let old = block[key].as_str().unwrap_or_default();
                        block[key] = json!(format!("{old}{more}"));
                    }
                }
                *input += d["partial_json"].as_str().unwrap_or_default();
            }
            Some("content_block_stop") => {
                let Some(i) = self.open.iter().position(|o| o.0 == index) else {
                    return;
                };
                let (_, mut block, input) = self.open.remove(i);
                if block["type"] == "tool_use" {
                    let input = serde_json::from_str(&input).ok();
                    block["input"] = input.filter(Value::is_object).unwrap_or(json!({}));
                }
                // The provider does not take back a text without anything in it.
                if block["type"] != "text" || block["text"].as_str().is_some_and(|t| !t.trim().is_empty()) {
                    self.whole.push(block);
                }
            }
            _ => {}
        }
    }

    /// One message holds all the calls, and it is valid at every moment: a call whose arguments are
    /// still being written is only laid beside it.
    fn call(&mut self, d: &Value) {
        for c in d["tool_calls"].as_array().map(Vec::as_slice).unwrap_or_default() {
            let index = c["index"].as_u64().unwrap_or(0);
            let named = c["function"]["name"].as_str().is_some_and(|n| !n.is_empty());
            let known = self.open.iter().position(|o| o.0 == index);
            let again = known.is_some_and(|i| named && !self.open[i].2.is_empty());
            let at = match known.filter(|_| !again) {
                Some(i) => i,
                None => {
                    // Some servers give all calls the number 0.
                    if let Some(i) = known {
                        self.open[i].0 = u64::MAX - i as u64;
                    }
                    let mut call = c.clone();
                    if let Some(o) = call.as_object_mut() {
                        o.remove("index");
                        o.insert("type".into(), json!("function"));
                    }
                    self.open.push((index, call, String::new()));
                    self.open.len() - 1
                }
            };
            let args = &c["function"]["arguments"];
            self.open[at].2 += &args.as_str().map_or_else(
                || if args.is_object() { args.to_string() } else { String::new() },
                String::from,
            );
        }
        let whole = |(_, call, args): &(u64, Value, String)| {
            serde_json::from_str::<Value>(args).ok()?;
            let mut call = call.clone();
            call["function"]["arguments"] = json!(args);
            Some(call)
        };
        let calls: Vec<Value> = self.open.iter().filter_map(whole).collect();
        if !calls.is_empty() {
            self.whole = vec![json!({"role": "assistant", "content": null, "tool_calls": calls})];
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::agent::{Desk, Place};
    use crate::frame::Frame;
    use crate::settings::{Part, Settings};
    use crate::types::Observation;
    use crate::wire::{brain_request_in, Body, Stream};

    /// Two requests of one task to that provider, with this reply in between.
    fn two(id: &str, reply: &[Value]) -> (Value, Value) {
        let mut s = Settings::default();
        s.brain.options.entry(id.into()).or_default().model = "m".into();
        let e = s.engine(Part::Brain, id).unwrap();
        let mut thread = Thread::default();
        let mut stream = Stream::new(e.wire);
        let place = Place::new();
        let mut ask = |turn: u32, news: &[String], picture: &str| {
            let obs = Observation {
                screenshot: Some(picture.into()),
                ..Default::default()
            };
            let p = Prompt {
                goal: "book a table",
                added: &["for two".into()],
                earlier: &["yesterday".into()],
                history: news,
                desk: &Desk::default(),
                learned: &[],
                about: &[],
                obs: &obs,
                sensitive: false,
                hard: false,
                place: Place {
                    turn,
                    added: turn as usize,
                    ..place
                },
                news,
                frame: Frame::default(),
            };
            let Body::Json(b) = brain_request_in(&e, Some("k"), &p, &mut thread).body else {
                panic!()
            };
            for v in reply {
                stream.push(&v.to_string());
            }
            *lock(&thread.reply()) = stream.whole().to_vec();
            b
        };
        let first = ask(0, &[], "Rmlyc3Q=");
        (first, ask(1, &["Click Tables: executed".into()], "U2Vjb25k"))
    }

    fn text(v: &Value) -> String {
        v["content"].as_array().unwrap().last().unwrap()["text"].to_string()
    }

    #[test]
    fn claude_gets_its_own_words_back_and_only_hears_what_is_new() {
        let block = |i: u32, b: Value| json!({"type": "content_block_start", "index": i, "content_block": b});
        let more = |i: u32, d: Value| json!({"type": "content_block_delta", "index": i, "delta": d});
        let stop = |i: u32| json!({"type": "content_block_stop", "index": i});
        let (first, next) = two(
            "anthropic",
            &[
                block(0, json!({"type": "thinking", "thinking": "", "signature": ""})),
                more(0, json!({"type": "thinking_delta", "thinking": "tables"})),
                more(0, json!({"type": "signature_delta", "signature": "abc"})),
                stop(0),
                block(1, json!({"type": "tool_use", "id": "t1", "name": "click", "input": {}})),
                more(1, json!({"type": "input_json_delta", "partial_json": "{\"id\""})),
                more(1, json!({"type": "input_json_delta", "partial_json": ": 4}"})),
                stop(1),
                // Cut off, because the first step did not work.
                block(2, json!({"type": "tool_use", "id": "t2", "name": "click", "input": {}})),
            ],
        );
        let (old, new) = (&first["messages"], next["messages"].as_array().unwrap());
        assert_eq!(new.len(), 3);
        // Everything before is the same, so it only has to be read once.
        assert_eq!(old[0]["content"], new[0]["content"]);
        let said = &new[1]["content"];
        assert_eq!(said[0], json!({"type": "thinking", "thinking": "tables", "signature": "abc"}));
        assert_eq!(said[1]["input"], json!({"id": 4}));
        assert_eq!(said.as_array().unwrap().len(), 2);
        assert_eq!(new[2]["content"][0]["tool_use_id"], "t1");
        assert_eq!(new[2]["content"][1]["source"]["data"], "U2Vjb25k");
        assert!(text(&new[0]).contains("yesterday") && text(&new[0]).contains("for two"));
        let news = text(&new[2]);
        assert!(news.contains("Click Tables: executed") && news.contains("book a table"));
        assert!(!news.contains("yesterday") && !news.contains("for two"));
        assert_eq!(new[2]["content"][2]["cache_control"]["type"], "ephemeral");
    }

    #[test]
    fn openai_and_the_others_keep_their_calls() {
        let done = |item: Value| json!({"type": "response.output_item.done", "item": item});
        let (_, next) = two(
            "openai",
            &[
                done(json!({"type": "reasoning", "id": "r", "encrypted_content": "x"})),
                done(json!({"type": "function_call", "id": "f", "status": "completed", "call_id": "c1",
                    "name": "click", "arguments": "{\"id\":4}"})),
            ],
        );
        let input = next["input"].as_array().unwrap();
        let kinds: Vec<&str> = input.iter().map(|i| i["type"].as_str().unwrap_or("message")).collect();
        assert_eq!(kinds, ["message", "reasoning", "function_call", "function_call_output", "message"]);
        assert!(input[2]["id"].is_null() && input[3]["call_id"] == "c1");

        let call = |i: u32, id: Option<&str>, args: &str| {
            json!({"choices": [{"delta": {"tool_calls": [{"index": i, "id": id,
                "function": {"name": id.map(|_| "click"), "arguments": args}}]}}]})
        };
        let (_, next) = two(
            "openrouter",
            &[call(0, Some("a"), "{\"id\""), call(0, None, ":4}"), call(1, Some("b"), "{\"i")],
        );
        let m = next["messages"].as_array().unwrap();
        let roles: Vec<&str> = m.iter().map(|m| m["role"].as_str().unwrap()).collect();
        assert_eq!(roles, ["system", "user", "assistant", "tool", "user"]);
        assert_eq!(m[2]["tool_calls"][0]["function"]["arguments"], "{\"id\":4}");
        assert_eq!(m[2]["tool_calls"].as_array().unwrap().len(), 1);
    }

    #[test]
    fn without_a_usable_reply_everything_is_told_again() {
        let (_, next) = two("anthropic", &[]);
        let m = next["messages"].as_array().unwrap();
        assert_eq!(m.len(), 1);
        assert!(text(&m[0]).contains("yesterday"));
    }
}
