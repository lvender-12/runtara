#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod config;
mod core;
mod diagnostics;
mod hosts;
mod package;
mod platform;
mod process;
mod project;
mod terminal;
mod tools;
mod ui;

fn main() {
    app::run();
}
