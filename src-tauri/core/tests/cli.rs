//! The apps the user is signed in to, played by small scripts that answer the way the real ones do.
#![cfg(unix)]

use joki_core::cli::{over, refresh, set_home, Ask, Cli, Piece, Ready, Told};
use joki_core::{Action, Cancel, Place, Slip, Stream, Wire};
use std::os::unix::fs::PermissionsExt;
use std::path::PathBuf;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const PLAN: &str = r#"{\"steps\": [{\"tool\": \"open_app\", \"name\": \"Notes\"}, {\"tool\": \"done\", \"summary\": \"ok\"}]}"#;

/// There is one spare process of Claude Code for everybody, so these tests take turns.
static CLAUDE: Mutex<()> = Mutex::new(());

struct Fake {
    path: String,
    dir: PathBuf,
}

/// `body` can use `$dir`, and `id` holds the number of the request in `$line`.
fn fake(name: &str, body: &str) -> Fake {
    let all = std::env::temp_dir().join(format!("joki-cli-test-{}", std::process::id()));
    set_home(all.join("home"));
    let dir = all.join(name);
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("app");
    let text = format!(
        "#!/bin/sh\ndir='{}'\nnumber() {{ printf '%s' \"$line\" | sed 's/^{{\"id\":\\([0-9]*\\).*/\\1/'; }}\n\
         say() {{ printf '%s\\n' \"$1\"; }}\n{body}\n",
        dir.display()
    );
    std::fs::write(&path, text).unwrap();
    std::fs::set_permissions(&path, PermissionsExt::from_mode(0o755)).unwrap();
    Fake {
        path: path.to_string_lossy().into(),
        dir,
    }
}

impl Fake {
    fn heard(&self, file: &str) -> String {
        std::fs::read_to_string(self.dir.join(file)).unwrap_or_default()
    }
}

struct Heard {
    end: Result<(), String>,
    actions: Vec<Result<Action, Slip>>,
    told: Told,
    took: Duration,
}

fn ask(cli: Cli, app: &Fake, stop_after: Option<Duration>) -> Heard {
    let question = Ask {
        text: "<goal>open Notes</goal>".into(),
        pictures: vec!["cGljdHVyZQ==".into()],
        place: Place::new(),
        ..Ask::default()
    };
    put(cli, app, &question, stop_after)
}

fn put(cli: Cli, app: &Fake, question: &Ask, stop_after: Option<Duration>) -> Heard {
    let (mut stream, mut told) = (Stream::new(Wire::Chat), Told::default());
    let mut actions = vec![];
    let cancel = Cancel::default();
    if let Some(d) = stop_after {
        let cancel = cancel.clone();
        std::thread::spawn(move || {
            std::thread::sleep(d);
            cancel.cancel();
        });
    }
    let begun = Instant::now();
    let end = cli.ask(&app.path, question, &cancel, &mut told, &mut |piece| {
        actions.extend(match piece {
            Piece::Text(t) => stream.say(t),
            Piece::Call(name, input) => stream.call(name, input),
        });
        !stream.complete
    });
    let took = begun.elapsed();
    actions.extend(stream.end());
    Heard {
        end,
        actions,
        told,
        took,
    }
}

fn is_the_plan(h: &Heard) {
    assert_eq!(h.end, Ok(()));
    let name = "Notes".to_string();
    assert_eq!(h.actions[0], Ok(Action::OpenApp { name }));
    assert!(matches!(h.actions[1], Ok(Action::Done { .. })));
    assert_eq!(h.actions.len(), 2);
}

/// A Codex that answers `$turn` to every question.
fn codex(name: &str, turn: &str) -> Fake {
    let body = r#"
case "$1 $2" in
"login status") echo "Logged in using ChatGPT"; exit 0 ;;
"features list") echo "shell_tool   stable   true"; echo "brand_new   stable   true"; exit 0 ;;
"mcp list") echo '[{"name":"mine","enabled":true}]'; exit 0 ;;
esac
echo "$*" >> "$dir/args"
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$dir/lines"
  id=$(number)
  case "$line" in
  *'"method":"initialize"'*) say "{\"id\":$id,\"result\":{}}" ;;
  *'"method":"model/list"'*) say "{\"id\":$id,\"result\":{\"data\":[{\"id\":\"small\",\"isDefault\":true,\"supportedReasoningEfforts\":[{\"reasoningEffort\":\"low\"}]}]}}" ;;
  *'"method":"thread/start"'*) say "{\"id\":$id,\"result\":{\"model\":\"small\",\"thread\":{\"id\":\"t$id\"}}}"; t=t$id ;;
  *'"method":"turn/start"'*) say "{\"id\":$id,\"result\":{\"turn\":{\"id\":\"turn1\"}}}"
TURN
  ;;
  esac
done"#;
    fake(name, &body.replace("TURN", turn))
}

fn delta(text: &str) -> String {
    format!(
        r#"say "{{\"method\":\"item/agentMessage/delta\",\"params\":{{\"threadId\":\"$t\",\"delta\":\"{}\"}}}}""#,
        text.replace('\\', "\\\\\\").replace('"', "\"")
    )
}

#[test]
fn codex_answers_without_tools_of_its_own() {
    let usage = r#"say "{\"method\":\"thread/tokenUsage/updated\",\"params\":{\"threadId\":\"$t\",\"tokenUsage\":{\"last\":{\"inputTokens\":100,\"cachedInputTokens\":60,\"outputTokens\":9}}}}"
say "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$t\",\"turn\":{\"error\":null}}}""#;
    let app = codex("codex-ok", &format!("{}\n{usage}", delta(PLAN)));
    let login = Cli::Codex.login(&app.path);
    assert_eq!((login.state, login.own), (Ready::SignedIn, true));
    assert_eq!(Cli::Codex.models(&app.path), Ok(vec!["small".into()]));
    for _ in 0..2 {
        let h = ask(Cli::Codex, &app, None);
        is_the_plan(&h);
        assert_eq!(h.told.model, "small");
        // Paid for by the plan, and the figures are those of the app.
        assert_eq!(h.told.used.said, Some(0.0));
        assert_eq!(
            (h.told.used.fresh, h.told.used.cached, h.told.used.out),
            (40, 60, 9)
        );
    }
    let args = app.heard("args");
    assert_eq!(args.lines().count(), 1, "it stays running: {args}");
    assert!(args.contains("--disable shell_tool"));
    assert!(args.contains("mcp_servers.mine.enabled=false"));
    // Only names this version knows, or it refuses to start.
    assert!(!args.contains("computer_use"));
    let lines = app.heard("lines");
    assert!(lines.contains("data:image/jpeg;base64,cGljdHVyZQ=="));
    assert!(lines.contains(r#""approvalPolicy":"never""#));
    assert!(lines.contains(r#""effort":"low""#));
}

#[test]
fn a_model_that_rambles_on_is_cut_short() {
    let on = format!(
        "{}\n(while :; do {}; sleep 0.05; done) & noise=$!\nIFS= read -r line; printf '%s\\n' \"$line\" >> \"$dir/lines\"; kill $noise",
        delta(PLAN),
        delta(" and another thing")
    );
    let app = codex("codex-rambles", &on);
    let h = ask(Cli::Codex, &app, None);
    is_the_plan(&h);
    assert!(h.took < Duration::from_secs(4), "{:?}", h.took);
    std::thread::sleep(Duration::from_millis(300));
    assert!(app.heard("lines").contains("turn/interrupt"));
}

#[test]
fn an_app_that_acts_by_itself_is_stopped() {
    let act = r#"say "{\"method\":\"item/started\",\"params\":{\"threadId\":\"$t\",\"item\":{\"type\":\"commandExecution\"}}}""#;
    let app = codex("codex-acts", act);
    let h = ask(Cli::Codex, &app, None);
    // It has said nothing that can be used, so it is asked again.
    assert!(h.actions.is_empty());
    std::thread::sleep(Duration::from_millis(300));
    assert!(app.heard("lines").contains("turn/interrupt"));

    // Asking for permission first does not help either.
    let act = r#"say "{\"id\":77,\"method\":\"item/commandExecution/requestApproval\",\"params\":{\"threadId\":\"$t\"}}"
IFS= read -r line; printf '%s\n' "$line" >> "$dir/lines"
say "{\"method\":\"turn/completed\",\"params\":{\"threadId\":\"$t\",\"turn\":{\"error\":null}}}""#;
    let app = codex("codex-asks", act);
    let h = ask(Cli::Codex, &app, None);
    assert!(h.actions.is_empty());
    let lines = app.heard("lines");
    let last = lines.lines().find(|l| l.contains("\"id\":77")).unwrap();
    assert!(last.contains("error") && !last.contains("result"), "{last}");
}

#[test]
fn trouble_becomes_a_sentence_for_the_user() {
    let _turn = CLAUDE.lock().unwrap_or_else(|e| e.into_inner());
    joki_core::speak("en");
    let no = |kind: &str| {
        let end = format!(
            r#"say "{{\"method\":\"turn/completed\",\"params\":{{\"threadId\":\"$t\",\"turn\":{{\"error\":{{\"message\":\"x\",\"codexErrorInfo\":\"{kind}\"}}}}}}}}""#
        );
        ask(Cli::Codex, &codex(&format!("codex-{kind}"), &end), None).end
    };
    let limit = Err("Codex rate limit reached. Try again later.".to_string());
    assert_eq!(no("usageLimitExceeded"), limit);
    assert_eq!(no("unauthorized"), Err("Codex is not signed in.".into()));

    let old = fake(
        "claude-old",
        "echo \"error: unknown option '--safe-mode'\" >&2; exit 1",
    );
    let old = ask(Cli::ClaudeCode, &old, None).end.unwrap_err();
    assert_eq!(
        old,
        "Claude Code on this computer is too old. Update it first."
    );
    let out = r#"IFS= read -r line; say '{"type":"result","is_error":true,"result":"Not logged in · Please run /login"}'"#;
    let out = ask(Cli::ClaudeCode, &fake("claude-out", out), None).end;
    assert_eq!(out, Err("Claude Code is not signed in.".into()));

    let gone = Fake {
        path: "/nowhere/claude".into(),
        dir: "/nowhere".into(),
    };
    assert!(ask(Cli::ClaudeCode, &gone, None).end.is_err());
    assert_eq!(Cli::ClaudeCode.login(&gone.path).state, Ready::Missing);
}

#[test]
fn claude_code_gets_a_process_for_each_task() {
    let _turn = CLAUDE.lock().unwrap_or_else(|e| e.into_inner());
    let body = format!(
        r#"
if [ "$1" = auth ]; then echo '{{"loggedIn": true, "apiProvider": "firstParty"}}'; exit 0; fi
echo "$*" >> "$dir/args"
IFS= read -r line || exit 0
printf '%s\n' "$line" >> "$dir/lines"
say '{{"type":"system","subtype":"init","model":"claude-sonnet-5-5","apiKeySource":"none"}}'
say '{{"type":"stream_event","event":{{"type":"content_block_delta","delta":{{"type":"text_delta","text":"{PLAN}"}}}}}}'
say '{{"type":"result","is_error":false,"total_cost_usd":0.5,"usage":{{"input_tokens":2,"cache_read_input_tokens":900,"output_tokens":40}}}}'
sleep 5"#
    );
    let app = fake("claude-ok", &body);
    assert_eq!(Cli::ClaudeCode.login(&app.path).state, Ready::SignedIn);
    for _ in 0..2 {
        let h = ask(Cli::ClaudeCode, &app, None);
        is_the_plan(&h);
        assert_eq!(h.told.model, "claude-sonnet-5-5");
        assert_eq!(h.told.used.said, Some(0.0), "a subscription is not billed");
        assert_eq!((h.told.used.cached, h.told.used.out), (900, 40));
        assert!(h.took < Duration::from_secs(3));
        std::thread::sleep(Duration::from_millis(400));
    }
    let lines = app.heard("lines");
    assert_eq!(lines.lines().count(), 2);
    assert!(lines.contains(r#""media_type":"image/jpeg""#));
    let args = app.heard("args");
    // Two tasks, and one process that is ready for the next.
    assert_eq!(args.lines().count(), 3, "{args}");
    assert!(args.contains("--tools  --model sonnet"));
    // Nothing of the user's own setup comes along, only Joki's tools.
    assert!(args.contains("--setting-sources  ") && args.contains("--strict-mcp-config"));
    assert!(args.contains("\"url\":\"http://127.0.0.1:"));
    // A question outside of a task gets no tools at all.
    let alone = Ask {
        system: Some("Answer briefly.".into()),
        text: "hello".into(),
        ..Ask::default()
    };
    put(Cli::ClaudeCode, &app, &alone, None);
    let args = app.heard("args");
    let last = args.lines().last().unwrap();
    assert!(last.contains("--safe-mode") && !last.contains("127.0.0.1"));
    over();
}

/// One process holds the whole task: its calls run while it is still writing, and the new screen is the
/// answer to the last one.
#[test]
fn claude_code_calls_the_tools_and_gets_the_screen_back() {
    let _turn = CLAUDE.lock().unwrap_or_else(|e| e.into_inner());
    let body = r#"
if [ "$1" = auth ]; then echo '{"loggedIn": true}'; exit 0; fi
echo "$*" >> "$dir/args"
url=$(printf '%s' "$*" | sed 's/.*"url":"\([^"]*\)".*/\1/')
event() { say "{\"type\":\"stream_event\",\"event\":$1}"; }
call() {
  event "{\"type\":\"content_block_start\",\"index\":$1,\"content_block\":{\"type\":\"tool_use\",\"id\":\"c$1\",\"name\":\"mcp__joki__$2\",\"input\":{}}}"
  event "{\"type\":\"content_block_delta\",\"index\":$1,\"delta\":{\"type\":\"input_json_delta\",\"partial_json\":\"$3\"}}"
  event "{\"type\":\"content_block_stop\",\"index\":$1}"
}
use() { curl -s -d "{\"jsonrpc\":\"2.0\",\"id\":$1,\"method\":\"tools/call\",\"params\":{}}" "$url" >> "$dir/answers"; }
IFS= read -r line || exit 0
printf '%s\n' "$line" >> "$dir/lines"
event '{"type":"message_start"}'
call 1 open_app '{\"name\": \"Notes\"}'
use 1 & one=$!
call 2 press_key '{\"keys\": \"cmd+n\"}'
event '{"type":"message_stop"}'
wait $one
use 2
event '{"type":"message_start"}'
call 1 done '{\"summary\": \"ok\"}'
event '{"type":"message_stop"}'
use 3"#;
    let app = fake("claude-tools", body);
    let first = Ask {
        text: "<goal>a new note</goal>".into(),
        place: Place::new(),
        ..Ask::default()
    };
    let h = put(Cli::ClaudeCode, &app, &first, None);
    assert_eq!(h.end, Ok(()));
    let name = "Notes".to_string();
    assert_eq!(h.actions[0], Ok(Action::OpenApp { name }));
    assert!(matches!(h.actions[1], Ok(Action::PressKey { .. })));
    let mut next = first.clone();
    next.place.turn = 1;
    next.next = "the new screen".into();
    next.pictures = vec!["cGljdHVyZQ==".into()];
    let h = put(Cli::ClaudeCode, &app, &next, None);
    assert_eq!(h.end, Ok(()));
    assert!(matches!(h.actions[..], [Ok(Action::Done { .. })]));
    assert_eq!(app.heard("lines").lines().count(), 1, "said only once");
    let answers = app.heard("answers");
    let (one, two) = answers.split_once("the new screen").unwrap();
    assert!(one.contains("see the answer to your last call"), "{one}");
    assert!(one.contains("cGljdHVyZQ==") && !two.contains("see the answer"));
    over();
}

#[test]
fn stopping_takes_effect_at_once() {
    let _turn = CLAUDE.lock().unwrap_or_else(|e| e.into_inner());
    let app = codex("codex-slow", "sleep 1");
    ask(Cli::Codex, &app, Some(Duration::from_millis(100)));
    let h = ask(Cli::Codex, &app, Some(Duration::from_millis(300)));
    assert!(h.end.is_err());
    assert!(h.took < Duration::from_millis(900), "{:?}", h.took);
    let app = fake("claude-slow", "echo $$ > \"$dir/pid\"; exec sleep 30");
    let h = ask(Cli::ClaudeCode, &app, Some(Duration::from_millis(300)));
    assert!(h.took < Duration::from_millis(900), "{:?}", h.took);
    over();
    let pid = app.heard("pid");
    let alive = std::process::Command::new("kill")
        .args(["-0", pid.trim()])
        .status();
    assert!(!alive.unwrap().success(), "it still runs");
}

#[test]
fn opencode_leaves_nothing_behind() {
    let body = format!(
        r#"
if [ "$1" = models ]; then [ "$2" = "" ] || exit 1; echo opencode/free; echo openai/gpt; exit 0; fi
printf '%s' "$OPENCODE_CONFIG_CONTENT" > "$dir/settings"
options='"configOptions":[{{"id":"model","currentValue":"openai/gpt","options":[{{"value":"openai/gpt"}},{{"value":"opencode/free"}}]}},{{"id":"effort","currentValue":"default","options":[{{"value":"low"}}]}}]'
while IFS= read -r line; do
  printf '%s\n' "$line" >> "$dir/lines"
  id=$(number)
  case "$line" in
  *'"method":"session/new"'*) say "{{\"id\":$id,\"result\":{{\"sessionId\":\"s$id\",$options}}}}"; s=s$id ;;
  *'"method":"session/prompt"'*)
    say "{{\"method\":\"session/update\",\"params\":{{\"sessionId\":\"$s\",\"update\":{{\"sessionUpdate\":\"agent_message_chunk\",\"content\":{{\"type\":\"text\",\"text\":\"{}\"}}}}}}}}"
    say "{{\"method\":\"session/update\",\"params\":{{\"sessionId\":\"$s\",\"update\":{{\"sessionUpdate\":\"usage_update\",\"cost\":{{\"amount\":0.002}}}}}}}}"
    say "{{\"id\":$id,\"result\":{{\"stopReason\":\"end_turn\",\"usage\":{{\"inputTokens\":50,\"outputTokens\":7,\"thoughtTokens\":3}}}}}}" ;;
  *'"id"'*) say "{{\"id\":$id,\"result\":{{}}}}" ;;
  esac
done"#,
        PLAN.replace('\\', "\\\\\\")
    );
    let app = fake("opencode-ok", &body);
    let login = Cli::OpenCode.login(&app.path);
    assert_eq!((login.state, login.own), (Ready::SignedIn, true));
    let models = vec!["openai/gpt".to_string(), "opencode/free".into()];
    assert_eq!(Cli::OpenCode.models(&app.path), Ok(models));
    let h = ask(Cli::OpenCode, &app, None);
    is_the_plan(&h);
    assert_eq!(h.told.model, "openai/gpt");
    assert_eq!(h.told.used.said, Some(0.002));
    assert_eq!((h.told.used.fresh, h.told.used.out), (50, 10));
    over();
    std::thread::sleep(Duration::from_millis(200));
    let lines = app.heard("lines");
    let count = |what: &str| lines.matches(what).count();
    assert_eq!(count("session/new"), count("session/delete"));
    assert!(lines.contains(r#""configId":"effort""#));
    let settings = app.heard("settings");
    assert!(settings.contains(r#""tools":{"*":false}"#) && settings.contains(r#""*":"deny""#));
}

#[test]
fn the_shell_is_asked_again_when_needed() {
    let has = |k: &str| refresh().iter().any(|(name, _)| name == k);
    assert!(has("PATH") && has("HOME"));
    assert!(!has("CLAUDECODE"));
}
