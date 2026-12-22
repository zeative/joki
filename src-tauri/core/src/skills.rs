//! Cara kerja paling cepat dan aman di tiap app. Yang dikasih ke model cuma punya app yang lagi di
//! depan, jadi instruksinya tetap pendek dan model kecil pun nggak perlu menebak.

use crate::types::Observation;

struct Skill {
    /// Potongan bundle id, nama app, atau alamat halaman.
    at: &'static [&'static str],
    how: &'static str,
}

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
              Build in small scripts: blockout first, then detail, then materials and light. After each one put object names and sizes in `result`, then look. \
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
        at: &["canva.com"],
        how: "Everything on the page is an element: click it once to select, twice to edit its text, then type with replace. Press t for new text, cmd+d to duplicate.",
    },
];

/// Cara kerja di app yang lagi di depan.
pub fn skill(o: &Observation) -> Option<&'static str> {
    let url = o.url.as_deref().unwrap_or_default().to_lowercase();
    let (id, name) = (o.bundle_id.to_lowercase(), o.app.to_lowercase());
    // Halaman web lebih spesifik dari browsernya.
    let hit = |k: &&str| match k.contains('/')
        || k.ends_with(".com") && !k.starts_with("com.")
        || k.ends_with(".so")
        || k.ends_with(".site")
    {
        true => url.contains(*k),
        false => id.contains(*k) || name.contains(*k),
    };
    SKILLS.iter().find(|s| s.at.iter().any(hit)).map(|s| s.how)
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
            skill(&o).unwrap_or_default()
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
        // Pendek, karena ikut di setiap langkah.
        assert!(SKILLS.iter().all(|s| s.how.len() < 900));
    }
}
