//! Codex, through its app server. It stays running, and every question gets a conversation of its
//! own that is never saved.

use super::talk::{app, held, lock, Fault, Mail, Talk};
use super::{find, Ask, Cli, Patience, Ready, Told, STEPS};
use crate::types::Cancel;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::time::Duration;

const CLI: Cli = Cli::Codex;
const SOON: Duration = Duration::from_secs(30);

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
    "code_mode",
    "code_mode_host",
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
        {"name": "joki", "title": "Joki", "version": env!("CARGO_PKG_VERSION")}});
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
    on: &mut dyn FnMut(&str) -> bool,
) -> Result<(), String> {
    let talk = talk(path)?;
    converse(path, &talk, ask, cancel, told, on).map_err(|f| f.text(CLI))
}

fn converse(
    path: &Path,
    talk: &Talk,
    ask: &Ask,
    cancel: &Cancel,
    told: &mut Told,
    on: &mut dyn FnMut(&str) -> bool,
) -> Result<(), Fault> {
    let all = list(path, talk, false, cancel)?;
    let here = super::nowhere().map_err(Fault::No)?;
    let model = Some(&ask.model).filter(|m| !m.is_empty());
    let new = json!({
        "ephemeral": true,
        "cwd": here,
        // Two more locks, should it ever get a tool: nothing is approved, nothing is written.
        "approvalPolicy": "never",
        "sandbox": "read-only",
        "baseInstructions": ask.system.as_deref().unwrap_or(&STEPS),
        "model": model,
    });
    let v = talk.call("thread/start", new, cancel, SOON)?;
    let id = v["thread"]["id"].as_str().unwrap_or_default().to_string();
    told.used.said = (!PAYS.load(Ordering::Relaxed)).then_some(0.0);
    told.model = v["model"].as_str().unwrap_or(&ask.model).into();

    let mut input: Vec<Value> = ask
        .pictures
        .iter()
        .map(|b| json!({"type": "image", "url": format!("data:image/jpeg;base64,{b}")}))
        .collect();
    input.push(json!({"type": "text", "text": ask.text}));
    let (tx, rx) = channel();
    talk.follow(&id, tx.clone());
    let turn = json!({"threadId": id, "input": input,
        "effort": effort(&all, &ask.model, ask.hard)});
    let mut turn_id = None;
    let mut patience = Patience::default();
    // `true`: it finished by itself.
    let run = || -> Result<bool, Fault> {
        talk.ask("turn/start", turn, tx)?;
        while !patience.enough() {
            let (method, p) = match talk.next(&rx, cancel, patience.left()) {
                Ok(Mail::Reply(r)) => {
                    let v = r.map_err(Fault::No)?;
                    turn_id = v["turn"]["id"].as_str().map(String::from);
                    continue;
                }
                Ok(Mail::News(method, p)) => (method, p),
                Err(_) if patience.enough() => break,
                Err(f) => return Err(f),
            };
            match method.as_str() {
                "item/agentMessage/delta" => {
                    patience.heard(on(p["delta"].as_str().unwrap_or_default()));
                }
                "item/started" => {
                    let kind = p["item"]["type"].as_str().unwrap_or_default();
                    let words = ["userMessage", "agentMessage", "reasoning", "plan"];
                    if !words.contains(&kind) {
                        // It was told it has no tools. Joki does not wait to see what it does.
                        return Err(Fault::No("it tried to act on its own".into()));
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
        Ok(false)
    };
    let end = run();
    talk.forget(&id);
    if let (Err(_) | Ok(false), Some(turn)) = (&end, turn_id) {
        let (tx, _) = channel();
        let stop = json!({"threadId": id, "turnId": turn});
        let _ = talk.ask("turn/interrupt", stop, tx);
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
