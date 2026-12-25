//! Tries the apps the user is signed in to, with Joki's real instructions:
//! cargo run -p joki-core --example signed_in -- codex [model] [rounds] [path] [picture.jpg]

use joki_core::cli::{refresh, set_home, Ask, Cli, Piece, Told};
use joki_core::{Cancel, Place, Stream, Wire};
use std::time::Instant;

fn main() {
    let arg = |n: usize| std::env::args().nth(n).unwrap_or_default();
    let begun = Instant::now();
    set_home(std::env::temp_dir().join("joki-signed-in"));
    refresh();
    println!("asked the shell in {:?}", begun.elapsed());
    let (model, rounds, path) = (arg(2), arg(3).parse().unwrap_or(1), arg(4));
    for cli in Cli::ALL {
        if !arg(1).is_empty() && arg(1) != cli.id() {
            continue;
        }
        let begun = Instant::now();
        println!(
            "{}: {:?} in {:?}",
            cli.name(),
            cli.login(&path),
            begun.elapsed()
        );
        if rounds == 0 {
            continue;
        }
        let begun = Instant::now();
        let models = cli.models(&path);
        println!("  models {models:?} in {:?}", begun.elapsed());
        cli.warm(&path, &model);
        std::thread::sleep(std::time::Duration::from_millis(1500));
        let text = std::env::var("ASK").unwrap_or_else(|_| {
            "<goal>open Notes and write: buy milk</goal>\n<history>\n(none)\n</history>\n\
             <screen>\napp: Finder\nwindow: Desktop\n</screen>\n<language>English</language>"
                .into()
        });
        let pictures: Vec<String> = std::fs::read_to_string(arg(5)).into_iter().collect();
        for _ in 0..rounds {
            let ask = Ask {
                model: model.clone(),
                text: text.clone(),
                pictures: pictures.clone(),
                place: Place::new(),
                ..Ask::default()
            };
            let begun = Instant::now();
            let mut stream = Stream::new(Wire::Chat);
            let mut told = Told::default();
            let mut raw = String::new();
            let end = cli.ask(&path, &ask, &Cancel::default(), &mut told, &mut |piece| {
                let new = match piece {
                    Piece::Text(t) => {
                        raw += t;
                        stream.say(t)
                    }
                    Piece::Call(name, input) => stream.call(name, input),
                };
                for a in new {
                    println!("  {:>5} ms {a:?}", begun.elapsed().as_millis());
                }
                !stream.complete
            });
            println!(
                "  {:>5} ms {end:?}, rest {:?}",
                begun.elapsed().as_millis(),
                stream.end()
            );
            println!("  {told:?}\n  {raw}");
        }
    }
}
