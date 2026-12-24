//! The apps on this Mac: which one is in front, which exist, and opening them.

use crate::os::{Front, Installed, Whereabouts};
use base64::Engine;
use objc2::rc::{autoreleasepool, Retained};
use objc2::AnyThread;
use objc2_app_kit::{
    NSApplicationActivationOptions, NSApplicationActivationPolicy, NSBitmapImageFileType,
    NSBitmapImageRep, NSRunningApplication, NSWorkspace,
};
use objc2_core_foundation::{CGPoint, CGRect, CGSize};
use objc2_foundation::{NSBundle, NSDictionary, NSString, NSURL};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

pub fn frontmost() -> Option<Front> {
    // Called repeatedly from a thread with no run loop, so the pool is drained manually.
    autoreleasepool(|_| {
        let app = NSWorkspace::sharedWorkspace().frontmostApplication()?;
        let text = |s: Option<Retained<NSString>>| s.map(|s| s.to_string()).unwrap_or_default();
        Some(Front {
            pid: app.processIdentifier(),
            id: text(app.bundleIdentifier()),
            name: text(app.localizedName()),
        })
    })
}

fn app_of(pid: i32) -> Option<Retained<NSRunningApplication>> {
    NSRunningApplication::runningApplicationWithProcessIdentifier(pid)
}

pub fn id_of(pid: i32) -> String {
    let id = app_of(pid).and_then(|a| a.bundleIdentifier());
    id.map(|s| s.to_string()).unwrap_or_default()
}

pub fn is_alive(pid: i32) -> bool {
    app_of(pid).is_some()
}

/// It is gone, and nobody told it to go. How it ended is not known here, so any end counts.
pub fn crashed(pid: i32) -> bool {
    !is_alive(pid)
}

/// Asks politely. macOS may ignore it.
pub fn activate(pid: i32) {
    if let Some(app) = app_of(pid) {
        app.activateWithOptions(NSApplicationActivationOptions::empty());
    }
}

/// Always obeyed. Without that app the Finder comes, which is always there.
pub fn insist(pid: i32) -> Result<(), String> {
    let id = app_of(pid)
        .and_then(|a| a.bundleIdentifier())
        .map(|s| s.to_string());
    launch(&["-b", id.as_deref().unwrap_or("com.apple.finder")])
}

/// Brings that app to the front through Accessibility.
pub fn raise(pid: i32) {
    super::tree::Root::of(pid).0.turn_on("AXFrontmost");
}

/// Installed apps: the name the user reads, and its path. Running ones come first.
pub fn installed() -> Vec<Installed> {
    let mut all = running();
    let home = std::env::var("HOME").unwrap_or_default();
    let mut folders: Vec<PathBuf> = [
        "/Applications",
        "/Applications/Utilities",
        "/System/Applications",
        "/System/Applications/Utilities",
        "/System/Library/CoreServices/Applications",
    ]
    .iter()
    .map(PathBuf::from)
    .collect();
    folders.push(PathBuf::from(home).join("Applications"));
    while let Some(folder) = folders.pop() {
        let Ok(items) = std::fs::read_dir(&folder) else {
            continue;
        };
        for item in items.flatten() {
            let path = item.path();
            let is_app = path.extension().is_some_and(|e| e == "app");
            if is_app && !all.iter().any(|a| a.path == path) {
                let name = path.file_stem().unwrap_or_default().to_string_lossy();
                all.push(Installed {
                    name: name.into_owned(),
                    path,
                });
            } else if !is_app && path.is_dir() && folder == Path::new("/Applications") {
                // Adobe and similar vendors put their apps in their own folders.
                folders.push(path);
            }
        }
    }
    let finder = PathBuf::from("/System/Library/CoreServices/Finder.app");
    if !all.iter().any(|a| a.path == finder) {
        all.push(Installed {
            name: "Finder".into(),
            path: finder,
        });
    }
    all
}

/// Regular apps that are running, not background processes and not Joki.
pub fn running() -> Vec<Installed> {
    autoreleasepool(|_| {
        let own = std::process::id() as i32;
        let apps = NSWorkspace::sharedWorkspace().runningApplications();
        let seen = apps.iter().filter(|a| {
            a.activationPolicy() == NSApplicationActivationPolicy::Regular
                && a.processIdentifier() != own
        });
        seen.filter_map(|a| {
            let path = a.bundleURL()?.path()?.to_string();
            Some(Installed {
                name: a.localizedName()?.to_string(),
                path: PathBuf::from(path),
            })
        })
        .collect()
    })
}

/// Opens an app, a file with its usual app, or a file with that app.
pub fn open(what: &Path, with: Option<&str>) -> Result<(), String> {
    let what = what.to_string_lossy();
    match with {
        Some(app) => launch(&["-a", app, &what]),
        None => launch(&[&what]),
    }
}

/// Opens an address. Returns the app that handles it.
pub fn open_url(url: &str) -> Result<Option<PathBuf>, String> {
    launch(&[url])?;
    Ok(autoreleasepool(|_| {
        let url = NSURL::URLWithString(&NSString::from_str(url))?;
        let app = NSWorkspace::sharedWorkspace().URLForApplicationToOpenURL(&url)?;
        Some(PathBuf::from(app.path()?.to_string()))
    }))
}

/// Opens an address without waiting for anything.
pub fn show_page(url: &str) {
    let _ = Command::new("/usr/bin/open").arg(url).spawn();
}

/// Runs a command in a window of the user's own terminal, for something only they can do there.
pub fn in_terminal(path: &Path, args: &[&str], home: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    // Terminal runs such a file when it is opened, and needs no permission for it.
    let file = home.join("terminal.command");
    let path = path.to_string_lossy().replace('\'', "'\\''");
    let text = format!("#!/bin/sh\nclear\nexec '{path}' {}\n", args.join(" "));
    std::fs::write(&file, text)
        .and_then(|()| std::fs::set_permissions(&file, PermissionsExt::from_mode(0o700)))
        .map_err(|e| e.to_string())?;
    launch(&[&file.to_string_lossy()])
}

/// Opens the app with these arguments, without waiting for it.
pub fn start_with(app: &Path, args: &[&str]) -> Result<(), String> {
    let mut open = Command::new("/usr/bin/open")
        .arg("-a")
        .arg(app)
        .arg("--args")
        .args(args)
        .spawn()
        .map_err(|e| e.to_string())?;
    // If the app hangs, this command never returns.
    std::thread::spawn(move || open.wait());
    Ok(())
}

/// A program with exactly that name is running.
pub fn has_process(name: &str) -> bool {
    let found = Command::new("/usr/bin/pgrep").args(["-x", name]).output();
    found.is_ok_and(|o| !o.stdout.is_empty())
}

/// Follows an app on its way to the front.
pub struct Tracker<'a> {
    path: &'a Path,
    /// An app's location can have two names, for example Safari. The identifier is always one.
    id: Option<String>,
}

impl<'a> Tracker<'a> {
    pub fn new(path: &'a Path) -> Self {
        let id = autoreleasepool(|_| {
            let path = NSString::from_str(&path.to_string_lossy());
            Some(
                NSBundle::bundleWithPath(&path)?
                    .bundleIdentifier()?
                    .to_string(),
            )
        });
        Self { path, id }
    }

    /// Its process, if it is in front.
    pub fn front(&self) -> Option<i32> {
        autoreleasepool(|_| {
            let front = NSWorkspace::sharedWorkspace().frontmostApplication()?;
            let same = match &self.id {
                Some(id) => front
                    .bundleIdentifier()
                    .is_some_and(|b| b.to_string() == *id),
                None => front
                    .bundleURL()
                    .and_then(|u| u.path())
                    .is_some_and(|p| Path::new(&p.to_string()) == self.path),
            };
            same.then(|| front.processIdentifier())
        })
    }

    /// Slower than `front`, so it is not asked at every turn.
    pub fn whereabouts(&self) -> Whereabouts {
        autoreleasepool(|_| {
            let Some(id) = &self.id else {
                return Whereabouts::Away;
            };
            let id = NSString::from_str(id);
            let running = NSRunningApplication::runningApplicationsWithBundleIdentifier(&id);
            match running.firstObject() {
                Some(a) if a.isFinishedLaunching() => Whereabouts::Behind(a.processIdentifier()),
                Some(_) => Whereabouts::Starting,
                None => Whereabouts::Away,
            }
        })
    }
}

/// Never waits forever: an app that hangs while opening would make this command never return.
fn launch(args: &[&str]) -> Result<(), String> {
    const MOST: Duration = Duration::from_secs(25);
    let mut child = Command::new("/usr/bin/open")
        .args(args)
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let begun = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(s)) if s.success() => return Ok(()),
            Ok(Some(_)) => {
                let mut said = String::new();
                if let Some(mut e) = child.stderr.take() {
                    let _ = std::io::Read::read_to_string(&mut e, &mut said);
                }
                return Err(said.trim().to_string());
            }
            Ok(None) if begun.elapsed() > MOST => {
                // The app itself is not killed, only the process waiting on it.
                let _ = child.kill();
                let _ = child.wait();
                return Err(match super::access::permission_asked() {
                    true => "macOS is asking on screen whether this may be opened. Only the user \
                             can answer that. Tell them with `ask`"
                        .into(),
                    false => "it did not finish opening within 25 seconds. It may hang: look at \
                              the screen, wait for it, or use another app"
                        .into(),
                });
            }
            Ok(None) => std::thread::sleep(Duration::from_millis(15)),
            Err(e) => return Err(e.to_string()),
        }
    }
}

/// The real icon of an installed app, as a data URL. `browser` means the user's default browser.
pub fn icon(id: &str) -> Option<String> {
    autoreleasepool(|_| {
        let ws = NSWorkspace::sharedWorkspace();
        let url = if id == "browser" {
            let web = NSURL::URLWithString(&NSString::from_str("https://example.com"))?;
            ws.URLForApplicationToOpenURL(&web)?
        } else {
            ws.URLForApplicationWithBundleIdentifier(&NSString::from_str(id))?
        };
        let icon = ws.iconForFile(&*url.path()?);
        // Twice the displayed size, so it is sharp on Retina screens.
        let mut size = CGRect {
            origin: CGPoint::default(),
            size: CGSize {
                width: 96.0,
                height: 96.0,
            },
        };
        let image = unsafe { icon.CGImageForProposedRect_context_hints(&mut size, None, None) }?;
        let bitmap = NSBitmapImageRep::initWithCGImage(NSBitmapImageRep::alloc(), &image);
        let png = unsafe {
            bitmap.representationUsingType_properties(
                NSBitmapImageFileType::PNG,
                &NSDictionary::new(),
            )
        }?;
        let b64 = base64::engine::general_purpose::STANDARD.encode(png.to_vec());
        Some(format!("data:image/png;base64,{b64}"))
    })
}
