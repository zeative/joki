//! Which of the apps the user is already signed in to can be used as the brain, so nobody has to
//! look for an API key first.

use crate::{log, os::apps, settings};
use joki_core::cli::{self, Cli, Login, Ready};
use joki_core::Part;
use std::collections::BTreeMap;
use std::sync::Mutex;
use tauri::{AppHandle, Emitter, Manager};

/// provider id -> what was found
pub type Logins = BTreeMap<&'static str, Login>;

static FOUND: Mutex<Logins> = Mutex::new(Logins::new());
/// Asking takes a few seconds, so it is not done twice at the same time.
static ASKING: Mutex<()> = Mutex::new(());

pub fn known() -> Logins {
    FOUND.lock().unwrap_or_else(|e| e.into_inner()).clone()
}

/// Asks all of them at once. The window hears about each one as soon as it answers.
fn look(app: &AppHandle) -> Logins {
    let _one = ASKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Ok(dir) = app.path().app_data_dir() {
        cli::set_home(dir.join("cli"));
    }
    cli::refresh();
    let s = settings::load(app);
    std::thread::scope(|all| {
        for cli in Cli::ALL {
            let own = s.engine(Part::Brain, cli.id()).map(|e| e.base);
            all.spawn(move || {
                let login = cli.login(&own.unwrap_or_default());
                let mut found = FOUND.lock().unwrap_or_else(|e| e.into_inner());
                if found.insert(cli.id(), login.clone()) != Some(login.clone()) {
                    log::write(&format!("{}: {:?} {}", cli.name(), login.state, login.path));
                }
                let _ = app.emit("logins", &*found);
            });
        }
    });
    known()
}

/// When Joki opens. Somebody without a key for the chosen provider gets the first app they are
/// signed in to. Whoever has a working setup keeps it.
pub fn choose(app: &AppHandle) {
    let found = look(app);
    let mut s = settings::load(app);
    let stuck = s
        .current(Part::Brain)
        .is_ok_and(|e| e.needs_key && settings::key(&e).is_none());
    let mine = Cli::ALL.into_iter().find(|c| {
        let login = found.get(c.id());
        login.is_some_and(|l| l.state == Ready::SignedIn && l.own)
    });
    if let Some(cli) = mine.filter(|_| stuck) {
        s.brain.provider = cli.id().into();
        match settings::save(app, &s) {
            Ok(()) => log::write(&format!("no API key, so {} is used", cli.name())),
            Err(e) => log::write(&e),
        }
        let _ = app.emit("settings", &s);
        let _ = app.emit("logins", &found);
    }
    if let Ok(e) = s.current(Part::Brain) {
        if let Some(cli) = e.cli() {
            cli.warm(&e.base, &e.model);
        }
    }
}

#[tauri::command]
pub async fn find_logins(app: AppHandle) -> Result<(), String> {
    crate::app::blocking(move || {
        look(&app);
        Ok(())
    })
    .await
}

/// Opens the user's terminal with the app's own way to sign in, or its page if it is not there
/// yet. Joki has no part in the sign-in itself. When the user comes back, it is looked up again.
#[tauri::command(async)]
pub fn sign_in(provider: String) -> Result<(), String> {
    let cli = Cli::ALL.into_iter().find(|c| c.id() == provider);
    let cli = cli.ok_or("unknown provider")?;
    match cli.at("") {
        Ok(path) => apps::in_terminal(&path, cli.sign_in(), &cli::home()?),
        Err(_) => {
            apps::show_page(cli.page());
            Ok(())
        }
    }
}
