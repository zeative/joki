//! The fastest and safest way to work in each app. Only the one for the frontmost app is given to
//! the model, so the instructions stay short and even a small model does not need to guess.

use crate::system::{system, System};
use crate::types::Observation;
use std::borrow::Cow;

struct Skill {
    /// Fragments of a bundle id, an app name, or a page address.
    at: &'static [&'static str],
    how: &'static str,
}

/// Where the advice for the Mac leans on something only the Mac has.
const PC: &[Skill] = &[
    Skill {
        at: &["com.microsoft.excel"],
        how: "Use read_cells and write_cells. For formatting, charts and new sheets use the ribbon, or run in the shell through Excel's COM object on Windows.",
    },
    Skill {
        at: &["com.microsoft.powerpoint"],
        how: "Make slides with the ribbon and shortcuts: ctrl+m adds a slide. On Windows many slides at once go faster with run in the shell through PowerPoint's COM object.",
    },
];

const SKILLS: &[Skill] = &[
    Skill {
        at: &["docs.google.com/document"],
        how: "Google Docs draws its text, so it is not in the element list. Use read_document and write_document for \
              everything: text, headings, bold, lists and checklists. Other commands: press alt+/ , type the command name, press return.",
    },
    Skill {
        at: &["docs.google.com/spreadsheets"],
        how: "Use read_cells and write_cells. For rows, sorting, filters or colours: press alt+/ , type the command name, press return. \
              If the sheet uses Indonesian settings, formula arguments are separated by ; instead of ,.",
    },
    Skill {
        at: &["docs.google.com/presentation"],
        how: "New slide: ctrl+m. To fill a text box: click it, press return to edit, type, press escape twice. \
              Other commands: press alt+/ , type the name, press return.",
    },
    Skill {
        at: &["notion.so", "notion.id", "notion.site"],
        how: "Use read_document and write_document for page text. Open a page: cmd+k and type its name. Do not type / commands.",
    },
    Skill {
        at: &["com.microsoft.vscode", "com.todesktop.230313mzl4w4u92", "dev.zed.zed", "com.exafunction.windsurf"],
        how: "Work on code with run in the shell: list, search, edit and test files in the project folder, several files at once. \
              For only the open file use read_document and write_document. Open a file: cmd+p and its name. Any command: cmd+shift+p and its name. \
              Terminal: ctrl+`. After changing code, run its build or tests and read the output.",
    },
    Skill {
        at: &["com.apple.dt.xcode"],
        how: "Edit files with run in the shell. Build with xcodebuild there, or cmd+b in the app. Open a file: cmd+shift+o and its name.",
    },
    Skill {
        at: &["org.blenderfoundation.blender", "blender"],
        how: "Use run with app Blender and Python (bpy) for all modelling, materials, light, camera, animation and rendering. \
              The user watches it grow, so build in small scripts, one part each and finished with its material: first the ground, the camera and the light, then the main shapes, then the details. \
              After each one put object names and sizes in `result`, then look. \
              Name every object. Reuse and change what is there instead of deleting everything. Prefer bpy.data over bpy.ops. \
              For renders set a low sample count first.",
    },
    Skill {
        at: &["premiere"],
        how: "Never build a long edit by dragging. To assemble or recut a timeline, write a Final Cut Pro 7 XML file (xmeml version 5: sequence, tracks, clipitems with file path, in, out, start, end) \
              with run in the shell, then menu File > Import. Get clip lengths with mdls -name kMDItemDurationSeconds. \
              Small edits by keys, with the timeline focused (shift+3): cmd+k cuts at the playhead, up and down jump between cuts, i and o set in and out, \
              shift+delete closes the gap, cmd+d adds the default transition, cmd+t adds text, cmd+s saves. Export: cmd+m.",
    },
        Skill {
        at: &["capcut", "com.lemon.lvoverseas"],
        how: "Close yellow tips and pop-ups first, they cover buttons. If the timeline stays an empty dark area without a ruler and toolbar, this project loaded broken: \
              press cmd+q, open CapCut again and create a new project. Import with give_files on the Media area, all clips and the music at once. \
              To place one on the timeline: point at it in Media and click its round plus button, in the order you want; it lands at the playhead. \
              With the timeline focused: space plays, left and right move one frame, cmd+b splits at the playhead, q deletes everything left of the playhead in that clip, w everything right of it, \
              delete removes the selected clip and closes the gap, cmd+z undoes, cmd+e exports. The playhead time is above the timeline: read it before every cut. \
              Text, Audio, Transitions, Effects and Adjustment are tabs at the top left; the panel at the right changes the selected clip. \
              Items marked Pro need a paid plan, so use free ones.",
    },
    Skill {
        at: &["com.blackmagic-design.davinciresolve", "davinci resolve"],
        how: "To assemble or recut a timeline, write an FCPXML file with run in the shell, then menu File > Import > Timeline. \
              Small edits by keys: cmd+b cuts at the playhead, up and down jump between cuts, shift+delete closes the gap.",
    },
    Skill {
        at: &["com.apple.finalcut"],
        how: "To assemble or recut a timeline, write an FCPXML file with run in the shell and open it with Final Cut Pro. \
              Small edits by keys: cmd+b cuts at the playhead, up and down jump between cuts, delete closes the gap.",
    },
    Skill {
        at: &["com.adobe.aftereffects", "after effects"],
        how: "Use run with ExtendScript. Wrap changes in app.beginUndoGroup('Joki') and app.endUndoGroup(). \
              Address layers and properties by name, for example layer.property('Position').setValueAtTime(t, v).",
    },
    Skill {
        at: &["com.adobe.photoshop", "photoshop"],
        how: "Use run with ExtendScript for layers, text, resizing, export and batches. Work on new layers and never flatten the original. \
              For generative or brush work use the menus and look at the result.",
    },
    Skill {
        at: &["com.adobe.illustrator", "illustrator"],
        how: "Use run with ExtendScript to draw: pathItems, groupItems, textFrames, pathfinder through app.executeMenuCommand. \
              Coordinates are in points and y goes up. For a complex picture write an SVG file with run in the shell and open it in Illustrator.",
    },
    Skill {
        at: &["com.figma", "figma.com"],
        how: "Any command: cmd+k and type its name. To add a drawing or layout in one step, copy SVG source with run in the shell (pbcopy) and press cmd+v on the canvas. \
              Text: press t, click, type, press escape.",
    },
    Skill {
        at: &["com.microsoft.excel", "com.apple.iwork.numbers", "com.apple.numbers"],
        how: "Use read_cells and write_cells in Excel. For formatting, charts and new sheets use run with AppleScript, and in Numbers for cells too.",
    },
    Skill {
        at: &["com.microsoft.word", "com.apple.iwork.pages", "com.apple.pages", "com.apple.notes", "com.apple.textedit"],
        how: "Use read_document and write_document for text and formatting. Click inside the text first if the cursor is not there.",
    },
    Skill {
        at: &["com.microsoft.powerpoint", "com.apple.iwork.keynote", "com.apple.keynote"],
        how: "Use run with AppleScript to make slides, titles, body text and images in one go, then look at the slides.",
    },
    Skill {
        at: &["com.apple.finder"],
        how: "For many files (rename, move, sort, convert) use run in the shell with the folder set, list first and show what will change. sips converts images.",
    },
    Skill {
        at: &["paintbrush"],
        how: "A native Mac paint app. Prepare it once: press cmd+n, type the width of the paper, tab, the height, return (460 by 620 fits most screens). \
              Menu Window > Fill makes the window fill the screen, so that the floating Toolbox and the Colors panel lie inside your picture and can be clicked; menu Window > Toolbox shows a missing Toolbox. \
              Click the front colour square at the bottom of the Toolbox: the macOS Colors panel opens. Choose Color Sliders in it, then RGB Sliders, drag it off the paper and leave it open. \
              `open_app` Paintbrush goes back to the picture. From then on give every stroke in `draw` its `color`, with many colours in one call. Undo: cmd+z.",
    },
    Skill {
        at: &["jspaint"],
        how: "Works like Microsoft Paint: tools at the left, their size or fill style right under them, colours at the bottom. \
              Mix your colours first: double-click a colour you do not need, click Define Custom Colors, type Red, Green and Blue with `into` \"Red:\", \"Green:\", \"Blue:\" and replace, click OK. It then holds your colour. Do one, then all others in one `repeat`. \
              Under a shape tool are three styles: outline, outline with the second colour inside, and at the bottom filled with the main colour. That last one is best for pictures: `tap` the tool, then the style, then a colour. Each shape tool keeps its own style. \
              The brush is small: with the picture focused, press_key = widens it by one pixel per press and - narrows it, up to any width, so make it wide for large areas. \
              Fill With Color fills everything up to the next edge, so close the outline first. Paper size: Image > Attributes. Undo: ctrl+z.",
    },
    Skill {
        at: &["canva.com"],
        how: "Everything on the page is an element: click it once to select, twice to edit its text, then type with replace. Press t for new text, cmd+d to duplicate.",
    },
];

/// Benchmarks for a result worthy of being called professional work, per kind of work. Even a small
/// model knows what to check, not only how to press the buttons.
struct Craft {
    /// Apps whose content is this kind of work.
    at: &'static [&'static str],
    /// Words in the command, for work done in another app or through code.
    say: &'static [&'static str],
    bar: &'static str,
}

const CRAFTS: &[Craft] = &[
    Craft {
        at: &[
            "capcut", "premiere", "davinci", "com.apple.finalcut", "imovie", "shotcut", "kdenlive", "filmora",
            "after effects",
        ],
        say: &["video", "videonya", "klip", "footage", "reels", "tiktok", "vlog", "trailer", "clip"],
        bar: "Edit like a professional, do not just join clips. \
              1. `watch_file` every clip and the music first. `remember` the best moments and the beat times. \
              2. Write the cut list as your plan before touching the timeline: clip, from, to, and which beat it lands on. One story: open on the strongest shot, group what belongs together, end on a real ending. \
              Shots of 0.6 to 3 seconds with varied length, never under 0.4, every cut on a beat, no dead air, nothing shown twice, no still shot over 2 seconds. \
              3. Edit INSIDE the editor. Every shot is its own clip on the timeline, so the user can still change it. Never join shots or render the edit elsewhere and import the result. \
              4. Straight cuts by default. One transition style, at most half a second, only where place or time changes. \
              5. Text: one font, few words, on screen 1.5 to 2.5 seconds, clear of the outer 10 percent, strong contrast, short animation. A closing title or shot at the end. \
              6. Shots match in brightness and colour, and fill the frame. \
              7. Music around -16 dB on average with peaks under -1 dB, fading in and out. Voice clearly above it. \
              8. Export, then `watch_file` the export: length, order, cuts on the beat, text readable, no flash, black or frozen part, sound present.",
    },
    Craft {
        at: &["photoshop", "illustrator", "figma", "canva.com", "inkscape", "affinity", "sketch"],
        say: &["poster", "banner", "logo", "flyer", "undangan", "thumbnail", "ilustrasi", "illustration", "desain", "design", "feed"],
        bar: "Design like a professional. One clear focal point, seen first from far away. At most 2 typefaces and 3 text sizes with big steps between them. \
              One palette: a dominant colour, a quiet one, one accent, and strong contrast between text and background. \
              Everything sits on shared edges and even spacing, with generous empty space; nothing touches the border or another object by accident. \
              Shapes have consistent corners, line weight and light. Draw in named groups from back to front. \
              Export, then look at the export at full size: spelling, cut-off text, overlaps, wrong sizes, empty corners.",
    },
    Craft {
        at: &["blender", "cinema 4d", "sketchup", "fusion360"],
        say: &["3d", "render", "modelin"],
        bar: "Model like a professional. Real proportions, objects resting on the ground and touching where they should, no floating or intersecting parts. \
              Bevel hard edges, smooth round ones. Every material has its own colour and roughness; vary them a little. \
              Light with a key, a softer fill and a sky or rim, with soft shadows. Frame the subject to fill two thirds of the picture, slightly from above, with a simple background. \
              Look at a small test render, fix the weakest thing, repeat, then render the final one.",
    },
    Craft {
        at: &["powerpoint", "keynote", "docs.google.com/presentation"],
        say: &["presentasi", "slide", "slides", "ppt", "deck", "presentation"],
        bar: "One idea per slide, said in its title as a full claim. At most 25 words of body text, 24 points or larger. \
              Numbers become a chart or one big figure, not a list. Same margins, fonts and colours on every slide. \
              Start with the conclusion, end with what should happen next. Look at every slide: nothing cut off, overlapping or left as a placeholder.",
    },
    Craft {
        at: &["excel", "numbers", "libreoffice", "docs.google.com/spreadsheets"],
        say: &["spreadsheet", "excel", "rekap", "laporan keuangan", "xlsx", "budget"],
        bar: "Totals and derived values are formulas, not typed numbers, and the source data stays untouched. Header row bold and frozen, one unit per column, \
              dates as dates, money with separators and the same decimals, columns wide enough to read. Totals stand out. \
              Check the sums a second way before you finish, and look for error values and empty cells.",
    },
    Craft {
        at: &["musescore", "garageband", "logic pro", "ableton", "fl studio"],
        say: &["notasi", "partitur", "aransemen", "beat", "musik", "podcast"],
        bar: "Every bar adds up to its time signature, melody and chords agree, and the bass moves smoothly. Set tempo, key and dynamics. \
              Vary repeats a little and end on a real ending. For voice: cut long silences, even out the loudness, nothing clips, fade music under speech. \
              Listen to the export with `watch_file` before you finish.",
    },
    Craft {
        at: &["paint", "krita", "sketchbook", "kleki", "sketchpad", "procreate", "medibang"],
        say: &[
            "paint", "kuas", "lukis", "lukisin", "lukisan", "lukiskan", "ngelukis", "melukis", "sketsa", "gambarin", "gambarkan",
            "ngegambar", "menggambar", "draw", "painting", "drawing", "sketch", "doodle", "brush",
        ],
        bar: PAINT,
    },
    Craft {
        at: &["xcode"],
        say: &["aplikasi", "website", "web", "landing", "halaman", "app", "game", "gim"],
        bar: "Build it so it really works, then prove it: run it, use it like a user would, and look at the screen. \
              Clear layout with even spacing, one accent colour, readable text, states for empty, wrong and long input. \
              No placeholder text, dead buttons or errors in the output. Keep files small and named for what they do.",
    },
];

/// A way of painting whose result is fit to be displayed, not a scribble.
pub const PAINT: &str = "Paint like a trained artist, with the mouse, through `draw`. Use the tool the user named and no other: brush means brush strokes, shapes means the shape tools. \
    1. Prepare in one or two replies: give the paper the proportions of the subject (a portrait is taller than wide) and nearly the full height of the empty area around it, usually 600 to 850 pixels: on a small paper a face has no room for eyes. It must still fit without scrolling. \
    Mix 10 to 16 colours of the real thing, muted ones too: a shadow, a middle and a light for skin, for hair, for cloth and for the background. The bright default colours look childish. \
    `remember` the box of the paper, and where every tool, size and colour is. \
    2. Compose before the first stroke. `remember` the key points in your drawing units: outline of the head, eyes, nose, mouth, shoulders, hands, horizon. The subject fills the paper. \
    For a face: the eyes sit halfway down the head and one eye apart, the nose ends halfway between eyes and chin, the mouth a third of the way below the nose; a turned head shifts them all to one side. \
    3. Paint from back to front: background first and all of it, then the big masses, then shadows and lights inside each mass, then the features, last thin lines and small highlights. No white paper left over and no black outline around everything. \
    Curves in every path, hardly any straight lines. Soften a shadow with two or three steps of colour. Wide brush with `fill` for areas, small brush for details. \
    4. Look at the picture after each `draw`. Compare it with the real thing part by part, name the weakest part, and repaint it over the old one. Two to four rounds, until somebody else would recognise it at once and like it. Then `done`.";

/// A way to play any game, from never having seen it to winning.
pub const PLAY: &str = "Play to win, like someone who learns while playing. \
    1. First find out how it works. If there is a tutorial or a help button, watch it to the end before you skip it: several pictures with a short `wait` in between. Then try one control and see what moved. Moving the pointer often only aims; the real move may need a press, a hold, or dragging back and letting go. `learn` each control once you know it. \
    Never guess which side is yours: press nothing for two seconds, then press once, and see what moves only now. A score that rises may be the other side's. \
    Take hints on the screen literally, and use the key next to your own side: HOLD means keeping it down a second or longer, and a long press often does more than a tap. \
    Shots you pull back (billiards, slingshots, bows, golf): point at where it should go, press right there without moving, drag the opposite way, back past the ball or bow, and let go. The further back, the harder. Send it as one `drag` from the aimed spot backwards. \
    2. After every move check that it really counted: pieces moved, or the score, turn or clock changed. A change only at your pointer, at the aim line, or in an advert is not a move. Never send a move again that did not count. \
    3. Hitting something at an exact place: get exact positions with `reflex` report, calculate the line, aim, look at the guide line the game draws, correct it, and only then shoot. \
    To send a ball into a hole, aim the striking ball at the point one ball width behind the target ball, on the line from the hole through the target ball. Take the easiest shot first: short, straight, nothing in the way. \
    4. Timing: act on what you see (`reflex` press when it is close), not in a fixed rhythm. In running and jumping games use `reflex` dodge with the spot of your player and the jump key: it times the jumps better than any zone you can guess, and keeps retrying by itself. Call it again if the score is not there yet. While you think, the other side plays on, so send 30 to 60 seconds of play in one `gesture` or `reflex`. Against a live opponent use one `reflex` with several rules (`also`), so you chase, act when close and defend all at once; blind sequences of keys lose. \
    5. `remember` the score and what each attempt gave. When something fails twice, change one thing: strength, angle, timing, side. Losing is information: say why, `learn` it, and play again when the user wants to win.";

/// The task is playing a game, not playing a song or making a game.
fn plays(said: &[String]) -> bool {
    let has = |all: &[&str]| said.iter().any(|w| all.contains(&w.as_str()));
    has(&[
        "main",
        "mainin",
        "mainkan",
        "maenin",
        "play",
        "tandingin",
        "menangin",
        "kalahin",
        "win",
        "beat",
    ]) && !has(&[
        "bikin", "bikinin", "buat", "buatin", "buatkan", "edit", "editin", "make", "create",
        "build",
    ]) && !has(&[
        "lagu", "musik", "music", "song", "video", "playlist", "album", "podcast", "film", "movie",
        "spotify", "youtube",
    ])
}

/// The result benchmark for this work, from the app used or from the command.
pub fn craft(goal: &str, o: &Observation) -> Option<&'static str> {
    let url = o.url.as_deref().unwrap_or_default().to_lowercase();
    let (id, name) = (o.bundle_id.to_lowercase(), o.app.to_lowercase());
    let said = crate::policy::words(goal);
    // Asking about a video does not mean editing a video.
    const MAKE: &[&str] = &[
        "bikin",
        "bikinin",
        "buat",
        "buatin",
        "buatkan",
        "edit",
        "editin",
        "gambar",
        "gambarin",
        "desain",
        "rapihin",
        "gabungin",
        "potong",
        "render",
        "tulisin",
        "rekap",
        "make",
        "create",
        "build",
        "draw",
        "cut",
        "compose",
        "write",
        "susun",
        "masukin",
        "tambahin",
        "kasih",
        "lukis",
        "lukisin",
        "lukiskan",
        "ngelukis",
        "melukis",
        "gambarkan",
        "ngegambar",
        "menggambar",
        "paint",
        "sketch",
    ];
    let makes = said.iter().any(|w| MAKE.contains(&w.as_str()));
    let by_app = |c: &&Craft| {
        let at = |k: &&str| match k.contains(".com") && !k.starts_with("com.") {
            true => url.contains(*k),
            false => id.contains(*k) || name.contains(*k),
        };
        c.at.iter().any(at)
    };
    let by_goal = |c: &&Craft| c.say.iter().any(|k| said.iter().any(|w| w == k));
    if plays(&said) {
        return Some(PLAY);
    }
    if !makes {
        return None;
    }
    let found = CRAFTS.iter().find(|c| by_goal(c));
    found.or_else(|| CRAFTS.iter().find(by_app)).map(|c| c.bar)
}

/// How to work in the frontmost app, in the words of this system.
pub fn skill(o: &Observation) -> Option<Cow<'static, str>> {
    skill_on(system(), o)
}

fn skill_on(here: System, o: &Observation) -> Option<Cow<'static, str>> {
    let url = o.url.as_deref().unwrap_or_default().to_lowercase();
    let (id, name) = (o.bundle_id.to_lowercase(), o.app.to_lowercase());
    // A web page is more specific than the browser.
    let hit = |k: &&str| match k.contains('/')
        || k.ends_with(".com") && !k.starts_with("com.")
        || k.ends_with(".so")
        || k.ends_with(".site")
    {
        true => url.contains(*k),
        false => id.contains(*k) || name.contains(*k),
    };
    let own: &[Skill] = match here {
        System::Mac => &[],
        _ => PC,
    };
    let found = own.iter().chain(SKILLS).find(|s| s.at.iter().any(hit))?;
    Some(here.words(found.how))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_place_gets_its_own_advice() {
        let at = |id: &str, app: &str, url: &str| {
            let o = Observation {
                bundle_id: id.into(),
                app: app.into(),
                url: Some(url.to_string()).filter(|u| !u.is_empty()),
                ..Default::default()
            };
            skill(&o).unwrap_or_default().into_owned()
        };
        let doc = "https://docs.google.com/document/d/abc/edit";
        assert!(at("com.apple.Safari", "Safari", doc).contains("write_document"));
        let sheet = "https://docs.google.com/spreadsheets/d/abc";
        assert!(at("com.google.Chrome", "Chrome", sheet).contains("write_cells"));
        assert!(at("com.adobe.PremierePro.26", "Adobe Premiere Pro 2026", "").contains("xmeml"));
        assert!(at("org.blenderfoundation.blender", "Blender", "").contains("bpy"));
        assert!(at("com.figma.Desktop", "Figma", "").contains("SVG"));
        assert!(at(
            "com.apple.Safari",
            "Safari",
            "https://www.figma.com/design/x"
        )
        .contains("SVG"));
        assert_eq!(
            at("com.apple.Safari", "Safari", "https://news.com/blender"),
            ""
        );
        assert!(at("com.lemon.lvoverseas", "CapCut", "").contains("give_files"));
        // Short, because it is included in every step.
        assert!(SKILLS.iter().all(|s| s.how.len() < 1200));
        assert!(CRAFTS.iter().all(|c| c.bar.len() < 1800 || c.bar == PAINT));
    }

    #[test]
    fn making_something_brings_the_quality_bar_for_it() {
        let at = |goal: &str, app: &str| {
            let o = Observation {
                app: app.into(),
                ..Default::default()
            };
            craft(goal, &o).unwrap_or_default()
        };
        assert!(at("editin video liburan gue dong", "Finder").contains("cut list"));
        assert!(at("bikinin poster kajian", "Canva").contains("focal point"));
        assert!(at("bikinin rumah kecil yang lucu", "Blender").contains("proportions"));
        assert!(at("tambahin teks di klip pertama", "CapCut").contains("cut list"));
        assert!(at("coba gambar monalisa di paint pakai kuas", "Finder").contains("trained artist"));
        assert!(at(
            "gambar monalisa di app Paint pake shape aja",
            "Google Chrome"
        )
        .contains("trained artist"));
        assert!(at("gambar kucing", "Paintbrush").contains("trained artist"));
        assert!(at("lukisin pemandangan sawah", "Google Chrome").contains("trained artist"));
        assert!(at("gambarin logo kopi", "Canva").contains("focal point"));
        // Only watching or asking.
        assert_eq!(at("cariin gambar kucing", "Google Chrome"), "");
        assert_eq!(at("puterin video kucing", "Safari"), "");
        assert_eq!(at("buka CapCut", "Finder"), "");
        assert!(at("mainin biliar yang kebuka di Chrome", "Google Chrome").contains("Play to win"));
        assert!(at(
            "main biliar, masukin bola sebanyak mungkin",
            "Google Chrome"
        )
        .contains("Play to win"));
        assert!(!at("bikin game yang bisa dimainin", "Xcode").contains("Play to win"));
        assert!(at("play this level until you win", "Safari").contains("Play to win"));
        assert_eq!(at("mainin lagu Tulus", "Spotify"), "");
        assert_eq!(at("play some music", "Finder"), "");
    }
}
