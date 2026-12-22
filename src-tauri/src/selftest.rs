//! `joki --selftest`: jalanin tugas kecil di Mac asli dengan model tiruan, dipakai di CI.
//! Isinya tetap, jadi nggak bisa dipakai buat nyuruh Joki hal lain.

use crate::{access, app, desktop, notes, screens, settings};
use joki_core::{
    Action, Answer, Cancel, Crew, Desktop, Memory, Model, Observation, Outcome, Pace, Part, Plan,
    Policy, Press, Prompt, Settings, Ui,
};
use std::cell::{Cell, RefCell};
use std::time::{Duration, Instant};
use tauri::AppHandle;

const TEXT: &str = "Halo dari Joki, ditulis tanpa disentuh.";

struct Script(RefCell<Vec<Vec<Action>>>);

impl Model for Script {
    fn next<'a>(&'a self, p: &Prompt, _: &'a Cancel) -> Plan<'a> {
        println!(
            "  model ditanya, layar: {} ({} elemen)",
            p.obs.app,
            p.obs.elements.len()
        );
        for h in p.history {
            println!("    {h}");
        }
        let mut plan = self.0.borrow_mut();
        let next = if plan.is_empty() {
            vec![]
        } else {
            plan.remove(0)
        };
        Box::new(next.into_iter().map(Ok))
    }
}

struct Log<'a>(Instant, &'a AppHandle, Cell<bool>);

impl Ui for Log<'_> {
    fn step(&self, kind: &str, text: &str) {
        println!("  {:>5} ms  {kind}: {text}", self.0.elapsed().as_millis());
        if kind == "click" && text.contains("Delete") {
            self.2.set(true);
        }
        app::emit(self.1, "working", text, "");
    }
    fn confirm(&self, what: &str, why: &str, _: &Cancel) -> Answer {
        println!(
            "  {:>5} ms  izin: {what} ({why})",
            self.0.elapsed().as_millis()
        );
        app::emit(self.1, "confirm", what, why);
        // Kasih waktu buat difoto.
        std::thread::sleep(Duration::from_millis(1500));
        Answer::Yes
    }
    fn ask(&self, _: &str, _: &[String], _: &Cancel) -> Option<String> {
        None
    }
}

fn task(
    app: &AppHandle,
    pace: Pace,
    goal: &str,
    plan: Vec<Vec<Action>>,
) -> Result<(Outcome, bool), String> {
    println!("tugas: {goal}");
    let begun = Instant::now();
    let mac = desktop::Mac::new(pace, app::overlay(app))?;
    let script = Script(RefCell::new(plan));
    let log = Log(begun, app, Cell::new(false));
    let crew = Crew {
        max_steps: 20,
        policy: &Policy::default(),
        desktop: &mac,
        model: &script,
        ui: &log,
        cancel: &Cancel::default(),
        book: &joki_core::NoBook,
    };
    let end = joki_core::run(goal, &crew, &mut Memory::default(), None);
    println!("  {:>5} ms  selesai: {end:?}", begun.elapsed().as_millis());
    Ok((end, log.2.get()))
}

fn check(app: &AppHandle) -> Result<(), String> {
    println!(
        "izin: {}",
        serde_json::to_string(&access::status()).unwrap_or_default()
    );
    if !desktop::accessibility_granted(false) {
        return Err("Accessibility belum aktif di mesin ini.".into());
    }
    let opened = task(app, Pace::Fast, "buka TextEdit", vec![])?;
    if !matches!(opened.0, Outcome::Done(_)) {
        return Err("TextEdit nggak kebuka lewat jalur instan.".into());
    }
    let key = |k: &str| Action::PressKey {
        keys: k.into(),
        times: None,
    };
    let written = task(
        app,
        Pace::Fast,
        "tulis salam di dokumen baru",
        vec![
            vec![
                Action::OpenApp {
                    name: "TextEdit".into(),
                },
                key("cmd+n"),
                Action::TypeText {
                    text: TEXT.into(),
                    id: None,
                    replace: false,
                    into: String::new(),
                },
            ],
            vec![Action::Done {
                summary: "beres".into(),
                expect: String::new(),
            }],
        ],
    )?;
    if !matches!(written.0, Outcome::Done(_)) {
        return Err("Rangkaian tugasnya nggak selesai.".into());
    }
    let mac = desktop::Mac::new(Pace::Fast, |_| {})?;
    let mut times = vec![];
    let mut seen = Observation::default();
    for _ in 0..10 {
        let t = Instant::now();
        seen = mac.observe(false)?;
        times.push(t.elapsed().as_micros() as f64 / 1000.0);
    }
    times.sort_by(f64::total_cmp);
    println!(
        "baca layar: median {:.1} ms, {} elemen",
        times[5],
        seen.elements.len()
    );
    let value = seen.focus.map(|f| f.value).unwrap_or_default();
    println!("isi dokumen: {value:?}");
    if !value.contains(TEXT) {
        return Err("Teksnya nggak masuk ke dokumen.".into());
    }
    let title = seen.window;
    let closed = task(
        app,
        Pace::Slow,
        "tutup dokumen tanpa disimpan",
        vec![
            vec![
                key("cmd+w"),
                Action::ClickText {
                    label: "Delete".into(),
                    how: Press::Left,
                },
            ],
            vec![Action::Done {
                summary: "beres".into(),
                expect: String::new(),
            }],
        ],
    )?;
    let after = mac.observe(false)?.window;
    println!("jendela: {title:?} jadi {after:?}");
    if !closed.1 {
        return Err("App-nya nggak nanya simpan, berarti teksnya bisa hilang diam-diam.".into());
    }
    let kept = std::process::Command::new("/usr/bin/pbpaste").output();
    let kept = kept.map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    println!("clipboard: {kept:?}");
    if kept.as_deref().unwrap_or_default() != "punya user" {
        return Err("Clipboard user nggak balik.".into());
    }
    if matches!(closed.0, Outcome::Done(_)) && after != title {
        Ok(())
    } else {
        Err("Dokumennya nggak ketutup.".into())
    }
}

/// Halaman panjang di Safari: cari teks yang jauh, geser slider, isi kolom, dan pilih menu.
fn browse(app: &AppHandle) -> Result<(), String> {
    let mut html = String::from(
        "<!doctype html><meta charset=utf-8><title>Halaman uji</title>\
         <style>header{position:sticky;top:0;background:#fff;padding:12px}</style>\
         <header><label>Terang <input type=range min=0 max=10 value=2 aria-label=Terang></label>\
         <input aria-label=Nama> <input aria-label=Kota value=Jakarta>\
         <input aria-label=Kode value=A onpaste='return false'>\
         <button onclick=\"this.textContent='Tersimpan'\">Simpan</button> <button>Diam</button></header>",
    );
    for i in 1..=90 {
        html += &format!(
            "<h2>Bagian {i}</h2><p>{}</p>",
            "Isi bagian ini. ".repeat(30)
        );
        if i == 71 {
            html += "<h2>Kontak Kami</h2>";
        }
    }
    let path = std::env::temp_dir().join("joki-uji.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    let _ = std::process::Command::new("/usr/bin/open")
        .args(["-a", "Safari"])
        .arg(&path)
        .status();
    let mac = desktop::Mac::new(Pace::Fast, |_| {})?;
    let mut seen = Observation::default();
    for _ in 0..40 {
        std::thread::sleep(Duration::from_millis(500));
        seen = mac.observe(false).unwrap_or_default();
        if seen.bundle_id != "com.apple.Safari" {
            println!("  yang di depan masih {:?}", seen.app);
            let safari = Action::OpenApp {
                name: "Safari".into(),
            };
            let _ = mac.perform(&safari, &Cancel::default());
        } else if seen.shows("Bagian 1") && !seen.shows("Stop loading") {
            break;
        }
    }
    for e in seen
        .elements
        .iter()
        .filter(|e| e.role != "AXMenuBarItem")
        .take(24)
    {
        println!("  [{}] {} {:?} = {:?}", e.id, e.role, e.label, e.value);
    }
    let id = |name: &str| {
        let e = seen
            .elements
            .iter()
            .find(|e| e.label == name && e.role != "AXStaticText");
        e.map(|e| e.id)
            .ok_or(format!("{name} nggak kebaca di Safari"))
    };
    let scroll = |lines| Action::Scroll {
        lines,
        across: 0,
        id: None,
    };
    let done = || Action::Done {
        summary: "beres".into(),
        expect: String::new(),
    };
    let press = |label: &str| Action::ClickText {
        label: label.into(),
        how: Press::Left,
    };
    let plan = vec![
        vec![
            Action::SetValue {
                id: id("Terang")?,
                value: 7.0,
            },
            Action::TypeText {
                text: "Joki".into(),
                id: Some(id("Nama")?),
                replace: false,
                into: String::new(),
            },
            Action::TypeText {
                text: "Bandung".into(),
                id: Some(id("Kota")?),
                replace: true,
                into: String::new(),
            },
            Action::TypeText {
                text: "XYZ".into(),
                id: Some(id("Kode")?),
                replace: false,
                into: String::new(),
            },
            press("Simpan"),
            press("Diam"),
        ],
        vec![Action::ScrollTo {
            text: "Kontak Kami".into(),
        }],
        vec![scroll(-15), scroll(200)],
        vec![Action::Menu {
            path: "View > Zoom In".into(),
        }],
        vec![done()],
        vec![done()],
    ];
    let end = task(app, Pace::Fast, "jelajahi halaman uji", plan)?;
    let page = mac.read_page(None)?;
    // Halamannya sudah digulir, tapi kepalanya nempel di atas.
    let last = mac.observe(false)?;
    println!(
        "halaman: {} huruf, sampai bagian 30: {}",
        page.len(),
        page.contains("Bagian 30")
    );
    let value = |name: &str| {
        let e = last
            .elements
            .iter()
            .find(|e| e.label == name && e.role != "AXStaticText");
        e.map(|e| e.value.clone()).unwrap_or_default()
    };
    let mut wrong = vec![];
    for (name, want) in [
        ("Terang", "7"),
        ("Nama", "Joki"),
        ("Kota", "Bandung"),
        ("Kode", "XYZ"),
    ] {
        let got = value(name);
        println!("{name}: {got:?}");
        if !got.contains(want) {
            wrong.push(format!("{name} isinya {got:?}, harusnya {want}"));
        }
    }
    if !last.shows("Tersimpan") {
        wrong.push("tombol Simpan nggak kepencet".into());
    }
    if !page.contains("Bagian 30") {
        wrong.push("isi halamannya nggak kebaca".into());
    }
    if !matches!(end.0, Outcome::Done(_)) {
        wrong.push(format!("tugasnya berakhir {:?}", end.0));
    }
    let find = |name: &str| last.elements.iter().find(|e| e.label == name).map(|e| e.id);
    let note = Action::Write {
        text: "- **Terang** jadi 7\n- **Nama** diisi Joki\n\nSisanya nggak disentuh.".into(),
        title: "Yang berubah".into(),
        id: None,
        place: String::new(),
        keep: false,
    };
    let mut show = vec![note];
    show.extend(find("Diam").map(|id| Action::Mark {
        id,
        label: "Tombol ini diam".into(),
    }));
    let want = show.len();
    show.push(done());
    let shown = task(app, Pace::Fast, "tunjukin yang berubah", vec![show])?;
    std::thread::sleep(Duration::from_millis(1500));
    println!("catatan di layar: {}, {:?}", notes::count(), shown.0);
    if notes::count() != want {
        wrong.push(format!(
            "catatannya ada {}, harusnya {want}",
            notes::count()
        ));
    }
    // Kasih waktu buat difoto.
    std::thread::sleep(Duration::from_millis(3500));
    task(app, Pace::Fast, "hapus catatan", vec![])?;
    std::thread::sleep(Duration::from_millis(2500));
    if notes::any() {
        wrong.push("catatannya nggak hilang".into());
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// App yang menggambar semuanya sendiri: macOS cuma lihat satu kotak, jadi tulisan dan tombolnya
/// harus dibaca dari gambarnya.
fn drawn(app: &AppHandle) -> Result<(), String> {
    let html = r#"<!doctype html><meta charset=utf-8><title>Studio Gambar</title>
<style>body{margin:0;overflow:hidden;background:#23262e}</style><canvas id=c></canvas><script>
const c=document.getElementById('c'),g=c.getContext('2d');let saved=false,n=0;
const B=[['Simpan Proyek',60,60],['Ekspor Video',300,60],['Hapus Semua',540,60]];
function draw(){const k=devicePixelRatio;c.width=innerWidth*k;c.height=innerHeight*k;c.style.width=innerWidth+'px';
g.scale(k,k);g.fillStyle='#23262e';g.fillRect(0,0,innerWidth,innerHeight);g.font='600 17px Helvetica';
for(const [t,x,y] of B){g.fillStyle='#3a4050';g.fillRect(x,y,200,40);g.fillStyle='#fff';g.fillText(t,x+34,y+26)}
g.fillStyle='#cfd6e4';g.fillText(saved?'Proyek sudah tersimpan':'Belum ada perubahan',60,170);
g.fillText('Lapisan 1',60,230);g.fillText('Lapisan 2',60,265);
g.strokeStyle='#fff';g.lineWidth=3;g.strokeRect(62,330,20,20);g.beginPath();g.arc(132,340,11,0,7);g.stroke();
g.beginPath();g.moveTo(180,350);g.lineTo(192,330);g.lineTo(204,350);g.closePath();g.stroke()}
c.onclick=e=>{for(const [t,x,y] of B)if(e.clientX>x&&e.clientX<x+200&&e.clientY>y&&e.clientY<y+40&&t[0]=='S')saved=true;n++;draw()};
onresize=draw;draw();</script>"#;
    let path = std::env::temp_dir().join("joki-kanvas.html");
    std::fs::write(&path, html).map_err(|e| e.to_string())?;
    let open = || {
        std::process::Command::new("/usr/bin/open")
            .args(["-a", "Safari"])
            .arg(&path)
            .status()
    };
    let _ = open();
    let mac = desktop::Mac::new(Pace::Fast, |_| {})?;
    let mut seen = Observation::default();
    for i in 0..24 {
        std::thread::sleep(Duration::from_millis(500));
        seen = mac.observe(false).unwrap_or_default();
        if seen.shows("Simpan Proyek") {
            break;
        }
        if i == 12 {
            let _ = open();
        }
    }
    let begun = Instant::now();
    let again = mac.observe(false)?;
    println!(
        "digambar sendiri: {:?}, baca lagi {} ms, area {:?}",
        seen.drawn,
        begun.elapsed().as_millis(),
        again.area
    );
    let icons = seen.elements.iter().filter(|e| e.role == "AXSeenIcon");
    println!("ikon: {}", icons.clone().count());
    for e in seen
        .elements
        .iter()
        .filter(|e| e.role.starts_with("AXSeen"))
    {
        println!("  [{}] {} {:?} {:?}", e.id, e.role, e.label, e.at);
    }
    let click = |label: &str| Action::ClickText {
        label: label.into(),
        how: Press::Left,
    };
    let plan = vec![
        vec![
            click("Simpan Proyek"),
            Action::Done {
                summary: "beres".into(),
                expect: "Proyek sudah tersimpan".into(),
            },
        ],
        vec![Action::Done {
            summary: "nggak kebukti".into(),
            expect: String::new(),
        }],
    ];
    let end = task(app, Pace::Fast, "simpan proyeknya", plan)?;
    match end.0 {
        Outcome::Done(s) if s == "beres" && icons.count() >= 3 => Ok(()),
        o => Err(format!("app yang menggambar sendiri belum beres: {o:?}")),
    }
}

/// Dua monitor: Safari di layar utama, dokumen dan island di layar kedua.
fn two_screens(app: &AppHandle) -> Result<(), String> {
    use tauri::Manager;
    let all = screens::displays();
    println!("layar: {all:?}");
    let Some(second) = all.get(1).copied() else {
        return Err("layar kedua nggak nyala".into());
    };
    let path = std::env::temp_dir().join("joki-layar.txt");
    std::fs::write(&path, "Rahasia layar kedua: kuda nil ungu").map_err(|e| e.to_string())?;
    let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
    let _ = std::process::Command::new("/usr/bin/open")
        .args(["-a", "TextEdit"])
        .arg(&path)
        .status();
    sleep(3000);
    let to = objc2_core_foundation::CGPoint {
        x: second.origin.x + 200.0,
        y: second.origin.y + 160.0,
    };
    let mac = desktop::Mac::new(Pace::Fast, |_| {})?;
    let notes = Action::OpenApp {
        name: "TextEdit".into(),
    };
    mac.perform(&notes, &Cancel::default())?;
    println!("jendela dipindah: {}", desktop::move_front_window(to));
    sleep(1500);
    let island = || {
        let w = app.get_webview_window("panel")?;
        let k = w.scale_factor().ok()?;
        w.outer_position()
            .ok()
            .map(|p| (f64::from(p.x) / k, f64::from(p.y) / k))
    };
    let there = |p: Option<(f64, f64)>| {
        p.is_some_and(|(x, y)| {
            (second.origin.x..second.origin.x + second.size.width).contains(&x)
                && (second.origin.y - 1.0..second.origin.y + 60.0).contains(&y)
        })
    };
    let mut wrong = vec![];
    println!("island: {:?}", island());
    if !there(island()) {
        wrong.push("island nggak ikut ke layar kedua");
    }
    let safari = Action::OpenApp {
        name: "Safari".into(),
    };
    mac.perform(&safari, &Cancel::default())?;
    app::look_after_joki("open")?;
    sleep(2500);
    mac.perform(&safari, &Cancel::default())?;
    sleep(1200);
    println!("island: {:?}", island());
    if there(island()) {
        wrong.push("island nggak balik ke layar utama");
    }
    let seen = mac.observe(false)?;
    let around = mac.around();
    println!("di depan: {} | sekitar: {:?}", seen.app, around.screens);
    for w in &around.windows {
        let some: Vec<&String> = w.text.iter().take(5).collect();
        println!(
            "  ({}) layar {} {} own={} {some:?}",
            w.id, w.screen, w.app, w.own
        );
    }
    let note = around.windows.iter().find(|w| w.app == "TextEdit");
    match note {
        Some(w) if w.screen == 2 && w.text.join(" ").contains("kuda nil ungu") => {
            let read = mac.read_page(Some(w.id)).unwrap_or_default();
            if !read.contains("kuda nil ungu") {
                wrong.push("isi jendela di layar kedua nggak kebaca penuh");
            }
            let go = Action::SwitchWindow { window: w.id };
            println!("pindah: {:?}", mac.perform(&go, &Cancel::default()));
            if desktop::frontmost().is_none_or(|f| f.2 != "TextEdit") {
                wrong.push("nggak bisa pindah ke jendela di layar kedua");
            }
        }
        _ => wrong.push("jendela di layar kedua nggak kelihatan"),
    }
    let own = around.windows.iter().find(|w| w.own);
    if own.is_none_or(|w| w.text.is_empty()) {
        wrong.push("jendela Joki sendiri nggak kelihatan");
    }
    match wrong.is_empty() {
        true => Ok(()),
        false => Err(wrong.join("; ")),
    }
}

/// Simpan atau baca key tiruan di Keychain, buat ngecek apa yang terjadi setelah app di-update.
fn keychain(app: &AppHandle, what: &str) -> Result<(), String> {
    if what == "titip" {
        return settings::hand_over(app);
    }
    let s = Settings::default();
    for (part, id) in [(Part::Voice, "elevenlabs"), (Part::Brain, "cerebras")] {
        let e = s.engine(part, id)?;
        match (what, settings::key(&e)) {
            // Key asli user nggak boleh ketimpa.
            ("simpan", None) => settings::set_key(&e, Some("kunci-tiruan"))?,
            ("simpan", Some(_)) => {}
            (_, Some(_)) => println!("key {id} kebaca"),
            (_, None) => return Err(format!("key {id} nggak kebaca")),
        }
    }
    Ok(())
}

pub fn run(app: &AppHandle) -> ! {
    let mode = std::env::args().skip_while(|a| a != "--selftest").nth(1);
    let result = match mode.as_deref() {
        Some("safari") => browse(app),
        Some("layar") => two_screens(app),
        Some("kanvas") => drawn(app),
        Some(m) => keychain(app, m),
        None => check(app),
    };
    let code = match result {
        Ok(()) => {
            println!("LOLOS");
            0
        }
        Err(e) => {
            println!("GAGAL: {e}");
            1
        }
    };
    std::process::exit(code)
}
