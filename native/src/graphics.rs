#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Motion Graphics Pro, for titles, logos and everything that moves.
fn main() {
    studio::start(studio::suite::Program::Graphics);
}
