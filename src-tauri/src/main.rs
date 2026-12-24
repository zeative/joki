mod app;
mod desktop;
mod ears;
mod eyes;
mod footage;
mod island;
mod jobs;
mod live;
mod log;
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

fn main() {
    joki_core::run_on(os::HERE);
    os::about::prepare();
    app::run()
}
