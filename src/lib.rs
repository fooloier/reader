pub mod app;
mod reading;
mod settings;
mod shelf;
mod ui;

pub use app::ReaderApp;
use nsh_core::prelude::*;

pub fn reader_tokens() -> nsh_core::element::Tokens {
    nsh_base::Theme::from_json(include_str!("ui/theme.json"))
        .expect("Reader theme")
        .into_tokens()
}

#[native_module("reader/native")]
fn native(registry: &mut Registry) {
    #[cfg(target_os = "linux")]
    configure_wayland();
    registry.register::<ReaderApp>();
    registry.assets(ely_nsh_base::assets());
}

#[cfg(target_os = "linux")]
pub fn configure_wayland() {
    nsh_platform_linux::gtk4::gdk::set_allowed_backends("wayland");
}

#[nsh_core::element::native_components(linux)]
pub fn configure_text_rendering(_: &nsh_platform_linux::Components) {
    use nsh_platform_linux::gtk4::{Settings, glib, prelude::*};

    let Some(settings) = Settings::default() else {
        return;
    };
    let Some(property) = settings.find_property("gtk-font-rendering") else {
        return;
    };
    let value = settings.property_value(property.name());
    if let Some((modes, current)) = glib::EnumValue::from_value(&value)
        && current.nick() == "automatic"
        && let Some(manual) = modes.to_value_by_nick("manual")
    {
        // GSK sizes its glyph cache from NSH’s unhinted metrics. Hinted ink can extend past it.
        settings.set_gtk_xft_hinting(0);
        settings.set_gtk_hint_font_metrics(false);
        settings.set_property(property.name(), manual);
    }
}
