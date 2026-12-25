// A window program on Windows, so no console appears next to it.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
// Where a primitive is still missing, its types cannot exist, so the compiler sees that what is built
// on them never runs. These warnings come back by themselves when `os::absent` is empty.
#![cfg_attr(
    not(target_os = "macos"),
    allow(
        dead_code,
        unreachable_code,
        unused_assignments,
        unused_mut,
        unused_variables
    )
)]

mod app;
mod desktop;
mod ears;
mod eyes;
mod footage;
mod island;
mod jobs;
mod live;
mod log;
mod logins;
mod net;
mod notes;
mod os;
mod screens;
mod scripts;
mod selftest;
mod settings;
mod sight;
mod speech;
mod store;
mod takeover;
mod update;
mod usage;
mod weights;

fn main() {
    joki_core::run_on(os::HERE);
    os::about::prepare();
    app::run()
}
