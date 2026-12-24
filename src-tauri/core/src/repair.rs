//! Fix tool calls whose format is off. Small models often get the intent right but write it wrong:
//! a number becomes text, the tool name is similar, or the call is written as a sentence.

use crate::agent::Slip;
use crate::apps::distance;
use crate::types::Action;
use crate::wire::{tools, Tool};
use serde_json::{json, Map, Value};

/// Other names that models often use for the same tool.
const NAMES: &[(&str, &[&str])] = &[
    (
        "click",
        &[
            "tap",
            "click_element",
            "left_click",
            "mouse_click",
            "select",
            "click_id",
        ],
    ),
    (
        "click_text",
        &[
            "click_button",
            "press_button",
            "click_label",
            "click_link",
            "click_name",
        ],
    ),
    (
        "type_text",
        &[
            "type",
            "input",
            "input_text",
            "enter_text",
            "fill",
            "fill_text",
            "insert_text",
            "write_text",
            "set_text",
            "keyboard_type",
        ],
    ),
    (
        "press_key",
        &[
            "press",
            "key",
            "keys",
            "hotkey",
            "keypress",
            "shortcut",
            "send_keys",
            "press_keys",
            "keyboard",
            "key_press",
        ],
    ),
    (
        "open_app",
        &[
            "open",
            "launch",
            "launch_app",
            "open_application",
            "activate_app",
            "focus_app",
            "switch_app",
            "start_app",
            "switch_to_app",
        ],
    ),
    (
        "open_url",
        &[
            "navigate",
            "goto",
            "go_to",
            "go_to_url",
            "open_link",
            "browse",
            "open_website",
            "visit",
        ],
    ),
    (
        "scroll",
        &["scroll_down", "scroll_up", "scroll_page", "swipe"],
    ),
    (
        "scroll_to",
        &["scroll_to_text", "scroll_into_view", "find_text"],
    ),
    (
        "menu",
        &[
            "select_menu",
            "menu_item",
            "menu_select",
            "choose_menu",
            "click_menu",
        ],
    ),
    ("set_value", &["set_slider", "slide", "adjust"]),
    (
        "read",
        &[
            "read_page",
            "get_text",
            "read_screen",
            "extract_text",
            "get_page_text",
        ],
    ),
    (
        "look",
        &["screenshot", "take_screenshot", "see", "capture_screen"],
    ),
    ("wait", &["sleep", "pause", "delay"]),
    ("wait_for", &["wait_for_text", "wait_until", "wait_text"]),
    (
        "switch_window",
        &["focus_window", "switch_to_window", "activate_window"],
    ),
    (
        "write",
        &["note", "show_note", "sticky_note", "write_note", "add_note"],
    ),
    ("mark", &["highlight", "circle", "point_at", "annotate"]),
    ("erase", &["clear", "clear_notes", "clear_screen"]),
    (
        "read_cells",
        &[
            "read_table",
            "get_cells",
            "read_sheet",
            "read_range",
            "copy_cells",
        ],
    ),
    (
        "reflex",
        &[
            "reflexes",
            "track",
            "auto_click",
            "autoclick",
            "aim",
            "watch_and_click",
            "react",
            "follow",
            "aim_and_shoot",
            "find_spots",
            "measure",
        ],
    ),
    (
        "gesture",
        &[
            "combo",
            "hold_key",
            "hold_keys",
            "press_and_hold",
            "long_press",
            "joystick",
            "stick",
            "move_stick",
            "swipe",
            "multi_touch",
            "macro",
            "together",
            "gestures",
            "play_keys",
        ],
    ),
    (
        "draw",
        &[
            "paint",
            "sketch",
            "draw_path",
            "draw_paths",
            "draw_stroke",
            "draw_strokes",
            "draw_line",
            "draw_lines",
            "draw_shape",
            "draw_shapes",
            "draw_svg",
            "brush",
            "stroke",
        ],
    ),
    (
        "read_document",
        &[
            "read_doc",
            "get_document",
            "get_doc",
            "get_document_text",
            "document_read",
            "view_document",
        ],
    ),
    (
        "write_document",
        &[
            "write_doc",
            "edit_document",
            "edit_doc",
            "update_document",
            "update_doc",
            "rewrite_document",
            "replace_document",
            "document_write",
            "insert_text",
            "str_replace",
            "apply_edits",
        ],
    ),
    (
        "write_cells",
        &[
            "write_table",
            "set_cells",
            "fill_cells",
            "write_sheet",
            "write_range",
            "paste_table",
        ],
    ),
    (
        "run",
        &[
            "run_code",
            "execute",
            "exec",
            "script",
            "run_script",
            "shell",
            "bash",
            "run_in_app",
            "applescript",
        ],
    ),
    (
        "give_files",
        &[
            "upload",
            "upload_file",
            "upload_files",
            "attach",
            "attach_file",
            "attach_files",
            "choose_file",
            "choose_files",
            "pick_file",
            "pick_files",
            "select_file",
            "select_files",
            "drop_file",
            "drop_files",
            "drag_files",
            "import_file",
            "import_files",
            "add_files",
            "save_as",
            "save_file",
            "file_dialog",
            "file_upload",
            "give_file",
        ],
    ),
    (
        "watch_file",
        &[
            "watch",
            "watch_video",
            "listen",
            "listen_to",
            "analyze_video",
            "analyze_audio",
            "analyze_media",
            "inspect_media",
            "view_video",
            "view_image",
            "probe",
            "play_file",
        ],
    ),
    (
        "plan",
        &[
            "todo",
            "set_plan",
            "update_plan",
            "make_plan",
            "checklist",
            "progress",
        ],
    ),
    (
        "learn",
        &[
            "save_lesson",
            "teach",
            "learn_lesson",
            "remember_forever",
            "add_rule",
            "learned",
        ],
    ),
    (
        "remember",
        &[
            "memorize",
            "save_note",
            "note_to_self",
            "memory",
            "save_fact",
            "store",
        ],
    ),
    ("ask", &["ask_user", "question", "clarify", "ask_question"]),
    (
        "done",
        &[
            "finish",
            "complete",
            "end",
            "finished",
            "final_answer",
            "answer",
            "respond",
            "reply",
            "task_complete",
            "submit_result",
        ],
    ),
];

/// Other names for each field.
const KEYS: &[(&str, &[&str])] = &[
    (
        "id",
        &[
            "element_id",
            "elementid",
            "element",
            "index",
            "idx",
            "ref",
            "target",
            "node",
            "node_id",
            "element_index",
            "number",
        ],
    ),
    (
        "label",
        &[
            "text",
            "name",
            "title",
            "target_text",
            "button",
            "value",
            "element",
            "target",
        ],
    ),
    (
        "text",
        &[
            "content", "value", "input", "string", "message", "body", "query", "note", "label",
        ],
    ),
    (
        "into",
        &[
            "field",
            "field_name",
            "label",
            "name",
            "element",
            "placeholder",
            "target",
        ],
    ),
    (
        "keys",
        &["key", "combo", "combination", "shortcut", "hotkey", "text"],
    ),
    (
        "name",
        &["app", "app_name", "application", "appname", "title", "text"],
    ),
    (
        "url",
        &["link", "href", "address", "uri", "site", "website"],
    ),
    (
        "summary",
        &[
            "message",
            "result",
            "answer",
            "text",
            "response",
            "output",
            "reason",
            "content",
            "final_answer",
        ],
    ),
    (
        "question",
        &["text", "message", "prompt", "query", "content"],
    ),
    ("options", &["choices", "answers"]),
    (
        "lines",
        &[
            "amount", "distance", "delta", "dy", "delta_y", "count", "steps",
        ],
    ),
    (
        "path",
        &[
            "menu",
            "item",
            "items",
            "menu_path",
            "name",
            "text",
            "file",
            "file_path",
            "video",
            "audio",
        ],
    ),
    ("to", &["level", "value", "volume", "action"]),
    (
        "ms",
        &["milliseconds", "duration", "time", "timeout", "duration_ms"],
    ),
    ("how", &["button", "click_type", "type", "mode"]),
    ("window", &["window_id", "id", "number"]),
    ("value", &["number", "amount", "level", "to"]),
    (
        "me_color",
        &["me_colour", "sight_color", "aim_color", "crosshair_color"],
    ),
    (
        "draw",
        &["draw_ms", "charge", "charge_ms", "min_hold", "pull_ms"],
    ),
    ("near", &["distance", "close", "within_distance", "radius"]),
    ("down", &["hold_ms", "press_ms", "key_ms", "press_for"]),
    ("find", &["target", "look_for", "color", "colour", "what"]),
    ("do", &["act", "action", "then"]),
    ("zone", &["trigger", "when", "trigger_zone", "window"]),
    ("area", &["watch", "region", "within"]),
    ("spot", &["tap_at", "button", "at_spot"]),
    ("arrows", &["steer_keys", "directions", "steer"]),
    (
        "me",
        &[
            "player",
            "paddle",
            "self",
            "own",
            "sight",
            "crosshair",
            "reticle",
        ],
    ),
    (
        "hands",
        &["moves", "tracks", "fingers", "gestures", "steps", "events"],
    ),
    (
        "canvas",
        &["paper", "area", "region", "bounds", "canvas_box", "within"],
    ),
    (
        "size",
        &["view_box", "viewbox", "view", "units", "drawing_size"],
    ),
    (
        "strokes",
        &[
            "paths", "lines", "shapes", "items", "steps", "marks", "layers",
        ],
    ),
    (
        "edits",
        &[
            "changes",
            "operations",
            "blocks",
            "updates",
            "patches",
            "edit",
        ],
    ),
    (
        "drop",
        &["delete", "allow_delete", "remove", "removes", "force"],
    ),
    ("restore", &["undo", "revert", "put_back"]),
    (
        "from",
        &["line", "start", "offset", "from_line", "start_line"],
    ),
    ("range", &["cells", "area", "a1", "address", "sheet_range"]),
    (
        "start",
        &["cell", "range", "at", "from", "top_left", "address"],
    ),
    ("rows", &["values", "data", "table", "cells"]),
    (
        "paths",
        &[
            "path",
            "files",
            "file",
            "file_path",
            "file_paths",
            "filename",
            "save_to",
            "to",
        ],
    ),
    (
        "code",
        &["script", "command", "cmd", "source", "python", "javascript"],
    ),
    ("lesson", &["text", "rule", "content", "note", "value"]),
    ("place", &["app", "site", "where", "scope"]),
    ("why", &["reason", "purpose", "description", "explanation"]),
    ("folder", &["cwd", "directory", "dir", "path", "workdir"]),
    ("items", &["steps", "plan", "tasks", "list"]),
    ("done", &["finished", "completed", "progress", "current"]),
    (
        "fact",
        &["text", "note", "content", "value", "memory", "info"],
    ),
    (
        "replace",
        &["clear", "clear_first", "overwrite", "clear_before"],
    ),
];

fn snake(s: &str) -> String {
    let mut out = String::new();
    for c in s.trim().chars() {
        if c.is_uppercase() && out.ends_with(|p: char| p.is_lowercase()) {
            out.push('_');
        }
        out.extend(
            match c {
                '-' | ' ' => '_',
                c => c,
            }
            .to_lowercase(),
        );
    }
    out
}

/// The name of the tool meant, or `None` if none is similar.
fn tool_name(said: &str, tools: &[Tool]) -> Option<&'static str> {
    let last = said.rsplit(['.', ':', '/']).next().unwrap_or(said);
    let said = snake(last.trim_matches(|c: char| !c.is_alphanumeric()));
    let known = |n: &str| tools.iter().find(|t| t.name == n).map(|t| t.name);
    if let Some(n) = known(&said) {
        return Some(n);
    }
    if let Some((n, _)) = NAMES.iter().find(|(_, l)| l.contains(&said.as_str())) {
        return known(n);
    }
    let near = tools.iter().filter(|_| said.len() > 3);
    let near = near.map(|t| (distance(&said, t.name), t.name));
    near.filter(|(d, _)| *d <= 2).min().map(|(_, n)| n)
}

/// The action from the name and its fields, corrected as far as possible.
pub fn action(name: &str, args: &Value) -> Result<Action, Slip> {
    let tools = tools();
    let Some(tool) = tool_name(name, &tools) else {
        let all: Vec<&str> = tools.iter().map(|t| t.name).collect();
        return Err(Slip::Bad(format!(
            "there is no tool called {name:?}. Tools: {}",
            all.join(", ")
        )));
    };
    let mut args = match args {
        Value::String(s) if s.trim().is_empty() => json!({}),
        Value::String(s) => lenient(s).unwrap_or_else(|| json!(s)),
        v => v.clone(),
    };
    // Some models wrap the fields once more.
    for wrap in [
        "arguments",
        "args",
        "parameters",
        "params",
        "input",
        "properties",
    ] {
        if let Some(inner) = args.get(wrap).filter(|v| v.is_object()) {
            args = inner.clone();
        }
    }
    let first = |t: &Tool| {
        let list = t.schema["required"].as_array();
        list.and_then(|l| l.first()?.as_str()).map(String::from)
    };
    let given = match args {
        Value::Object(o) => o,
        // The content is the value itself, for example `click(3)`.
        v if !v.is_null() => {
            let find = tools.iter().find(|t| t.name == tool).and_then(first);
            find.map(|k| Map::from_iter([(k, v)])).unwrap_or_default()
        }
        _ => Map::new(),
    };
    let given: Map<String, Value> = given
        .into_iter()
        .filter(|(_, v)| !v.is_null())
        .map(|(k, v)| (snake(&k), v))
        .collect();
    let (tool, given) = reroute(&snake(name), tool, given);
    let schema = tools.iter().find(|t| t.name == tool).map(|t| &t.schema);
    let props = schema.and_then(|s| s["properties"].as_object());
    let mut out = Map::new();
    for (key, about) in props.into_iter().flatten() {
        let other = KEYS.iter().find(|(k, _)| k == key).map(|(_, l)| *l);
        let taken = |k: &str| props.is_some_and(|p| p.contains_key(k));
        let found = given.get(key).or_else(|| {
            let mut other = other.unwrap_or_default().iter();
            other.find_map(|o| given.get(*o).filter(|_| !taken(o)))
        });
        if let Some(v) = found.and_then(|v| fit(key, v, about)) {
            out.insert(key.clone(), v);
        }
    }
    out.insert("kind".into(), json!(tool));
    serde_json::from_value(Value::Object(out)).map_err(|e| {
        let e = e.to_string();
        Slip::Bad(format!("the call to {tool} was not run: {e}"))
    })
}

/// A call whose intent is clear but sent to the wrong place, for example `click` with a button
/// name.
fn reroute(
    said: &str,
    tool: &'static str,
    mut a: Map<String, Value>,
) -> (&'static str, Map<String, Value>) {
    let text = |v: Option<&Value>| v.and_then(Value::as_str).map(str::to_string);
    let numeric = |v: &Value| v.is_number() || v.as_str().is_some_and(|s| digits(s).is_some());
    match tool {
        "click" | "click_text" => {
            let id = ["id", "element_id", "index", "element", "ref", "target"]
                .iter()
                .find_map(|k| a.get(*k).cloned());
            let name = ["label", "text", "name", "title", "button_text"]
                .iter()
                .find_map(|k| text(a.get(*k)));
            if said.starts_with("double") {
                a.insert("how".into(), json!("double"));
            }
            if said.starts_with("right") {
                a.insert("how".into(), json!("right"));
            }
            match (id.filter(numeric), name) {
                (Some(id), _) => {
                    a.insert("id".into(), id);
                    ("click", a)
                }
                (None, name) => {
                    let name = name.or_else(|| text(a.get("id")));
                    if let Some(n) = name {
                        a.insert("label".into(), json!(n));
                    }
                    ("click_text", a)
                }
            }
        }
        "scroll" => {
            let way = text(a.get("direction")).unwrap_or_default().to_lowercase();
            let way = if way.is_empty() { said } else { &way }.to_string();
            let far = ["lines", "amount", "distance", "count"]
                .iter()
                .find_map(|k| a.get(*k).and_then(number))
                .unwrap_or(12.0);
            if let Some(t) = text(a.get("text")).filter(|t| !t.is_empty()) {
                a.insert("text".into(), json!(t));
                return ("scroll_to", a);
            }
            // Pixels and percentages are sometimes mixed up with rows.
            let far = if far.abs() > 120.0 { far / 40.0 } else { far };
            let sign = |minus: &str| if way.contains(minus) { -far.abs() } else { far };
            if way.contains("left") || way.contains("right") {
                a.insert("lines".into(), json!(0));
                a.insert("across".into(), json!(sign("left") as i64));
            } else {
                a.insert("lines".into(), json!(sign("up") as i64));
            }
            (tool, a)
        }
        "open_app" => {
            let named = ["name", "app", "app_name", "application", "url"]
                .iter()
                .find_map(|k| text(a.get(*k)));
            match named.filter(|n| n.contains("://") || is_site(n)) {
                Some(url) => ("open_url", Map::from_iter([("url".into(), json!(url))])),
                None => (tool, a),
            }
        }
        "type_text" => {
            let enter = ["press_enter", "submit", "enter", "press_return"]
                .iter()
                .any(|k| a.get(*k).is_some_and(truthy));
            if enter {
                for k in ["text", "content", "value", "input"] {
                    if let Some(Value::String(s)) = a.get_mut(k) {
                        s.push('\n');
                        break;
                    }
                }
            }
            // A column name is put where the number goes.
            if let Some(n) = text(a.get("id")).filter(|n| digits(n).is_none()) {
                a.remove("id");
                a.insert("into".into(), json!(n));
            }
            (tool, a)
        }
        // A single hand written without its list.
        "gesture" => {
            let listed = [
                "hands", "moves", "tracks", "fingers", "gestures", "steps", "events",
            ];
            if !listed.iter().any(|k| a.contains_key(*k)) {
                let one = Value::Object(a.clone());
                a = Map::from_iter([("hands".into(), json!([one]))]);
            }
            (tool, a)
        }
        // A single stroke written without its list.
        "draw" => {
            let listed = [
                "strokes", "paths", "lines", "shapes", "items", "steps", "marks", "layers",
            ];
            if !listed.iter().any(|k| a.contains_key(*k)) {
                let mut one = a.clone();
                one.retain(|k, _| !["canvas", "size", "view_box"].contains(&k.as_str()));
                a.insert("strokes".into(), json!([one]));
            }
            (tool, a)
        }
        // A single change written without its list.
        "write_document" => {
            let listed = [
                "edits",
                "changes",
                "operations",
                "blocks",
                "updates",
                "patches",
            ];
            let texts = ["text", "content", "markdown", "new_text", "new_str"];
            if !listed.iter().any(|k| a.contains_key(*k))
                && texts.iter().any(|k| a.contains_key(*k))
            {
                let one = Value::Object(a.clone());
                a.insert("edits".into(), json!([one]));
            }
            (tool, a)
        }
        "wait" => {
            if let Some(s) = a.get("seconds").and_then(number) {
                a.insert("ms".into(), json!((s * 1000.0) as i64));
            }
            (tool, a)
        }
        "done" => {
            a.entry("summary").or_insert(json!(""));
            for k in ["message", "result", "answer", "text", "response", "content"] {
                if a["summary"] == "" {
                    if let Some(v) = a.get(k).cloned() {
                        a.insert("summary".into(), v);
                    }
                }
            }
            (tool, a)
        }
        _ => (tool, a),
    }
}

fn is_site(s: &str) -> bool {
    let end = [".com", ".id", ".org", ".net", ".io", ".app", ".dev"];
    !s.contains(' ') && end.iter().any(|e| s.to_lowercase().ends_with(e))
}

fn digits(s: &str) -> Option<i64> {
    let s = s.trim().trim_matches(['[', ']', '#', '"', '(', ')']);
    let s = s.strip_prefix("id").unwrap_or(s).trim();
    s.parse::<f64>().ok().map(|n| n.round() as i64)
}

fn number(v: &Value) -> Option<f64> {
    v.as_f64().or_else(|| {
        v.as_str()
            .and_then(|s| s.trim().trim_end_matches('%').parse().ok())
    })
}

fn truthy(v: &Value) -> bool {
    match v {
        Value::Bool(b) => *b,
        Value::Number(n) => n.as_f64() != Some(0.0),
        Value::String(s) => ["true", "yes", "1"].contains(&s.to_lowercase().as_str()),
        _ => false,
    }
}

/// Fit the value to the requested type. `None` means it is better to leave it unset.
fn fit(key: &str, v: &Value, about: &Value) -> Option<Value> {
    let alone = match v {
        Value::Array(l) if l.len() == 1 && about["type"] != "array" => &l[0],
        v => v,
    };
    if key == "rows" {
        return table(v);
    }
    if key == "paths" {
        // The comma is part of the file name, not a separator.
        if let Value::String(s) = v {
            let list = lenient(s).filter(Value::is_array);
            let lines = || s.lines().map(str::trim).filter(|l| !l.is_empty());
            return Some(list.unwrap_or_else(|| json!(lines().collect::<Vec<_>>())));
        }
    }
    if ["area", "zone", "spot", "aim", "canvas"].contains(&key) && about["type"] == "array" {
        let nums = numbers(v);
        let want = if ["area", "zone", "canvas"].contains(&key) {
            4
        } else {
            2
        };
        return (nums.len() == want).then(|| json!(nums));
    }
    if key == "size" && about["type"] == "array" {
        // It may also be written like viewBox: 0 0 600 900.
        let nums = numbers(v);
        let last = nums.len().checked_sub(2)?;
        return matches!(nums.len(), 2 | 4).then(|| json!(nums[last..]));
    }
    if key == "strokes" {
        return strokes(v);
    }
    if key == "find" || key == "me" {
        // A point may be written as a list.
        return match v {
            Value::Array(l) => {
                let l: Vec<String> = l.iter().filter_map(number).map(|n| n.to_string()).collect();
                Some(json!(l.join(",")))
            }
            Value::String(_) => Some(v.clone()),
            _ => None,
        };
    }
    if key == "hands" {
        return hands(v);
    }
    if key == "edits" {
        return edits(v);
    }
    if key == "also" {
        return rules(v);
    }
    match about["type"].as_str()? {
        "integer" => match alone {
            Value::String(s) => digits(s).map(|n| json!(n)),
            v => v.as_f64().map(|n| json!(n.round() as i64)),
        },
        "number" => number(alone).map(|n| json!(n)),
        "boolean" => Some(json!(truthy(alone))),
        "array" => match v {
            Value::Array(l) => {
                let text = |v: &Value| match v {
                    Value::String(s) => s.clone(),
                    // {"label": "Ya"} and the like.
                    Value::Object(o) => o
                        .values()
                        .find_map(|v| v.as_str())
                        .unwrap_or_default()
                        .into(),
                    v => v.to_string(),
                };
                Some(json!(l.iter().map(text).collect::<Vec<_>>()))
            }
            Value::String(s) => match lenient(s) {
                Some(l @ Value::Array(_)) => Some(l),
                _ => {
                    let split = if s.contains('\n') { '\n' } else { ',' };
                    let l = s.split(split).map(|s| s.trim().trim_start_matches("- "));
                    Some(json!(l.filter(|s| !s.is_empty()).collect::<Vec<_>>()))
                }
            },
            _ => None,
        },
        _ => {
            let said = match alone {
                Value::String(s) => s.clone(),
                Value::Array(l) => {
                    let glue = match key {
                        "keys" => "+",
                        "path" => " > ",
                        _ => "\n",
                    };
                    let l = l
                        .iter()
                        .map(|v| v.as_str().map_or(v.to_string(), String::from));
                    l.collect::<Vec<_>>().join(glue)
                }
                Value::Object(_) => return None,
                v => v.to_string(),
            };
            let Some(allowed) = about["enum"].as_array() else {
                return Some(json!(said));
            };
            let said = said.to_lowercase().replace([' ', '_'], "-");
            allowed
                .iter()
                .find(|a| a.as_str().is_some_and(|a| said.contains(a)))
                .cloned()
        }
    }
}

/// Numbers inside a list, text, or an object like {"x": 1, "y": 2}.
fn numbers(v: &Value) -> Vec<f64> {
    match v {
        Value::Array(l) => l.iter().filter_map(number).collect(),
        Value::Object(o) => [
            "x1", "y1", "x2", "y2", "x", "y", "width", "height", "w", "h",
        ]
        .iter()
        .filter_map(|k| number(o.get(*k)?))
        .collect(),
        Value::String(s) => s
            .split(|c: char| !c.is_ascii_digit() && c != '.' && c != '-')
            .filter_map(|n| n.parse().ok())
            .collect(),
        _ => vec![],
    }
}

/// Strokes from any shape: an SVG path, a list of points, a rectangle, or a circle.
fn strokes(v: &Value) -> Option<Value> {
    let list = match v {
        Value::Array(l) => l.clone(),
        Value::String(s) => match lenient(s) {
            Some(Value::Array(l)) => l,
            Some(o @ Value::Object(_)) => vec![o],
            _ => vec![v.clone()],
        },
        one => vec![one.clone()],
    };
    let path = |v: &Value| match v {
        Value::String(s) => Some(s.clone()),
        Value::Array(l) => {
            let each = l.iter().map(numbers).filter(|p| p.len() == 2);
            let each: Vec<String> = each.map(|p| format!("{} {}", p[0], p[1])).collect();
            (each.len() > 1).then(|| format!("M{}", each.join("L")))
        }
        _ => None,
    };
    let one = |v: &Value| -> Option<Value> {
        let o = match v {
            Value::Object(o) => o,
            v => return Some(json!({"d": path(v)?})),
        };
        let find = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k).filter(|v| !v.is_null()));
        let num = |keys: &[&str]| find(keys).and_then(number);
        let exact = |keys: &[&str], n: usize| find(keys).map(numbers).filter(|l| l.len() == n);
        let mut out = Map::new();
        if let Some(d) = find(&["d", "path", "line", "points", "curve", "svg"]).and_then(path) {
            out.insert("d".into(), json!(d));
        }
        let (cx, cy, r) = (num(&["cx"]), num(&["cy"]), num(&["r", "radius", "rx"]));
        if let (Some(x), Some(y), Some(rx)) = (cx, cy, r) {
            let ry = num(&["ry"]).unwrap_or(rx);
            let (l, w) = (x - rx, rx * 2.0);
            let d = format!("M{l} {y}a{rx} {ry} 0 1 1 {w} 0a{rx} {ry} 0 1 1 {} 0z", -w);
            out.entry("d").or_insert(json!(d));
        }
        let corner = exact(&["box", "corners", "rect", "bounds", "from_to"], 4).or_else(|| {
            let (x, y) = (num(&["x", "x1"])?, num(&["y", "y1"])?);
            let to = match (num(&["x2"]), num(&["y2"])) {
                (Some(a), Some(b)) => (a, b),
                _ => (x + num(&["width", "w"])?, y + num(&["height", "h"])?),
            };
            Some(vec![x, y, to.0, to.1])
        });
        if let Some(c) = corner {
            out.insert("box".into(), json!(c));
        }
        if let Some(t) = exact(&["tap", "click", "pick", "select", "color_at"], 2) {
            out.insert("tap".into(), json!(t));
        }
        if let Some(l) = find(&["clicks", "click_points"]) {
            let l: Vec<Vec<f64>> = match l {
                // A single point written flat.
                Value::Array(a) if a.iter().all(Value::is_number) => vec![numbers(l)],
                Value::Array(a) => a.iter().map(numbers).collect(),
                _ => vec![],
            };
            let l: Vec<Vec<f64>> = l.into_iter().filter(|p| p.len() == 2).collect();
            if !l.is_empty() {
                out.insert("clicks".into(), json!(l));
            }
        }
        match find(&["polygon", "is_polygon"]) {
            // The corners are written directly there.
            Some(l @ Value::Array(_)) => {
                if let Some(d) = path(l) {
                    out.insert("d".into(), json!(d));
                    out.insert("polygon".into(), json!(true));
                }
            }
            Some(v) if truthy(v) => {
                out.insert("polygon".into(), json!(true));
            }
            _ => {}
        }
        let fill = find(&["fill", "brush", "brush_width", "fill_width"]);
        // An SVG would give the color itself as the fill.
        let painted = fill.filter(|v| v.as_str().is_some_and(|s| s.trim().starts_with('#')));
        let color = find(&["color", "colour", "stroke", "ink"]).or(painted);
        if let Some(c) = color.and_then(Value::as_str) {
            out.insert("color".into(), json!(c));
        }
        let fill = match painted {
            Some(_) => find(&["brush", "brush_width", "fill_width"]),
            None => fill,
        };
        let fill = fill.map(|v| match v {
            Value::Bool(true) => 8.0,
            v => number(v).unwrap_or(0.0),
        });
        if let Some(f) = fill.filter(|f| *f > 0.0) {
            out.insert("fill".into(), json!(f));
        }
        (!out.is_empty()).then_some(Value::Object(out))
    };
    Some(json!(list.iter().filter_map(one).collect::<Vec<_>>()))
}

/// Hands from any shape: separate points, a start and a destination, or a joystick direction.
fn hands(v: &Value) -> Option<Value> {
    let point = |v: &Value| -> Option<Value> {
        match v {
            Value::Array(l) if l.len() >= 2 => Some(json!([number(&l[0])?, number(&l[1])?])),
            Value::Object(o) => Some(json!([number(o.get("x")?)?, number(o.get("y")?)?])),
            _ => None,
        }
    };
    let one = |v: &Value| -> Option<Value> {
        let o = match v {
            Value::String(s) => return Some(json!({"keys": s})),
            v => v.as_object()?,
        };
        let find = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k).filter(|v| !v.is_null()));
        let num = |keys: &[&str]| find(keys).and_then(number);
        let pair = |x: &[&str], y: &[&str]| Some(json!([num(x)?, num(y)?]));
        let keys = match find(&["keys", "key", "hold_keys", "combo"]) {
            Some(Value::Array(l)) => l
                .iter()
                .filter_map(Value::as_str)
                .collect::<Vec<_>>()
                .join("+"),
            Some(v) => v.as_str().unwrap_or_default().to_string(),
            None => String::new(),
        };
        let mut path: Vec<Value> = match find(&["path", "points", "spots"]) {
            // A single point written flat.
            Some(v @ Value::Array(l)) if l.len() == 2 && l.iter().all(Value::is_number) => {
                point(v).into_iter().collect()
            }
            Some(Value::Array(l)) => l.iter().filter_map(point).collect(),
            _ => vec![],
        };
        if path.is_empty() {
            path.extend(
                find(&["from", "start", "center", "centre", "point", "position"]).and_then(point),
            );
            if path.is_empty() {
                path.extend(pair(&["x", "x1", "cx"], &["y", "y1", "cy"]));
            }
            path.extend(find(&["to", "end"]).and_then(point));
            path.extend(pair(&["to_x", "x2"], &["to_y", "y2"]));
        }
        let way = find(&["angle", "direction", "way"]).and_then(|v| match v {
            Value::String(s) => crate::gesture::degrees(s),
            v => v.as_f64(),
        });
        let mut hold = num(&["hold", "stay", "hold_ms"]).unwrap_or(0.0);
        let mut ms = num(&["ms", "duration", "duration_ms", "for", "time"]).unwrap_or(0.0);
        if let (Some(way), [c]) = (way, path.as_slice()) {
            let far = num(&["radius", "distance", "strength"]).unwrap_or(70.0);
            let (x, y) = (c[0].as_f64()?, c[1].as_f64()?);
            let a = way.to_radians();
            path.push(json!([x + far * a.cos(), y - far * a.sin()]));
            // That duration is how long it is pushed, not how long it takes to move to the edge.
            (ms, hold) = (90.0, hold.max(ms));
        }
        let whole = |n: f64| n.max(0.0).round() as u64;
        Some(json!({
            "keys": keys,
            "path": path,
            "at": whole(num(&["at", "start_ms", "delay", "after"]).unwrap_or(0.0)),
            "ms": whole(ms),
            "hold": whole(hold),
            "times": whole(num(&["times", "repeat", "count"]).unwrap_or(1.0)),
            "every": whole(num(&["every", "interval", "gap"]).unwrap_or(0.0)),
            "right": find(&["right", "right_button"]).is_some_and(truthy)
                || o.get("button").and_then(Value::as_str) == Some("right"),
        }))
    };
    match v {
        Value::Array(l) => Some(json!(l.iter().filter_map(one).collect::<Vec<_>>())),
        Value::String(s) if s.trim_start().starts_with(['[', '{']) => hands(&lenient(s)?),
        v => Some(json!([one(v)?])),
    }
}

/// A list of document changes from any shape. Text alone means the content of the whole document.
/// Additional reflex rules. Each one is tidied up the same way as the main reflex.
fn rules(v: &Value) -> Option<Value> {
    let list = match v {
        Value::Array(l) => l.clone(),
        Value::String(s) => match lenient(s)? {
            Value::Array(l) => l,
            one => vec![one],
        },
        one => vec![one.clone()],
    };
    let each = list.iter().filter_map(|r| {
        let r = match r {
            Value::String(s) => lenient(s)?,
            r => r.clone(),
        };
        match action("reflex", &r).ok()? {
            Action::Reflex { rule } => serde_json::to_value(rule).ok(),
            _ => None,
        }
    });
    Some(Value::Array(each.collect()))
}

fn edits(v: &Value) -> Option<Value> {
    let one = |v: &Value| -> Option<Value> {
        let o = match v {
            Value::String(s) => return Some(json!({"lines": "all", "text": s})),
            v => v.as_object()?,
        };
        let find = |keys: &[&str]| keys.iter().find_map(|k| o.get(*k).filter(|v| !v.is_null()));
        let text = find(&[
            "text",
            "new_text",
            "content",
            "markdown",
            "value",
            "new_str",
            "replacement",
        ]);
        let text = match text {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(l)) => {
                let l = l
                    .iter()
                    .map(|v| v.as_str().map_or(v.to_string(), String::from));
                l.collect::<Vec<_>>().join("\n")
            }
            _ => String::new(),
        };
        let place = find(&["lines", "line", "range", "at", "where", "position", "place"]);
        let mut lines = match place {
            Some(Value::String(s)) => s.clone(),
            Some(Value::Array(l)) if l.len() == 2 => format!("{}-{}", l[0], l[1]),
            Some(Value::Array(l)) if l.len() == 1 => l[0].to_string(),
            Some(v) => v.to_string(),
            None => match (
                find(&["from", "start", "start_line"]).and_then(number),
                find(&["to", "end", "end_line"]).and_then(number),
                find(&["after", "after_line", "insert_after", "insert_line"]).and_then(number),
            ) {
                (Some(a), Some(b), _) => format!("{a}-{b}"),
                (Some(a), None, _) => format!("{a}"),
                (_, _, Some(a)) => format!("after {a}"),
                _ => String::new(),
            },
        };
        let how = ["mode", "op", "action", "operation", "type"]
            .iter()
            .find_map(|k| o.get(*k)?.as_str());
        if how.is_some_and(|h| h.contains("insert") || h == "after") && digits(&lines).is_some() {
            lines = format!("after {lines}");
        }
        let was = find(&["was", "old_text", "old_str", "anchor"]).and_then(Value::as_str);
        Some(json!({"lines": lines, "text": text, "was": was.unwrap_or_default()}))
    };
    match v {
        Value::Array(l) => Some(json!(l.iter().filter_map(one).collect::<Vec<_>>())),
        Value::String(s) if s.trim_start().starts_with(['[', '{']) => match lenient(s) {
            Some(v @ (Value::Array(_) | Value::Object(_))) => edits(&v),
            _ => Some(json!([one(v)?])),
        },
        v => Some(json!([one(v)?])),
    }
}

/// A table from any shape: a list of rows, a single row, a list of objects, or tab-separated text.
fn table(v: &Value) -> Option<Value> {
    let text = |v: &Value| match v {
        Value::String(s) => s.clone(),
        Value::Null => String::new(),
        v => v.to_string(),
    };
    let rows: Vec<Vec<String>> = match v {
        Value::String(s) => match lenient(s) {
            Some(l @ Value::Array(_)) => return table(&l),
            _ => crate::table::parse(s),
        },
        Value::Array(l) if l.iter().any(Value::is_array) => l
            .iter()
            .map(|r| {
                r.as_array()
                    .map_or(vec![text(r)], |r| r.iter().map(text).collect())
            })
            .collect(),
        Value::Array(l) if l.iter().any(Value::is_object) => l
            .iter()
            .map(|r| {
                r.as_object()
                    .map_or(vec![], |o| o.values().map(text).collect())
            })
            .collect(),
        // A plain list means a single column going down, which is what is most often meant.
        Value::Array(l) => l.iter().map(|c| vec![text(c)]).collect(),
        _ => return None,
    };
    Some(json!(rows))
}

/// Slightly broken JSON: single quotes, trailing commas, unquoted keys, or missing brackets.
pub fn lenient(s: &str) -> Option<Value> {
    if let Ok(v) = serde_json::from_str::<Value>(s) {
        // Some servers wrap the JSON into text twice.
        return match &v {
            Value::String(inner) if inner.trim_start().starts_with(['{', '[']) => lenient(inner),
            _ => Some(v),
        };
    }
    let start = s.find(['{', '['])?;
    let chars: Vec<char> = s[start..].chars().collect();
    Loose { s: &chars, at: 0 }.value()
}

struct Loose<'a> {
    s: &'a [char],
    at: usize,
}

impl Loose<'_> {
    fn peek(&mut self) -> Option<char> {
        while self.s.get(self.at).is_some_and(|c| c.is_whitespace()) {
            self.at += 1;
        }
        self.s.get(self.at).copied()
    }

    fn value(&mut self) -> Option<Value> {
        match self.peek()? {
            '{' => {
                self.at += 1;
                let mut o = Map::new();
                loop {
                    match self.peek() {
                        None => break,
                        Some('}') => {
                            self.at += 1;
                            break;
                        }
                        Some(',') => {
                            self.at += 1;
                            continue;
                        }
                        _ => {}
                    }
                    let key = match self.peek()? {
                        '"' | '\'' => self.string(),
                        _ => self.bare(&[':', '=', '}']),
                    };
                    if matches!(self.peek(), Some(':' | '=')) {
                        self.at += 1;
                    } else {
                        break;
                    }
                    let Some(v) = self.value() else { break };
                    o.insert(key.trim().into(), v);
                }
                Some(Value::Object(o))
            }
            '[' => {
                self.at += 1;
                let mut l = vec![];
                loop {
                    match self.peek() {
                        None => break,
                        Some(']') => {
                            self.at += 1;
                            break;
                        }
                        Some(',') => {
                            self.at += 1;
                            continue;
                        }
                        _ => {}
                    }
                    let from = self.at;
                    let Some(v) = self.value().filter(|_| self.at > from) else {
                        break;
                    };
                    l.push(v);
                }
                Some(Value::Array(l))
            }
            '"' | '\'' => Some(json!(self.string())),
            _ => {
                let word = self.bare(&[',', '}', ']']);
                let word = word.trim();
                Some(match word.to_lowercase().as_str() {
                    "" => return None,
                    "true" => json!(true),
                    "false" => json!(false),
                    "null" | "none" | "undefined" => Value::Null,
                    _ => serde_json::from_str(word).unwrap_or_else(|_| json!(word)),
                })
            }
        }
    }

    fn string(&mut self) -> String {
        let quote = self.s[self.at];
        self.at += 1;
        let mut out = String::new();
        while let Some(c) = self.s.get(self.at).copied() {
            self.at += 1;
            match c {
                '\\' => {
                    let next = self.s.get(self.at).copied().unwrap_or('\\');
                    self.at += 1;
                    match next {
                        'n' => out.push('\n'),
                        't' => out.push('\t'),
                        'r' => {}
                        'u' => {
                            let hex: String = self.s[self.at..].iter().take(4).collect();
                            self.at = (self.at + 4).min(self.s.len());
                            let code = u32::from_str_radix(&hex, 16).ok();
                            out.extend(code.and_then(char::from_u32));
                        }
                        c => out.push(c),
                    }
                }
                c if c == quote => break,
                c => out.push(c),
            }
        }
        out
    }

    fn bare(&mut self, end: &[char]) -> String {
        let mut out = String::new();
        while let Some(c) = self.s.get(self.at).copied() {
            if end.contains(&c) || c == '\n' {
                break;
            }
            out.push(c);
            self.at += 1;
        }
        out
    }
}

/// Calls that the model wrote as a sentence, not through the tool channel.
pub fn calls_in(text: &str) -> Vec<Result<Action, Slip>> {
    let tools = tools();
    let mut found: Vec<(String, Value)> = vec![];
    let chars: Vec<char> = text.chars().collect();
    let mut at = 0;
    while at < chars.len() {
        if !matches!(chars[at], '{' | '[') {
            at += 1;
            continue;
        }
        let mut l = Loose {
            s: &chars[at..],
            at: 0,
        };
        let calls = l
            .value()
            .map(|v| from_value(&v, &tools))
            .unwrap_or_default();
        at += if calls.is_empty() { 1 } else { l.at.max(1) };
        found.extend(calls);
    }
    if found.is_empty() {
        found = tagged(text, &tools);
    }
    if found.is_empty() {
        found = text.lines().filter_map(|l| spelled(l, &tools)).collect();
    }
    found.iter().flat_map(|(n, a)| calls(n, a)).collect()
}

/// Everything one tool call stands for. That is one action, except for `repeat`, which becomes its
/// steps once per row.
pub fn calls(name: &str, args: &Value) -> Vec<Result<Action, Slip>> {
    let tools = tools();
    if tool_name(name, &tools) != Some("repeat") {
        return vec![action(name, args)];
    }
    let args = match args {
        Value::String(s) => lenient(s).unwrap_or_default(),
        v => v.clone(),
    };
    let list = |keys: &[&str]| -> Vec<Value> {
        match keys.iter().find_map(|k| args.get(*k)) {
            Some(Value::Array(l)) => l.clone(),
            Some(Value::String(s)) => match lenient(s) {
                Some(Value::Array(l)) => l,
                _ => vec![],
            },
            _ => vec![],
        }
    };
    let steps = list(&["steps", "do", "actions"]);
    let rows = list(&["with", "rows", "items", "values", "for_each", "each"]);
    if steps.is_empty() || rows.is_empty() || steps.len() * rows.len() > 2000 {
        return vec![Err(Slip::Bad(
            "`repeat` needs `steps` with at least one step and `with` with one object per round"
                .into(),
        ))];
    }
    let mut out = vec![];
    for row in &rows {
        for s in &steps {
            let filled = fill_in(s, row);
            if let Some(left) = blank(&filled) {
                let why = format!("`repeat` has no value for {left} in {row}");
                return vec![Err(Slip::Bad(why))];
            }
            out.push(match step(&filled, &tools) {
                Some((n, _)) if tool_name(&n, &tools) == Some("repeat") => {
                    Err(Slip::Bad("a `repeat` cannot hold another one".into()))
                }
                Some((n, a)) => action(&n, &a),
                None => Err(Slip::Bad(format!(
                    "this step has no known `tool`: {filled}"
                ))),
            });
        }
    }
    out
}

/// The step with this row's values in place of its `{names}`. A text that is nothing but a name
/// takes over the value itself, so a number stays a number.
fn fill_in(step: &Value, row: &Value) -> Value {
    let values: Vec<(String, &Value)> = match row {
        Value::Object(o) => o.iter().map(|(k, v)| (format!("{{{k}}}"), v)).collect(),
        Value::Array(l) => {
            let each = l.iter().enumerate();
            each.map(|(i, v)| (format!("{{{}}}", i + 1), v)).collect()
        }
        v => vec![("{item}".into(), v)],
    };
    match step {
        Value::String(s) => {
            if let Some((_, v)) = values.iter().find(|(k, _)| k == s) {
                return (*v).clone();
            }
            let mut s = s.clone();
            for (k, v) in &values {
                s = s.replace(k, &v.as_str().map_or(v.to_string(), String::from));
            }
            Value::String(s)
        }
        Value::Array(l) => Value::Array(l.iter().map(|v| fill_in(v, row)).collect()),
        Value::Object(o) => {
            let each = o.iter().map(|(k, v)| (k.clone(), fill_in(v, row)));
            Value::Object(each.collect())
        }
        v => v.clone(),
    }
}

/// A `{name}` that never got a value. Braces around anything else are just text, such as code.
fn blank(v: &Value) -> Option<String> {
    match v {
        Value::String(s) => {
            let inside = s.trim().strip_prefix('{')?.strip_suffix('}')?;
            let name =
                !inside.is_empty() && inside.chars().all(|c| c.is_alphanumeric() || c == '_');
            name.then(|| s.trim().to_string())
        }
        Value::Array(l) => l.iter().find_map(blank),
        Value::Object(o) => o.values().find_map(blank),
        _ => None,
    }
}

/// A sequence from one object: a single call, a list, or `{"steps": [...]}`.
fn from_value(v: &Value, tools: &[Tool]) -> Vec<(String, Value)> {
    match v {
        Value::Array(l) => l.iter().flat_map(|v| from_value(v, tools)).collect(),
        Value::Object(o) => {
            let named = step(v, tools).filter(|(n, _)| tool_name(n, tools) == Some("repeat"));
            if let Some(whole) = named {
                return vec![whole];
            }
            for k in ["steps", "actions", "tool_calls", "plan", "calls"] {
                if let Some(Value::Array(l)) = o.get(k) {
                    return l.iter().flat_map(|v| from_value(v, tools)).collect();
                }
            }
            step(v, tools).into_iter().collect()
        }
        _ => vec![],
    }
}

/// A single call in the form `{"tool": "click", "id": 3}` and its siblings.
fn step(v: &Value, tools: &[Tool]) -> Option<(String, Value)> {
    let o = v.as_object()?;
    if let Some(f) = o.get("function").filter(|f| f.is_object()) {
        return step(f, tools);
    }
    for k in [
        "tool",
        "name",
        "tool_name",
        "function",
        "action",
        "kind",
        "do",
        "type",
    ] {
        let Some(n) = o.get(k).and_then(Value::as_str) else {
            continue;
        };
        if tool_name(n, tools).is_none() {
            continue;
        }
        let inside = [
            "arguments",
            "args",
            "parameters",
            "params",
            "input",
            "action_input",
        ];
        let inside = inside.iter().find_map(|k| o.get(*k));
        let args = inside.cloned().unwrap_or_else(|| {
            let rest = o.iter().filter(|(key, _)| *key != k);
            Value::Object(rest.map(|(k, v)| (k.clone(), v.clone())).collect())
        });
        return Some((n.into(), args));
    }
    // {"click": {"id": 3}}
    let (n, a) = o.iter().next().filter(|_| o.len() == 1)?;
    tool_name(n, tools).map(|_| (n.clone(), a.clone()))
}

/// The format some models fall back to from their training: `<function=click><parameter=id>3`,
/// or `<invoke name="click"><parameter name="id">3`, with or without something of their own in
/// front of the word.
fn tagged(text: &str, tools: &[Tool]) -> Vec<(String, Value)> {
    let mut out: Vec<(String, Map<String, Value>)> = vec![];
    let mut rest = text;
    while let Some((_, after)) = rest.split_once('<') {
        let Some((tag, body)) = after.split_once('>') else {
            break;
        };
        rest = body;
        if let Some(name) = tag_name(tag, &["function", "invoke"]) {
            out.push((name, Map::new()));
        } else if let Some(key) = tag_name(tag, &["parameter"]) {
            let ends = |i: usize| {
                let close = body[i..].split('>').next().unwrap_or_default();
                close.contains("parameter")
            };
            let end = body.match_indices("</").map(|(i, _)| i).find(|i| ends(*i));
            let value = body[..end.unwrap_or(body.len())].trim();
            if let Some((_, args)) = out.last_mut() {
                args.insert(key, json!(value));
            }
            rest = &body[end.unwrap_or(body.len())..];
        }
    }
    out.into_iter()
        .filter(|(name, _)| tool_name(name, tools).is_some())
        .map(|(name, args)| (name, Value::Object(args)))
        .collect()
}

/// `function=click` and `invoke name="click"` both give `click`.
fn tag_name(tag: &str, kinds: &[&str]) -> Option<String> {
    if tag.starts_with('/') {
        return None;
    }
    let rest = kinds.iter().find_map(|k| Some(tag.split_once(k)?.1))?;
    let rest = rest.trim_start();
    let rest = rest.strip_prefix("name").unwrap_or(rest).trim_start();
    let rest = rest.strip_prefix('=')?.trim_start();
    let end = |c: char| c == '"' || c == '\'' || c.is_whitespace();
    let name = rest.trim_start_matches(['"', '\'']).split(end).next()?;
    (!name.is_empty()).then(|| name.into())
}

/// `click(id=3)` or `open_app("Notes")`, on a line by itself.
fn spelled(line: &str, tools: &[Tool]) -> Option<(String, Value)> {
    let line = line.trim().trim_start_matches(['-', '*', '`', ' ', '>']);
    let line = line.trim_start_matches(|c: char| c.is_ascii_digit() || c == '.' || c == ' ');
    let (name, rest) = line.split_once('(')?;
    let known = tools.iter().any(|t| t.name == name.trim());
    let inside = rest.rsplit_once(')')?.0.trim();
    if !known {
        return None;
    }
    let named = inside
        .split_once('=')
        .is_some_and(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_alphanumeric() || c == '_'));
    let args = match named {
        true => lenient(&format!("{{{inside}}}"))?,
        false if inside.is_empty() => json!({}),
        false => lenient(&format!("[{inside}]"))?.get(0)?.clone(),
    };
    Some((name.trim().into(), args))
}

/// A single step from the `steps` tool.
pub fn one_step(raw: &str) -> Vec<Result<Action, Slip>> {
    let v = lenient(raw).unwrap_or_default();
    match step(&v, &tools()) {
        Some((n, a)) => calls(&n, &a),
        None => vec![Err(Slip::Bad(format!(
            "this step has no known `tool`: {}",
            raw.chars().take(120).collect::<String>()
        )))],
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Press;

    fn ok(name: &str, args: Value) -> Action {
        action(name, &args).unwrap_or_else(|e| panic!("{name} {args}: {e:?}"))
    }
    fn click(id: usize) -> Action {
        Action::Click {
            id,
            how: Press::Left,
        }
    }

    #[test]
    fn small_mistakes_are_understood() {
        for args in [
            json!({"id": "3"}),
            json!({"id": 3.0}),
            json!({"id": "[3]"}),
            json!({"id": 3, "how": null}),
            json!({"element_id": 3}),
            json!({"elementId": "3"}),
            json!({"arguments": {"index": 3}}),
            json!("{\"id\": 3,}"),
            json!("{'id': 3}"),
            json!("{id: 3"),
            json!("\"{\\\"id\\\": 3}\""),
            json!(3),
        ] {
            assert_eq!(ok("click", args), click(3));
        }
        assert_eq!(ok("functions.clickElement", json!({"id": 3})), click(3));
        assert_eq!(ok("clik", json!({"id": 3})), click(3));
        assert!(matches!(action("teleport", &json!({})), Err(Slip::Bad(_))));
    }

    #[test]
    fn the_intent_picks_the_tool() {
        let named = |label: &str| Action::ClickText {
            label: label.into(),
            how: Press::Left,
        };
        assert_eq!(ok("click", json!({"text": "Kirim"})), named("Kirim"));
        assert_eq!(ok("click", json!({"id": "Kirim"})), named("Kirim"));
        assert_eq!(ok("click_text", json!({"id": 3})), click(3));
        let scroll = |lines, across| Action::Scroll {
            lines,
            across,
            id: None,
        };
        assert_eq!(
            ok("scroll", json!({"direction": "up", "amount": 5})),
            scroll(-5, 0)
        );
        assert_eq!(ok("scroll_down", json!({})), scroll(12, 0));
        assert_eq!(ok("scroll", json!({"direction": "left"})), scroll(0, -12));
        assert_eq!(
            ok("open_app", json!({"app_name": "youtube.com"})),
            Action::OpenUrl {
                url: "youtube.com".into()
            }
        );
        assert_eq!(
            ok("press", json!({"keys": ["cmd", "n"]})),
            Action::PressKey {
                keys: "cmd+n".into(),
                times: None
            }
        );
        let Action::TypeText { text, into, .. } = ok(
            "type",
            json!({"field": "Cari", "value": "sepatu", "submit": true}),
        ) else {
            panic!()
        };
        assert_eq!((text.as_str(), into.as_str()), ("sepatu\n", "Cari"));
        assert_eq!(
            ok("finish", json!({"message": "Beres"})),
            Action::Done {
                summary: "Beres".into(),
                expect: String::new()
            }
        );
        let Action::Ask { options, .. } =
            ok("ask_user", json!({"text": "Yang mana?", "choices": "A, B"}))
        else {
            panic!()
        };
        assert_eq!(options, ["A", "B"]);
    }

    #[test]
    fn reflexes_come_in_many_shapes() {
        use crate::reflex::Do;
        let rule = |name: &str, v: Value| match ok(name, v) {
            Action::Reflex { rule } => rule,
            a => panic!("{a:?}"),
        };
        let r = rule(
            "reflex",
            json!({"find": "#ff3b30", "do": "click", "ms": 8000, "times": 5}),
        );
        assert_eq!((r.act, r.ms, r.times, r.every), (Do::Click, 8000, 5, 120));
        let r = rule(
            "reflex",
            json!({"find": "#ff9500", "do": "steer", "me": "#2864ff", "arrows": ["left", "right"], "ms": 20000,
                "also": [{"find": "#ff9500", "action": "press", "keys": "x", "near": 110, "me": "#2864ff"},
                    "{\"find\": \"#ff9500\", \"do\": \"press\", \"keys\": \"up\", \"zone\": [600, 0, 900, 1000]}"]}),
        );
        assert_eq!(r.also.len(), 2);
        assert_eq!((r.also[0].act, r.also[0].near), (Do::Press, 110.0));
        assert_eq!(r.also[1].zone, Some([600.0, 0.0, 900.0, 1000.0]));
        let r = rule(
            "track",
            json!({"target": [420, 310], "action": "press", "keys": "space", "zone": "400,0,600,1000"}),
        );
        assert_eq!(
            (r.find.as_str(), r.act, r.zone),
            ("420,310", Do::Press, Some([400.0, 0.0, 600.0, 1000.0]))
        );
        let r = rule(
            "reflex",
            json!({"find": "moving", "do": "steer", "me": "blue", "arrows": ["a", "d"]}),
        );
        assert_eq!((r.act, r.arrows.len(), r.area), (Do::Steer, 2, None));
        assert_eq!(
            rule("reflex", json!({"find": "red", "do": "report"})).act,
            Do::Report
        );
    }

    #[test]
    fn gestures_come_in_many_shapes() {
        let hands = |name: &str, v: Value| match ok(name, v) {
            Action::Gesture { hands, .. } => hands,
            a => panic!("{a:?}"),
        };
        let h = hands(
            "gesture",
            json!({"hands": [
                {"keys": "w", "ms": 1500},
                {"path": [[700, 600]], "at": 300, "times": 3},
                {"x": 100, "y": 200, "to_x": 300, "to_y": 400, "duration": 250},
            ]}),
        );
        assert_eq!(
            (h[0].keys.as_str(), h[0].ms, h[1].at, h[1].times),
            ("w", 1500, 300, 3)
        );
        assert_eq!(h[2].path, [[100.0, 200.0], [300.0, 400.0]]);
        let h = hands(
            "joystick",
            json!({"x": 150, "y": 800, "direction": "up", "duration": 2000}),
        );
        assert_eq!(h[0].path[0], [150.0, 800.0]);
        assert!((h[0].path[1][1] - 730.0).abs() < 0.01 && h[0].hold == 2000);
        let h = hands("hold_key", json!({"key": "space", "ms": 800}));
        assert_eq!((h[0].keys.as_str(), h[0].ms), ("space", 800));
        assert_eq!(
            hands(
                "combo",
                json!({"moves": "[{\"keys\": [\"shift\", \"w\"]}]"})
            )[0]
            .keys,
            "shift+w"
        );
    }

    #[test]
    fn strokes_come_in_many_shapes() {
        let draw = |name: &str, v: Value| match ok(name, v) {
            Action::Draw { drawing } => drawing,
            a => panic!("{a:?}"),
        };
        let d = draw(
            "draw",
            json!({"canvas": [50, 40, 580, 510], "size": [600, 900], "strokes": [
                {"tap": [30, 950]},
                {"d": "M0 0L10 10", "fill": 12},
                {"box": [1, 2, 3, 4]},
                {"tap": [60, 950], "d": "M5 5H9"},
                {"polygon": [[1, 2], [3, 4], [5, 1]]},
                {"clicks": [7, 8]},
                {"d": "M0 0H5V5Z", "fill": "#102030", "brush": 6},
            ]}),
        );
        assert_eq!((d.canvas[2], d.size), (580.0, Some([600.0, 900.0])));
        assert_eq!(d.strokes[0].tap, Some([30.0, 950.0]));
        assert_eq!(
            (d.strokes[1].fill, d.strokes[1].d.as_str()),
            (12.0, "M0 0L10 10")
        );
        assert_eq!(d.strokes[2].corners, Some([1.0, 2.0, 3.0, 4.0]));
        assert!(d.strokes[3].tap.is_some() && !d.strokes[3].d.is_empty());
        assert_eq!(
            (d.strokes[4].polygon, d.strokes[4].d.as_str()),
            (true, "M1 2L3 4L5 1")
        );
        assert_eq!(d.strokes[5].clicks[0], [7.0, 8.0]);
        assert_eq!(
            (d.strokes[6].color.as_str(), d.strokes[6].fill),
            ("#102030", 6.0)
        );
        let d = draw(
            "draw_paths",
            json!({"canvas": "50, 40, 580, 510", "viewBox": "0 0 600 900", "paths": [
                "M0 0 C1 1 2 2 3 3",
                [[1, 2], [3, 4], [5, 6]],
                {"points": [{"x": 1, "y": 2}, {"x": 3, "y": 4}]},
                {"cx": 10, "cy": 20, "r": 5, "fill": true},
                {"x": 10, "y": 20, "width": 5, "height": 6},
            ]}),
        );
        assert_eq!(d.size, Some([600.0, 900.0]));
        assert_eq!(d.strokes[1].d, "M1 2L3 4L5 6");
        assert_eq!(d.strokes[2].d, "M1 2L3 4");
        assert_eq!(
            (d.strokes[3].fill, d.strokes[3].d.starts_with("M5 20a5 5")),
            (8.0, true)
        );
        assert_eq!(d.strokes[4].corners, Some([10.0, 20.0, 15.0, 26.0]));
        // A single stroke without its list.
        let d = draw(
            "paint",
            json!({"canvas": [0, 0, 1000, 1000], "d": "M0 0L9 9"}),
        );
        assert_eq!((d.strokes.len(), d.size), (1, None));
    }

    #[test]
    fn one_repeat_becomes_its_steps_for_every_row() {
        let mix = json!({
            "steps": [
                {"tool": "click_at", "x": "{x}", "y": 933, "how": "double"},
                {"tool": "type_text", "into": "Red:", "text": "{r}", "replace": true},
                {"tool": "click_text", "label": "Colour {name}"},
            ],
            "with": [{"x": 45, "r": 169, "name": "sky"}, {"x": 57, "r": 127, "name": "hill"}],
        });
        let all: Vec<Action> = calls("repeat", &mix)
            .into_iter()
            .map(Result::unwrap)
            .collect();
        assert_eq!(all.len(), 6);
        assert!(matches!(all[3], Action::ClickAt { x, how: Press::Double, .. } if x == 57.0));
        assert!(matches!(&all[4], Action::TypeText { text, .. } if text == "127"));
        assert!(matches!(&all[5], Action::ClickText { label, .. } if label == "Colour hill"));
        // The same thing inside a plan, the way models with one call per reply send it.
        let mut one = mix.clone();
        one["tool"] = json!("repeat");
        let said = json!({"steps": [{"tool": "press_key", "keys": "cmd+n"}, one]}).to_string();
        assert_eq!(calls_in(&said).len(), 7);
        // Plain values, and what goes wrong is said instead of typed.
        let plain =
            json!({"steps": [{"tool": "type_text", "text": "{item}\n"}], "with": ["a", "b"]});
        let texts = calls("repeat", &plain);
        assert!(matches!(&texts[1], Ok(Action::TypeText { text, .. }) if text == "b\n"));
        for bad in [
            json!({"steps": [{"tool": "type_text", "text": "{q}"}], "with": [{"r": 1}]}),
            json!({"steps": [], "with": [{"r": 1}]}),
            json!({"steps": [{"tool": "look"}]}),
        ] {
            assert!(
                matches!(calls("repeat", &bad)[..], [Err(Slip::Bad(_))]),
                "{bad}"
            );
        }
    }

    #[test]
    fn document_edits_come_in_many_shapes() {
        let edits = |v: Value| match ok("write_document", v) {
            Action::WriteDocument { edits, .. } => edits
                .into_iter()
                .map(|e| format!("{}={}", e.lines, e.text))
                .collect::<Vec<_>>()
                .join("|"),
            a => panic!("{a:?}"),
        };
        for (v, want) in [
            (
                json!({"edits": [{"lines": "2-3", "text": "a"}, {"lines": 5, "text": "b"}]}),
                "2-3=a|5=b",
            ),
            (json!({"text": "# Baru", "lines": "all"}), "all=# Baru"),
            (json!({"edits": "# Semua baru"}), "all=# Semua baru"),
            (
                json!({"edits": {"after": 4, "content": ["x", "y"]}}),
                "after 4=x\ny",
            ),
            (
                json!({"edits": "[{\"lines\": \"end\", \"text\": \"z\"}]"}),
                "end=z",
            ),
            (
                json!({"changes": [{"op": "insert", "line": 3, "new_text": "q"}]}),
                "after 3=q",
            ),
            (
                json!({"edits": [{"start_line": 2, "end_line": 6, "text": ""}]}),
                "2-6=",
            ),
        ] {
            assert_eq!(edits(v.clone()), want, "{v}");
        }
        assert!(matches!(
            ok("edit_document", json!({"restore": true})),
            Action::WriteDocument { restore: true, .. }
        ));
        assert_eq!(
            ok("read_document", json!({})),
            Action::ReadDocument { from: None }
        );
    }

    #[test]
    fn tables_come_in_many_shapes() {
        for given in [
            json!({"paths": ["~/a, b.mp4"]}),
            json!({"path": "~/a, b.mp4"}),
            json!({"files": "[\"~/a, b.mp4\"]"}),
        ] {
            assert_eq!(
                ok("upload_file", given),
                Action::GiveFiles {
                    paths: vec!["~/a, b.mp4".into()],
                    id: None,
                    x: None,
                    y: None
                }
            );
        }
        let rows = |v: Value| match ok("write_cells", json!({"start": "B2", "rows": v})) {
            Action::WriteCells { rows, .. } => rows,
            a => panic!("{a:?}"),
        };
        let want = vec![
            vec!["a".to_string(), "1".into()],
            vec!["b".into(), "2".into()],
        ];
        assert_eq!(rows(json!([["a", 1], ["b", 2]])), want);
        assert_eq!(rows(json!("a\t1\nb\t2")), want);
        assert_eq!(rows(json!("[[\"a\", 1], [\"b\", 2]]")), want);
        assert_eq!(rows(json!(["x", "y"])), [["x"], ["y"]]);
    }

    #[test]
    fn calls_written_as_text_still_run() {
        let open = Action::OpenApp {
            name: "Notes".into(),
        };
        for text in [
            "Sure!\n```json\n{\"name\": \"open_app\", \"arguments\": {\"name\": \"Notes\"}}\n```",
            "<tool_call>{'tool': 'open_app', 'name': 'Notes'}</tool_call>",
            "I will open it. open_app is next:\nopen_app(\"Notes\")",
            "1. open_app(name=\"Notes\")",
            "<function=open_app><parameter=name>Notes</parameter></function>",
            "<invoke name=\"open_app\">\n<parameter name=\"name\">Notes</parameter>\n</invoke>",
            "<｜DSML｜ calls>\n<｜DSML｜ invoke name=\"open_app\">\n<｜DSML｜ parameter name=\"name\" \
             string=\"true\">Notes</｜DSML｜ parameter>\n</｜DSML｜ invoke>\n</｜DSML｜ calls>",
            "{\"steps\": [{\"tool\": \"open_app\", \"name\": \"Notes\"}]}",
            "{\"open_app\": {\"name\": \"Notes\"}}",
        ] {
            assert_eq!(calls_in(text), [Ok(open.clone())], "{text}");
        }
        // Two calls, one of them with a tag inside its text.
        let two = "<invoke name='click'><parameter name='id'>3</parameter></invoke>\
                   <invoke name='type_text'><parameter name='text'><b>Hi</b> you</parameter></invoke>";
        let two = calls_in(two);
        assert_eq!(two[0], Ok(click(3)));
        assert!(matches!(&two[1], Ok(Action::TypeText { text, .. }) if text == "<b>Hi</b> you"));
        assert!(calls_in("Safari sudah kebuka (versi 3).").is_empty());
        assert_eq!(
            calls_in("[{\"tool\":\"click\",\"id\":1},{\"tool\":\"click\",\"id\":2}]").len(),
            2
        );
    }
}
