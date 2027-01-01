#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
//! Motion Picture Pro, the video editor.
fn main() {
    studio::start(studio::suite::Program::Picture);
}
