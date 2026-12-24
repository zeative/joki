//! OpenCode, through the Agent Client Protocol. The app stays running and every question gets a
//! conversation of its own, which is deleted afterwards so the user's list stays clean.

use super::talk::{app, held, Fault, Mail, Talk};
use super::{find, note, Ask, Cli, Patience, Ready, Told, STEPS};
use crate::types::Cancel;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::mpsc::channel;
use std::sync::Arc;
use std::time::Duration;

const CLI: Cli = Cli::OpenCode;
/// For local questions such as opening a conversation. The first one also loads its settings.
const SOON: Duration = Duration::from_secs(30);

pub fn login(path: &Path) -> (Ready, bool) {
    let list = |args: &[&str]| {
        let c = app(path, args).ok()?;
        find::short(c, Duration::from_secs(15)).filter(|s| s.good)
    };
    // Version 2 would leave a server running in the background, version 1 does not know the option.
    let said = list(&["models", "--standalone"]).or_else(|| list(&["models"]));
    let said = said.map(|s| s.said).unwrap_or_default();
    let all: Vec<&str> = said.lines().filter(|l| l.contains('/')).collect();
    // Without any account there are only its own free ones.
    let own = all.iter().any(|m| !m.trim().starts_with("opencode/"));
    match all.is_empty() {
        true => (Ready::SignedOut, false),
        false => (Ready::SignedIn, own),
    }
}

fn start(path: &Path) -> Result<Talk, String> {
    let steps = note(&STEPS, "md")?;
    // An agent that can only talk: whatever tool it has or gets later is off and refused.
    let mute = |prompt: String| {
        json!({"mode": "primary", "prompt": prompt, "permission": {"*": "deny"},
            "tools": {"*": false}})
    };
    let settings = json!({
        "default_agent": "joki",
        "agent": {
            "joki": mute(format!("{{file:{}}}", steps.to_string_lossy().replace('\\', "/"))),
            "joki-chat": mute(
                "Follow the instructions in the message exactly. Answer with text only.".into(),
            ),
            // It would ask a model for a name for every conversation.
            "title": {"disable": true},
        },
        "share": "disabled",
        "autoupdate": false,
    });
    let mut c = app(path, &["acp"])?;
    c.env("OPENCODE_CONFIG_CONTENT", settings.to_string())
        .env("OPENCODE_DISABLE_CLAUDE_CODE", "1")
        .env("OPENCODE_DISABLE_AUTOUPDATE", "1");
    let talk = Talk::start(c)?;
    let hello = json!({
        "protocolVersion": 1,
        "clientInfo": {"name": "joki", "title": "Joki", "version": env!("CARGO_PKG_VERSION")},
        "clientCapabilities":
            {"fs": {"readTextFile": false, "writeTextFile": false}, "terminal": false},
    });
    talk.call("initialize", hello, &Cancel::default(), SOON)
        .map_err(|f| f.text(CLI))?;
    Ok(talk)
}

fn talk(path: &Path) -> Result<Arc<Talk>, String> {
    held(CLI, path, || start(path))
}

pub fn warm(path: &Path) {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        // The first conversation is the slow one.
        if let Ok(talk) = talk(&path) {
            if let Ok(c) = Conversation::open(&talk, &Cancel::default()) {
                c.close();
            }
        }
    });
}

struct Conversation<'a> {
    talk: &'a Talk,
    id: String,
    options: Value,
}

impl<'a> Conversation<'a> {
    fn open(talk: &'a Talk, cancel: &Cancel) -> Result<Self, Fault> {
        let here = super::nowhere().map_err(Fault::No)?;
        let new = json!({"cwd": here, "mcpServers": []});
        let v = talk.call("session/new", new, cancel, SOON)?;
        Ok(Self {
            talk,
            id: v["sessionId"].as_str().unwrap_or_default().into(),
            options: v["configOptions"].clone(),
        })
    }

    fn option(&self, id: &str) -> &Value {
        let all = self.options.as_array().map(Vec::as_slice);
        let all = all.unwrap_or_default();
        all.iter().find(|o| o["id"] == id).unwrap_or(&Value::Null)
    }

    /// The values that can be chosen. They may come in groups.
    fn choices(&self, id: &str) -> Vec<String> {
        let list = |v: &Value| v.as_array().cloned().unwrap_or_default();
        let each = |o: &Value| o["value"].as_str().map(String::from);
        list(&self.option(id)["options"])
            .iter()
            .flat_map(|o| match each(o) {
                Some(v) => vec![v],
                None => list(&o["options"]).iter().filter_map(each).collect(),
            })
            .collect()
    }

    /// Does nothing if it is already so, or if there is no such choice.
    fn choose(&mut self, id: &str, value: &str, cancel: &Cancel) -> Result<(), Fault> {
        if self.option(id)["currentValue"] == value || !self.choices(id).iter().any(|c| c == value)
        {
            return Ok(());
        }
        let set = json!({"sessionId": self.id, "configId": id, "value": value});
        let v = self
            .talk
            .call("session/set_config_option", set, cancel, SOON)?;
        if v["configOptions"].is_array() {
            self.options = v["configOptions"].clone();
        }
        Ok(())
    }

    fn close(self) {}
}

impl Drop for Conversation<'_> {
    fn drop(&mut self) {
        self.talk.forget(&self.id);
        // Nobody waits for the answer.
        let (tx, _) = channel();
        let gone = json!({"sessionId": self.id});
        let _ = self.talk.ask("session/delete", gone, tx);
    }
}

pub fn models(path: &Path) -> Result<Vec<String>, String> {
    let talk = talk(path)?;
    let c = Conversation::open(&talk, &Cancel::default()).map_err(|f| f.text(CLI))?;
    Ok(c.choices("model"))
}

pub fn ask(
    path: &Path,
    ask: &Ask,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(&str) -> bool,
) -> Result<(), String> {
    let talk = talk(path)?;
    converse(&talk, ask, cancel, told, on).map_err(|f| f.text(CLI))
}

fn converse(
    talk: &Talk,
    ask: &Ask,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(&str) -> bool,
) -> Result<(), Fault> {
    let mut c = Conversation::open(talk, cancel)?;
    if !ask.model.is_empty() {
        c.choose("model", &ask.model, cancel)?;
    }
    c.choose("effort", if ask.hard { "medium" } else { "low" }, cancel)?;
    let words = match &ask.system {
        Some(system) => {
            c.choose("mode", "joki-chat", cancel)?;
            format!("<instructions>\n{system}\n</instructions>\n\n{}", ask.text)
        }
        None => ask.text.clone(),
    };
    told.model = c.option("model")["currentValue"]
        .as_str()
        .unwrap_or(&ask.model)
        .into();
    let mut prompt: Vec<Value> = ask
        .pictures
        .iter()
        .map(|b| json!({"type": "image", "mimeType": "image/jpeg", "data": b}))
        .collect();
    prompt.push(json!({"type": "text", "text": words}));
    let (tx, rx) = channel();
    talk.follow(&c.id, tx.clone());
    let prompt = json!({"sessionId": c.id, "prompt": prompt});
    talk.ask("session/prompt", prompt, tx)?;
    let mut patience = Patience::default();
    let end = loop {
        if patience.enough() {
            break Ok(None);
        }
        match talk.next(&rx, cancel, patience.left()) {
            Ok(Mail::News(_, p)) => {
                let u = &p["update"];
                match u["sessionUpdate"].as_str().unwrap_or_default() {
                    "agent_message_chunk" => {
                        if let Some(text) = u["content"]["text"].as_str() {
                            patience.heard(on(text));
                        }
                    }
                    "usage_update" => told.used.said = u["cost"]["amount"].as_f64(),
                    // It was told it has none. Joki does not wait to see what it does.
                    "tool_call" => break Err(Fault::No("it tried to act on its own".into())),
                    _ => {}
                }
            }
            Ok(Mail::Reply(r)) => break r.map(Some).map_err(Fault::No),
            Err(_) if patience.enough() => {}
            Err(f) => break Err(f),
        }
    };
    if !matches!(end, Ok(Some(_))) {
        talk.tell("session/cancel", json!({"sessionId": c.id}));
    }
    let Some(v) = end? else { return Ok(()) };
    let n = |k: &str| v["usage"][k].as_u64().unwrap_or(0);
    let used = &mut told.used;
    used.fresh = n("inputTokens");
    used.cached = n("cachedReadTokens");
    used.wrote = n("cachedWriteTokens");
    used.out = n("outputTokens") + n("thoughtTokens");
    if v["stopReason"] == "refusal" {
        return Err(Fault::No(
            crate::t(
                "Modelnya menolak tugas ini.",
                "The model declined this task.",
            )
            .into(),
        ));
    }
    Ok(())
}
