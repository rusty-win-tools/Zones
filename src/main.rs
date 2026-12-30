#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod plan;
mod ui;

fn main() {
    pulse_ui::run("Zones", ui::Zones::new);
}
