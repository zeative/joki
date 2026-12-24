#[cfg(not(target_os = "macos"))]
compile_error!("Joki only supports macOS for now. To test the core: cargo test -p joki-core");

#[cfg(target_os = "macos")]
mod access;
#[cfg(target_os = "macos")]
mod app;
#[cfg(target_os = "macos")]
mod capture;
#[cfg(target_os = "macos")]
mod desktop;
#[cfg(target_os = "macos")]
mod ears;
mod eyes;
mod footage;
#[cfg(target_os = "macos")]
mod island;
mod jobs;
#[cfg(target_os = "macos")]
mod live;
#[cfg(target_os = "macos")]
mod log;
#[cfg(target_os = "macos")]
mod logins;
#[cfg(target_os = "macos")]
mod net;
mod notes;
#[cfg(target_os = "macos")]
mod screens;
mod scripts;
mod selftest;
#[cfg(target_os = "macos")]
mod settings;
mod sight;
#[cfg(target_os = "macos")]
mod speech;
#[cfg(target_os = "macos")]
mod store;
#[cfg(target_os = "macos")]
mod takeover;
#[cfg(target_os = "macos")]
mod update;
mod usage;

#[cfg(target_os = "macos")]
fn main() {
    app::run()
}
