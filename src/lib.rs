pub mod app;
mod reading;
mod settings;
mod shelf;
mod ui;

pub use app::ReaderApp;
use nsh_core::prelude::*;

#[native_module("reader/native")]
fn native(registry: &mut Registry) {
    registry.register::<ReaderApp>();
}
