//! Codex, through its app server. It stays running, and every task gets a conversation of its own that
//! is never saved.

use super::talk::{app, held, lock, Fault, Mail, Talk};
use super::{find, Ask, Cli, Patience, Piece, Ready, Shelf, Told, RULES_FOR_ONE, STEPS};
use crate::types::Cancel;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

const CLI: Cli = Cli::Codex;
const SOON: Duration = Duration::from_secs(30);

/// The newest models call tools only from code that they write. This is how the code runs, and with it
/// they can be told to call Joki's tools directly.
const CODE: &str = "code_mode_host";
/// The name that Joki's tools have in common.
const HANDS: &str = "joki";

/// Everything that lets it act by itself. Without this list the model also has to read about all
/// of it at every step.
const ABILITIES: &[&str] = &[
    "shell_tool",
    "unified_exec",
    "view_image",
    "apps",
    "artifact",
    "browser_use",
    "browser_use_external",
    "browser_use_full_cdp_access",
    "computer_use",
    "goals",
    "hooks",
    "image_generation",
    "in_app_browser",
    "memories",
    "multi_agent",
    "plugins",
    "remote_plugin",
    "skill_mcp_dependency_install",
    "sleep_tool",
    "tool_suggest",
    "workspace_dependencies",
    "worktrees",
];

fn said(path: &Path, args: &[&str]) -> Option<find::Said> {
    find::short(app(path, args).ok()?, Duration::from_secs(12))
}

/// Signed in with an API key instead of a ChatGPT plan, so every request costs money.
static PAYS: AtomicBool = AtomicBool::new(false);

pub fn login(path: &Path) -> (Ready, bool) {
    let said = said(path, &["login", "status"]).filter(|s| s.good);
    PAYS.store(
        said.as_ref().is_some_and(|s| s.said.contains("API key")),
        Ordering::Relaxed,
    );
    match said {
        Some(_) => (Ready::SignedIn, true),
        None => (Ready::SignedOut, false),
    }
}

/// The switches for this version of Codex. It refuses to start over a name it does not know.
fn switches(path: &Path) -> Vec<String> {
    let known = said(path, &["features", "list"]).map(|s| s.said);
    let known = known.unwrap_or_default();
    let known: Vec<&str> = known
        .lines()
        .filter_map(|l| l.split_whitespace().next())
        .collect();
    let mut all: Vec<String> = ABILITIES
        .iter()
        .filter(|a| known.contains(a))
        .flat_map(|a| ["--disable".to_string(), a.to_string()])
        .collect();
    let servers = said(path, &["mcp", "list", "--json"]).map(|s| s.said);
    let servers: Value = serde_json::from_str(&servers.unwrap_or_default()).unwrap_or_default();
    let mut set = vec![
        "web_search=\"disabled\"".to_string(),
        "project_doc_max_bytes=0".into(),
    ];
    if known.contains(&CODE) {
        set.push(format!(
            "features.code_mode={{enabled=true,direct_only_tool_namespaces=[\"{HANDS}\"]}}"
        ));
    }
    for s in servers.as_array().into_iter().flatten() {
        if let Some(name) = s["name"].as_str() {
            set.push(format!("mcp_servers.{name}.enabled=false"));
        }
    }
    all.extend(set.into_iter().flat_map(|s| ["-c".to_string(), s]));
    all
}

fn start(path: &Path) -> Result<Talk, String> {
    login(path);
    let mut c = app(path, &["app-server"])?;
    c.args(switches(path));
    let talk = Talk::start(c)?;
    let hello = json!({"clientInfo":
        {"name": "joki", "title": "Joki", "version": env!("CARGO_PKG_VERSION")},
        // Tools of one's own belong to it.
        "capabilities": {"experimentalApi": true}});
    talk.call("initialize", hello, &Cancel::default(), SOON)
        .map_err(|f| f.text(CLI))?;
    talk.tell("initialized", json!({}));
    Ok(talk)
}

fn talk(path: &Path) -> Result<Arc<Talk>, String> {
    held(CLI, path, || start(path))
}

struct Model {
    id: String,
    efforts: Vec<String>,
    usual: bool,
}

type Known = Mutex<Option<(PathBuf, Arc<Vec<Model>>)>>;
static KNOWN: Known = Mutex::new(None);

fn list(path: &Path, talk: &Talk, again: bool, cancel: &Cancel) -> Result<Arc<Vec<Model>>, Fault> {
    if let Some((p, l)) = lock(&KNOWN).as_ref().filter(|_| !again) {
        if p == path {
            return Ok(l.clone());
        }
    }
    let v = talk.call("model/list", json!({}), cancel, SOON)?;
    let arr = |v: &Value| v.as_array().cloned().unwrap_or_default();
    let text = |v: &Value| v.as_str().map(String::from);
    let all = arr(&v["data"]).into_iter().filter_map(|m| {
        let efforts = arr(&m["supportedReasoningEfforts"]);
        Some(Model {
            id: text(&m["id"])?,
            efforts: efforts
                .iter()
                .filter_map(|e| text(&e["reasoningEffort"]))
                .collect(),
            usual: m["isDefault"] == true,
        })
    });
    let all = Arc::new(all.collect::<Vec<_>>());
    if !all.is_empty() {
        *lock(&KNOWN) = Some((path.into(), all.clone()));
    }
    Ok(all)
}

pub fn warm(path: &Path) {
    let path = path.to_path_buf();
    std::thread::spawn(move || {
        if let Ok(talk) = talk(&path) {
            let _ = list(&path, &talk, false, &Cancel::default());
        }
    });
}

pub fn models(path: &Path) -> Result<Vec<String>, String> {
    let talk = talk(path)?;
    let all = list(path, &talk, true, &Cancel::default()).map_err(|f| f.text(CLI))?;
    Ok(all.iter().map(|m| m.id.clone()).collect())
}

/// Small models are fine without thinking, the rest think briefly. Only what this model offers.
fn effort(all: &[Model], model: &str, hard: bool) -> Option<&'static str> {
    let m = all.iter().find(|m| {
        if model.is_empty() {
            m.usual
        } else {
            m.id == model
        }
    })?;
    let wanted: &[&'static str] = match hard {
        true => &["medium", "low"],
        false => &["none", "minimal", "low", "medium"],
    };
    let small = ["luna", "terra", "mini"].iter().any(|s| m.id.contains(s));
    let mut wanted = wanted
        .iter()
        .copied()
        .filter(|e| small || !["none", "minimal"].contains(e));
    wanted.find(|e| m.efforts.iter().any(|x| x == e))
}

pub fn ask(
    path: &Path,
    ask: &Ask,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(Piece) -> bool,
) -> Result<(), String> {
    let talk = talk(path)?;
    converse(path, &talk, ask, cancel, told, on).map_err(|f| f.text(CLI))
}

/// The conversation of one task.
struct Live {
    talk: Arc<Talk>,
    id: String,
    model: String,
    tx: Sender<Mail>,
    rx: Receiver<Mail>,
    /// The answer that has not been heard to its end.
    midway: bool,
    /// Its calls that wait for the next screen.
    calls: Vec<Value>,
    /// The number of the answer it is busy with.
    turn: Option<String>,
}

impl Drop for Live {
    fn drop(&mut self) {
        self.talk.forget(&self.id);
    }
}

static LIVE: Shelf<Live> = Shelf::new();

pub fn over() {
    LIVE.clear();
}

impl Live {
    fn open(talk: &Arc<Talk>, ask: &Ask, cancel: &Cancel) -> Result<Self, Fault> {
        let here = super::nowhere().map_err(Fault::No)?;
        let model = Some(&ask.model).filter(|m| !m.is_empty());
        let new = |hands: bool| {
            let own = if hands { &RULES_FOR_ONE } else { &STEPS };
            let mut v = json!({
                "ephemeral": true,
                "cwd": here,
                // Two more locks on everything else: nothing is approved, nothing is written.
                "approvalPolicy": "never",
                "sandbox": "read-only",
                "baseInstructions": ask.system.as_deref().unwrap_or(own),
                "model": model,
            });
            if hands {
                let mut all = crate::wire::tools_for_one();
                all.iter_mut().for_each(|t| t["type"] = json!("function"));
                v["dynamicTools"] = json!([{"type": "namespace", "name": HANDS,
                    "description": "The screen, the mouse and the keyboard of the user's computer.",
                    "tools": all}]);
            }
            v
        };
        let hands = ask.system.is_none();
        let v = match talk.call("thread/start", new(hands), cancel, SOON) {
            // A version that does not know them yet.
            Err(Fault::No(_)) if hands => talk.call("thread/start", new(false), cancel, SOON),
            v => v,
        }?;
        let id = v["thread"]["id"].as_str().unwrap_or_default().to_string();
        let (tx, rx) = channel();
        talk.follow(&id, tx.clone());
        Ok(Self {
            talk: talk.clone(),
            id,
            model: v["model"].as_str().unwrap_or(&ask.model).into(),
            tx,
            rx,
            midway: false,
            calls: vec![],
            turn: None,
        })
    }

    /// The new screen is the answer to its last call. `false`: it has made none.
    fn answer(&mut self, ask: &Ask) -> bool {
        let Some(last) = self.calls.pop() else {
            return false;
        };
        let say = |text: &str| json!({"type": "inputText", "text": text});
        for id in self.calls.drain(..) {
            let brief = json!({"contentItems": [say("see the answer to your last call")], "success": true});
            self.talk.answer(&id, brief);
        }
        let mut all: Vec<Value> = ask
            .pictures
            .iter()
            .map(|b| json!({"type": "inputImage", "imageUrl": format!("data:image/jpeg;base64,{b}")}))
            .collect();
        all.push(say(&ask.next));
        self.talk
            .answer(&last, json!({"contentItems": all, "success": true}))
    }

    fn interrupt(&self, turn: &Value) {
        let (tx, _) = channel();
        let stop = json!({"threadId": self.id, "turnId": turn});
        let _ = self.talk.ask("turn/interrupt", stop, tx);
    }

    /// Waits until the answer that was cut short is over.
    fn settle(&mut self, cancel: &Cancel) -> bool {
        let begun = Instant::now();
        if self.midway {
            self.calls.clear();
        }
        while self.midway {
            let Some(left) = Duration::from_millis(2500).checked_sub(begun.elapsed()) else {
                return false;
            };
            match self.talk.next(&self.rx, cancel, left) {
                Ok(Mail::News(method, _)) if method == "turn/completed" => self.midway = false,
                // It was let go before it could say the number of the answer.
                Ok(Mail::Reply(Ok(v))) if v["turn"]["id"].is_string() => {
                    self.interrupt(&v["turn"]["id"]);
                }
                Ok(_) => {}
                Err(_) => return false,
            }
        }
        true
    }
}

fn converse(
    path: &Path,
    talk: &Arc<Talk>,
    ask: &Ask,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(Piece) -> bool,
) -> Result<(), Fault> {
    let all = list(path, talk, false, cancel)?;
    let old = LIVE.take(ask).filter(|l| Arc::ptr_eq(&l.talk, talk));
    let old = old.and_then(|mut l| l.settle(cancel).then_some(l));
    let going = old.is_some();
    let mut live = match old {
        Some(l) => l,
        None => match Live::open(talk, ask, cancel) {
            Ok(l) => l,
            Err(f) => {
                LIVE.give_back(ask, None);
                return Err(f);
            }
        },
    };
    let end = answer(&all, &mut live, ask, going, cancel, told, on);
    let fine = matches!(end, Ok(()) | Err(Fault::Stopped));
    LIVE.give_back(ask, fine.then_some(live));
    end
}

fn answer(
    all: &[Model],
    live: &mut Live,
    ask: &Ask,
    going: bool,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(Piece) -> bool,
) -> Result<(), Fault> {
    let talk = live.talk.clone();
    told.used.said = (!PAYS.load(Ordering::Relaxed)).then_some(0.0);
    told.model.clone_from(&live.model);
    let mut input: Vec<Value> = ask
        .pictures
        .iter()
        .map(|b| json!({"type": "image", "url": format!("data:image/jpeg;base64,{b}")}))
        .collect();
    let text = if going { &ask.next } else { &ask.text };
    input.push(json!({"type": "text", "text": text}));
    let turn = json!({"threadId": live.id, "input": input,
        "effort": effort(all, &ask.model, ask.hard)});
    let mut turn_id = live.turn.take();
    let mut patience = Patience::default();
    let answered = going && live.answer(ask);
    let mut counted = false;
    // `true`: it has said everything.
    let run = || -> Result<bool, Fault> {
        if !answered {
            talk.ask("turn/start", turn, live.tx.clone())?;
        }
        while !patience.enough() {
            let (method, p) = match talk.next(&live.rx, cancel, patience.left()) {
                Ok(Mail::Reply(r)) => {
                    let v = r.map_err(Fault::No)?;
                    turn_id = v["turn"]["id"].as_str().map(String::from);
                    continue;
                }
                Ok(Mail::Call(id, p)) => {
                    live.calls.push(id);
                    let name = p["tool"].as_str().unwrap_or_default();
                    on(Piece::Call(name, &p["arguments"]));
                    // The figures come right after it, or have come right before it.
                    if counted {
                        return Ok(true);
                    }
                    patience.heard(false);
                    continue;
                }
                Ok(Mail::News(method, p)) => (method, p),
                Err(_) if patience.enough() => break,
                Err(f) => return Err(f),
            };
            match method.as_str() {
                "item/agentMessage/delta" => {
                    patience.heard(on(Piece::Text(p["delta"].as_str().unwrap_or_default())));
                }
                "item/started" => {
                    let kind = p["item"]["type"].as_str().unwrap_or_default();
                    let fine = ["userMessage", "agentMessage", "reasoning", "plan", "dynamicToolCall"];
                    if !fine.contains(&kind) {
                        // Only Joki's hands act, so Joki does not wait to see what it does. Without a
                        // plan it is asked again.
                        return Ok(false);
                    }
                }
                "thread/tokenUsage/updated" => {
                    let u = &p["tokenUsage"]["last"];
                    let n = |k: &str| u[k].as_u64().unwrap_or(0);
                    told.used.cached = n("cachedInputTokens");
                    told.used.wrote = n("cacheWriteInputTokens");
                    let read = told.used.cached + told.used.wrote;
                    told.used.fresh = n("inputTokens").saturating_sub(read);
                    told.used.out = n("outputTokens");
                    // The reply is over. It now waits for the answer to its calls.
                    if !live.calls.is_empty() {
                        return Ok(true);
                    }
                    counted = true;
                }
                "turn/completed" => {
                    let e = &p["turn"]["error"];
                    return match e.is_null() {
                        true => Ok(true),
                        false => Err(Fault::No(why(e))),
                    };
                }
                _ => {}
            }
        }
        Ok(!live.calls.is_empty())
    };
    let end = run();
    live.turn.clone_from(&turn_id);
    if let Err(_) | Ok(false) = &end {
        live.midway = true;
        if let Some(turn) = turn_id {
            live.interrupt(&json!(turn));
        }
    }
    end.map(|_| ())
}

/// The kind of failure is stable, the sentence is not.
fn why(e: &Value) -> String {
    let said = e["message"].as_str().unwrap_or_default();
    match e["codexErrorInfo"].as_str().unwrap_or_default() {
        kind if kind.ends_with("LimitExceeded") => "usage limit".into(),
        "unauthorized" => "unauthorized".into(),
        _ => said.into(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn thinks_as_little_as_the_model_allows() {
        let m = |id: &str, efforts: &[&str], usual| Model {
            id: id.into(),
            efforts: efforts.iter().map(|e| e.to_string()).collect(),
            usual,
        };
        let all = [
            m("gpt-6-sol", &["none", "low", "medium", "high"], false),
            m("gpt-6-luna", &["low", "medium", "high"], true),
            m("gpt-6-terra", &["none", "low", "medium"], false),
        ];
        assert_eq!(effort(&all, "", false), Some("low"));
        assert_eq!(effort(&all, "", true), Some("medium"));
        assert_eq!(effort(&all, "gpt-6-sol", false), Some("low"));
        assert_eq!(effort(&all, "gpt-6-terra", false), Some("none"));
        assert_eq!(effort(&all, "unknown", false), None);
    }
}
