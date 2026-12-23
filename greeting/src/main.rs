mod ui;

use gtk4::gdk;
use gtk4::prelude::*;

const APP_ID: &str = "org.viyos.greeting";
const STYLE_CSS: &str = include_str!("style.css");

fn main() -> gtk4::glib::ExitCode {
    let app = gtk4::Application::builder().application_id(APP_ID).build();

    app.connect_startup(|_| {
        let provider = gtk4::CssProvider::new();
        provider.load_from_string(STYLE_CSS);
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(
                &display,
                &provider,
                gtk4::STYLE_PROVIDER_PRIORITY_APPLICATION,
            );
        }
    });

    app.connect_activate(ui::build_ui);
    app.run()
}
