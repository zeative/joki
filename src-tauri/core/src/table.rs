//! Table: cell addresses, tab-separated text, and checking what was written.

pub type Rows = Vec<Vec<String>>;

/// Column and row, starting from 1. "C7" becomes (3, 7).
pub fn cell(name: &str) -> Option<(usize, usize)> {
    let name = name.trim().rsplit('!').next()?.replace('$', "");
    let split = name.find(|c: char| c.is_ascii_digit())?;
    let (letters, digits) = name.split_at(split);
    if letters.is_empty() || !letters.chars().all(|c| c.is_ascii_alphabetic()) {
        return None;
    }
    let col = letters
        .to_uppercase()
        .bytes()
        .fold(0, |n, b| n * 26 + usize::from(b - b'A' + 1));
    let row = digits.parse().ok().filter(|r| *r > 0)?;
    (col <= 18_278).then_some((col, row))
}

pub fn cell_name(mut col: usize, row: usize) -> String {
    let mut letters = vec![];
    while col > 0 {
        letters.push(b'A' + ((col - 1) % 26) as u8);
        col = (col - 1) / 26;
    }
    letters.reverse();
    format!("{}{row}", String::from_utf8_lossy(&letters))
}

/// Split text copied from a spreadsheet. A cell whose content has several lines is wrapped in
/// quotes.
pub fn parse(text: &str) -> Rows {
    let mut rows = vec![vec![String::new()]];
    let mut chars = text.trim_end_matches(['\n', '\r']).chars().peekable();
    let mut quoted = false;
    while let Some(c) = chars.next() {
        let row = rows.last_mut().expect("there is always one row");
        let here = row.last_mut().expect("there is always one cell");
        match c {
            '"' if quoted && chars.peek() == Some(&'"') => {
                chars.next();
                here.push('"');
            }
            '"' if quoted => quoted = false,
            '"' if here.is_empty() => quoted = true,
            '\t' if !quoted => row.push(String::new()),
            '\r' if !quoted => {}
            '\n' if !quoted => rows.push(vec![String::new()]),
            c => here.push(c),
        }
    }
    rows
}

pub fn join(rows: &[Vec<String>]) -> String {
    let one = |c: &String| match c.contains(['\t', '\n', '"']) {
        true => format!("\"{}\"", c.replace('"', "\"\"")),
        false => c.clone(),
    };
    let line = |r: &Vec<String>| r.iter().map(one).collect::<Vec<_>>().join("\t");
    rows.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// The range that will be filled if this table is pasted starting at `start`.
pub fn span(start: (usize, usize), rows: &[Vec<String>]) -> String {
    let wide = rows.iter().map(Vec::len).max().unwrap_or(1).max(1);
    let end = cell_name(start.0 + wide - 1, start.1 + rows.len().max(1) - 1);
    format!("{}:{end}", cell_name(start.0, start.1))
}

/// The table content for the model to read, with row numbers and column names.
pub fn show(rows: &[Vec<String>], start: (usize, usize)) -> String {
    let wide = rows.iter().map(Vec::len).max().unwrap_or(0);
    let heads: Vec<String> = (0..wide)
        .map(|i| cell_name(start.0 + i, 1).trim_end_matches('1').to_string())
        .collect();
    let mut out = format!("row\t{}\n", heads.join("\t"));
    for (i, r) in rows.iter().enumerate() {
        let cells: Vec<String> = r.iter().map(|c| c.replace(['\n', '\t'], " ")).collect();
        out += &format!("{}\t{}\n", start.1 + i, cells.join("\t"));
    }
    out
}

/// Cells whose content does not match. Formulas are skipped because what is read is the result, and
/// numbers are compared without formatting, because "Rp144.000" is 144000.
pub fn differences(
    want: &[Vec<String>],
    got: &[Vec<String>],
    start: (usize, usize),
) -> Vec<String> {
    let plain = |s: &str| {
        let s = s.trim().to_lowercase();
        let digits: String = s.chars().filter(char::is_ascii_digit).collect();
        let mostly = digits.len() * 2 >= s.chars().filter(|c| !c.is_whitespace()).count();
        match digits.is_empty() || !mostly {
            true => s.split_whitespace().collect::<Vec<_>>().join(" "),
            // 1.200,00 and 1200 are the same.
            false => digits
                .trim_start_matches('0')
                .trim_end_matches('0')
                .to_string(),
        }
    };
    let mut out = vec![];
    for (y, row) in want.iter().enumerate() {
        for (x, w) in row.iter().enumerate() {
            let g = got.get(y).and_then(|r| r.get(x)).map_or("", String::as_str);
            if w.starts_with('=') {
                let broken = ["#ERROR", "#NAME", "#REF", "#VALUE", "#N/A", "#DIV"];
                if g.is_empty() || broken.iter().any(|b| g.starts_with(b)) {
                    let name = cell_name(start.0 + x, start.1 + y);
                    out.push(format!("{name} formula {w:?} gives {g:?}"));
                }
            } else if plain(w) != plain(g) {
                let name = cell_name(start.0 + x, start.1 + y);
                out.push(format!("{name} should be {w:?} but is {g:?}"));
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rows(r: &[&[&str]]) -> Vec<Vec<String>> {
        r.iter()
            .map(|r| r.iter().map(|c| (*c).to_string()).collect())
            .collect()
    }

    #[test]
    fn addresses() {
        assert_eq!(cell("C7"), Some((3, 7)));
        assert_eq!(cell("'Data 1'!$AA$10"), Some((27, 10)));
        assert_eq!((cell("7"), cell("C"), cell("C0")), (None, None, None));
        for n in [1, 26, 27, 52, 703] {
            assert_eq!(cell(&cell_name(n, 4)), Some((n, 4)));
        }
        assert_eq!(span((9, 1), &rows(&[&["a", "b"], &["c", "d"]])), "I1:J2");
    }

    #[test]
    fn cells_survive_the_clipboard() {
        let t = rows(&[
            &["Nama", "Catatan"],
            &["Rani", "baris 1\nbaris \"2\""],
            &["", "x"],
        ]);
        assert_eq!(parse(&join(&t)), t);
        assert_eq!(parse("a\tb\r\nc\td\r\n"), rows(&[&["a", "b"], &["c", "d"]]));
        assert!(show(&t, (3, 5)).starts_with("row\tC\tD\n5\tNama\tCatatan\n6\tRani"));
    }

    #[test]
    fn only_real_mistakes_are_reported() {
        let want = rows(&[&["144000", "=B2*12", "Gagal bayar"], &["20", "=X9", "OK"]]);
        let got = rows(&[
            &["Rp144.000", "Rp1.728.000", "Gagal bayar"],
            &["20,00", "#REF!", "Oke"],
        ]);
        let d = differences(&want, &got, (2, 2));
        assert_eq!(d.len(), 2, "{d:?}");
        assert!(d[0].starts_with("C3 formula") && d[1].starts_with("D3 should be"));
    }
}
