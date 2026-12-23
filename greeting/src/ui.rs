use gtk4::gdk;
use gtk4::gio;
use gtk4::glib;
use gtk4::prelude::*;
use std::fs;
use std::path::PathBuf;
use std::process::Command;

const VIYOS_LOGO_SVG: &[u8] = include_bytes!("../../brands/viyos.svg");

pub fn build_ui(app: &gtk4::Application) {
    let window = gtk4::ApplicationWindow::builder()
        .application(app)
        .title("Tentang VIYOs")
        .default_width(540)
        .default_height(580)
        .build();
    window.add_css_class("viyos-window");

    let root_vbox = gtk4::Box::new(gtk4::Orientation::Vertical, 0);

    // Top white banner (classic winver style)
    root_vbox.append(&build_banner());

    // Scrollable classic gray body
    let body = build_body();
    let scroll = gtk4::ScrolledWindow::builder()
        .hscrollbar_policy(gtk4::PolicyType::Never)
        .vscrollbar_policy(gtk4::PolicyType::Automatic)
        .hexpand(true)
        .vexpand(true)
        .build();
    scroll.set_child(Some(&body));
    root_vbox.append(&scroll);

    // Bottom classic footer bar
    root_vbox.append(&build_footer(&window));

    window.set_child(Some(&root_vbox));
    window.present();
}

fn load_logo_picture(size: i32) -> gtk4::Image {
    let bytes = glib::Bytes::from_static(VIYOS_LOGO_SVG);
    let stream = gio::MemoryInputStream::from_bytes(&bytes);
    if let Ok(pixbuf) = gtk4::gdk_pixbuf::Pixbuf::from_stream_at_scale(
        &stream,
        size,
        size,
        true,
        gio::Cancellable::NONE,
    ) {
        let texture = gdk::Texture::for_pixbuf(&pixbuf);
        let img = gtk4::Image::from_paintable(Some(&texture));
        img.set_pixel_size(size);
        return img;
    }
    let img = gtk4::Image::from_icon_name("viyos-logo");
    img.set_pixel_size(size);
    img
}

fn build_banner() -> gtk4::Box {
    let banner = gtk4::Box::new(gtk4::Orientation::Horizontal, 16);
    banner.add_css_class("banner-header");
    banner.set_halign(gtk4::Align::Fill);

    let logo = load_logo_picture(56);
    banner.append(&logo);

    let text_box = gtk4::Box::new(gtk4::Orientation::Vertical, 2);
    text_box.set_valign(gtk4::Align::Center);

    let title = gtk4::Label::new(Some("VIYOs"));
    title.set_halign(gtk4::Align::Start);
    title.add_css_class("banner-title");

    let subtitle = gtk4::Label::new(Some("Panduan Singkat Pengguna"));
    subtitle.set_halign(gtk4::Align::Start);
    subtitle.add_css_class("banner-subtitle");

    text_box.append(&title);
    text_box.append(&subtitle);
    banner.append(&text_box);

    banner
}

fn build_body() -> gtk4::Box {
    let body = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    body.add_css_class("body-area");

    let intro = gtk4::Label::new(Some(
        "Selamat datang di VIYOs Desktop (berbasis Debian).\nAkun bawaan: viyos  |  Kata sandi: viyos",
    ));
    intro.set_halign(gtk4::Align::Start);
    intro.set_wrap(true);
    intro.set_selectable(true);
    intro.add_css_class("info-text");
    body.append(&intro);

    body.append(&etched_separator());

    // Section: sudo vi
    body.append(&section_heading("Pasang & Hapus Aplikasi (sudo vi)"));
    let vi_cmds = [
        ("sudo vi install <aplikasi>", "Memasang aplikasi baru (contoh: sudo vi install htop)"),
        ("sudo vi install -y <aplikasi>", "Memasang aplikasi langsung tanpa konfirmasi"),
        ("sudo vi uninstall <aplikasi>", "Menghapus aplikasi yang sudah terpasang"),
    ];
    for (cmd, desc) in vi_cmds {
        body.append(&build_cmd_item(cmd, desc));
    }

    body.append(&etched_separator());

    // Section: sudo runitrs
    body.append(&section_heading("Kelola Layanan (sudo runitrs)"));
    let runitrs_cmds = [
        ("sudo runitrs list", "Melihat daftar semua layanan dan statusnya"),
        ("sudo runitrs status <layanan>", "Memeriksa kondisi layanan tertentu"),
        ("sudo runitrs start <layanan>", "Menyalakan layanan secara manual"),
        ("sudo runitrs stop <layanan>", "Menghentikan layanan yang sedang berjalan"),
    ];
    for (cmd, desc) in runitrs_cmds {
        body.append(&build_cmd_item(cmd, desc));
    }

    body.append(&etched_separator());

    // Section: Lainnya
    body.append(&section_heading("Perintah Lainnya"));
    body.append(&build_cmd_item(
        "sudo apt update && sudo apt upgrade",
        "Memperbarui daftar aplikasi dan sistem ke versi terbaru",
    ));

    body.append(&etched_separator());

    let author_lbl = gtk4::Label::new(None);
    author_lbl.set_halign(gtk4::Align::Start);
    author_lbl.set_wrap(true);
    author_lbl.add_css_class("info-text");
    author_lbl.set_markup(
        "Dibuat oleh Yohanes Oktanio\nGitHub: <a href=\"https://github.com/yohanesokta\">github.com/yohanesokta</a>  |  Instagram: <a href=\"https://instagram.com/yohanesoktanio\">@yohanesoktanio</a>",
    );
    body.append(&author_lbl);

    body
}

fn etched_separator() -> gtk4::Box {
    let sep = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    sep.add_css_class("etched-line");
    sep.set_margin_top(4);
    sep.set_margin_bottom(2);
    sep
}

fn section_heading(text: &str) -> gtk4::Label {
    let lbl = gtk4::Label::new(Some(text));
    lbl.set_halign(gtk4::Align::Start);
    lbl.add_css_class("section-heading");
    lbl
}

fn build_cmd_item(cmd: &str, desc: &str) -> gtk4::Box {
    let wrapper = gtk4::Box::new(gtk4::Orientation::Vertical, 3);

    let desc_lbl = gtk4::Label::new(Some(desc));
    desc_lbl.set_halign(gtk4::Align::Start);
    desc_lbl.set_wrap(true);
    desc_lbl.add_css_class("cmd-desc");

    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    row.add_css_class("cmd-row");

    let cmd_lbl = gtk4::Label::new(Some(cmd));
    cmd_lbl.set_halign(gtk4::Align::Start);
    cmd_lbl.set_hexpand(true);
    cmd_lbl.set_selectable(true);
    cmd_lbl.add_css_class("cmd-label");

    let copy_btn = gtk4::Button::with_label("Salin");
    copy_btn.add_css_class("copy-button");
    let cmd_str = cmd.to_string();
    copy_btn.connect_clicked(move |btn| {
        if let Some(display) = gdk::Display::default() {
            display.clipboard().set_text(&cmd_str);
            btn.set_label("Disalin");
            let btn_weak = btn.downgrade();
            glib::timeout_add_local_once(std::time::Duration::from_millis(1200), move || {
                if let Some(b) = btn_weak.upgrade() {
                    b.set_label("Salin");
                }
            });
        }
    });

    row.append(&cmd_lbl);
    row.append(&copy_btn);

    wrapper.append(&desc_lbl);
    wrapper.append(&row);
    wrapper
}

fn build_footer(window: &gtk4::ApplicationWindow) -> gtk4::Box {
    let footer = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    footer.add_css_class("footer-bar");

    let autostart_check = gtk4::CheckButton::with_label("Tampilkan saat login");
    autostart_check.add_css_class("autostart-check");
    autostart_check.set_active(is_autostart_enabled());
    autostart_check.connect_toggled(|chk| {
        set_autostart_enabled(chk.is_active());
    });

    let spacer = gtk4::Box::new(gtk4::Orientation::Horizontal, 0);
    spacer.set_hexpand(true);

    let term_btn = gtk4::Button::with_label("Buka Terminal");
    term_btn.add_css_class("classic-button");
    term_btn.connect_clicked(|_| {
        launch_terminal();
    });

    let ok_btn = gtk4::Button::with_label("OK");
    ok_btn.add_css_class("classic-button");
    let win_clone = window.clone();
    ok_btn.connect_clicked(move |_| {
        win_clone.close();
    });

    footer.append(&autostart_check);
    footer.append(&spacer);
    footer.append(&term_btn);
    footer.append(&ok_btn);

    footer
}

fn autostart_file_path() -> Option<PathBuf> {
    std::env::var_os("HOME").map(|h| {
        PathBuf::from(h)
            .join(".config")
            .join("autostart")
            .join("viyos-greeting.desktop")
    })
}

fn is_autostart_enabled() -> bool {
    let Some(path) = autostart_file_path() else {
        return false;
    };
    if !path.exists() {
        return false;
    }
    let content = fs::read_to_string(&path).unwrap_or_default();
    !content.contains("Hidden=true")
}

fn set_autostart_enabled(enabled: bool) {
    let Some(path) = autostart_file_path() else {
        return;
    };
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    let content = format!(
        "[Desktop Entry]\nType=Application\nName=VIYOs Greeting\nComment=Panduan cepat VIYOs\nExec=/usr/bin/viyos-greeting\nIcon=viyos-logo\nTerminal=false\nX-GNOME-Autostart-enabled={}\nHidden={}\n",
        if enabled { "true" } else { "false" },
        if enabled { "false" } else { "true" }
    );
    let _ = fs::write(path, content);
}

fn launch_terminal() {
    for term in ["xfce4-terminal", "x-terminal-emulator", "alacritty", "kitty"] {
        if Command::new(term).spawn().is_ok() {
            return;
        }
    }
}
