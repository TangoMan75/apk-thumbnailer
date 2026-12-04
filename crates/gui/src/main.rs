//! GNOME settings application for apk-thumbnailer.
//!
//! The window edits `~/.config/apk-thumbnailer/config.toml` and rewrites the
//! `Exec=` line of `~/.local/share/thumbnailers/apk.thumbnailer`. The flags are
//! baked into the thumbnailer entry because the Nautilus sandbox may not expose
//! `$HOME`.

use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::mpsc;
use std::time::Duration;

use libadwaita as adw;

use adw::prelude::*;
use apk_thumbnailer_core::config::{Config, HARD_MAX_SIZE};
use gtk::prelude::*;
use gtk::{glib, Adjustment};

const APP_ID: &str = "io.github.tangoman75.ApkThumbnailer";

fn main() -> glib::ExitCode {
    let application = adw::Application::builder().application_id(APP_ID).build();
    application.connect_activate(build_window);
    application.run()
}

fn build_window(application: &adw::Application) {
    gtk::Window::set_default_icon_name(APP_ID);

    let settings = Config::load_default();
    let state = Rc::new(RefCell::new(settings.clone()));

    let window = adw::PreferencesWindow::builder()
        .application(application)
        .title("APK Thumbnailer")
        .default_width(560)
        .build();

    let page = adw::PreferencesPage::new();

    // --- Behavior -----------------------------------------------------------
    let behavior = adw::PreferencesGroup::builder()
        .title("Thumbnails")
        .description("Settings are saved immediately and applied to new thumbnails.")
        .build();

    let bundles = adw::SwitchRow::builder()
        .title("Thumbnail Android bundles")
        .subtitle("Read the base APK from .xapk, .apks and .apkm files")
        .active(settings.bundles)
        .build();
    behavior.add(&bundles);

    let max_size = adw::SpinRow::new(
        Some(&Adjustment::new(
            f64::from(settings.max_thumbnail_size),
            16.0,
            f64::from(HARD_MAX_SIZE),
            16.0,
            64.0,
            0.0,
        )),
        1.0,
        0,
    );
    max_size.set_title("Maximum thumbnail size (pixels)");
    behavior.add(&max_size);

    let bundle_max = adw::SpinRow::new(
        Some(&Adjustment::new(
            settings.bundle_max_mib as f64,
            1.0,
            65_536.0,
            16.0,
            256.0,
            0.0,
        )),
        1.0,
        0,
    );
    bundle_max.set_title("Maximum base APK size (MiB)");
    behavior.add(&bundle_max);

    let free_margin = adw::SpinRow::new(
        Some(&Adjustment::new(
            settings.free_space_margin_mib as f64,
            0.0,
            65_536.0,
            16.0,
            256.0,
            0.0,
        )),
        1.0,
        0,
    );
    free_margin.set_title("Required free space before extracting (MiB)");
    behavior.add(&free_margin);

    let debug = adw::SwitchRow::builder()
        .title("Debug logging")
        .subtitle("Write external commands and failures to stderr")
        .active(settings.debug)
        .build();
    behavior.add(&debug);

    page.add(&behavior);

    // --- Maintenance --------------------------------------------------------
    let maintenance = adw::PreferencesGroup::builder()
        .title("Maintenance")
        .build();

    let clear_cache = gtk::Button::with_label("Clear failed thumbnail cache");
    clear_cache.set_halign(gtk::Align::Start);

    let clear_spinner = gtk::Spinner::new();
    clear_spinner.set_valign(gtk::Align::Center);
    clear_spinner.set_visible(false);

    let clear_row = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    clear_row.set_margin_top(6);
    clear_row.set_margin_bottom(6);
    clear_row.set_margin_start(12);
    clear_row.set_margin_end(12);
    clear_row.append(&clear_cache);
    clear_row.append(&clear_spinner);
    maintenance.add(&clear_row);

    {
        let window = window.clone();
        let clear_cache = clear_cache.clone();
        let clear_spinner = clear_spinner.clone();
        clear_cache.connect_clicked(move |button| {
            button.set_sensitive(false);
            clear_spinner.set_visible(true);
            clear_spinner.start();

            // Remove the cache off the main loop so the spinner keeps moving
            // even when the directory contains many entries.
            let (sender, receiver) = mpsc::channel();
            std::thread::spawn(move || {
                let _ = sender.send(clear_failed_cache());
            });

            let window = window.clone();
            let button = button.clone();
            let clear_spinner = clear_spinner.clone();
            glib::timeout_add_local(Duration::from_millis(50), move || {
                let result = match receiver.try_recv() {
                    Ok(result) => result,
                    Err(mpsc::TryRecvError::Empty) => return glib::ControlFlow::Continue,
                    Err(mpsc::TryRecvError::Disconnected) => Err(std::io::Error::other(
                        "cache cleanup task stopped unexpectedly",
                    )),
                };
                clear_spinner.stop();
                clear_spinner.set_visible(false);
                button.set_sensitive(true);
                show_cache_result(window.upcast_ref(), result);
                glib::ControlFlow::Break
            });
        });
    }

    let restart = gtk::Button::with_label("Restart Nautilus");
    restart.set_halign(gtk::Align::Start);
    restart.set_margin_top(6);
    restart.set_margin_bottom(6);
    restart.set_margin_start(12);
    restart.set_margin_end(12);
    restart.connect_clicked(|_| {
        let _ = std::process::Command::new("nautilus").arg("-q").status();
    });
    maintenance.add(&restart);

    let status = adw::ActionRow::builder()
        .title("Status")
        .subtitle("Settings are saved automatically.")
        .build();
    maintenance.add(&status);

    // Reset: setting the widgets fires the handlers installed below.
    let reset = gtk::Button::with_label("Reset to defaults");
    reset.set_halign(gtk::Align::Start);
    reset.set_margin_top(6);
    reset.set_margin_bottom(6);
    reset.set_margin_start(12);
    reset.set_margin_end(12);
    maintenance.add(&reset);

    page.add(&maintenance);
    window.add(&page);

    // --- Persistence --------------------------------------------------------
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        bundles.connect_active_notify(move |row| {
            state.borrow_mut().bundles = row.is_active();
            persist(&state.borrow(), &status);
        });
    }
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        max_size.connect_value_notify(move |row| {
            state.borrow_mut().max_thumbnail_size = row.value().round() as u32;
            persist(&state.borrow(), &status);
        });
    }
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        bundle_max.connect_value_notify(move |row| {
            state.borrow_mut().bundle_max_mib = row.value().round().max(0.0) as u64;
            persist(&state.borrow(), &status);
        });
    }
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        free_margin.connect_value_notify(move |row| {
            state.borrow_mut().free_space_margin_mib = row.value().round().max(0.0) as u64;
            persist(&state.borrow(), &status);
        });
    }
    {
        let state = Rc::clone(&state);
        let status = status.clone();
        debug.connect_active_notify(move |row| {
            state.borrow_mut().debug = row.is_active();
            persist(&state.borrow(), &status);
        });
    }

    // Reset: setting the widgets fires the handlers above.
    {
        let state = Rc::clone(&state);
        let bundles = bundles.clone();
        let max_size = max_size.clone();
        let bundle_max = bundle_max.clone();
        let free_margin = free_margin.clone();
        let debug = debug.clone();
        let status = status.clone();
        reset.connect_clicked(move |_| {
            let defaults = Config::default();
            *state.borrow_mut() = defaults.clone();
            bundles.set_active(defaults.bundles);
            max_size.set_value(f64::from(defaults.max_thumbnail_size));
            bundle_max.set_value(defaults.bundle_max_mib as f64);
            free_margin.set_value(defaults.free_space_margin_mib as f64);
            debug.set_active(defaults.debug);
            persist(&defaults, &status);
        });
    }

    window.present();
}

/// Write the config and regenerate the thumbnailer entry.
fn persist(config: &Config, status: &adw::ActionRow) {
    if let Some(path) = Config::path() {
        if let Err(error) = config.save(&path) {
            status.set_subtitle(&format!("Could not save config: {error}"));
            return;
        }
    }
    // A Flatpak sandbox cannot register a host thumbnailer that the host
    // bubblewrap sandbox can execute. The host installation remains required.
    let in_flatpak = std::path::Path::new("/.flatpak-info").exists();
    let host_binary = std::path::Path::new(apk_thumbnailer_core::config::BINARY_PATH).exists();
    if in_flatpak && !host_binary {
        status.set_subtitle("Saved. Install apk-thumbnailer on the host to generate thumbnails.");
        return;
    }
    if let Some(path) = Config::thumbnailer_path() {
        if let Err(error) = config.write_thumbnailer(&path) {
            status.set_subtitle(&format!("Could not update thumbnailer: {error}"));
            return;
        }
    }
    status.set_subtitle("Saved. New thumbnails will use these settings.");
}

/// Remove the failed-thumbnail markers so Nautilus retries.
fn clear_failed_cache() -> std::io::Result<()> {
    let Some(directory) = failed_cache_dir() else {
        return Ok(());
    };
    match std::fs::remove_dir_all(directory) {
        Ok(()) => Ok(()),
        // Nothing was cached: the directory is already clear.
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn show_cache_result(parent: &gtk::Window, result: std::io::Result<()>) {
    let (heading, body) = match result {
        Ok(()) => (
            "Cache cleared",
            "Failed thumbnail markers were removed. GNOME Files will retry these thumbnails."
                .to_string(),
        ),
        Err(error) => (
            "Could not clear the cache",
            format!("The failed-thumbnail cache could not be removed: {error}"),
        ),
    };
    let dialog = adw::AlertDialog::builder()
        .heading(heading)
        .body(body)
        .build();
    dialog.add_response("ok", "OK");
    dialog.set_default_response(Some("ok"));
    dialog.set_close_response("ok");
    dialog.present(Some(parent));
}

fn failed_cache_dir() -> Option<PathBuf> {
    let cache = std::env::var_os("XDG_CACHE_HOME")
        .filter(|value| !value.is_empty())
        .map(PathBuf::from)
        .or_else(|| {
            std::env::var_os("HOME")
                .filter(|value| !value.is_empty())
                .map(|home| PathBuf::from(home).join(".cache"))
        })?;
    Some(cache.join("thumbnails/fail/gnome-thumbnail-factory"))
}
