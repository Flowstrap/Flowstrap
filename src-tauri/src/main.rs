#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

fn main() {
    if flowstrap_lib::maybe_run_relay_worker() {
        return;
    }
    flowstrap_lib::run()
}
