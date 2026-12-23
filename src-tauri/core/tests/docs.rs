//! A copy of a real Google Docs page, so that reading is not only tested against self-made
//! examples.

use joki_core::paper::{from_html, Edit, Paper};

fn read(name: &str) -> Paper {
    let path = format!("{}/tests/docs/{name}.html", env!("CARGO_MANIFEST_DIR"));
    from_html(&std::fs::read_to_string(path).unwrap())
}

#[test]
fn real_google_docs_are_read_correctly() {
    for (name, want) in [
        (
            "checklist-nested",
            "1| - [x] done\n2| - [ ] todo\n3|   - [x] done\n4|   - [ ] todo\n5| - [ ] todo\n",
        ),
        (
            "mixed-nesting",
            "1| 1. GL19 Number\n2|   - GL20 Bullet below a number\n3| 1. GL21 Second number\n4| \n\
             5| - GL22 Bullet\n6|   1. GL23 Number below a bullet\n",
        ),
        (
            "empty-paragraphs",
            "1| GB21 Paragraph with a first-line indent.\n2| \n3| \n4| GB22 After two empty paragraphs.\n",
        ),
        (
            "headings-plain",
            "1| # GB01 Paste test document\n2| ## GB02 Level two heading\n3| ### GB03 Level three heading\n\
             4| GB04 Plain paragraph without formatting.\n",
        ),
    ] {
        assert_eq!(read(name).show(1, 9999), want, "{name}");
    }
    let links = read("links").show(1, 9999);
    assert!(links.contains("[an example page](https://example.com/domternal/gdocs-v1) in a"));
    let table = read("table-text").show(1, 9999);
    assert!(table.contains("| GT05 Gray cell | GT06 Plain cell | GT07 Third cell |"));
}

#[test]
fn untouched_parts_of_a_real_doc_survive_a_rewrite() {
    for name in [
        "checklist-nested",
        "mixed-nesting",
        "links",
        "table-text",
        "inline-formatting",
    ] {
        let old = read(name);
        let edit = Edit {
            lines: "start".into(),
            text: "# Judul baru".into(),
            ..Edit::default()
        };
        let new = old.apply(&[edit]).unwrap();
        let again = from_html(&new.to_html());
        assert!(
            new.misses(&again).is_empty(),
            "{name}: {}",
            new.misses(&again)
        );
        assert!(
            old.lost(&again).is_empty() && old.slips(&again).is_empty(),
            "{name}"
        );
    }
}
