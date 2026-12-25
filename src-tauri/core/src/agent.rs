use crate::apps::similar;
use crate::frame::{spot, Frame};
use crate::instant::instant;
use crate::lang::t;
use crate::picture::{Area, Picture};
use crate::policy::{explain, is_chatter, is_stop, is_text_input, normalize_keys, Policy, Verdict};
use crate::recipe::{Book, Cook};
use crate::settings::Mode;
use crate::tr;
use crate::types::{Action, Around, Cancel, Named, Observation, Press, Sight};
use crate::words::{self, Kind};
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::time::{Duration, Instant};

pub struct Prompt<'a> {
    pub goal: &'a str,
    /// What the user said in the middle of the task, the oldest first.
    pub added: &'a [String],
    /// Earlier tasks in the same conversation.
    pub earlier: &'a [String],
    pub history: &'a [String],
    pub desk: &'a Desk,
    /// Lessons from earlier tasks that apply here.
    pub learned: &'a [String],
    /// What is known about the user from their own words.
    pub about: &'a [String],
    pub obs: &'a Observation,
    pub sensitive: bool,
    /// Worth thinking about longer: the task is hard, or the last attempt did not work.
    pub hard: bool,
    /// Where this belongs in the conversation with the model, and what happened since its last reply.
    pub place: Place,
    pub news: &'a [String],
    /// How the model counts positions in the picture.
    pub frame: Frame,
}

/// Where a request belongs in the conversation with the model.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Place {
    /// Which conversation. Another number starts a new one.
    pub talk: u64,
    /// How many requests of it came before this one.
    pub turn: u32,
    /// How much of what the user added it has already heard.
    pub added: usize,
    /// It is in another app or on another site than at the last request.
    pub moved: bool,
}

impl Place {
    /// The beginning of a new conversation.
    pub fn new() -> Self {
        static COUNT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        Self {
            talk: COUNT.fetch_add(1, std::sync::atomic::Ordering::Relaxed),
            moved: true,
            ..Self::default()
        }
    }
}

/// After this many requests, or this much in pictures, a conversation starts over with what matters of
/// it: the plan, the notes and what was done. Every step sends all of it once more, so a long one gets
/// slower and slower.
const LONG: u32 = 24;
const HEAVY: usize = 2_600_000;

/// The desk: the plan and facts that are carried along while the task runs.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Desk {
    pub plan: Vec<String>,
    pub done: usize,
    pub facts: Vec<String>,
}

/// Consecutive steps in an already-seen state, before the model is reminded. Twice that: start over
/// with a clear head.
const CIRCLE: usize = 12;
/// How many times to start over without anything new on the screen, before asking the user, and
/// before truly giving up. This is the only reason Joki stops by itself.
const TRIES: u32 = 3;
const LAST_TRY: u32 = 6;

/// The limit on the notes, in characters. Enough for dozens of table rows.
const FACTS_MOST: usize = 14_000;

impl Desk {
    fn plan(&mut self, items: &[String], done: usize) {
        if !items.is_empty() {
            self.plan = items.to_vec();
        }
        self.done = done.min(self.plan.len());
    }

    /// `Err` if the desk is full.
    fn remember(&mut self, key: &str, fact: &str) -> Result<(), String> {
        let (key, fact) = (key.trim(), fact.trim());
        let line = match key.is_empty() {
            true => fact.to_string(),
            false => format!("{key}: {fact}"),
        };
        if fact.is_empty() || self.facts.contains(&line) {
            return Ok(());
        }
        if !key.is_empty() {
            let head = format!("{key}: ");
            self.facts.retain(|f| !f.starts_with(&head));
        }
        let used: usize = self.facts.iter().map(String::len).sum();
        if used + line.len() > FACTS_MOST {
            return Err(format!(
                "not saved, your notes are full ({used} characters). Reuse a `key` to replace an \
                 old note, or keep facts shorter"
            ));
        }
        self.facts.push(line);
        Ok(())
    }

    /// What is still unfinished in the plan.
    fn open(&self) -> &[String] {
        &self.plan[self.done.min(self.plan.len())..]
    }
}

/// A report whose content says "cannot".
pub fn gives_up(summary: &str) -> bool {
    words::said(&summary.replace('’', "'")).has(Kind::Cannot)
}

/// The movement settings, to compare with other attempts and to turn into a lesson.
fn numbers(a: &Action) -> String {
    let each: Vec<String> = match a {
        Action::ClickAt { x, y, .. } | Action::HoverAt { x, y } => {
            vec![format!("at {}", spot([*x, *y]))]
        }
        Action::Drag { x1, y1, x2, y2 } => {
            vec![format!("from {} to {}", spot([*x1, *y1]), spot([*x2, *y2]))]
        }
        Action::Draw { drawing } => {
            let [x1, y1, x2, y2] = drawing.canvas;
            let mut v = vec![format!("on the canvas {} to {}", spot([x1, y1]), spot([x2, y2]))];
            if let Some(s) = drawing.size {
                v.push(format!("size {:.0} x {:.0}", s[0], s[1]));
            }
            v
        }
        Action::Gesture { hands, .. } => hands
            .iter()
            .take(4)
            .map(|h| {
                let path: Vec<String> = h.path.iter().take(4).map(|p| spot(*p)).collect();
                let mut s = [h.keys.clone(), path.join(" to ")].concat();
                if h.ms > 0 {
                    s += &format!(" held {} ms", h.ms);
                }
                if h.times > 1 {
                    s += &format!(", {} times, every {} ms", h.times, h.every);
                }
                s
            })
            .collect(),
        Action::Reflex { rule } => {
            let what = match rule.act {
                crate::reflex::Do::Dodge => &rule.me,
                _ => &rule.find,
            };
            let mut v = vec![format!("{:?} {what}", rule.act).to_lowercase()];
            if !rule.keys.is_empty() {
                v.push(format!("key {}", rule.keys));
            }
            if rule.aim != [0.0; 2] {
                v.push(format!("aim offset {}", spot(rule.aim)));
            }
            if rule.lead != 0.0 {
                v.push(format!("lead {:.0} ms", rule.lead));
            }
            if let Some(z) = rule.zone {
                v.push(format!("zone {} to {}", spot([z[0], z[1]]), spot([z[2], z[3]])));
            }
            if rule.near > 0.0 {
                v.push(format!("near {:.0} of {}", rule.near, rule.me));
            }
            if rule.down > 20 {
                v.push(format!("held {} ms", rule.down));
            }
            if !rule.also.is_empty() {
                v.push(format!("and {} more rules", rule.also.len()));
            }
            v
        }
        _ => return String::new(),
    };
    format!(" ({})", each.join("; "))
}

/// Where a part of the picture is, from corner to corner.
fn corners([x, y, w, h]: &Area) -> String {
    let at = |x: i32, y: i32| spot([f64::from(x), f64::from(y)]);
    format!("{} to {}", at(*x, *y), at(x + w, y + h))
}

fn size(a: &Area) -> i64 {
    i64::from(a[2]) * i64::from(a[3])
}

/// The area found in both.
fn both(a: &Area, b: &Area) -> i64 {
    let side = |i: usize| (a[i] + a[i + 2]).min(b[i] + b[i + 2]) - a[i].max(b[i]);
    i64::from(side(0).max(0)) * i64::from(side(1).max(0))
}

/// The user asked to win, and the report says it lost.
fn lost(goal: &str, summary: &str) -> bool {
    let (goal, said) = (words::said(goal), words::said(summary));
    goal.has(Kind::Win) && said.has(Kind::Lost) && !said.has(Kind::Win)
}

/// A command that looks long, judging by its words alone.
pub fn is_heavy(goal: &str) -> bool {
    let w = words::words(goal);
    let many = words::count(goal, &[Kind::Many]);
    // "The last 20 chats" is much heavier than "3 tabs".
    let plenty = w
        .iter()
        .any(|w| w.parse::<u32>().is_ok_and(|n| (5..1000).contains(&n)));
    let long = words::length(goal);
    long >= 22 || many >= 2 || (many == 1 || plenty) && long >= 8
}

/// The result of one measured action.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Effect {
    /// The explanation for the model, for example how far the screen scrolled. May be empty.
    pub note: String,
    /// Checked and confirmed to have worked.
    pub sure: bool,
    /// Long output, shown in full in the next reply.
    pub output: String,
    /// An image shown along with it in the next reply, as base64 JPEG.
    pub picture: Option<String>,
    /// What the image contains, if it does not come from a file.
    pub about: String,
}

impl Effect {
    pub fn sure(note: impl Into<String>) -> Self {
        Self {
            note: note.into(),
            sure: true,
            output: String::new(),
            picture: None,
            about: String::new(),
        }
    }
    pub fn unsure(note: impl Into<String>) -> Self {
        Self {
            note: note.into(),
            sure: false,
            output: String::new(),
            picture: None,
            about: String::new(),
        }
    }
}

pub trait Desktop {
    fn observe(&self, screenshot: bool) -> Result<Observation, String>;
    /// To read every element is the slowest part of a step. What was read before still counts if nothing
    /// on the screen has moved since.
    fn observe_if_moved(&self) -> Result<Observation, String> {
        self.observe(false)
    }
    /// Reads everything now, while there is something else to wait for anyway.
    fn read_ahead(&self) {}
    /// How the window looked just before it was last read, and when that was.
    fn pictured(&self) -> Option<(Picture, Instant)> {
        None
    }
    /// Adds the picture of the window that was just read.
    fn photograph(&self, seen: &mut Observation) -> Result<(), String> {
        *seen = self.observe(true)?;
        Ok(())
    }
    /// That part of the active window, as large as it can be shown.
    fn closer(&self, _area: [f64; 4]) -> Result<String, String> {
        Err("this window cannot be enlarged".into())
    }
    /// The model looks at the pictures itself, so nothing in them has to be recognised for it.
    fn give_eyes(&self, _has: bool) {}
    /// That text can be read in the picture of the window, for an app that draws everything itself.
    fn reads(&self, _text: &str) -> bool {
        false
    }
    /// Where exactly that is written in the picture, if it is there only once.
    fn find_drawn(&self, _text: &str) -> Option<(f64, f64)> {
        None
    }
    /// What is written around that point in the picture.
    fn text_at(&self, _x: f64, _y: f64) -> Option<String> {
        None
    }
    /// Only the app, window, address and active field. Much faster than `observe`.
    fn glance(&self) -> Result<Observation, String> {
        self.observe(false)
    }
    /// Returns after the screen has settled and is ready to be read again.
    fn perform(&self, action: &Action, cancel: &Cancel) -> Result<Effect, String>;
    /// That press had no effect, so try clicking with the real mouse. `false` if the previous one
    /// already used the mouse.
    fn insist(&self, _action: &Action, _cancel: &Cancel) -> Result<bool, String> {
        Ok(false)
    }
    /// All the text on the page, including what is not yet visible.
    fn read_page(&self, _window: Option<usize>) -> Result<String, String> {
        Ok(String::new())
    }
    /// Other windows that are also visible to the user, on all displays.
    fn around(&self) -> Around {
        Around::default()
    }
    /// Background jobs: those that just finished with their results, and those still running.
    fn jobs(&self) -> (Vec<(String, String)>, Vec<String>) {
        (vec![], vec![])
    }
    /// Important things that happened on their own since the last time it was asked, for example
    /// the app crashing.
    fn news(&self) -> Vec<String> {
        vec![]
    }
    /// An image of one other window.
    fn shot_of(&self, _window: usize) -> Result<String, String> {
        Err("no such window".into())
    }
    /// All the screens as the user sees them. Of the ordinary windows only the active one and those
    /// in `known` may be in there, and nothing of an app that is `private`, by its name and its id.
    fn sights(&self, _known: &[usize], _private: &dyn Fn(&str, &str) -> bool) -> Vec<Sight> {
        vec![]
    }
    /// Scroll to that text if it is in this window but not yet visible. Fast, and `false` if it is
    /// not there.
    fn reveal(&self, _text: &str, _cancel: &Cancel) -> bool {
        false
    }
    /// A fingerprint of the active window's state. Cheap to read, and it changes as soon as the
    /// screen reacts.
    fn pulse(&self) -> u64 {
        0
    }
    /// A fingerprint of the active window's image, or zero if it cannot be captured.
    fn face(&self) -> u64 {
        0
    }
    /// A small image of the active window, to tell which part changed.
    fn scene(&self) -> Option<Picture> {
        None
    }
    /// Mark the target on the screen, called before asking for permission and before touching it.
    fn show_target(&self, _action: &Action) {}
    /// The name of the element at that point, in the active window's 0..1000 coordinates.
    fn label_at(&self, _x: f64, _y: f64) -> Option<String> {
        None
    }
}

/// What can go wrong in the middle of a model reply.
#[derive(Clone, Debug, PartialEq)]
pub enum Slip {
    /// The format is wrong. It may be asked again.
    Bad(String),
    /// Answered with sentences, without calling any tool.
    Prose(String),
    /// The network, the API key, or the model refused. Repeating is pointless.
    Fatal(String),
}

/// Actions that arrive one by one, while the model is still thinking about the rest.
pub type Plan<'a> = Box<dyn Iterator<Item = Result<Action, Slip>> + Send + 'a>;

pub trait Model {
    /// Returns immediately. The waiting happens when an action is taken.
    fn next<'a>(&'a self, prompt: &Prompt, cancel: &'a Cancel) -> Plan<'a>;
    /// Can see images. If not, no screenshot needs to be taken.
    fn sees(&self) -> bool {
        true
    }
    /// An image more costs hardly any time, so it sees the window at every step.
    fn is_quick_to_see(&self) -> bool {
        self.sees()
    }
    /// Positions in a picture are counted in its pixels, not from 0 to 1000.
    fn counts_pixels(&self) -> bool {
        false
    }
}

/// Whether the pictures of whole screens come along.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Wide {
    #[default]
    No,
    /// Only if the user sees more than the active window.
    IfMore,
    Yes,
}

/// A reply that was requested early, while the user had not finished speaking.
pub struct HeadStart<'a> {
    /// The screen the model saw at that time.
    pub obs: Observation,
    pub plan: Plan<'a>,
    /// The conversation it began.
    pub place: Place,
}

pub trait Ui {
    /// `kind` comes from `Action::kind`, or `blocked`.
    fn step(&self, kind: &str, text: &str);
    fn confirm(&self, what: &str, why: &str, cancel: &Cancel) -> Answer;
    /// `options` is empty if the answer is free-form.
    fn ask(&self, question: &str, options: &[String], cancel: &Cancel) -> Option<String>;
    /// The latest mode, because the user may change it in the middle of a task.
    fn mode(&self) -> Option<Mode> {
        None
    }
    /// The plan changed, or something finished.
    fn progress(&self, _desk: &Desk) {}
    /// The code about to run, exactly as it is: when asking for permission, and when it starts
    /// running.
    fn preview(&self, _code: &str) {}
    fn code(&self, _code: &str) {}
    /// The output of the code that just finished, or why it failed.
    fn ran(&self, _output: &str) {}
    /// Joki is waiting for the model. `_where` = the app currently being looked at.
    fn thinking(&self, _where: &str) {}
    /// What the user said while Joki was working. Must not block.
    fn heard(&self) -> Option<String> {
        None
    }
}

#[derive(Debug, PartialEq)]
pub enum Answer {
    Yes,
    No,
    /// Not yes or no, but a different command.
    Instead(String),
}

/// What is remembered during one conversation.
#[derive(Default)]
pub struct Memory {
    pub earlier: Vec<String>,
    /// The last unfinished task, so that "continue" does not start from zero.
    pub unfinished: Option<Unfinished>,
    /// Events of the last task, to be evaluated.
    pub trace: Option<crate::lessons::Trace>,
}

/// Everything needed to continue a task, even after the app has been closed.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Unfinished {
    pub goal: String,
    pub desk: Desk,
    pub history: Vec<String>,
}

/// The user asks for the previous task to be continued, without a new command.
fn is_resume(goal: &str) -> bool {
    words::said(goal).has(Kind::Go) && words::only(goal, &[Kind::Go, Kind::Task])
}

const REMEMBER: usize = 6;

/// Everything needed to carry out the task.
pub struct Crew<'a> {
    pub max_steps: usize,
    pub policy: &'a Policy,
    pub desktop: &'a dyn Desktop,
    pub model: &'a dyn Model,
    pub ui: &'a dyn Ui,
    pub cancel: &'a Cancel,
    pub book: &'a dyn Book,
}

#[derive(Debug, PartialEq)]
pub enum Outcome {
    Done(String),
    Stopped,
    Rejected,
    Failed(String),
}

const MAX_BAD_REPLIES: u32 = 3;
/// Below this the Accessibility tree is considered too poor, so include a screenshot.
const POOR_TREE: usize = 8;
/// How many times the screen is re-read while waiting for an element or field to appear.
const PATIENCE: u32 = 14;
const TICK: Duration = Duration::from_millis(if cfg!(test) { 1 } else { 120 });
/// How many checks until the result promised by `done` is considered not to have appeared.
const PROOF: u32 = 18;

/// Why a series of actions stopped.
enum Next {
    /// Continue to the next action.
    Go,
    /// The screen does not match the plan. Ask the model again.
    Replan,
    /// Not a single usable action yet.
    Bad(String),
    Prose(String),
    End(Outcome),
}

struct Agent<'a> {
    crew: &'a Crew<'a>,
    /// The rules, along with everything the user has said so far.
    policy: Policy,
    history: Vec<String>,
    added: Vec<String>,
    want_shot: bool,
    want_wide: Wide,
    /// The last image the model saw, and when.
    scene: Option<(Picture, Instant)>,
    /// Something was done since that image, and through a keyboard key.
    since: bool,
    keyed: bool,
    /// What was done should have a visible effect.
    acted: bool,
    scrolled: bool,
    /// Where Joki last touched the image.
    touch: Option<(f64, f64)>,
    /// The image exactly before the first action, and the parts that tend to move by themselves:
    /// ads, clocks, videos. For the second: how many times that was observed.
    still: Option<Picture>,
    wild: Vec<(Area, u32)>,
    /// The part that moved while the key still reached it.
    reach: Option<Area>,
    /// How many times another image was requested without doing anything.
    looks: u32,
    /// Another window to be captured in the next step, and the part of this one to enlarge.
    want_other: Option<usize>,
    want_area: Option<[f64; 4]>,
    /// The conversation with the model, how many lines of the history it has heard, how much was sent
    /// in pictures, and where it worked last.
    place: Place,
    heard: usize,
    weight: usize,
    here: String,
    /// Whether this conversation was begun to think longer.
    deep: bool,
    /// How the model counts positions in the picture it saw last.
    frame: Frame,
    /// The last screen shown to the model.
    shown: Option<Observation>,
    /// The text that was just typed, to be explained when Enter asks for permission.
    typed: Option<String>,
    /// The screen that was just read to check the result of an action, so it is not read twice.
    fresh: Option<(Observation, Instant)>,
    /// The last full read, and the screen exactly before the last action.
    full: Option<Observation>,
    past: Option<Observation>,
    /// The last click had no effect.
    dud: bool,
    cook: Cook,
    desk: Desk,
    /// How many consecutive replies produced nothing.
    stuck: u32,
    /// A step succeeded since the last reply.
    moved: bool,
    /// How many times `done` was rejected because the plan was unfinished.
    warned: u32,
    /// Image from the file that was just watched, for the next reply.
    sheet: Option<(String, String)>,
    /// About the user, and what will be remembered from this task: what was made and the questions
    /// and answers.
    about: Vec<String>,
    made: Vec<String>,
    talk: Vec<String>,
    /// The places worked in and how long was spent there, and the lessons that were already shown.
    places: Vec<(String, u32)>,
    lessons: Vec<u64>,
    /// Uses reflexes or simultaneous movement, so it can be practiced.
    practice: bool,
    /// Drawings made for this task.
    drawn: u32,
    /// How many times told to wait for background jobs.
    waited: u32,
    /// How many times it was prevented from giving up, and how many times told to play again.
    pushed: u32,
    lost: u32,
    /// The result has been compared with the benchmark.
    reviewed: bool,
    /// What is still wrong according to the measurements in the file last watched, and how many
    /// times it has been reminded.
    flaws: String,
    nagged: u32,
    /// Jobs still running in the background.
    busy: Vec<String>,

    /// Page text that has been read but not yet shown to the model.
    pages: Vec<String>,
    /// What was just shown, to be restored if the plan is discarded by the user too early.
    showed: Vec<String>,
    /// Fingerprints of pages that were read. Re-reading the same page is not progress.
    known_pages: Vec<u64>,
    /// The last action was read back and is correct.
    checked: bool,
    /// The content of the document or table that was read last.
    shown_text: String,
    /// Fingerprints of everything that was ever written and read.
    news: std::collections::HashSet<u64>,
    /// Plan progress and the notes last counted.
    marks: (usize, usize),
    /// Fingerprints of all the states ever seen in this task.
    scenes: std::collections::HashSet<u64>,
    /// Steps since something new last appeared.
    idle: usize,
    /// Steps since the last reply, and whether there is a confirmed result.
    walked: usize,
    /// All steps in this task.
    all_steps: usize,
    solid: bool,
    told: bool,
    /// How many times it has started over with a clear head.
    restarts: u32,
    /// Remaining replies that need to be thought about longer.
    think: u32,
    /// The same action on exactly the same screen, and how many times.
    tried: HashMap<(u64, String), (u32, u64)>,
    /// The user interrupted, so this reply is not counted as stuck.
    interrupted: bool,
    /// How many times in a row the user has said no.
    refused: u32,
    /// A part of the plan that has just finished or just started. Worth thinking about longer.
    turning: bool,
}

/// After this many replies without a result, the model is told to change approach. Twice that, it
/// stops.
const STUCK: u32 = 4;
/// The history shown to the model. Anything older is covered by the plan and its notes.
const RECENT: usize = 45;

/// Screen reads older than this are read again.
const FRESH: Duration = Duration::from_millis(250);

/// One step that has already run.
struct Did {
    screen: Option<Observation>,
    sure: bool,
}

const MAX_REPEATS: u32 = 2;

pub fn run(goal: &str, crew: &Crew, memory: &mut Memory, head: Option<HeadStart>) -> Outcome {
    let earlier = std::mem::take(&mut memory.earlier);
    let old = memory.unfinished.take();
    let resumed = old.clone().filter(|_| is_resume(goal));
    let whole = resumed.as_ref().map(|u| u.goal.clone());
    let goal = whole.as_deref().unwrap_or(goal);
    // The guess made when the user says "lanjut" does not yet know what the task is.
    let head = head.filter(|_| resumed.is_none());
    let mut agent = Agent {
        crew,
        policy: Policy {
            said: goal.into(),
            ..crew.policy.clone()
        },
        history: vec![],
        added: vec![],
        want_shot: false,
        want_wide: Wide::IfMore,
        scene: None,
        since: false,
        keyed: false,
        acted: false,
        scrolled: false,
        touch: None,
        still: None,
        wild: vec![],
        reach: None,
        looks: 0,
        want_other: None,
        want_area: None,
        place: Place::new(),
        heard: 0,
        weight: 0,
        here: String::new(),
        deep: false,
        frame: Frame::default(),
        shown: None,
        typed: None,
        fresh: None,
        full: None,
        past: None,
        dud: false,
        cook: Cook::new(goal),
        desk: Desk::default(),
        stuck: 0,
        moved: false,
        warned: 0,
        sheet: None,
        about: crew.book.about(goal),
        made: vec![],
        talk: vec![],
        places: vec![],
        lessons: vec![],
        practice: false,
        drawn: 0,
        waited: 0,

        pushed: 0,
        lost: 0,
        reviewed: false,
        flaws: String::new(),
        nagged: 0,

        busy: vec![],

        pages: vec![],
        showed: vec![],
        known_pages: vec![],
        tried: HashMap::new(),
        interrupted: false,
        refused: 0,
        turning: false,
        checked: false,
        shown_text: String::new(),
        news: std::collections::HashSet::new(),
        marks: (0, 0),
        scenes: std::collections::HashSet::new(),
        idle: 0,
        walked: 0,
        all_steps: 0,
        solid: false,
        told: false,
        restarts: 0,
        think: 0,
    };
    if let Some(u) = resumed {
        agent.desk = u.desk;
        agent.history = u.history;
        agent.note("(the task was interrupted here. Look at the screen now: some things may have changed.)");
        agent.cook.spoil();
        crew.ui.progress(&agent.desk);
    }
    let outcome = agent.run(goal, &earlier, head);
    let worth = agent.history.len() > 2 || agent.desk != Desk::default();
    memory.unfinished = match &outcome {
        Outcome::Done(_) => None,
        _ if !worth => old,
        _ => {
            let keep = agent.history.len().saturating_sub(RECENT);
            Some(Unfinished {
                goal: goal.into(),
                desk: agent.desk.clone(),
                history: agent.history[keep..].to_vec(),
            })
        }
    };
    if let Outcome::Done(reply) = &outcome {
        let cook = std::mem::take(&mut agent.cook);
        cook.finish(reply)
            .into_iter()
            .for_each(|r| crew.book.save(r));
    }
    let tail = agent.history.len().saturating_sub(6);
    let how = match &outcome {
        Outcome::Done(s) => format!("done: {s}"),
        // The last step is saved so that it can be continued.
        Outcome::Stopped => format!(
            "stopped halfway by the user after: {}",
            agent.history[tail..].join("; ")
        ),
        Outcome::Rejected => "the user refused to approve a step".into(),
        Outcome::Failed(e) => format!("failed: {e}"),
    };
    agent.places.sort_by_key(|p| std::cmp::Reverse(p.1));
    memory.trace = Some(crate::lessons::Trace {
        goal: goal.into(),
        places: agent.places.into_iter().map(|p| p.0).take(6).collect(),
        history: agent.history,
        added: agent.added,
        outcome: how.clone(),
        shown: agent.lessons,
        facts: agent.desk.facts.clone(),
        made: agent.made,
        talk: agent.talk,
        practice: agent.practice,
    });
    memory.earlier = earlier;
    memory.earlier.push(format!("{goal:?} -> {how}"));
    let extra = memory.earlier.len().saturating_sub(REMEMBER);
    memory.earlier.drain(..extra);
    outcome
}

impl Agent<'_> {
    fn run(&mut self, goal: &str, earlier: &[String], mut head: Option<HeadStart>) -> Outcome {
        let cancel = self.crew.cancel;
        // Zero means no limit.
        let mut left = match self.crew.max_steps {
            0 => usize::MAX,
            n => n,
        };
        if let Some(i) = instant(goal) {
            let plan = Box::new(i.actions.into_iter().map(Ok));
            match self.play(plan, None, &mut left) {
                Ok(Next::Go) => return Outcome::Done(i.reply),
                Ok(Next::End(o)) => return o,
                Ok(Next::Replan | Next::Bad(_) | Next::Prose(_)) => {}
                Err(e) => return Outcome::Failed(e),
            }
        }
        if let Some(o) = self.repeat(goal, &mut left) {
            return o;
        }
        let mut bad_replies = 0;
        let mut prose = 0;
        let heavy = is_heavy(goal);
        while left > 0 {
            self.overheard();
            if cancel.is_cancelled() {
                return Outcome::Stopped;
            }
            let wide = std::mem::take(&mut self.want_wide);
            let eyes = self.crew.model.is_quick_to_see();
            let (obs, plan) = match head.take() {
                Some(h) => {
                    self.place = Place { turn: 1, ..h.place };
                    self.here = crate::lessons::place(&h.obs);
                    self.count_in(&h.obs);
                    (h.obs, h.plan)
                }
                None => {
                    let shot = std::mem::take(&mut self.want_shot);
                    let c = self.crew;
                    let read = self.fresh.is_some();
                    // What was just read to check an action's result is still valid.
                    let known = self.known().filter(|o| {
                        let enough = o.elements.len() >= POOR_TREE && o.drawn.is_none();
                        !eyes && !shot && wide == Wide::No && enough && !c.policy.sensitive(o)
                    });
                    if eyes && self.since {
                        self.rest(read);
                    }
                    let seen = match known {
                        Some(o) => Ok((o, false)),
                        None => look_patiently(c, shot, wide),
                    };
                    let (mut obs, sensitive) = match seen {
                        Ok(o) => o,
                        Err(e) => return Outcome::Failed(e),
                    };
                    let (other, area) = (self.want_other.take(), self.want_area.take());
                    self.gather();

                    self.showed = std::mem::take(&mut self.pages);
                    if !self.showed.is_empty() && !sensitive {
                        obs.reading = Some(self.showed.join("\n\n"));
                    }
                    let sheet = self.sheet.take();
                    let may_see = c.model.sees() && !sensitive;
                    obs.sheet = sheet.filter(|_| may_see);
                    if let Some(w) = other.filter(|_| may_see) {
                        obs.other = c.desktop.shot_of(w).ok().map(|p| (w, p));
                    }
                    if let Some(a) = area.filter(|_| may_see) {
                        match c.desktop.closer(a) {
                            Ok(p) => obs.closer = Some((p, a)),
                            Err(e) => self.note(&format!("look closer: FAILED ({e})")),
                        }
                    }
                    if obs.screenshot.is_some() && !sensitive {
                        obs.compared = self.compare();
                    }
                    if obs.around == Around::default() && !sensitive {
                        obs.around = surroundings(c.desktop, c.policy);
                    }
                    if let Some(old) = self.shown.as_ref().filter(|_| !sensitive) {
                        obs.changes = obs.since(old);
                    }
                    if !sensitive {
                        self.compass(&obs);
                    }
                    self.count_in(&obs);
                    // The composition has to be thought through in every round, not only at the
                    // start.
                    let art = crate::skills::craft(goal, &obs) == Some(crate::skills::PAINT);
                    let hard = art
                        || self.stuck > 0
                        || self.think > 0
                        || !eyes
                            && (heavy && obs.reading.is_some()
                                || heavy && self.desk.plan.is_empty()
                                || self.turning && !self.desk.plan.is_empty());
                    if self.place.turn >= LONG || self.weight > HEAVY {
                        self.start_over();
                    }
                    if self.place.turn == 0 {
                        self.deep = hard;
                    }
                    // A very long history makes the model forget its goal, and makes it slower.
                    let cut = self.history.len().saturating_sub(RECENT);
                    let mut recent = self.history[cut..].to_vec();
                    let busy = format!("(still running: {})", self.busy.join(", "));
                    let news = self.history[self.heard.min(self.history.len())..].iter();
                    let mut news: Vec<String> = news.cloned().collect();
                    if !self.busy.is_empty() {
                        recent.push(busy.clone());
                        news.push(busy);
                    }
                    if cut > 0 {
                        recent.insert(0, format!("({cut} earlier steps, see your plan and notes)"));
                    }
                    let learned = match sensitive {
                        true => vec![],
                        false => self.recall(goal, &obs),
                    };
                    let here = crate::lessons::place(&obs);
                    self.place.moved = self.place.turn == 0 || here != self.here;
                    self.here = here;
                    let prompt = Prompt {
                        goal,
                        learned: &learned,
                        about: &self.about,
                        added: &self.added,
                        earlier,
                        history: &recent,
                        desk: &self.desk,
                        obs: &obs,
                        sensitive,
                        hard: if eyes { self.deep } else { hard },
                        place: self.place,
                        news: &news,
                        frame: self.frame,
                    };
                    let plan = self.crew.model.next(&prompt, cancel);
                    self.heard = self.history.len();
                    self.place.turn += 1;
                    self.place.added = self.added.len();
                    (obs, plan)
                }
            };
            let frame = self.frame;
            let plan: Plan = Box::new(plan.map(move |a| a.map(|a| frame.read(a))));
            self.shown = Some(obs.clone());
            self.full = Some(obs.clone());
            self.crew.ui.thinking(&obs.in_view());
            self.moved = false;
            self.interrupted = false;
            self.turning = false;
            let had = left;
            if eyes {
                // The first step comes only after a moment of thinking.
                self.crew.desktop.read_ahead();
            }
            let end = self.play(plan, Some(&obs), &mut left);
            // A reply containing only notes also costs something, so it is still counted.
            if left == had {
                left = left.saturating_sub(1);
            }
            if matches!(end, Ok(Next::Bad(_) | Next::Prose(_))) {
                self.want_wide = wide;
            }
            if self.interrupted {
                // Pages that were just read have not yet been used.
                self.pages.splice(0..0, std::mem::take(&mut self.showed));
            }
            // What counts is the result, not the number of steps. A long task may keep going as
            // long as it is still progressing.
            self.stuck = match (self.moved, self.interrupted) {
                (true, _) => 0,
                (_, true) => self.stuck,
                _ => self.stuck + 1,
            };
            if self.stuck == STUCK {
                self.want_shot = true;
                self.want_wide = Wide::IfMore;
                self.note(
                    "nothing has worked for a while. Stop repeating yourself: study the attached \
                     picture, then try a completely different way. If a part of the app stays \
                     blank or ignores everything, it loaded broken: save, quit the app, open it \
                     again, and start that part fresh.",
                );
            }
            self.think = self.think.saturating_sub(1);
            let going = !matches!(end, Ok(Next::End(_)));
            if going && self.idle >= CIRCLE && !self.told {
                self.told = true;
                self.note(&format!(
                    "You are going in circles: the last {} steps only led back to screens you \
                     already saw. The task is still {goal:?}. Decide what single result is missing \
                     and get it in a different way.",
                    self.idle
                ));
            }
            if going && (self.idle >= CIRCLE * 2 || self.stuck >= STUCK * 2) {
                self.restarts += 1;
                if self.restarts >= LAST_TRY {
                    return Outcome::Failed(
                        t(
                            "Aku udah coba banyak cara, tapi layarnya nggak berubah sama sekali.",
                            "I tried many ways, but nothing on the screen changes.",
                        )
                        .into(),
                    );
                }
                self.fresh_start();
                if self.restarts == TRIES {
                    let q = t(
                        "Aku mentok di sini. Enaknya gimana?",
                        "I'm stuck here. What should I try?",
                    );
                    let answer = self.crew.ui.ask(q, &[], cancel);
                    if cancel.is_cancelled() {
                        return Outcome::Stopped;
                    }
                    // Not being answered is no reason to stop.
                    if let Some(a) = answer {
                        self.restarts = 0;
                        self.note(&format!("you said you are stuck, the user answered {a:?}"));
                        self.add(a);
                    }
                }
            }
            match end {
                Ok(Next::End(o)) => return o,
                Ok(Next::Bad(e)) => {
                    bad_replies += 1;
                    if bad_replies == MAX_BAD_REPLIES {
                        self.fresh_start();
                    }
                    if bad_replies >= MAX_BAD_REPLIES * 2 {
                        return Outcome::Failed(tr!(
                            "Balasan model nggak valid: {e}",
                            "The model sent an invalid reply: {e}"
                        ));
                    }
                    self.note(&format!("invalid reply: {e}"));
                }
                Ok(Next::Prose(said)) => {
                    // Reminded once. If it is still a sentence, that really is the answer.
                    prose += 1;
                    if prose > 1 {
                        return Outcome::Done(said);
                    }
                    self.note(&format!(
                        "you replied with plain text, so nothing was done. Call a tool now. If \
                         that text is the final answer, call `done` with it: {said:?}"
                    ));
                }
                Ok(_) => (bad_replies, prose) = (0, 0),
                Err(e) => return Outcome::Failed(e),
            }
        }
        Outcome::Failed(tr!(
            "Udah {} langkah tapi belum selesai, jadi aku berhenti.",
            "I stopped after {} steps without finishing.",
            self.crew.max_steps
        ))
    }

    /// This task succeeded before, so it is repeated without asking the model. Every step is still
    /// checked, and as soon as one goes wrong the model continues from there.
    fn repeat(&mut self, goal: &str, left: &mut usize) -> Option<Outcome> {
        let r = self.crew.book.find(goal)?;
        let here = match r.app.is_empty() {
            true => Observation::default(),
            false => self.crew.desktop.glance().ok()?,
        };
        if !r.fits(&here) {
            return None;
        }
        self.cook = Cook::new(goal);
        let end = self.play(Box::new(r.steps.iter().cloned().map(Ok)), None, left);
        let reply = r.reply.as_str();
        let clean = std::mem::replace(&mut self.cook, Cook::new(goal)).finish(reply);
        match end {
            Ok(Next::Go) if clean.is_some() => return Some(Outcome::Done(r.reply)),
            Ok(Next::End(o)) => return Some(o),
            _ => {}
        }
        // What has already run cannot be treated as steps from scratch, so the result is not saved.
        self.cook.spoil();
        self.crew.book.failed(goal);
        self.note(
            "the steps above came from the last time this worked, but the screen is different \
             now. Keep what already worked and finish the rest yourself.",
        );
        None
    }

    /// Record what the user says during the work. `true` if there is anything new.
    fn overheard(&mut self) -> bool {
        let mut new = false;
        while let Some(t) = self.crew.ui.heard() {
            if is_stop(&t) {
                self.crew.cancel.cancel();
            } else if is_chatter(&t) {
                // "Sip" and "oke" are not new commands, so the plan keeps going.
                continue;
            } else {
                self.note(&format!("the user said while you were working: {t:?}"));
                self.cook.spoil();
                self.add(t);
            }
            new = true;
        }
        new
    }

    /// Run the actions as they arrive. `seen` = the screen the model saw when planning them.
    fn play(
        &mut self,
        plan: Plan,
        seen: Option<&Observation>,
        left: &mut usize,
    ) -> Result<Next, String> {
        let mut before = seen.cloned();
        // All actions so far were checked for their result when they ran.
        let mut proven = true;
        let mut played = 0;
        // Those that really touched the screen. Notes and plans do not mean the screen may change.
        let mut acted = 0;
        let mut opened = false;
        self.dud = false;
        self.past = None;
        for item in plan {
            // The user said something else in the meantime, so this plan is stale.
            let stale = self.overheard();
            if self.crew.cancel.is_cancelled() {
                return Ok(Next::End(Outcome::Stopped));
            }
            if stale || *left == 0 {
                self.interrupted = stale;
                return Ok(Next::Replan);
            }
            let action = match item {
                Ok(a) => a,
                Err(Slip::Fatal(e)) if played == 0 => return Err(e),
                Err(Slip::Bad(e)) if played == 0 => return Ok(Next::Bad(e)),
                Err(Slip::Prose(said)) if played == 0 => return Ok(Next::Prose(said)),
                // The earlier ones already ran, so continue from the new screen.
                Err(Slip::Bad(e)) => {
                    self.note(&format!("the next step was NOT run: {e}"));
                    return Ok(Next::Replan);
                }
                Err(_) => return Ok(Next::Replan),
            };
            match &action {
                Action::Plan { items, done, proof } => {
                    let old = self.desk.clone();
                    // The part claimed to be finished is checked first, not just trusted.
                    if *done > old.done && !proof.trim().is_empty() && !self.shows_now(proof)? {
                        self.note(&format!(
                            "plan: item {done} was NOT closed, {proof:?} is not visible on screen"
                        ));
                        self.desk.plan(items, old.done);
                    } else {
                        self.desk.plan(items, *done);
                    }
                    if self.desk != old {
                        self.moved = true;
                        self.turning = true;
                        self.crew.ui.progress(&self.desk);
                    }
                    played += 1;
                    continue;
                }
                Action::Learn { lesson, place } => {
                    self.crew
                        .ui
                        .step("learn", &action.describe(&Observation::default()));
                    self.crew.book.teach(place, lesson);
                    self.note("saved as a lesson for all future tasks");
                    self.moved = true;
                    self.cook.spoil();
                    played += 1;
                    continue;
                }
                Action::Remember { fact, key } => {
                    let old = self.desk.facts.clone();
                    if let Err(e) = self.desk.remember(key, fact) {
                        self.note(&e);
                    }
                    self.moved |= self.desk.facts != old;
                    // Facts from today's screen do not apply tomorrow.
                    self.cook.spoil();
                    played += 1;
                    continue;
                }
                _ => *left -= 1,
            }
            match &action {
                Action::Done { summary, expect } => {
                    // A plan where not everything is finished means the task is not done.
                    let open = self.desk.open().to_vec();
                    if !open.is_empty() && self.warned < 3 {
                        self.warned += 1;
                        self.note(&format!(
                            "done: NOT accepted, your plan still has {} open items: {}. Finish \
                             them. If one really cannot be done, close it with `plan` and say why \
                             in `done`.",
                            open.len(),
                            open.join("; ")
                        ));
                        return Ok(Next::Replan);
                    }
                    let had = self.pages.len();
                    self.gather();
                    if (!self.busy.is_empty() || self.pages.len() > had) && self.waited < 40 {
                        self.waited += 1;
                        self.note(
                            "done: NOT accepted, work is still running in the background. `wait` \
                             for it, then check its result.",
                        );
                        return Ok(Next::Replan);
                    }
                    if let Some(push) = self.too_early(summary) {
                        self.note(&push);
                        self.think = self.think.max(2);
                        return Ok(Next::Replan);
                    }
                    // The work is checked by its maker first, right before handing it over.
                    let bar = seen.and_then(|s| crate::skills::craft(&self.policy.said, s));
                    let craft = bar.is_some();
                    // For one that sees every step this takes a moment, and it is what separates a first
                    // sketch from something worth showing.
                    let least = if self.crew.model.is_quick_to_see() { 1 } else { 4 };
                    if craft && !self.reviewed && self.all_steps >= least {
                        self.reviewed = true;
                        self.want_shot = true;
                        self.think = self.think.max(3);
                        if bar.is_some_and(|b| b == crate::skills::PLAY) {
                            // A rising score is easily mistaken for one's own score.
                            self.note(
                                "done: one check first. Read the attached picture literally. Which \
                                 side is yours: the one your keys moved, the one with your key hint \
                                 next to it? Who does the screen name as the winner, and what is the \
                                 score of YOUR side? CPU, computer or a rival winning means you \
                                 lost. Correct any wrong note or lesson with `learn`. If you did \
                                 what the user asked, call `done` again right now with the true \
                                 result and press nothing: this screen is the user's proof, and a \
                                 new round wipes it. Only if the goal is not reached, play on.",
                            );
                            return Ok(Next::Replan);
                        }
                        self.note(
                            "done: one check first. Compare the finished result with every point in \
                             <craft> and with what the user asked: look at the attached picture, or open \
                             or `watch_file` the exported file. Would the user be proud to show it? Fix \
                             the weakest points now, and start over if it is far from it: there is time. \
                             Only if everything already holds, call `done` again.",
                        );
                        return Ok(Next::Replan);
                    }
                    // What is measured as still wrong cannot be closed with words.
                    if craft && !self.flaws.is_empty() && self.nagged < 3 {
                        self.nagged += 1;
                        self.think = self.think.max(2);
                        let list = std::mem::take(&mut self.flaws);
                        self.note(&format!(
                            "done: NOT accepted yet. Measured in the last file you watched:{list}\n\
                             Fix what is really wrong at exactly those times in the editor, export \
                             again and `watch_file` the new export. If a point is meant to be like \
                             that, leave it and call `done` again."
                        ));
                        return Ok(Next::Replan);
                    }
                    // A long task is closed after its final result has been seen, not in the same
                    // reply as its last step.
                    let long = !self.desk.plan.is_empty() || self.history.len() > 15;
                    // Text that has already been read back does not need to be looked at again.
                    let proven = proven && (self.checked || !(long && acted > 0));
                    // What was already visible before the plan ran is not proof.
                    let old = seen.is_some_and(|s| s.shows(expect));
                    if proven || !old && self.proof(expect)? {
                        return Ok(Next::End(Outcome::Done(summary.clone())));
                    }
                    if self.crew.cancel.is_cancelled() {
                        return Ok(Next::End(Outcome::Stopped));
                    }
                    self.note("done: NOT accepted yet, verify the result on this screen first");
                    return Ok(Next::Replan);
                }
                Action::Look { all: true, .. } => {
                    self.cook.spoil();
                    self.want_wide = Wide::Yes;
                    if acted == 0 && self.shown.as_ref().is_some_and(|s| !s.sights.is_empty()) {
                        self.think = self.think.max(1);
                        self.note(
                            "looked at all screens again without doing anything in between. Decide \
                             from these pictures now, or `look` at one window to see it larger.",
                        );
                    }
                    return Ok(Next::Replan);
                }
                Action::Look { area: Some(a), .. } => {
                    self.cook.spoil();
                    self.want_area = Some(*a);
                    self.want_shot = true;
                    self.moved = true;
                    return Ok(Next::Replan);
                }
                Action::Look { window, .. } | Action::Read { window } => {
                    self.cook.spoil();
                    // Only windows that were actually shown to the model. Sensitive ones are never
                    // in the list.
                    let shown = self.shown.as_ref();
                    let known = |id: &usize| {
                        shown.is_some_and(|s| s.around.windows.iter().any(|w| w.id == *id))
                    };
                    if window.as_ref().is_some_and(|w| !known(w)) {
                        self.note("there is no such window, pick one from the list");
                        return Ok(Next::Replan);
                    }
                    if matches!(action, Action::Read { .. }) {
                        self.keep_page(*window, before.as_ref())?;
                        played += 1;
                        continue;
                    }
                    self.want_other = *window;
                    self.want_shot = window.is_none();
                    let had = self
                        .shown
                        .as_ref()
                        .is_some_and(|s| s.screenshot.is_some());
                    if acted == 0 && had && window.is_none() {
                        // The image is already in hand. What is awaited is certainly the screen
                        // changing, so it is waited for here, instead of asking the model many
                        // times.
                        self.looks += 1;
                        self.think = self.think.max(1);
                        self.note(match self.await_scene() {
                            true if self.looks > 2 => {
                                "looked again: something in the picture moves all the time. Looking \
                                 once more will not settle it. Decide from it now."
                            }
                            true => "looked again: the picture has changed",
                            false => {
                                "looked again: the picture is still the same, and looking once more \
                                 will not change that. Decide from it now."
                            }
                        });
                    }
                    return Ok(Next::Replan);
                }
                Action::Ask { question, options } => {
                    self.cook.spoil();
                    let answer = self.crew.ui.ask(question, options, self.crew.cancel);
                    if self.crew.cancel.is_cancelled() {
                        return Ok(Next::End(Outcome::Stopped));
                    }
                    let Some(a) = answer else {
                        let why = t(
                            "Nggak ada jawaban, jadi aku berhenti.",
                            "No answer, so I stopped.",
                        );
                        return Ok(Next::End(Outcome::Failed(why.into())));
                    };
                    self.talk
                        .push(format!("Joki asked {question:?}, the user answered {a:?}"));
                    let of = match options.is_empty() {
                        true => String::new(),
                        false => format!(" with the options {options:?}"),
                    };
                    self.moved = true;
                    self.note(&format!(
                        "asked the user {question:?}{of}, they answered {a:?}"
                    ));
                    self.policy.said += &format!("\n{a}");
                    // The user's answer must not be lost when the history gets too long.
                    let _ = self.desk.remember(question, &a);
                    return Ok(Next::Replan);
                }
                _ => {}
            }
            let own = |id: usize| {
                let shown = self.shown.iter().flat_map(|s| &s.around.windows);
                shown.into_iter().any(|w| w.own && w.id == id)
            };
            if matches!(&action, Action::SwitchWindow { window } if own(*window)) {
                self.note(
                    "NOT executed: that is your own window. You can read it, but never operate it. \
                     Use the `joki` tool instead.",
                );
                return Ok(Next::Replan);
            }
            // A position read off a whole screen would land somewhere else in the window.
            let far = seen.is_some_and(|s| !s.sights.is_empty() && s.screenshot.is_none());
            if far && point(&action).is_some() {
                self.want_shot = true;
                self.note(
                    "NOT executed: positions count in a picture of the window, and you only had \
                     the whole screen. The window is attached now.",
                );
                return Ok(Next::Replan);
            }
            if opened && target(&action).is_some() {
                self.note(
                    "the next step was NOT executed: its element id is from the screen before you \
                     opened something. Use the ids below.",
                );
                return Ok(Next::Replan);
            }
            // A number that was never in the list, not an element that changed.
            let known = self.shown.as_ref().filter(|s| !s.elements.is_empty());
            if let (Some(id), Some(s)) = (target(&action), known) {
                if s.element(id).is_none() {
                    self.note(&format!(
                        "the next step was NOT executed: there is no element {id}, the list goes \
                         from 0 to {}. Pick one from it, or use `click_text` with a name.",
                        s.elements.len() - 1
                    ));
                    return Ok(Next::Replan);
                }
            }
            let did = match self.step(&action, before.as_ref(), acted > 0)? {
                Ok(did) => did,
                Err(next) => return Ok(next),
            };
            proven &= did.sure;
            // Going to another app is only allowed through an action that opens it. After that, the
            // app that is touched first becomes the new reference.
            before = match action {
                Action::OpenApp { .. } | Action::OpenUrl { .. } | Action::SwitchWindow { .. } => {
                    opened = true;
                    None
                }
                _ => before.or(did.screen),
            };
            played += 1;
            acted += 1;
        }
        if self.crew.cancel.is_cancelled() {
            return Ok(Next::End(Outcome::Stopped));
        }
        Ok(match played {
            0 => Next::Bad("no tool was called".into()),
            _ => Next::Go,
        })
    }

    /// Check for oneself whether the result promised by the model is visible on the screen.
    fn proof(&self, expect: &str) -> Result<bool, String> {
        if expect.trim().is_empty() {
            return Ok(false);
        }
        self.await_text(expect, false, TICK * PROOF)
    }

    fn await_text(&self, text: &str, gone: bool, most: Duration) -> Result<bool, String> {
        let begun = Instant::now();
        loop {
            let now = self.crew.desktop.observe(false)?;
            if self.policy.sensitive(&now) || self.crew.cancel.is_cancelled() {
                return Ok(false);
            }
            // Only a model without eyes gets what is drawn as a part of the list.
            let drawn = self.crew.model.is_quick_to_see()
                && (now.elements.len() < POOR_TREE || now.is_drawn());
            let there = now.shows(text) || drawn && self.crew.desktop.reads(text);
            if there != gone {
                return Ok(true);
            }
            if begun.elapsed() >= most {
                return Ok(false);
            }
            std::thread::sleep(TICK);
        }
    }

    /// Wait until the image differs from the last one the model saw, then until it is still again.
    fn await_scene(&self) -> bool {
        let Some((seen, _)) = &self.scene else {
            return true;
        };
        let changed = |now: &Picture, old: &Picture| now.changed(old).is_none_or(|c| !c.is_empty());
        let mut last: Option<Picture> = None;
        let mut moved = false;
        // The more often it is requested, the longer it is waited for.
        for _ in 0..(8 * self.looks.min(4)) {
            std::thread::sleep(TICK * 2);
            if self.crew.cancel.is_cancelled() {
                break;
            }
            let Some(now) = self.crew.desktop.scene() else {
                return true;
            };
            moved |= changed(&now, seen);
            if moved && last.as_ref().is_some_and(|l| !changed(&now, l)) {
                break;
            }
            last = Some(now);
        }
        moved
    }

    /// While the model is thinking, the screen keeps running. What changes there is not due to
    /// Joki.
    fn settle_scene(&mut self) {
        let Some(now) = self.crew.desktop.scene() else {
            return;
        };
        for w in &mut self.wild {
            // Something that passes only once, for example the opponent's turn, is not considered
            // continuous movement.
            if w.1 == 1 {
                w.1 = 0;
            }
        }
        self.wild.retain(|w| w.1 > 0);
        let parts = self.scene.as_ref().and_then(|(old, _)| now.changed(old));
        for p in parts.unwrap_or_default() {
            // What moves across nearly the whole screen is the game itself.
            if size(&p) > 300_000 {
                continue;
            }
            match self.wild.iter_mut().find(|w| both(&w.0, &p) * 2 > size(&p)) {
                Some(w) => {
                    let (x, y) = (w.0[0].min(p[0]), w.0[1].min(p[1]));
                    let (r, b) = (
                        (w.0[0] + w.0[2]).max(p[0] + p[2]),
                        (w.0[1] + w.0[3]).max(p[1] + p[3]),
                    );
                    *w = ([x, y, r - x, b - y], w.1 + 2);
                }
                None => self.wild.push((p, 1)),
            }
        }
        self.still = Some(now);
    }

    /// The model only gets one image at a time, so the difference from the previous one has to be
    /// told. Without it, even a game that stopped long ago would not be noticed.
    fn compare(&mut self) -> Option<String> {
        let desktop = self.crew.desktop;
        // The window as it was just read, if that is how the model sees it.
        let read = desktop.pictured().filter(|(_, at)| at.elapsed() < TICK * 4);
        let now = read.map(|(p, _)| p).or_else(|| desktop.scene())?;
        let old = self.scene.replace((now.clone(), Instant::now()));
        let since = std::mem::take(&mut self.since);
        let keyed = std::mem::take(&mut self.keyed);
        let acted = std::mem::take(&mut self.acted);
        let scrolled = std::mem::take(&mut self.scrolled);
        let still = self.still.take();
        let (old, at) = old?;
        let ago = at.elapsed().as_secs_f32();
        // After acting, what is compared is the state exactly before the action.
        let base = still.filter(|_| since).unwrap_or(old);
        let Some(all) = now.changed(&base) else {
            self.reach = None;
            return None;
        };
        let area = size;
        // What moves where Joki is playing is the game, not an ad.
        let stage = |w: &Area| {
            let here = self.touch.is_some_and(|(x, y)| {
                let [a, b, c, d] = w.map(f64::from);
                x > a - 60.0 && x < a + c + 60.0 && y > b - 60.0 && y < b + d + 60.0
            });
            here || match (&self.reach, keyed) {
                (Some(r), _) => both(w, r) > 0,
                (None, keyed) => keyed,
            }
        };
        let wild: Vec<&Area> = self
            .wild
            .iter()
            .map(|w| &w.0)
            .filter(|w| !stage(w))
            .collect();
        let mine = |p: &&Area| !wild.iter().any(|w| both(p, w) * 10 > size(p) * 6);
        let parts: Vec<Area> = match since {
            true => all.iter().filter(mine).copied().collect(),
            false => all.clone(),
        };
        let what = match parts.first() {
            None if all.is_empty() => "NOTHING in it changed".to_string(),
            None => "NOTHING changed except a part that moves by itself, such as an advert".into(),
            Some(a) if area(a) > 600_000 => "most of it changed".into(),
            Some(_) => {
                let each = parts
                    .iter()
                    .take(5)
                    .map(corners);
                format!("what changed is at {}", each.collect::<Vec<_>>().join("; "))
            }
        };
        // An ad next to it can move by itself, so what is looked at is the part that did obey the
        // keys before.
        let lost = keyed
            && match &self.reach {
                Some(r) => parts.iter().all(|p| both(p, r) == 0),
                None => parts.is_empty(),
            };
        if keyed && !lost {
            let big = parts.first().filter(|p| area(p) > 100_000);
            self.reach = big.copied().or(self.reach);
        }
        let lost = match (lost, &self.reach) {
            (false, _) if scrolled && parts.is_empty() => {
                ". Nothing scrolled: that list is already at its end, or the pointer is not over it. \
                 Scroll the other way, or point at the list first"
                    .into()
            }
            (false, _) if acted && parts.is_empty() && !keyed => {
                ". So that step did not count. Do not send it again: find out what this really \
                 needs, for example a press that is held, or dragging back and letting go"
                    .into()
            }
            (false, _) => String::new(),
            (_, None) => ". Your keys did not get there: click once on a harmless spot inside the \
                          part that should react, then press them again"
                .into(),
            (_, Some(r)) => format!(
                ". The part your keys moved before ({}) stood completely \
                 still, so they no longer reach it. Do not press them again yet: first click once \
                 on a harmless spot inside that part",
                corners(r)
            ),
        };
        if since {
            self.note(&format!("(picture after that: {what}{lost})"));
        }
        if !lost.is_empty() {
            self.think = self.think.max(1);
        }
        let told = format!("compared with your previous picture, {ago:.0} s ago: {what}{lost}");
        Some(self.frame.tell(&told))
    }

    /// That text is visible now, on the screen shown to the model or the most recent one.
    fn shows_now(&self, text: &str) -> Result<bool, String> {
        let typed = |o: &Observation| {
            let want = text.trim().to_lowercase();
            o.elements
                .iter()
                .any(|e| e.value.to_lowercase().contains(&want))
        };
        if self
            .shown
            .as_ref()
            .is_some_and(|s| s.shows(text) || typed(s))
        {
            return Ok(true);
        }
        // The content of a long document is not all visible on the screen.
        let flat = |s: &str| -> String {
            let s = s.chars().filter(|c| c.is_alphanumeric());
            s.flat_map(char::to_lowercase).collect()
        };
        let want = flat(text);
        if want.len() > 2 && flat(&self.shown_text).contains(&want) {
            return Ok(true);
        }
        let now = self.crew.desktop.observe(false)?;
        Ok(!self.policy.sensitive(&now) && (now.shows(text) || typed(&now)))
    }

    /// Never written or read in this task.
    fn is_news(&mut self, text: &str) -> bool {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let mut h = DefaultHasher::new();
        text.hash(&mut h);
        self.news.insert(h.finish())
    }

    /// Still progressing, or going back to the same states? Only the screen is looked at, not which
    /// tool is used. So it applies to any work: chess, design, or reading dozens of pages.
    fn compass(&mut self, obs: &Observation) {
        let marks = (self.desk.done, self.desk.facts.len());
        let grew = marks != self.marks;
        self.marks = marks;
        let steps = std::mem::take(&mut self.walked);
        let solid = std::mem::take(&mut self.solid);
        let mut new = self.scenes.insert(obs.scene());
        if !new && !solid && !grew {
            // An app that draws its own list can stay the same even though the image changes.
            let face = self.crew.desktop.face();
            new = face != 0 && self.scenes.insert(face);
        }
        if solid || grew {
            self.restarts = 0;
        }
        match new || solid || grew {
            true => {
                self.idle = 0;
                self.told = false;
            }
            false => self.idle += steps.max(1),
        }
    }

    /// Discard the history that makes the model keep repeating, keeping the plan, the notes, and
    /// everything that has been proven to fail. The model starts from the current screen.
    fn fresh_start(&mut self) {
        let mut failed: Vec<String> = vec![];
        for h in self.history.iter().rev() {
            let bad = ["FAILED", "NOT ", "NOTHING", "no effect"]
                .iter()
                .any(|w| h.contains(w));
            if bad && !h.starts_with("You are") && !failed.contains(h) && failed.len() < 8 {
                failed.push(h.chars().take(220).collect());
            }
        }
        let done: Vec<String> = self.history.iter().rev().take(6).rev().cloned().collect();
        let failed = match failed.is_empty() {
            true => String::new(),
            false => format!(
                " These did not work, do not repeat them: {}.",
                failed.join(" | ")
            ),
        };
        self.history = vec![format!(
            "(A fresh look: the older steps were cleared because they led nowhere. The last ones \
             were: {}.{failed} Look at the screen as if for the first time, check what is already \
             finished, and reach the goal in a completely different way.)",
            done.join(" | ")
        )];
        self.idle = 0;
        self.stuck = 0;
        self.told = false;
        self.start_over();
        self.want_shot = true;
        self.want_wide = Wide::IfMore;
        self.think = 3;
        self.cook.spoil();
    }

    /// Read one page right now, so that several tabs can be read in one reply.
    fn keep_page(
        &mut self,
        window: Option<usize>,
        before: Option<&Observation>,
    ) -> Result<(), String> {
        let now = self.crew.desktop.glance()?;
        if window.is_none() && self.policy.sensitive(&now) {
            self.note("read: NOT done, this app or site is off limits");
            return Ok(());
        }
        let name = match window {
            Some(id) => {
                let all = self.shown.iter().flat_map(|s| &s.around.windows);
                let w = all.into_iter().find(|w| w.id == id);
                w.map(|w| format!("{} {}", w.app, w.title))
                    .unwrap_or_default()
            }
            None => {
                let from = before.unwrap_or(&now);
                let title = if now.window.is_empty() {
                    &from.window
                } else {
                    &now.window
                };
                format!("{} {title}", now.app)
            }
        };
        match self.crew.desktop.read_page(window) {
            Ok(text) => {
                use std::hash::{DefaultHasher, Hash, Hasher};
                let mut h = DefaultHasher::new();
                text.hash(&mut h);
                let print = h.finish();
                if !self.known_pages.contains(&print) {
                    self.known_pages.push(print);
                    self.moved = true;
                    self.solid = true;
                }
                self.note(&format!(
                    "read {name:?}: {} characters",
                    text.chars().count()
                ));
                self.pages.push(format!("== {name} ==\n{text}"));
            }
            Err(e) => self.note(&format!("read {name:?}: FAILED ({e})")),
        }
        Ok(())
    }

    /// What the user said in the middle of the task. Lessons that match this screen, and record
    /// everywhere the task is carried out.
    fn recall(&mut self, goal: &str, obs: &Observation) -> Vec<String> {
        let place = crate::lessons::place(obs);
        if place.is_empty() {
            return vec![];
        }
        match self.places.iter_mut().find(|p| p.0 == place) {
            Some(p) => p.1 += 1,
            None => self.places.push((place.clone(), 1)),
        }
        let all = self.crew.book.learned(&place, goal);
        for l in &all {
            if !self.lessons.contains(&l.id) {
                self.lessons.push(l.id);
            }
        }
        all.iter().map(|l| l.told(&place)).collect()
    }

    /// Collect the results of finished background jobs.
    fn gather(&mut self) {
        for n in self.crew.desktop.news() {
            self.note(&n);
        }
        let (ready, busy) = self.crew.desktop.jobs();
        for (what, out) in ready {
            self.note(&format!("{what}: finished in the background"));
            self.pages.push(format!("== output of {what} ==\n{out}"));
        }
        self.busy = busy;
    }

    /// A small model gives up easily as soon as one approach does not work. Before it is trusted,
    /// it is reminded which tools have not been tried yet.
    fn too_early(&mut self, summary: &str) -> Option<String> {
        if self.lost < 12 && lost(&self.policy.said, summary) {
            self.lost += 1;
            return Some(
                "done: NOT accepted yet, the user wants a win and you lost. Work out from the \
                 pictures and your notes why you lost, `learn` the one thing to do differently, \
                 then start another round and play it that way. Do not repeat what lost."
                    .into(),
            );
        }
        if self.pushed >= 2 || !gives_up(summary) {
            return None;
        }
        self.pushed += 1;
        let done = |w: &str| self.history.iter().any(|h| h.contains(w));
        let mut ways = vec![];
        if self.crew.model.sees() && !done("screenshot") {
            ways.push(
                "`look` shows the window as a picture, and `click_at`, `drag` and `gesture` work on \
                 anything drawn in it, even when no element is listed",
            );
        }
        if !done("Reflex") && !done("Refleks") {
            ways.push("`reflex` with do \"report\" gives exact positions of things in the picture");
        }
        if done("BLOCKED") {
            ways.push(
                "a script that was blocked can be sent again without the part that was not allowed",
            );
        }
        ways.push("`menu`, shortcuts, `run` with code, or another app that can do the same");
        Some(format!(
            "done: NOT accepted yet. You are giving up, but there are ways left: {}. Try them \
             now, step by step. Only stop if the user alone can fix it (a password, a payment, a \
             permission, a missing file), and then say exactly what they must do.",
            ways.join("; ")
        ))
    }

    fn add(&mut self, said: String) {
        // They may mean something they see somewhere else.
        self.want_wide = Wide::IfMore;
        self.policy.said += &format!("\n{said}");
        self.added.push(said);
    }

    fn note(&mut self, s: &str) {
        self.history.push(self.frame.tell(s));
    }

    /// The model does not have this conversation any more, so the next request tells it everything.
    fn start_over(&mut self) {
        self.place = Place::new();
        self.weight = 0;
    }

    /// How large the pictures of this request are, and how the model counts in the last one.
    fn count_in(&mut self, o: &Observation) {
        let all = o.sights.iter().map(|s| &s.picture).chain(&o.screenshot);
        let all = all.chain(o.closer.iter().map(|c| &c.0));
        self.weight += all.map(String::len).sum::<usize>();
        let frame = o.screenshot.as_deref().and_then(Frame::of);
        let frame = frame.filter(|_| self.crew.model.counts_pixels());
        self.frame = frame.unwrap_or_default();
    }

    /// What was done needs a moment to show. Waits until the picture stands still again, so that the
    /// model never decides from a menu that is half open. `read`: the screen was read since.
    fn rest(&self, read: bool) {
        // Shorter than this, two pictures of something that moves can be the same.
        const APART: Duration = TICK.checked_div(3).expect("not zero");
        let desktop = self.crew.desktop;
        let begun = Instant::now();
        // To read everything takes a while too, so that is done instead of waiting. If the picture
        // is the same after it as before, nothing has moved.
        if !read {
            desktop.read_ahead();
        }
        let first = desktop.pictured().or_else(|| Some((desktop.scene()?, Instant::now())));
        let Some((mut last, mut at)) = first else {
            return;
        };
        while begun.elapsed() < TICK * 8 && !self.crew.cancel.is_cancelled() {
            std::thread::sleep(APART.saturating_sub(at.elapsed()));
            let Some(now) = desktop.scene() else {
                return;
            };
            let still = now.same(&last);
            let answered = self.still.as_ref().is_none_or(|b| !now.same(b));
            if still && (answered || begun.elapsed() > TICK * 3) {
                return;
            }
            (last, at) = (now, Instant::now());
        }
    }

    /// Read the screen just enough for this action. Reading all the elements is the slowest part.
    /// `anew`: what was read before was not enough.
    fn read(&self, action: &Action, anew: bool) -> Result<Observation, String> {
        let eyes = self.crew.model.is_quick_to_see();
        let all = || match anew {
            true => self.crew.desktop.observe(false),
            false => self.crew.desktop.observe_if_moved(),
        };
        // Of a place in the picture only the app and the page matter, and what is written right there is
        // asked for separately.
        if let Some(f) = self.full.as_ref().filter(|_| eyes && !anew && point(action).is_some()) {
            let mut now = self.crew.desktop.glance()?;
            let same = |o: &Observation| (o.bundle_id.clone(), o.window.clone(), o.url.clone());
            if now.elements.is_empty() && same(&now) == same(f) {
                now.elements.clone_from(&f.elements);
                now.area = f.area;
                return Ok(now);
            }
        }
        match action {
            _ if no_screen(action) => Ok(Observation::default()),
            Action::TypeText { id: None, into, .. } if !into.is_empty() => all(),
            Action::TypeText { id: None, .. }
            | Action::ReadCells { .. }
            | Action::ReadDocument { .. }
            | Action::WriteDocument { .. }
            | Action::WriteCells { .. }
            | Action::PressKey { .. }
            | Action::Menu { .. }
            | Action::ScrollTo { .. }
            | Action::HoverAt { .. }
            | Action::Scroll { id: None, .. } => self.crew.desktop.glance(),
            _ => all(),
        }
    }

    /// The screen that was just read, if it is not yet stale.
    fn known(&mut self) -> Option<Observation> {
        let (o, at) = self.fresh.take()?;
        (at.elapsed() < FRESH).then_some(o)
    }

    /// Read the screen until the target is there. Follow-up actions are often faster than the app.
    /// The inner `Err`: why the action could not be carried out.
    #[allow(clippy::type_complexity)]
    fn wait_for(
        &mut self,
        action: &Action,
        follow_up: bool,
    ) -> Result<(Observation, Result<Action, String>), String> {
        let mut now = match self.known().filter(|_| !no_screen(action)) {
            Some(o) => o,
            None => self.read(action, false)?,
        };
        // The first step is planned from the screen that is already visible, so it does not need to
        // be waited for long.
        let begun = Instant::now();
        let most = TICK * if follow_up { PATIENCE } else { 3 };
        let mut n = 0;
        while begun.elapsed() < most {
            n += 1;
            let ready = match action {
                Action::ClickText { label, .. } => {
                    matches!(
                        now.named(label, self.past.as_ref()),
                        Named::One(_) | Named::Many(_)
                    )
                }
                Action::TypeText { id: None, into, .. } if !into.is_empty() => {
                    now.field(into).is_some()
                }
                // The field often becomes active only a moment after being clicked. Some apps never
                // say that the field is a text field, so do not wait too long.
                Action::TypeText { id: None, .. } if follow_up => match &now.focus {
                    Some(f) => is_text_input(&f.role) || n >= 4,
                    None => false,
                },
                _ => true,
            };
            if ready || self.crew.cancel.is_cancelled() || self.policy.sensitive(&now) {
                break;
            }
            std::thread::sleep(TICK);
            now = self.read(action, true)?;
        }
        // Not visible yet, but it may be further down or up. Scrolled there once.
        let missing = match action {
            Action::ClickText { label, .. } => {
                matches!(now.named(label, self.past.as_ref()), Named::None).then_some(label)
            }
            Action::TypeText { id: None, into, .. } if !into.is_empty() => {
                now.field(into).is_none().then_some(into)
            }
            _ => None,
        };
        if let Some(label) = missing.filter(|_| !self.policy.sensitive(&now)) {
            if self.crew.desktop.reveal(label, self.crew.cancel) {
                now = self.crew.desktop.observe(false)?;
            }
        }
        if let Action::TypeText {
            text,
            replace,
            id: None,
            into,
        } = action
        {
            if !into.is_empty() {
                let filled = |id| Action::TypeText {
                    text: text.clone(),
                    replace: *replace,
                    id: Some(id),
                    into: String::new(),
                };
                let found = now
                    .field(into)
                    .map(filled)
                    .ok_or(format!("there is no text field called {into:?} here"));
                return Ok((now, found));
            }
        }
        let Action::ClickText { label, how } = action else {
            return Ok((now, Ok(action.clone())));
        };
        let drawn = match now.named(label, self.past.as_ref()) {
            Named::None => self.drawn_at(label, &now),
            _ => None,
        };
        if let Some((x, y)) = drawn {
            return Ok((now, Ok(Action::ClickAt { x, y, how: *how })));
        }
        let found = match now.named(label, self.past.as_ref()) {
            Named::One(e) | Named::Close(e) => Ok(Action::Click {
                id: e.id,
                how: *how,
            }),
            Named::Many(all) => {
                let each = all.iter().take(6).map(|e| match now.beside(e) {
                    Some(near) => format!("[{}] near {near:?}", e.id),
                    None => format!("[{}]", e.id),
                });
                Err(format!(
                    "{} elements are called {label:?}: {}. Pick one by its id",
                    all.len(),
                    each.collect::<Vec<_>>().join(", ")
                ))
            }
            Named::None => {
                let names: Vec<String> = now
                    .elements
                    .iter()
                    .filter(|e| !e.label.is_empty() && e.label.len() < 60)
                    .map(|e| e.label.clone())
                    .collect();
                let close = match self.policy.sensitive(&now) {
                    true => vec![],
                    false => similar(label, &names, 5),
                };
                Err(match close.is_empty() {
                    true => "no such element on screen".into(),
                    false => format!("no such element on screen. Closest: {}", close.join(", ")),
                })
            }
        };
        Ok((now, found))
    }

    /// An app that draws its own buttons does not list them, but the words on them can be read.
    fn drawn_at(&self, label: &str, now: &Observation) -> Option<(f64, f64)> {
        // A browser that does not say which page it shows may be showing one that is off limits.
        let known = !now.veiled && !self.policy.sensitive(now);
        let may = self.crew.model.is_quick_to_see() && known;
        may.then(|| self.crew.desktop.find_drawn(label)).flatten()
    }

    /// Compare the screen with the one before the action. Wait a little, because apps often react
    /// late. `None` if nothing can be measured, empty if nothing really changed.
    fn react(&mut self, action: &Action, now: &Observation) -> Result<Option<Vec<String>>, String> {
        let light = matches!(action, Action::PressKey { .. }) && !enters(action);
        // A shortcut is only glanced at, so the earlier elements are taken from the last full read.
        let mut before = now.clone();
        if before.elements.is_empty() {
            let full = self.full.as_ref().filter(|f| f.bundle_id == now.bundle_id);
            before.elements = full.map(|f| f.elements.clone()).unwrap_or_default();
        }
        // A shortcut is only checked briefly, so that the typing after it does not land in the old
        // window.
        let most = match action {
            _ if quiet(action) => Duration::ZERO,
            _ if light => TICK + TICK / 2,
            _ if enters(action) => TICK * 10,
            _ => TICK * 5,
        };
        let begun = Instant::now();
        // The first sign of an answer is cheap to see, and before that there is nothing to read.
        let eyes = self.crew.model.is_quick_to_see();
        let calm = self.crew.desktop.pictured().filter(|_| eyes && !light);
        while let Some((calm, _)) = calm.as_ref().filter(|_| begun.elapsed() < most * 2 / 5) {
            let now = self.crew.desktop.scene();
            if self.crew.cancel.is_cancelled() || now.is_none_or(|now| !now.same(calm)) {
                break;
            }
            std::thread::sleep(TICK / 12);
        }
        let mut halfway = false;
        loop {
            let pulse = self.crew.desktop.pulse();
            let last = begun.elapsed() >= most;
            let after = match light {
                true => self.crew.desktop.glance()?,
                false => self.crew.desktop.observe(false)?,
            };
            if self.policy.sensitive(&after) || self.crew.cancel.is_cancelled() {
                return Ok(None);
            }
            if before.elements.is_empty() || light {
                before.elements = after.elements.clone();
            }
            let changes = after.diff(&before);
            // A screen whose elements are almost empty cannot be judged from here.
            let blind = after.elements.len() < POOR_TREE;
            if !light {
                self.full = Some(after.clone());
                self.fresh = Some((after, Instant::now()));
            }
            if !changes.is_empty() {
                return Ok(Some(changes));
            }
            if blind && !light {
                return Ok(None);
            }
            if last {
                break;
            }
            // A full read is expensive. So it waits until there is a sign that the screen reacted,
            // and once in the middle for apps that never give a sign.
            loop {
                std::thread::sleep(TICK / 6);
                let gone = begun.elapsed();
                if gone >= most || self.crew.desktop.pulse() != pulse {
                    break;
                }
                if !halfway && gone >= most * 2 / 5 {
                    halfway = true;
                    break;
                }
            }
        }
        // A point in the image is usually used on a canvas, whose contents are not in the element
        // list.
        let on_list = matches!(action, Action::Click { .. } | Action::Menu { .. });
        Ok((on_list || enters(action)).then(Vec::new))
    }

    /// It may be clicked once more with the mouse if the first press had no effect. Anything that
    /// can send, delete, or toggle a state is never repeated.
    fn may_insist(&self, action: &Action, now: &Observation) -> bool {
        let Action::Click {
            id,
            how: Press::Left,
        } = action
        else {
            return false;
        };
        let Some(e) = now.element(*id).filter(|e| !e.label.is_empty()) else {
            return false;
        };
        let plain = [
            "AXButton",
            "AXLink",
            "AXCell",
            "AXRow",
            "AXImage",
            "AXTab",
            "AXMenuButton",
            "AXStaticText",
        ];
        let toggles = [
            "play",
            "pause",
            "putar",
            "jeda",
            "like",
            "suka",
            "follow",
            "ikuti",
            "mute",
            "bisu",
            "record",
            "rekam",
            "add",
            "tambah",
            "next",
            "previous",
            "berikutnya",
            "+",
            "-",
        ];
        let label = e.label.to_lowercase();
        plain.contains(&e.role.as_str())
            && !toggles.iter().any(|t| label.contains(t))
            && self.policy.any_risk(&e.label, now).is_none()
    }

    /// One action, with the screen rechecked right before it is touched.
    fn step(
        &mut self,
        planned: &Action,
        before: Option<&Observation>,
        follow_up: bool,
    ) -> Result<Result<Did, Next>, String> {
        // The model thinks for a few seconds, so recheck the screen before touching anything.
        let (mut now, found) = self.wait_for(planned, follow_up)?;
        // An incomplete read looks like the element disappeared, especially if the page has just
        // changed. Read again briefly before giving up.
        if let Some(b) = before.filter(|_| target(planned).is_some()) {
            for _ in 0..3 {
                let gone = b.bundle_id == now.bundle_id && b.again(&now, planned, false).is_none();
                if !gone || self.crew.cancel.is_cancelled() || self.policy.sensitive(&now) {
                    break;
                }
                std::thread::sleep(TICK * 2);
                now = self.crew.desktop.observe(false)?;
            }
        }
        if self.crew.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        // A number belongs to the screen the model saw. On this read it may already be another
        // button's, and the name is what the user is asked about.
        let seen = before.filter(|_| target(planned).is_some()).unwrap_or(&now);
        let mut action = match found {
            Ok(a) => a,
            // A sensitive screen is still checked below, so that the reason is clear.
            Err(_) if self.policy.sensitive(&now) => planned.clone(),
            Err(why) => {
                self.note(&format!("{}: NOT executed, {why}.", planned.describe(seen)));
                return Ok(Err(Next::Replan));
            }
        };
        // Without that click, the typing would land somewhere else.
        let aimless = matches!(
            action,
            Action::TypeText { id: None, .. } | Action::PressKey { .. }
        );
        if std::mem::take(&mut self.dud) && aimless {
            self.note(&format!(
                "{}: NOT executed, because the click before it had no effect.",
                action.describe(&now)
            ));
            return Ok(Err(Next::Replan));
        }
        // The window's name is on the screen the model saw, not in this read.
        let mut what = match (&action, &self.shown) {
            (Action::SwitchWindow { .. }, Some(s)) => action.describe(s),
            _ => action.describe(seen),
        };
        if let (Action::PressKey { keys, .. }, Some(t)) = (&action, &self.typed) {
            if normalize_keys(keys) == "return" {
                what = tr!(
                    "Tekan Enter buat “{t}” di {}",
                    "Press Enter for “{t}” in {}",
                    now.app
                );
            }
        }
        let sensitive = self.policy.sensitive(&now);
        if let Some(b) = before.filter(|_| !sensitive && !no_screen(&action)) {
            let loose = match &action {
                // A sequence may change focus and window, as long as the app stays the same.
                Action::TypeText { id: None, .. }
                | Action::PressKey { .. }
                | Action::Menu { .. }
                | Action::ScrollTo { .. }
                | Action::Scroll { .. } => follow_up,
                Action::TypeText { id: Some(_), .. } => target(planned).is_none(),
                _ => matches!(planned, Action::ClickText { .. }),
            };
            let same = match loose {
                true => (b.bundle_id == now.bundle_id).then(|| action.clone()),
                false => b.again(&now, &action, false),
            };
            let Some(same) = same else {
                self.note(&format!(
                    "{what}: NOT executed, the screen changed. Re-check it."
                ));
                return Ok(Err(Next::Replan));
            };
            action = same;
        }
        // The exact same action on the exact same screen. Going back and forth between two screens
        // counts too. What is custom-drawn cannot be detected as changed, so scrolling there is
        // left alone.
        let blind = now.elements.is_empty() || now.drawn.is_some();
        let scrolls = matches!(action, Action::Scroll { .. });
        let screen = match now.elements.is_empty() {
            true => self.full.as_ref().map_or(0, Observation::print) ^ now.print(),
            false => now.print(),
        };
        if !follow_up && !(blind && scrolls) {
            // Complete with the point and the number, because the names can be the same.
            let key = (screen, format!("{action:?}"));
            let (mut times, mut face) = self.tried.get(&key).copied().unwrap_or_default();
            times += 1;
            if times >= MAX_REPEATS {
                // The element list can stay the same even though the image keeps moving, for
                // example in a game. As long as the image changes, repeating is reasonable.
                let now = self.crew.desktop.face();
                if now != face {
                    times = times.min(MAX_REPEATS);
                }
                face = now;
            }
            self.tried.insert(key, (times, face));
            if times > MAX_REPEATS {
                let times = times - 1;
                self.note(&format!(
                    "{what}: NOT executed. You already did this {times} times on this exact \
                     screen. Try a different way, or call `done` and tell the user."
                ));
                return Ok(Err(Next::Replan));
            }
        }

        self.policy.mode = self.crew.ui.mode().unwrap_or(self.policy.mode);
        let mut verdict = self.policy.check(&action, &now);
        let passing = !matches!(verdict, Verdict::Block(_));
        if let (true, Some((x, y))) = (passing, point(&action)) {
            // A point in the image still has its button name checked, if the app is willing to
            // tell.
            let mut label = self.crew.desktop.label_at(x, y).unwrap_or_default();
            if label.trim().is_empty() && self.policy.mode != Mode::Full {
                label = self.crew.desktop.text_at(x, y).unwrap_or_default();
            }
            // Found by the words on it, so those are what the user is asked about.
            if let Action::ClickText { label: name, .. } = planned {
                if self.policy.risk(name, &now).is_some() {
                    label.clone_from(name);
                }
            }
            if let Some(why) = self.policy.risk(&label, &now) {
                what = tr!("Klik “{label}” di {}", "Click “{label}” in {}", now.app);
                verdict = Verdict::Confirm(why);
            }
        }
        match verdict {
            Verdict::Allow => {}
            Verdict::Block(why) => {
                self.crew
                    .ui
                    .step("blocked", &format!("{what}: {}", explain(why)));
                self.note(&match &action {
                    Action::Run { .. } => format!(
                        "{what}: BLOCKED, the script was not run ({why}). That part is never \
                         allowed. If the task does not need it, send the script again without it."
                    ),
                    // Not forbidden, only the wrong tool for it.
                    Action::OpenUrl { .. } if why == crate::policy::NO_WEB => format!(
                        "{what}: NOT executed, {why}. To get to an app or to its settings use \
                         `open_app`, and then the menus and buttons in it."
                    ),
                    _ => format!("{what}: BLOCKED by policy ({why}). Do not work around it."),
                });
                return Ok(Err(Next::Replan));
            }
            Verdict::Confirm(why) => {
                self.crew.desktop.show_target(&action);
                if let Action::Run { code, .. } = &action {
                    self.crew.ui.preview(code);
                }
                match self.crew.ui.confirm(&what, explain(why), self.crew.cancel) {
                    _ if self.crew.cancel.is_cancelled() => {
                        return Ok(Err(Next::End(Outcome::Stopped)))
                    }
                    Answer::Yes => self.refused = 0,
                    // One "no" means skip this one, not discard everything that has already run.
                    Answer::No => {
                        self.refused += 1;
                        if self.refused >= 2 || self.desk.plan.is_empty() {
                            return Ok(Err(Next::End(Outcome::Rejected)));
                        }
                        self.interrupted = true;
                        self.note(&format!(
                            "{what}: NOT executed, the user said no. Never try it again. Go on \
                             with the rest of the plan without it."
                        ));
                        return Ok(Err(Next::Replan));
                    }
                    Answer::Instead(said) => {
                        self.note(&format!(
                            "{what}: NOT executed, the user did not approve and said {said:?}"
                        ));
                        self.add(said);
                        return Ok(Err(Next::Replan));
                    }
                }
                let after = self.read(&action, true)?;
                // What can send or delete must be exactly the same as what was approved. Shortcuts
                // and points in the image have no name, so having the same app is enough.
                let loose = match &action {
                    Action::PressKey { keys, .. } => normalize_keys(keys) != "return",
                    a => point(a).is_some(),
                };
                let same = match loose {
                    true => (now.bundle_id == after.bundle_id).then(|| action.clone()),
                    false => now.again(&after, &action, true),
                };
                let blocked =
                    |a: &Action| matches!(self.policy.check(a, &after), Verdict::Block(_));
                let Some(same) = same.filter(|a| !blocked(a)) else {
                    self.note(&format!(
                        "{what}: NOT executed, the screen changed during confirmation."
                    ));
                    return Ok(Err(Next::Replan));
                };
                action = same;
            }
        }
        if self.crew.cancel.is_cancelled() {
            return Ok(Err(Next::End(Outcome::Stopped)));
        }
        self.crew.desktop.show_target(&action);
        self.crew.ui.step(action.kind(), &what);
        let runs = matches!(action, Action::Run { .. });
        if let Action::Run { code, .. } = &action {
            self.crew.ui.code(code);
        }

        // Someone working through images needs a new image after pressing a key or waiting, too.
        let eyed = self.shown.as_ref().is_some_and(|s| s.screenshot.is_some());
        if eyed && !self.since {
            self.settle_scene();
        }
        if point(&action).is_some() {
            self.touch = point(&action);
        }
        self.scrolled = matches!(action, Action::Scroll { .. })
            || self.scrolled && matches!(action, Action::Wait { .. });
        self.acted |= matches!(
            action,
            Action::ClickAt { .. }
                | Action::Drag { .. }
                | Action::PressKey { .. }
                | Action::Gesture { .. }
                | Action::Draw { .. }
                | Action::Reflex { .. }
        );
        let blind = matches!(
            action,
            Action::PressKey { .. } | Action::Wait { .. } | Action::Scroll { .. }
        );
        self.looks = 0;
        self.since = true;
        self.keyed |= matches!(action, Action::PressKey { .. })
            || matches!(&action, Action::Reflex { rule } if !rule.keys.is_empty() || !rule.arrows.is_empty())
            || matches!(&action, Action::Gesture { hands, .. } if hands.iter().any(|h| !h.keys.is_empty()));
        if point(&action).is_some()
            || eyed && blind
            || matches!(action, Action::Gesture { .. } | Action::Reflex { .. })
        {
            // The result of a click in the image can only be judged from the next image.
            self.want_shot = true;
            self.practice |= matches!(action, Action::Gesture { .. } | Action::Reflex { .. });
        }
        if let Action::WaitFor { text, gone } = &action {
            let ok = self.await_text(text, *gone, TICK * 80)?;
            let how = if ok { "it did" } else { "NOT within 10 s" };
            self.note(&format!("{what}: {how}"));
            return Ok(match ok {
                true => Ok(Did {
                    screen: None,
                    sure: true,
                }),
                false => Err(Next::Replan),
            });
        }
        self.past = match now.elements.is_empty() {
            true => self.full.clone(),
            false => Some(now.clone()),
        };
        let mut effect = match self.crew.desktop.perform(&action, self.crew.cancel) {
            Ok(e) => {
                if runs {
                    self.crew.ui.ran(if e.output.is_empty() {
                        &e.note
                    } else {
                        &e.output
                    });
                }
                e
            }
            Err(e) => {
                if runs {
                    self.crew.ui.ran(&e);
                }
                self.cook.spoil();
                self.note(&format!("{what}: FAILED ({e})"));
                return Ok(Err(Next::Replan));
            }
        };
        if matches!(action, Action::Draw { .. }) {
            self.drawn += 1;
            // A painter can go on forever. Every round costs the user time and money.
            if self.drawn >= 6 {
                effect.note += &format!(
                    ". That was drawing {} for this picture. If it is recognised at once, call \
                     `done` now. Only go on for something that is plainly wrong, and then fix all \
                     of it in one call",
                    self.drawn
                );
            }
        }
        self.checked = matches!(
            action,
            Action::WriteDocument { .. } | Action::WriteCells { .. }
        ) && effect.sure;
        if matches!(action, Action::WatchFile { .. }) {
            let after = effect.output.split_once(crate::media::FIX);
            self.flaws = after.map(|a| a.1.into()).unwrap_or_default();
        }
        if !effect.output.is_empty() {
            self.shown_text.clone_from(&effect.output);
            let output = self.frame.tell(&effect.output);
            self.pages.push(format!("== output of {what} ==\n{output}"));
            self.moved = true;
        }
        if let Some(p) = effect.picture.take() {
            let about = std::mem::take(&mut effect.about);
            self.sheet = Some((
                p,
                if about.is_empty() {
                    what.clone()
                } else {
                    about
                },
            ));
        }
        if matches!(action, Action::GiveFiles { .. }) {
            self.want_shot = true;
        }
        if matches!(action, Action::Run { .. }) {
            // The code running does not mean the result matches. Look first.
            self.want_shot = true;
        }
        self.typed = match &action {
            Action::TypeText { text, .. } => Some(text.clone()),
            _ => None,
        };
        self.cook.add(&action, &now);
        let secret = now.focus.as_ref().is_some_and(|f| f.secure);
        if let Some(m) = made(&action).filter(|_| !secret) {
            if self.made.last() != Some(&m) {
                self.made.push(m);
            }
        }
        let solid = effect.sure
            && match &action {
                Action::WriteDocument { .. } | Action::WriteCells { .. } | Action::Run { .. } => {
                    true
                }
                Action::ReadDocument { .. }
                | Action::ReadCells { .. }
                | Action::WatchFile { .. } => self.is_news(&effect.output),
                Action::GiveFiles { .. } => true,
                Action::TypeText { text, .. } => self.is_news(text),
                Action::SetValue { .. } => self.is_news(&what),
                _ => false,
            };
        self.walked += 1;
        self.all_steps += 1;
        self.solid |= solid;
        let sure = self.judge(&action, &now, &what, effect)?;
        // A click that changes nothing is not progress.
        self.moved |= !self.dud;
        Ok(Ok(Did {
            screen: (!no_screen(&action)).then_some(now),
            sure,
        }))
    }

    /// Record what really happened. `true` if the success is certain.
    fn judge(
        &mut self,
        action: &Action,
        now: &Observation,
        what: &str,
        effect: Effect,
    ) -> Result<bool, String> {
        let said = |note: &str| match note.is_empty() {
            true => String::new(),
            false => format!(", {note}"),
        };
        // Without the numbers, the model does not remember which one was already tried.
        let what = &format!("{what}{}", numbers(action));
        if !leaves_a_mark(action) {
            let doubt = match effect.sure {
                true => "",
                false => ", check it on screen",
            };
            self.note(&format!("{what}: executed{}{doubt}", said(&effect.note)));
            return Ok(effect.sure);
        }
        // A click in an input field only moves the text cursor.
        let field = match action {
            Action::Click { id, .. } => now.element(*id).is_some_and(|e| is_text_input(&e.role)),
            _ => false,
        };
        // What a step in the picture or a key did is seen in the next picture.
        let eyes = self.crew.model.is_quick_to_see();
        let plain = matches!(action, Action::Click { .. } | Action::Menu { .. });
        if eyes && !plain {
            self.note(&head_of(what, "", &effect.note));
            return Ok(matches!(action, Action::PressKey { .. }) && !enters(action));
        }
        let mut changes = match field {
            true => None,
            false => self.react(action, now)?,
        };
        let mut how = "";
        if changes.as_ref().is_some_and(Vec::is_empty)
            && self.may_insist(action, now)
            && self.crew.desktop.insist(action, self.crew.cancel)?
        {
            how = " with the mouse, after a plain press did nothing";
            changes = self.react(action, now)?;
        }
        let head = head_of(what, how, &effect.note);
        match changes {
            Some(c) if c.is_empty() => {
                self.cook.spoil();
                self.dud = matches!(action, Action::Click { .. });
                self.note(&format!("{head}, but NOTHING changed on screen"));
                Ok(false)
            }
            Some(c) => {
                let c: String = c.join("; ").chars().take(320).collect();
                let only = c.starts_with("focus is now on") && !c.contains("; ");
                let extra = if only {
                    ", and nothing else changed"
                } else {
                    ""
                };
                self.note(&format!("{head}. Result: {c}{extra}"));
                // A click and Enter are only proven if the result is really what was intended.
                Ok(matches!(action, Action::PressKey { .. }) && !enters(action))
            }
            None if field => {
                self.note(&head);
                Ok(false)
            }
            None => {
                self.note(&format!("{head}, check the result on screen"));
                Ok(quiet(action))
            }
        }
    }
}

fn head_of(what: &str, how: &str, note: &str) -> String {
    match note.is_empty() {
        true => format!("{what}: executed{how}"),
        false => format!("{what}: executed{how}, {note}"),
    }
}

/// The screen to show to the model, plus whether its content is hidden because it is sensitive.
pub fn look(
    desktop: &dyn Desktop,
    policy: &Policy,
    model: &dyn Model,
    want_shot: bool,
    wide: Wide,
) -> Result<(Observation, bool), String> {
    let (sees, eyes) = (model.sees(), model.is_quick_to_see());
    desktop.give_eyes(eyes);
    // The screenshot is only taken after the screen is confirmed not to be a sensitive one.
    let mut obs = desktop.observe_if_moved()?;
    let mut sensitive = policy.sensitive(&obs);
    let poor = || obs.elements.len() < POOR_TREE || obs.drawn.is_some();
    if !sensitive && sees && !obs.veiled && (eyes || want_shot || poor()) {
        desktop.photograph(&mut obs)?;
        sensitive = policy.sensitive(&obs);
    }
    if sensitive {
        obs = Observation {
            app: obs.app,
            bundle_id: obs.bundle_id,
            ..Default::default()
        };
    } else {
        obs.around = surroundings(desktop, policy);
        let more = wide == Wide::Yes || wide == Wide::IfMore && obs.around.has_more();
        if sees && more && !obs.veiled {
            obs.sights = sights(desktop, policy, &obs.around);
        }
    }
    Ok((obs, sensitive))
}

/// An app being opened or closed can make the screen fail to be read for a moment. The task must
/// not stop just because of that.
fn look_patiently(c: &Crew, shot: bool, wide: Wide) -> Result<(Observation, bool), String> {
    let wide = match wide {
        Wide::IfMore if !c.model.is_quick_to_see() => Wide::No,
        w => w,
    };
    let mut last = String::new();
    for wait in [0, 150, 400, 900, 1800] {
        std::thread::sleep(Duration::from_millis(wait));
        if c.cancel.is_cancelled() {
            break;
        }
        match look(c.desktop, c.policy, c.model, shot, wide) {
            Ok(o) => return Ok(o),
            Err(e) => last = e,
        }
    }
    Err(last)
}

fn surroundings(desktop: &dyn Desktop, policy: &Policy) -> Around {
    let mut around = desktop.around();
    policy.hide_private(&mut around);
    around
}

/// All the screens at once, without anything that may not be read.
fn sights(desktop: &dyn Desktop, policy: &Policy, around: &Around) -> Vec<Sight> {
    let known: Vec<usize> = around.windows.iter().map(|w| w.id).collect();
    desktop.sights(&known, &|app, bundle| policy.is_private(app, bundle, None))
}

/// Does not depend on what is currently on the screen.
fn no_screen(a: &Action) -> bool {
    matches!(
        a,
        Action::OpenApp { .. }
            | Action::OpenUrl { .. }
            | Action::SwitchWindow { .. }
            | Action::Volume { .. }
            | Action::Wait { .. }
            | Action::WaitFor { .. }
            | Action::Write { id: None, .. }
            | Action::Joki { .. }
            | Action::Run { .. }
            | Action::WatchFile { .. }
            | Action::Erase {}
    )
}

/// What the user will ask about again later: "send that", "open the file from earlier".
fn made(a: &Action) -> Option<String> {
    Some(match a {
        Action::Write { text, title, .. } => format!("note: {} {text}", title.trim()),
        Action::TypeText { text, .. } if text.chars().count() >= 12 => format!("typed: {text}"),
        Action::OpenUrl { url } => format!("opened {url}"),
        Action::GiveFiles { paths, .. } => format!("files: {}", paths.join(", ")),
        Action::WatchFile { path, .. } => format!("file: {path}"),
        Action::Run {
            why, folder, app, ..
        } if !why.trim().is_empty() => match folder.trim() {
            "" => format!("code in {app}: {why}"),
            f => format!("code in {app}, folder {f}: {why}"),
        },
        Action::WriteDocument { edits, .. } if !edits.is_empty() => {
            let all: Vec<&str> = edits.iter().map(|e| e.text.as_str()).collect();
            format!("wrote in the document: {}", all.join(" "))
        }
        _ => return None,
    })
}

/// Pressing Enter, whether through the key or through a newline at the end of the text.
fn enters(a: &Action) -> bool {
    match a {
        Action::PressKey { keys, .. } => normalize_keys(keys) == "return",
        Action::TypeText { text, .. } => text.ends_with('\n'),
        _ => false,
    }
}

/// The result is only visible from the screen. Other actions check their result themselves when
/// run.
fn leaves_a_mark(a: &Action) -> bool {
    enters(a)
        || matches!(
            a,
            Action::Click { .. }
                | Action::ClickAt { .. }
                | Action::Drag { .. }
                | Action::Gesture { .. }
                | Action::Draw { .. }
                | Action::Reflex { .. }
                | Action::Menu { .. }
                | Action::PressKey { .. }
        )
}

/// A shortcut that really changes nothing on the screen.
fn quiet(a: &Action) -> bool {
    match a {
        Action::PressKey { keys, .. } => {
            ["cmd+c", "cmd+a", "escape"].contains(&normalize_keys(keys).as_str())
        }
        _ => false,
    }
}

/// The number of the element this action touches.
fn target(a: &Action) -> Option<usize> {
    match a {
        Action::Click { id, .. }
        | Action::Hover { id }
        | Action::SetValue { id, .. }
        | Action::Mark { id, .. } => Some(*id),
        Action::TypeText { id, .. } | Action::Scroll { id, .. } => *id,
        _ => None,
    }
}

fn point(a: &Action) -> Option<(f64, f64)> {
    match a {
        Action::ClickAt { x, y, .. }
        | Action::HoverAt { x, y }
        | Action::Drag { x2: x, y2: y, .. } => Some((*x, *y)),
        Action::Gesture { hands, .. } => {
            let p = hands.iter().find_map(|h| h.path.last())?;
            Some((p[0], p[1]))
        }
        Action::Draw { drawing } => {
            let [x1, y1, x2, y2] = drawing.canvas;
            Some(((x1 + x2) / 2.0, (y1 + y2) / 2.0))
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::types::Element;
    use std::cell::{Cell, RefCell};

    struct Fake {
        screens: RefCell<Vec<Observation>>, // the last one used keeps being used
        replies: RefCell<Vec<Vec<Action>>>,
        asked: Cell<u32>,
        fail: bool,
        performed: RefCell<Vec<Action>>,
        approve: bool,
        confirms: Cell<u32>,
        shots: Cell<u32>,
        cancel_on_confirm: bool,
        says: RefCell<Vec<(u32, String)>>,
        instead: Option<String>,
        seen: RefCell<Vec<(Vec<String>, Vec<String>)>>,
        history: RefCell<Vec<String>>,
        insisted: Cell<u32>,
        recipes: RefCell<Vec<crate::recipe::Recipe>>,
        desks: RefCell<Vec<Desk>>,
        readings: RefCell<Vec<String>>,
        scenes: RefCell<Vec<Picture>>, // the last one used keeps being used
        compared: RefCell<Vec<Option<String>>>,
        told: RefCell<Vec<String>>, // what the user reads, in the island and in the question
        around: Around,
        known: RefCell<Vec<usize>>, // the windows that may be in a picture of the whole screen
        wide: RefCell<Vec<usize>>,  // how many whole screens came with each request
        eyes: Cell<bool>,           // it sees the window at every step
        heard: RefCell<Vec<(Place, Vec<String>)>>, // where each request belongs, and what is new
        reads: RefCell<String>, // how it was read: ahead, if moved, or just a glance. Empty: not noted
    }
    impl Book for Fake {
        fn find(&self, goal: &str) -> Option<crate::recipe::Recipe> {
            let goal = crate::recipe::plain(goal);
            self.recipes
                .borrow()
                .iter()
                .find(|r| r.goal == goal)
                .cloned()
        }
        fn save(&self, r: crate::recipe::Recipe) {
            self.recipes.borrow_mut().push(r);
        }
        fn failed(&self, _: &str) {
            self.recipes.borrow_mut().clear();
        }
    }
    impl Fake {
        fn note_read(&self, how: char) -> bool {
            let mut all = self.reads.borrow_mut();
            let notes = !all.is_empty();
            if notes {
                all.push(how);
            }
            notes
        }
    }
    impl Desktop for Fake {
        fn observe(&self, shot: bool) -> Result<Observation, String> {
            if shot {
                self.shots.set(self.shots.get() + 1);
            }
            let mut s = self.screens.borrow_mut();
            let mut o = if s.len() > 1 {
                s.remove(0)
            } else {
                s[0].clone()
            };
            if shot && !self.scenes.borrow().is_empty() {
                o.screenshot = Some("QUJD".into());
            }
            Ok(o)
        }
        fn observe_if_moved(&self) -> Result<Observation, String> {
            self.note_read('m');
            self.observe(false)
        }
        fn read_ahead(&self) {
            self.note_read('a');
        }
        fn glance(&self) -> Result<Observation, String> {
            match self.note_read('g') {
                true => Ok(Observation {
                    elements: vec![],
                    ..self.screens.borrow()[0].clone()
                }),
                false => self.observe(false),
            }
        }
        fn photograph(&self, seen: &mut Observation) -> Result<(), String> {
            self.shots.set(self.shots.get() + 1);
            if !self.scenes.borrow().is_empty() {
                seen.screenshot = Some("QUJD".into());
            }
            Ok(())
        }
        fn find_drawn(&self, text: &str) -> Option<(f64, f64)> {
            ["Modeling", "Send message"]
                .contains(&text)
                .then_some((400.0, 30.0))
        }
        fn around(&self) -> Around {
            self.around.clone()
        }
        fn sights(&self, known: &[usize], private: &dyn Fn(&str, &str) -> bool) -> Vec<Sight> {
            assert!(
                private("Bitwarden", "com.bitwarden.desktop")
                    && !private("Safari", "com.apple.Safari")
            );
            *self.known.borrow_mut() = known.to_vec();
            let one = |screen| Sight {
                screen,
                picture: "V0lERQ==".into(),
            };
            (1..=self.around.screens.len()).map(one).collect()
        }
        fn scene(&self) -> Option<Picture> {
            let mut s = self.scenes.borrow_mut();
            match s.len() {
                0 => None,
                1 => s.first().cloned(),
                _ => Some(s.remove(0)),
            }
        }
        fn perform(&self, a: &Action, _: &Cancel) -> Result<Effect, String> {
            if self.fail {
                return Err("none".into());
            }
            self.performed.borrow_mut().push(a.clone());
            let mut e = Effect::sure("");
            if let Action::WatchFile { path, .. } = a {
                // The second watching is already clean.
                let again = self.performed.borrow().iter().filter(|p| *p == a).count() > 1;
                e.output = match again {
                    true => format!("{path}, 14 seconds"),
                    false => format!("{path}\n{}\n- flashes: 9.00-9.07", crate::media::FIX),
                };
            }
            Ok(e)
        }
        fn insist(&self, _: &Action, _: &Cancel) -> Result<bool, String> {
            self.insisted.set(self.insisted.get() + 1);
            Ok(true)
        }
    }
    impl Model for Fake {
        fn is_quick_to_see(&self) -> bool {
            self.eyes.get()
        }
        fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
            self.asked.set(self.asked.get() + 1);
            self.seen
                .borrow_mut()
                .push((p.added.to_vec(), p.earlier.to_vec()));
            *self.history.borrow_mut() = p.history.to_vec();
            self.desks.borrow_mut().push(p.desk.clone());
            self.readings.borrow_mut().extend(p.obs.reading.clone());
            self.compared.borrow_mut().push(p.obs.compared.clone());
            self.wide.borrow_mut().push(p.obs.sights.len());
            self.heard.borrow_mut().push((p.place, p.news.to_vec()));
            let blank = p.obs.elements.is_empty() && p.obs.screenshot.is_none();
            assert!(!p.sensitive || blank && p.obs.sights.is_empty());
            let mut r = self.replies.borrow_mut();
            let plan = if r.is_empty() { vec![] } else { r.remove(0) };
            Box::new(plan.into_iter().map(Ok))
        }
    }
    impl Ui for Fake {
        fn step(&self, _: &str, text: &str) {
            self.told.borrow_mut().push(text.into());
        }
        fn heard(&self) -> Option<String> {
            let mut s = self.says.borrow_mut();
            let due = s
                .first()
                .is_some_and(|(after, _)| self.asked.get() >= *after);
            due.then(|| s.remove(0).1)
        }
        fn confirm(&self, what: &str, _: &str, c: &Cancel) -> Answer {
            self.told.borrow_mut().push(what.into());
            self.confirms.set(self.confirms.get() + 1);
            if self.cancel_on_confirm {
                c.cancel();
            }
            match &self.instead {
                Some(t) => Answer::Instead(t.clone()),
                None if self.approve => Answer::Yes,
                None => Answer::No,
            }
        }
        fn ask(&self, q: &str, _: &[String], _: &Cancel) -> Option<String> {
            // Nobody is there when Joki gets stuck.
            (!q.contains("mentok")).then(|| "biru".into())
        }
    }

    fn screen(label: &str) -> Observation {
        let el = |id, l: &str| Element {
            id,
            role: "AXButton".into(),
            label: l.into(),
            ..Default::default()
        };
        let mut elements = vec![el(0, label)];
        elements.extend((1..10).map(|i| el(i, "Tab")));
        Observation {
            bundle_id: "x".into(),
            elements,
            ..Default::default()
        }
    }
    fn fake(screens: Vec<Observation>, replies: Vec<Action>, approve: bool) -> Fake {
        batches(
            screens,
            replies.into_iter().map(|a| vec![a]).collect(),
            approve,
        )
    }
    fn batches(screens: Vec<Observation>, replies: Vec<Vec<Action>>, approve: bool) -> Fake {
        Fake {
            screens: RefCell::new(screens),
            replies: RefCell::new(replies),
            asked: Cell::new(0),
            fail: false,
            performed: Default::default(),
            approve,
            confirms: Cell::new(0),
            shots: Cell::new(0),
            cancel_on_confirm: false,
            says: Default::default(),
            instead: None,
            seen: Default::default(),
            history: Default::default(),
            insisted: Cell::new(0),
            recipes: Default::default(),
            desks: Default::default(),
            readings: Default::default(),
            scenes: Default::default(),
            compared: Default::default(),
            told: Default::default(),
            around: Default::default(),
            known: Default::default(),
            wide: Default::default(),
            eyes: Cell::new(false),
            heard: Default::default(),
            reads: RefCell::default(),
        }
    }

    fn picture(v: u8) -> Picture {
        Picture {
            w: 80,
            h: 50,
            gray: vec![v; 4000],
        }
    }

    /// The image is already there, so asking again means waiting for the screen to change, not
    /// asking repeatedly.
    #[test]
    fn asking_for_the_same_picture_waits_and_says_so() {
        let look = Action::Look {
            window: None,
            all: false,
            area: None,
        };
        let f = fake(
            vec![screen("Main")],
            vec![look.clone(), look.clone(), look],
            true,
        );
        f.scenes.borrow_mut().push(picture(90));
        talk(&f, "main game", &mut Memory::default());
        let h = f.history.borrow().join("\n");
        assert_eq!(h.matches("still the same").count(), 2, "{h}");
        assert!(!h.contains("requested"), "{h}");
        let seen = f.compared.borrow();
        assert_eq!(seen[0], None);
        assert!(seen[2].as_ref().unwrap().contains("NOTHING in it changed"));
    }

    #[test]
    fn losing_is_not_the_end_when_the_user_wants_a_win() {
        assert!(lost(
            "mainin basket, usahain menang",
            "Selesai, tapi kalah 0-5."
        ));
        assert!(lost("play until you win", "I lost 2 to 5."));
        assert!(!lost("mainin basket", "Kalah 0-5."));
        assert!(!lost("usahain menang", "Menang 5-3, sempat kalah sekali."));
        let done = |s: &str| Action::Done {
            summary: s.into(),
            expect: String::new(),
        };
        let f = fake(
            vec![screen("Main")],
            vec![done("Kalah 1-5."), done("Menang 5-2!")],
            true,
        );
        let end = talk(&f, "mainin basket sampai menang", &mut Memory::default());
        assert_eq!(end, Outcome::Done("Menang 5-2!".into()));
    }

    /// An edit that is measured as still flickering must not be declared finished.
    #[test]
    fn a_measured_flaw_stops_done_once() {
        let mut editor = screen("Export");
        editor.bundle_id = "com.lemon.lvoverseas".into();
        editor.app = "CapCut".into();
        let watch = Action::WatchFile {
            path: "~/Desktop/promo.mov".into(),
            from: None,
            to: None,
        };
        let done = || Action::Done {
            summary: "Beres".into(),
            expect: String::new(),
        };
        let f = fake(
            vec![editor],
            vec![watch.clone(), done(), watch, done()],
            true,
        );
        let end = talk(&f, "editin video promo", &mut Memory::default());
        assert_eq!(end, Outcome::Done("Beres".into()));
        assert_eq!(f.asked.get(), 4);
        let h = f.history.borrow().join("\n");
        assert!(
            h.contains("NOT accepted yet. Measured") && h.contains("9.00-9.07"),
            "{h}"
        );
    }

    /// The ad changes by itself while the model is thinking. The click has no effect, and that must
    /// be noticed.
    #[test]
    fn an_advert_does_not_hide_a_step_that_did_nothing() {
        let look = Action::Look {
            window: None,
            all: false,
            area: None,
        };
        let click = |x: f64| Action::ClickAt {
            x,
            y: 300.0,
            how: Press::Left,
        };
        let f = fake(
            vec![screen("Main")],
            vec![look, click(200.0), click(300.0)],
            true,
        );
        let ad = |v: u8| {
            let mut p = picture(90);
            p.gray[3440..].fill(v);
            p
        };
        let mut ball = ad(60);
        for y in 10..20 {
            ball.gray[y * 80 + 20..y * 80 + 30].fill(250);
        }
        f.scenes
            .borrow_mut()
            .extend([ad(20), ad(140), ad(220), ad(20), ball]);
        talk(&f, "mainin biliar", &mut Memory::default());
        let seen = f.compared.borrow();
        let first = seen[2].as_ref().unwrap();
        assert!(
            first.contains("such as an advert. So that step did not count"),
            "{first}"
        );
        let second = seen[3].as_ref().unwrap();
        assert!(
            second.contains("what changed is at 250,160 to 400,400"),
            "{second}"
        );
        assert!(!second.contains("y 840"), "{second}");
    }

    /// A game that stopped long ago is only noticed if the images are compared.
    #[test]
    fn keys_that_change_nothing_are_noticed() {
        let look = Action::Look {
            window: None,
            all: false,
            area: None,
        };
        let jump = |keys: &str| Action::PressKey {
            keys: keys.into(),
            times: None,
        };
        let f = fake(
            vec![screen("Main")],
            vec![look, jump("w"), jump("w"), jump("d")],
            true,
        );
        let mut last = picture(90);
        last.gray[..2000].fill(10);
        // The images are taken when the model looks, right before acting, and afterwards. The first
        // has no effect, the second moves, the third is only the ad.
        let mut ad = last.clone();
        ad.gray[3200..].fill(200);
        let same = || picture(90);
        f.scenes
            .borrow_mut()
            .extend([same(), same(), same(), same(), last.clone(), last, ad]);
        talk(&f, "main game", &mut Memory::default());
        let seen = f.compared.borrow();
        assert!(seen[2]
            .as_ref()
            .unwrap()
            .contains("Your keys did not get there"));
        let moved = seen[3].as_ref().unwrap();
        assert!(moved.contains("changed is at 0,0 to 1000,"), "{moved}");
        assert!(!moved.contains("our keys"), "{moved}");
        // Only the ad changed, the game stays still.
        let still = seen[4].as_ref().unwrap();
        assert!(still.contains("no longer reach it"), "{still}");
        let h = f.history.borrow().join("\n");
        assert!(
            h.contains("(picture after that: NOTHING in it changed. Your keys"),
            "{h}"
        );
    }
    fn talk(f: &Fake, goal: &str, memory: &mut Memory) -> Outcome {
        let crew = Crew {
            max_steps: 5,
            policy: &Policy::default(),
            desktop: f,
            model: f,
            ui: f,
            cancel: &Cancel::default(),
            book: f,
        };
        run(goal, &crew, memory, None)
    }
    fn go(f: &Fake) -> Outcome {
        talk(f, "tes", &mut Memory::default())
    }
    const CLICK: Action = Action::Click {
        id: 0,
        how: crate::types::Press::Left,
    };
    fn done() -> Action {
        Action::Done {
            summary: "beres".into(),
            expect: String::new(),
        }
    }

    #[test]
    fn giving_up_too_early_is_sent_back() {
        let end = |s: &str| Action::Done {
            summary: s.into(),
            expect: String::new(),
        };
        let lost = "Papannya cuma gambar, jadi nggak bisa.";
        // Pushed twice, after that it is trusted.
        let f = fake(
            vec![screen("Inbox")],
            vec![end(lost), end(lost), end(lost)],
            false,
        );
        assert_eq!(go(&f), Outcome::Done(lost.into()));
        assert_eq!(f.asked.get(), 3);
        // If it turns out it can, then it is finished.
        let f = fake(vec![screen("Inbox")], vec![end(lost), CLICK, done()], false);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.performed.borrow().len(), 1);
        assert!(gives_up("Couldn’t open it") && !gives_up("Udah beres, 3 file"));
    }

    #[test]
    fn safe_action_runs_without_confirmation() {
        let f = fake(vec![screen("Inbox")], vec![CLICK, done()], false);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(
            (f.performed.borrow().len(), f.confirms.get(), f.shots.get()),
            (1, 0, 0)
        );
    }

    #[test]
    fn risky_action_needs_approval() {
        let f = fake(vec![screen("Kirim")], vec![CLICK, done()], false);
        assert_eq!(go(&f), Outcome::Rejected);
        assert!(f.performed.borrow().is_empty());

        let f = fake(vec![screen("Kirim")], vec![CLICK, done()], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (1, 1));
    }

    #[test]
    fn changed_screen_is_never_clicked() {
        // Changes while the model is thinking.
        let f = fake(
            vec![screen("Inbox"), screen("Hapus")],
            vec![CLICK, done()],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        // Changes while waiting for confirmation.
        let f = fake(
            vec![screen("Kirim"), screen("Kirim"), screen("Hapus")],
            vec![CLICK, done()],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
    }

    #[test]
    fn sensitive_screen_is_hidden_and_untouched() {
        let mut s = screen("Inbox");
        s.bundle_id = "com.bitwarden.desktop".into();
        let f = fake(
            vec![s],
            vec![
                CLICK,
                Action::Look {
                    window: None,
                    all: false,
                    area: None,
                },
                done(),
            ],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        assert_eq!(f.shots.get(), 0);
    }

    fn typing(text: &str) -> Action {
        Action::TypeText {
            text: text.into(),
            id: None,
            replace: false,
            into: String::new(),
        }
    }
    fn at(label: &str, focus: Option<&str>) -> Observation {
        let mut s = screen(label);
        s.focus = focus.map(|l| crate::types::Focus {
            role: "AXTextArea".into(),
            label: l.into(),
            ..Default::default()
        });
        s
    }

    #[test]
    fn one_reply_can_do_many_things() {
        // The field only becomes active after the button is clicked, and the second button appears
        // later.
        let f = batches(
            vec![
                at("Baru", None),
                at("Baru", None),
                at("x", None),
                at("x", Some("Isi")),
                at("x", Some("Isi")),
                at("Simpan", Some("Isi")),
            ],
            vec![
                vec![
                    CLICK,
                    typing("halo"),
                    Action::ClickText {
                        label: "simpan".into(),
                        how: Default::default(),
                    },
                ],
                vec![done()],
            ],
            false,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [CLICK, typing("halo"), CLICK]);
        assert_eq!((f.asked.get(), f.confirms.get()), (2, 0));
    }

    #[test]
    fn a_batch_stops_when_another_app_steps_in() {
        let mut other = at("x", Some("Chat"));
        other.bundle_id = "lain".into();
        let f = batches(
            vec![at("Baru", None), at("Baru", None), other],
            vec![vec![CLICK, typing("rahasia")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [CLICK]);
    }

    #[test]
    fn done_after_an_action_needs_another_look() {
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![CLICK, done()], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 2);
        let f = batches(
            vec![at("Baru", Some("Isi"))],
            vec![vec![typing("halo"), done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 1);
        let open = Action::OpenApp {
            name: "Notes".into(),
        };
        let f = batches(vec![screen("Inbox")], vec![vec![open, done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 1);
    }

    #[test]
    fn a_promised_result_is_checked_without_asking_again() {
        let sure = |text: &str| Action::Done {
            summary: "terkirim".into(),
            expect: text.into(),
        };
        let f = batches(
            vec![
                screen("Inbox"),
                screen("Inbox"),
                screen("Inbox"),
                screen("Pesan terkirim"),
            ],
            vec![vec![CLICK, sure("terkirim")]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("terkirim".into()));
        assert_eq!(f.asked.get(), 1);
        // Does not appear, so the model has to look for itself.
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![CLICK, sure("terkirim")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 2);
    }

    #[test]
    fn the_model_hears_what_changed() {
        let mut after = screen("Inbox");
        after.elements.push(Element {
            id: 10,
            label: "Balasan baru".into(),
            ..Default::default()
        });
        assert_eq!(
            after.since(&screen("Inbox")),
            ["appeared: \"Balasan baru\""]
        );
        assert_eq!(
            screen("Inbox").since(&screen("Inbox")),
            ["nothing visible changed"]
        );
    }

    #[test]
    fn risky_steps_inside_a_batch_still_ask() {
        let f = batches(
            vec![screen("Kirim")],
            vec![vec![Action::ClickText {
                label: "Kirim".into(),
                how: Default::default(),
            }]],
            false,
        );
        assert_eq!(go(&f), Outcome::Rejected);
        assert!(f.performed.borrow().is_empty());
    }

    fn keys(k: &str) -> Action {
        Action::PressKey {
            keys: k.into(),
            times: None,
        }
    }

    #[test]
    fn an_approved_shortcut_runs_even_if_the_page_moves() {
        // The title and focus change when the user clicks "Ya".
        let page = |title: &str, focus: Option<&str>| {
            let mut s = at("Kanvas", focus);
            s.window = title.into();
            s
        };
        let odd = keys("cmd+shift+q");
        let f = batches(
            vec![
                page("Gambar", None),
                page("Gambar", None),
                page("Gambar - diedit", Some("x")),
            ],
            vec![vec![odd.clone()], vec![odd.clone()], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (2, 2));
    }

    #[test]
    fn a_button_that_moved_is_still_the_same_button() {
        let mut later = screen("Pesan baru");
        later.elements.push(Element {
            id: 10,
            role: "AXButton".into(),
            label: "Kirim".into(),
            ..Default::default()
        });
        let f = batches(
            vec![screen("Kirim"), screen("Kirim"), later],
            vec![vec![CLICK], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        let moved = Action::Click {
            id: 10,
            how: Default::default(),
        };
        assert_eq!(*f.performed.borrow(), [moved]);
        assert_eq!(f.confirms.get(), 1);
    }

    #[test]
    fn the_user_is_asked_about_the_button_that_will_be_clicked() {
        // The list shifted while the model was thinking, so its number now belongs to another button.
        let shifted = with(screen("Pesan baru"), &[("Kirim", [0, 0, 9, 9])]);
        let f = batches(
            vec![screen("Kirim"), shifted],
            vec![vec![CLICK], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        let told = f.told.borrow();
        assert_eq!(f.confirms.get(), 1);
        assert!(told.iter().all(|t| t.contains("Kirim")), "{told:?}");
    }

    #[test]
    fn repeating_without_any_effect_stops() {
        let f = batches(vec![screen("Inbox")], vec![vec![CLICK]; 4], true);
        assert!(matches!(go(&f), Outcome::Failed(_)));
        assert_eq!(f.performed.borrow().len(), 2);
    }

    fn click_text(label: &str) -> Action {
        Action::ClickText {
            label: label.into(),
            how: Default::default(),
        }
    }
    fn with(mut s: Observation, more: &[(&str, [i32; 4])]) -> Observation {
        for (label, at) in more {
            s.elements.push(Element {
                id: s.elements.len(),
                role: "AXButton".into(),
                label: (*label).into(),
                at: Some(*at),
                ..Default::default()
            });
        }
        s
    }

    #[test]
    fn old_ids_die_when_another_app_is_opened() {
        let open = Action::OpenApp {
            name: "Notes".into(),
        };
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![open.clone(), CLICK], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [open.clone()]);
        // The app that was opened becomes the new reference. If another app barges in, stop.
        let app = |id: &str| {
            let mut s = at("Isi", Some("Isi"));
            s.bundle_id = id.into();
            s
        };
        let f = batches(
            vec![app("x"), app("notes"), app("notes"), app("lain")],
            vec![
                vec![open.clone(), keys("cmd+n"), typing("halo")],
                vec![done()],
            ],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [open, keys("cmd+n")]);
    }

    #[test]
    fn a_name_must_point_at_one_thing() {
        // "OK" is not part of "Bookmarks", so it is waited for until it appears.
        let f = batches(
            vec![
                screen("Bookmarks"),
                screen("Bookmarks"),
                screen("Buka"),
                screen("OK"),
            ],
            vec![vec![CLICK, click_text("OK")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.performed.borrow().len(), 2);
        // Two identical buttons: not guessed, the model is told the difference.
        let two = with(
            screen("Kotak"),
            &[
                ("Rani", [0, 0, 80, 20]),
                ("Arsip", [300, 0, 60, 20]),
                ("Bagas", [0, 200, 80, 20]),
                ("Arsip", [300, 200, 60, 20]),
            ],
        );
        let f = batches(
            vec![two],
            vec![vec![click_text("Arsip")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        let told = f.history.borrow().join("\n");
        assert!(
            told.contains("[11] near \"Rani\"") && told.contains("[13] near \"Bagas\""),
            "{told}"
        );
    }

    #[test]
    fn a_click_without_effect_is_noticed() {
        // Nothing changed, so the typing must not land in another field.
        let same = at("Arsip", Some("Cari"));
        let f = batches(
            vec![same],
            vec![vec![CLICK, typing("rahasia")], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(*f.performed.borrow(), [CLICK]);
        assert_eq!(f.insisted.get(), 1, "retried once with the mouse");
        assert!(f.history.borrow()[0].contains("NOTHING changed"));
        // Anything that can send is never repeated.
        let f = batches(vec![screen("Kirim")], vec![vec![CLICK], vec![done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.insisted.get()), (1, 0));
    }

    #[test]
    fn a_weak_model_is_told_what_went_wrong() {
        // A number that does not exist is not "the screen changed".
        let odd = Action::Click {
            id: 312,
            how: Press::Left,
        };
        let f = batches(vec![screen("Inbox")], vec![vec![odd], vec![done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.history.borrow()[0].contains("there is no element 312"));
        // The field name is enough, the number is found automatically.
        let mut form = screen("Kirim");
        form.elements.push(Element {
            id: 10,
            role: "AXTextField".into(),
            label: "Nama".into(),
            ..Default::default()
        });
        let named = Action::TypeText {
            text: "Rani".into(),
            replace: false,
            id: None,
            into: "nama".into(),
        };
        let f = batches(vec![form], vec![vec![named], vec![done()]], true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(matches!(
            f.performed.borrow()[0],
            Action::TypeText { id: Some(10), .. }
        ));
    }

    #[test]
    fn work_that_succeeded_is_repeated_without_the_model() {
        // On every click, the screen changes.
        let screens = || {
            let mut all = vec![];
            for l in ["Baru", "Baru", "Isi", "Isi"] {
                all.push(screen(l));
            }
            all
        };
        let f = batches(screens(), vec![vec![CLICK], vec![done()]], true);
        let ask = |f: &Fake| talk(f, "bikin dokumen", &mut Memory::default());
        assert_eq!(ask(&f), Outcome::Done("beres".into()));
        assert_eq!((f.asked.get(), f.recipes.borrow().len()), (2, 1));
        // The second time the model is not asked at all.
        *f.screens.borrow_mut() = screens();
        assert_eq!(ask(&f), Outcome::Done("beres".into()));
        assert_eq!((f.asked.get(), f.performed.borrow().len()), (2, 2));
        // The button is gone, so the model sorts it out and the recipe is discarded.
        *f.screens.borrow_mut() = vec![screen("Lain")];
        *f.replies.borrow_mut() = vec![vec![done()]];
        assert_eq!(ask(&f), Outcome::Done("beres".into()));
        assert_eq!((f.asked.get(), f.recipes.borrow().len()), (3, 0));
        assert!(f
            .history
            .borrow()
            .join(" ")
            .contains("last time this worked"));
    }

    #[test]
    fn long_work_keeps_its_plan_and_facts() {
        let plan = |items: &[&str], done| Action::Plan {
            items: items.iter().map(|s| (*s).to_string()).collect(),
            done,
            proof: String::new(),
        };
        let fact = Action::Remember {
            fact: "BBRI 4.120".into(),
            key: String::new(),
        };
        let f = batches(
            vec![screen("Inbox")],
            vec![
                vec![
                    plan(&["kumpulin harga", "tulis di Notes"], 0),
                    fact.clone(),
                    fact,
                ],
                vec![done()],
                vec![plan(&[], 2), done()],
            ],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        // The first `done` is rejected because the plan is unfinished.
        assert_eq!(f.asked.get(), 3);
        assert!(f.history.borrow().join(" ").contains("tulis di Notes"));
        let desk = f.desks.borrow();
        assert_eq!((desk[1].facts.len(), desk[1].done), (1, 0));
    }

    #[test]
    fn a_busy_model_cannot_spin_forever() {
        // Only makes the same plan over and over, without doing anything.
        let plan = Action::Plan {
            items: vec!["a".into()],
            done: 0,
            proof: String::new(),
        };
        let f = batches(vec![screen("Inbox")], vec![vec![plan]; 60], true);
        let crew = crew(&f, 100);
        let end = run("tes", &crew, &mut Memory::default(), None);
        assert!(matches!(end, Outcome::Failed(_)) && f.asked.get() < 60);
        let look = Action::Look {
            window: None,
            all: false,
            area: None,
        };
        let f = batches(vec![screen("Inbox")], vec![vec![look]; 60], true);
        let end = run(
            "tes",
            &super::tests::crew(&f, 100),
            &mut Memory::default(),
            None,
        );
        assert!(matches!(end, Outcome::Failed(_)) && f.asked.get() < 60);
    }

    fn crew(f: &Fake, max_steps: usize) -> Crew<'_> {
        static CANCEL: std::sync::LazyLock<Cancel> = std::sync::LazyLock::new(Cancel::default);
        static POLICY: std::sync::LazyLock<Policy> = std::sync::LazyLock::new(Policy::default);
        Crew {
            max_steps,
            policy: &POLICY,
            desktop: f,
            model: f,
            ui: f,
            cancel: &CANCEL,
            book: &crate::recipe::NoBook,
        }
    }

    #[test]
    fn notes_do_not_loosen_the_focus_check() {
        // Focus moved while the model was thinking. Notes up front do not make that allowed.
        let f = batches(
            vec![at("Isi", Some("Catatan")), at("Isi", Some("Chat bos"))],
            vec![
                vec![
                    Action::Remember {
                        fact: "x".into(),
                        key: String::new(),
                    },
                    typing("rahasia"),
                ],
                vec![done()],
            ],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
    }

    #[test]
    fn a_no_skips_one_step_and_the_rest_can_continue_later() {
        let plan = Action::Plan {
            items: vec!["kirim".into(), "arsipkan".into()],
            done: 0,
            proof: String::new(),
        };
        let f = batches(
            vec![screen("Kirim")],
            vec![vec![plan, CLICK], vec![CLICK]],
            false,
        );
        let mut memory = Memory::default();
        assert_eq!(talk(&f, "beresin inbox", &mut memory), Outcome::Rejected);
        assert_eq!(f.asked.get(), 2, "one refusal does not stop everything");
        let left = memory.unfinished.clone().expect("should be resumable");
        assert_eq!(
            (left.goal.as_str(), left.desk.plan.len()),
            ("beresin inbox", 2)
        );
        // "Lanjutin" continues the previous task, along with its plan.
        *f.replies.borrow_mut() = vec![vec![done()]; 5];
        talk(&f, "lanjutin yang tadi", &mut memory);
        assert_eq!(f.desks.borrow().last().unwrap().plan.len(), 2);
        assert!(is_resume("lanjut dong") && !is_resume("lanjut ke halaman dua"));
    }

    #[test]
    fn several_pages_can_be_read_in_one_reply() {
        let read = Action::Read { window: None };
        let f = batches(
            vec![screen("Harga")],
            vec![vec![read.clone(), keys("ctrl+tab"), read], vec![done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.readings.borrow().len(), 1);
        assert_eq!(f.readings.borrow()[0].matches("== ").count(), 2);
    }

    #[test]
    fn work_that_goes_nowhere_ends_by_itself() {
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![click_text("Nggak Ada")]; 200],
            true,
        );
        let crew = Crew {
            max_steps: 100,
            policy: &Policy::default(),
            desktop: &f,
            model: &f,
            ui: &f,
            cancel: &Cancel::default(),
            book: &crate::recipe::NoBook,
        };
        let end = run("tes", &crew, &mut Memory::default(), None);
        assert!(matches!(end, Outcome::Failed(_)));
        // Tried from a clear head several times first.
        assert_eq!(f.asked.get(), STUCK * 2 * LAST_TRY);
        assert!(f.history.borrow()[0].contains("A fresh look"));
        assert!(is_heavy(
            "bandingin harga semua laptop di empat tab ini terus tulis di Notes"
        ));
        assert!(!is_heavy("buka Safari") && !is_heavy("bikin catatan baru"));
    }

    #[test]
    fn only_going_in_circles_counts_as_being_lost() {
        let long = |f: &Fake, goal: &str| {
            let crew = Crew {
                max_steps: 0,
                policy: &Policy::default(),
                desktop: f,
                model: f,
                ui: f,
                cancel: &Cancel::default(),
                book: &crate::recipe::NoBook,
            };
            run(goal, &crew, &mut Memory::default(), None)
        };
        // Playing chess: hundreds of clicks, with a different board each time. Never stopped.
        let board = |i: i32| {
            let mut o = screen("Papan");
            o.elements[1].label = format!("Langkah {i}");
            o
        };
        let boards: Vec<Observation> = (0..9000).map(board).collect();
        let mut replies = vec![vec![CLICK, CLICK]; 700];
        replies.push(vec![done(), done()]);
        replies.push(vec![done()]);
        let f = batches(boards, replies, true);
        assert_eq!(long(&f, "main catur"), Outcome::Done("beres".into()));
        assert!(f.asked.get() > 700);
        assert!(!f
            .history
            .borrow()
            .iter()
            .any(|h| h.contains("circles") || h.contains("fresh")));
        // Back and forth between the same two screens.
        let two: Vec<Observation> = (0..2000)
            .map(|i| screen(if i % 2 == 0 { "Inbox" } else { "Lain" }))
            .collect();
        let open = |i: usize| Action::OpenApp {
            name: format!("App {i}"),
        };
        let f = batches(two, (0..400).map(|i| vec![open(i)]).collect(), true);
        assert!(matches!(long(&f, "rapiin dokumennya"), Outcome::Failed(_)));
        assert!(f.asked.get() < 200, "{}", f.asked.get());
    }

    #[test]
    fn a_checked_document_needs_no_second_look() {
        let write = Action::WriteDocument {
            edits: vec![crate::paper::Edit {
                lines: "all".into(),
                text: "# Judul".into(),
                ..Default::default()
            }],
            drop: false,
            restore: false,
        };
        let plan = |done| Action::Plan {
            items: if done == 0 {
                vec!["Tulis".into()]
            } else {
                vec![]
            },
            done,
            proof: String::new(),
        };
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![plan(0)], vec![write, plan(1), done()]],
            true,
        );
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 2);
    }

    #[test]
    fn done_needs_real_proof() {
        let asked = |screens, plan: Vec<Action>| {
            let f = batches(screens, vec![plan, vec![done()]], true);
            assert_eq!(go(&f), Outcome::Done("beres".into()));
            f.asked.get()
        };
        let sure = |text: &str| Action::Done {
            summary: "beres".into(),
            expect: text.into(),
        };
        let focused = || at("Baru", Some("Isi"));
        assert_eq!(asked(vec![focused()], vec![keys("cmd+s"), done()]), 2);
        assert_eq!(asked(vec![focused()], vec![keys("cmd+c"), done()]), 1);
        // Already visible before the click, so it is not proof.
        assert_eq!(asked(vec![screen("Inbox")], vec![CLICK, sure("Inbox")]), 2);
        // Text that is still in the input field has not necessarily been sent.
        let mut draft = screen("Tulis");
        draft.elements.push(Element {
            id: 10,
            role: "AXTextArea".into(),
            value: "halo Rani".into(),
            ..Default::default()
        });
        let screens = vec![screen("Tulis"), screen("Tulis"), draft];
        assert_eq!(asked(screens, vec![CLICK, sure("halo Rani")]), 2);
    }

    #[test]
    fn private_windows_on_other_screens_stay_private() {
        let w = |id, app: &str, bundle: &str| crate::types::Window {
            id,
            app: app.into(),
            bundle_id: bundle.into(),
            ..Default::default()
        };
        let mut around = Around {
            windows: vec![
                w(1, "Notes", "com.apple.Notes"),
                w(2, "Bitwarden", "com.bitwarden.desktop"),
            ],
            pointed: Some(crate::types::Pointed {
                app: "Bitwarden".into(),
                bundle_id: "com.bitwarden.desktop".into(),
                name: "rahasia".into(),
                screen: 2,
            }),
            ..Default::default()
        };
        Policy::default().hide_private(&mut around);
        assert_eq!(around.windows.len(), 1);
        assert!(around.pointed.is_none());
        // A window that is not in the list cannot be read.
        let plan = vec![vec![Action::Read { window: Some(2) }], vec![done()]];
        let f = batches(vec![screen("Inbox")], plan, true);
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.history.borrow()[0].contains("no such window"));
    }

    /// Two screens: a terminal in front, a page behind it, a password manager beside it.
    fn desk() -> Around {
        let w = |id, app: &str, url: Option<&str>| crate::types::Window {
            id,
            app: app.into(),
            bundle_id: format!("com.{}.desktop", app.to_lowercase()),
            url: url.map(String::from),
            seen: 60,
            behind: vec!["Terminal".into(), "Bitwarden".into()],
            ..Default::default()
        };
        Around {
            screens: vec!["main".into(), "left of the main one".into()],
            here: 1,
            windows: vec![
                w(7, "Safari", Some("https://my.dcloud.co.id/")),
                w(8, "Bitwarden", None),
                w(9, "Safari", Some("https://ibank.klikbca.com/login")),
            ],
            ..Default::default()
        }
    }

    #[test]
    fn a_task_starts_with_everything_the_user_sees() {
        let all = Action::Look {
            window: None,
            all: true,
            area: None,
        };
        let plan = vec![vec![CLICK], vec![all], vec![CLICK], vec![done()]];
        let mut f = batches(vec![screen("Inbox")], plan, true);
        f.around = desk();
        f.eyes.set(true);
        go(&f);
        // At the start, and again only when it is asked for.
        assert_eq!(*f.wide.borrow(), [2, 0, 2, 0]);
        assert_eq!(*f.known.borrow(), [7]);
        let mut around = desk();
        Policy::default().hide_private(&mut around);
        assert_eq!(around.windows.len(), 1);
        assert_eq!(around.windows[0].behind, ["Terminal"]);

        // A single window on a single screen has nothing around it to show.
        let mut f = batches(vec![screen("Inbox")], vec![vec![CLICK], vec![done()]], true);
        f.around.screens = vec!["main".into()];
        f.eyes.set(true);
        go(&f);
        assert_eq!(*f.wide.borrow(), [0, 0]);
    }

    /// Nothing has to be asked for: the window comes with every step, and only what is new is told.
    #[test]
    fn one_task_is_one_conversation_with_open_eyes() {
        let at = |x: f64| Action::ClickAt {
            x,
            y: 400.0,
            how: Press::Left,
        };
        let plan = vec![vec![at(100.0), at(200.0)], vec![at(300.0)], vec![done()]];
        let f = batches(vec![screen("Chart")], plan, true);
        f.eyes.set(true);
        f.scenes.borrow_mut().push(picture(90));
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.asked.get()), (3, 3));
        assert_eq!(f.shots.get(), 3);
        let heard = f.heard.borrow();
        let turns: Vec<u32> = heard.iter().map(|h| h.0.turn).collect();
        assert_eq!(turns, [0, 1, 2]);
        assert!(heard.iter().all(|h| h.0.talk == heard[0].0.talk));
        let steps = |i: usize| heard[i].1.iter().filter(|l| l.contains("executed")).count();
        assert_eq!([0, 1, 2].map(steps), [0, 2, 1]);
        assert!(heard[0].0.moved && !heard[1].0.moved);
    }

    /// Reading everything is the slowest part of a step, so it is done while something else has to be
    /// waited for: the thinking, and what the last step did.
    #[test]
    fn open_eyes_read_while_they_wait() {
        let at = |x: f64| Action::ClickAt {
            x,
            y: 400.0,
            how: Press::Left,
        };
        let plan = vec![vec![at(100.0), at(200.0)], vec![done()]];
        let f = batches(vec![screen("Chart")], plan, true);
        f.eyes.set(true);
        f.scenes.borrow_mut().push(picture(90));
        f.reads.borrow_mut().push(' ');
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!(f.performed.borrow().len(), 2);
        assert_eq!(*f.reads.borrow(), " maggama");
        // A click on an element needs all of them, but nothing new if nothing moved.
        let f = batches(vec![screen("Inbox")], vec![vec![CLICK], vec![done()]], true);
        f.eyes.set(true);
        f.reads.borrow_mut().push(' ');
        go(&f);
        assert!(f.reads.borrow().starts_with(" mam"), "{}", f.reads.borrow());
    }

    /// A button that the app draws itself is not in the list, but its name can be read.
    #[test]
    fn a_drawn_button_is_clicked_by_its_name() {
        let name = |label: &str| Action::ClickText {
            label: label.into(),
            how: Press::Left,
        };
        let plan = vec![vec![name("Modeling")], vec![name("Sculpting")], vec![done()]];
        let f = batches(vec![screen("Layout")], plan, true);
        f.eyes.set(true);
        f.scenes.borrow_mut().push(picture(90));
        go(&f);
        let at = Action::ClickAt {
            x: 400.0,
            y: 30.0,
            how: Press::Left,
        };
        assert_eq!(*f.performed.borrow(), [at]);
        assert!(f.history.borrow().iter().any(|h| h.contains("no such element")));
    }

    /// The words on a drawn button count as much as the name of a listed one.
    #[test]
    fn a_drawn_button_that_sends_is_asked_about() {
        let send = || Action::ClickText {
            label: "Send message".into(),
            how: Press::Left,
        };
        let f = batches(vec![screen("Chat")], vec![vec![send()]], false);
        f.eyes.set(true);
        assert_eq!(go(&f), Outcome::Rejected);
        assert_eq!((f.confirms.get(), f.performed.borrow().len()), (1, 0));
        // Nobody knows which page this is, so nothing in it is looked for either.
        let mut page = screen("Chat");
        page.veiled = true;
        let f = batches(vec![page], vec![vec![send()], vec![done()]], true);
        f.eyes.set(true);
        go(&f);
        assert!(f.performed.borrow().is_empty());
    }

    /// Starting over with a clear head also means a new conversation, that hears everything.
    #[test]
    fn a_new_attempt_is_a_new_conversation() {
        let look = || {
            vec![Action::Look {
                window: None,
                all: true,
                area: None,
            }]
        };
        let f = batches(vec![screen("Chart")], (0..10).map(|_| look()).collect(), true);
        f.eyes.set(true);
        f.scenes.borrow_mut().push(picture(90));
        let crew = Crew {
            max_steps: 10,
            policy: &Policy::default(),
            desktop: &f,
            model: &f,
            ui: &f,
            cancel: &Cancel::default(),
            book: &f,
        };
        run("tes", &crew, &mut Memory::default(), None);
        let heard = f.heard.borrow();
        let first = heard[0].0.talk;
        let next = heard.iter().find(|h| h.0.talk != first).expect("a new one");
        assert_eq!(next.0.turn, 0);
    }

    #[test]
    fn a_position_in_a_whole_screen_is_not_one_in_the_window() {
        let at = Action::ClickAt {
            x: 300.0,
            y: 400.0,
            how: Press::Left,
        };
        let all = Action::Look {
            window: None,
            all: true,
            area: None,
        };
        let plan = vec![
            vec![all],
            vec![at.clone()],
            vec![at.clone()],
            vec![done()],
        ];
        let mut f = batches(vec![screen("Inbox")], plan, true);
        f.around = desk();
        f.scenes.borrow_mut().push(picture(90));
        go(&f);
        assert!(f.history.borrow()[0].contains("positions count in a picture of the window"));
        // The second time there is a picture of the window, so it goes through.
        assert_eq!(*f.performed.borrow(), [at]);
    }

    #[test]
    fn small_talk_does_not_drop_the_plan() {
        let f = batches(
            vec![screen("Inbox"), screen("Inbox"), screen("Surat")],
            vec![vec![CLICK, CLICK], vec![done()]],
            true,
        );
        f.says.borrow_mut().push((1, "sip".into()));
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(!f.performed.borrow().is_empty());
        assert!(f.seen.borrow()[1].0.is_empty());
    }

    #[test]
    fn earlier_tasks_are_remembered() {
        let f = batches(
            vec![screen("Timeline")],
            vec![vec![CLICK], vec![done()], vec![CLICK], vec![done()]],
            true,
        );
        let mut memory = Memory::default();
        assert_eq!(talk(&f, "satu", &mut memory), Outcome::Done("beres".into()));
        assert_eq!(talk(&f, "dua", &mut memory), Outcome::Done("beres".into()));
        let seen = f.seen.borrow();
        assert!(seen[0].1.is_empty() && seen[2].1[0].contains("satu"));
        drop(seen);
        // The content is remembered too, not just the task's title.
        let note = Action::Write {
            text: "Taksaka 09.20".into(),
            title: "Kereta".into(),
            id: None,
            place: String::new(),
            keep: false,
        };
        let f = fake(vec![screen("Timeline")], vec![note, done()], true);
        talk(&f, "cariin kereta", &mut memory);
        let t = memory.trace.take().unwrap();
        assert_eq!(t.made, ["note: Kereta Taksaka 09.20"]);
        let past = crate::recall::Past::new(1, &t).unwrap();
        assert!(past.result.contains("beres") && past.made[0].contains("Taksaka"));
    }

    #[test]
    fn what_the_user_asked_for_is_not_asked_again() {
        let f = fake(vec![screen("Hapus")], vec![CLICK, done()], false);
        let end = talk(&f, "hapus email promo", &mut Memory::default());
        assert_eq!(end, Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (1, 0));
        // Being told in the middle of the run also counts.
        let f = batches(
            vec![screen("Kirim")],
            vec![vec![CLICK], vec![CLICK], vec![done()]],
            false,
        );
        f.says.borrow_mut().push((1, "sekalian kirim".into()));
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.confirms.get()), (1, 0));
    }

    #[test]
    fn thinking_can_start_before_the_task() {
        let f = fake(vec![screen("Inbox")], vec![done()], true);
        let crew = Crew {
            max_steps: 5,
            policy: &Policy::default(),
            desktop: &f,
            model: &f,
            ui: &f,
            cancel: &Cancel::default(),
            book: &crate::recipe::NoBook,
        };
        let head = |plan: Vec<Result<Action, Slip>>| {
            Some(HeadStart {
                obs: screen("Inbox"),
                plan: Box::new(plan.into_iter()),
                place: Place::new(),
            })
        };
        let mut memory = Memory::default();
        let end = run("tes", &crew, &mut memory, head(vec![Ok(CLICK)]));
        assert_eq!(end, Outcome::Done("beres".into()));
        assert_eq!((f.performed.borrow().len(), f.asked.get()), (1, 1));
        let dead = head(vec![Err(Slip::Fatal("key salah".into()))]);
        let end = run("tes", &crew, &mut memory, dead);
        assert_eq!(end, Outcome::Failed("key salah".into()));
    }

    #[test]
    fn talking_midway_changes_the_plan() {
        let f = batches(
            vec![screen("Inbox")],
            vec![vec![CLICK, CLICK], vec![done()]],
            true,
        );
        f.says.borrow_mut().push((1, "yang kedua aja".into()));
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty(), "rencana lama dibuang");
        assert_eq!(f.seen.borrow()[1].0, ["yang kedua aja"]);

        let f = batches(vec![screen("Inbox")], vec![vec![CLICK; 3]], true);
        f.says.borrow_mut().push((1, "stop".into()));
        assert_eq!(go(&f), Outcome::Stopped);
        assert!(f.performed.borrow().is_empty());
    }

    #[test]
    fn answering_with_another_request_replans() {
        let mut f = batches(vec![screen("Kirim")], vec![vec![CLICK], vec![done()]], true);
        f.instead = Some("ganti jadi jam empat".into());
        assert_eq!(go(&f), Outcome::Done("beres".into()));
        assert!(f.performed.borrow().is_empty());
        assert_eq!(f.seen.borrow()[1].0, ["ganti jadi jam empat"]);
    }

    #[test]
    fn simple_goals_never_reach_the_model() {
        let run_goal = |f: &Fake| talk(f, "buka Notes", &mut Memory::default());
        let f = fake(vec![screen("Inbox")], vec![], true);
        assert_eq!(run_goal(&f), Outcome::Done("Notes udah kebuka.".into()));
        assert_eq!(f.asked.get(), 0);
        // The app is not there, so the model takes over.
        let mut f = fake(vec![screen("Inbox")], vec![done()], true);
        f.fail = true;
        assert_eq!(run_goal(&f), Outcome::Done("beres".into()));
        assert_eq!(f.asked.get(), 1);
    }

    #[test]
    fn stops() {
        let mut f = fake(vec![screen("Kirim")], vec![CLICK, done()], true);
        f.cancel_on_confirm = true;
        assert_eq!(go(&f), Outcome::Stopped);
        assert!(f.performed.borrow().is_empty());

        let f = batches(vec![screen("Inbox")], vec![vec![CLICK; 9]], true);
        assert!(matches!(go(&f), Outcome::Failed(_)));
        assert_eq!(f.performed.borrow().len(), 5);

        assert!(matches!(
            go(&fake(vec![screen("Inbox")], vec![], true)),
            Outcome::Failed(_)
        ));
    }
}
