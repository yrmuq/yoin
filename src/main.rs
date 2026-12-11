// Copyright (C) 2026 yrmuq
// SPDX-License-Identifier: GPL-3.0-or-later

mod client;
mod config;
mod ha;
mod icons;
mod i18n;
mod notices;
mod notify;
mod place;
mod theme;
mod tray;
mod windows;

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::fs::File;
use std::os::fd::AsRawFd;
use std::rc::Rc;
use std::time::{Duration, Instant};

use std::sync::{Arc, Mutex};

use slint::winit_030::{winit, EventResult, WinitWindowAccessor};
use slint::{ComponentHandle, Model, ModelRc, VecModel};

use crate::client::{ClientCmd, ClientEv, Session};
use crate::config::Config;
use crate::ha::Entity;
use crate::i18n::Catalog;
use crate::tray::{TrayCmd, TrayView, YoinTray};
use crate::windows::{POPUP_CLASS, NOTICES_CLASS};

slint::include_modules!();

type TrayHandle = Arc<ksni::Handle<YoinTray>>;

struct App {
    cfg: Config,
    catalog: Catalog,
    entities: HashMap<String, Entity>,
    names: Vec<Entity>,
    dark: bool,
    popup_open: bool,
    closing: bool,
    popup_focused: bool,
    popup_seen_focus: bool,
    close_popup: bool,
    blur_at: Instant,
    pinned: bool,
    editing: Option<usize>,
    editor_ids: Vec<String>,
    popup_at: Instant,
    placer_ok: bool,
    place_warned: bool,
    status: String,
    connection: u32,
    notes: Vec<notices::Note>,
}

struct Shell {
    settings: Option<Settings>,
    settings_visibility: windows::Visibility,
    popup_visibility: windows::Visibility,
    notices_visibility: windows::Visibility,
    popup: Option<Popup>,
    slide_timer: Option<Rc<slint::Timer>>,
    notice_slide: Option<Rc<slint::Timer>>,
    raise_timer: Option<slint::Timer>,
    notice_timer: Option<Rc<slint::Timer>>,
    notices: Option<Notices>,
    notices_creating: bool,
}

struct Ctx {
    app: Rc<RefCell<App>>,
    shell: Rc<RefCell<Shell>>,
    client_tx: tokio::sync::mpsc::UnboundedSender<ClientCmd>,
    view: Arc<Mutex<TrayView>>,
    tray: TrayHandle,
    rt: tokio::runtime::Handle,
}

fn main() {
    let _lock = match single_instance() {
        Some(file) => file,
        None => return,
    };
    if let Err(err) = slint::BackendSelector::new()
        .backend_name("winit".into())
        .renderer_name("femtovg".into())
        .with_winit_window_attributes_hook(windows::window_attributes)
        .select()
    {
        eprintln!("[YOIN-E001] Could not initialize graphics: {err}");
        std::process::exit(1);
    }
    // Wayland reports this as the window class. Settings stay "yoin" so they
    // remain on the taskbar. The tray windows use yoin-popup-* classes, set before the
    // window is mapped, because the caption arrives one frame later.
    let _ = slint::set_xdg_app_id("yoin");
    let mut cfg = config::load_config(&config::config_path());
    let folder = i18n::language_dir();
    if cfg.device_id.is_empty() {
        cfg.device_id = uuid::Uuid::new_v4().simple().to_string();
    }
    if cfg.device_name.is_empty() {
        cfg.device_name = config::hostname();
    }
    let catalog = Catalog::load(&folder, &cfg.language);
    let rt = tokio::runtime::Runtime::new().expect("[YOIN-E002] Could not start the async runtime");
    let (tray_tx, mut tray_rx) = tokio::sync::mpsc::unbounded_channel();
    let (client_tx, client_rx) = tokio::sync::mpsc::unbounded_channel();
    let (ev_tx, mut ev_rx) = tokio::sync::mpsc::unbounded_channel();
    let shot_tx = ev_tx.clone();
    let view = std::sync::Arc::new(std::sync::Mutex::new(TrayView {
        settings: catalog.tr(1),
        quit: catalog.tr(2),
        icon: Vec::new(),
    }));
    let tray = YoinTray { view: view.clone(), tx: tray_tx };
    let rt_handle = rt.handle().clone();
    let (tray_handle, placer_ok) = rt.block_on(async {
        client::spawn(client_rx, ev_tx);
        let placer_ok = place::install().await;
        let handle = ksni::TrayMethods::assume_sni_available(tray, true)
            .disable_dbus_name(std::path::Path::new("/.flatpak-info").is_file())
            .spawn()
            .await
            .expect("[YOIN-E003] Could not export the tray item on D-Bus");
        (Arc::new(handle), placer_ok)
    });
    let notes = loaded_notes(cfg.notice_limit);
    let ctx = Rc::new(Ctx {
        app: Rc::new(RefCell::new(App {
            cfg,
            catalog,
            entities: HashMap::new(),
            names: Vec::new(),
            dark: false,
            popup_open: false,
            closing: false,
            popup_focused: false,
            popup_seen_focus: false,
            close_popup: false,
            blur_at: Instant::now(),
            pinned: false,
            editing: None,
            editor_ids: Vec::new(),
            popup_at: Instant::now(),
            placer_ok,
            place_warned: false,
            status: String::new(),
            connection: 26,
            notes,
        })),
        shell: Rc::new(RefCell::new(Shell {
            settings: None,
            settings_visibility: windows::Visibility::default(),
            popup_visibility: windows::Visibility::default(),
            notices_visibility: windows::Visibility::default(),
            popup: None,
            slide_timer: None,
            notice_slide: None,
            raise_timer: None,
            notice_timer: None,
            notices: None,
            notices_creating: false,
        })),
        client_tx: client_tx.clone(),
        view: view.clone(),
        tray: tray_handle.clone(),
        rt: rt_handle.clone(),
    });
    paint_theme(&ctx);
    if ctx.app.borrow().cfg.autostart {
        let _ = config::apply_autostart(true, &config::autostart_path());
    }
    if ctx.app.borrow().cfg.url.is_empty() || ctx.app.borrow().cfg.token.is_empty() {
        open_settings(&ctx);
    } else {
        start_client(&ctx.app, &ctx.client_tx);
    }
    let ctx_timer = ctx.clone();
    let last_toggle = Cell::new(None::<Instant>);
    let mut sharpen_left = 0u8;
    let mut age_tick = Instant::now();
    let timer = slint::Timer::default();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(80), move || {
        let mut toggles = 0u32;
        while let Ok(cmd) = tray_rx.try_recv() {
            match cmd {
                TrayCmd::Settings => {
                    open_settings(&ctx_timer);
                }
                TrayCmd::Toggle => toggles += 1,
            }
        }
        if toggles > 0 {
            let now = Instant::now();
            // Plasma can deliver one click as several Activate calls. An even
            // count must still open the window, not cancel itself.
            let allow = last_toggle.get().is_none_or(|at| now.duration_since(at) >= Duration::from_millis(300));
            if allow {
                last_toggle.set(Some(now));
                if toggle_popup(&ctx_timer) {
                    sharpen_left = 8;
                }
            }
        }
        while let Ok(ev) = ev_rx.try_recv() {
            match ev {
                ClientEv::Status(id) => {
                    let text = ctx_timer.app.borrow().catalog.status(id, &[]);
                    note_status(&ctx_timer, text);
                }
                ClientEv::StatusDetail(id, detail) => {
                    let text = ctx_timer.app.borrow().catalog.status(id, &[&detail]);
                    note_status(&ctx_timer, text);
                }
                ClientEv::Registered(webhook) => {
                    ctx_timer.app.borrow_mut().cfg.webhook_id = webhook;
                    let _ = config::save_config(&ctx_timer.app.borrow().cfg, &config::config_path());
                }
                ClientEv::Entities(list) => {
                    ctx_timer.app.borrow_mut().entities = list.iter().map(|e| (e.entity_id.clone(), e.clone())).collect();
                    ctx_timer.app.borrow_mut().names = list;
                    if let Some(settings) = settings_of(&ctx_timer.shell) {
                        fill_rows(&ctx_timer.app, &settings);
                    }
                    if let Some(_popup) = popup_of(&ctx_timer.shell) {
                        refresh_popup(&ctx_timer.app, &ctx_timer.shell);
                    }
                }
                ClientEv::State(entity) => {
                    ctx_timer.app.borrow_mut().entities.insert(entity.entity_id.clone(), entity.clone());
                    if let Some(settings) = settings_of(&ctx_timer.shell) {
                        fill_rows(&ctx_timer.app, &settings);
                    }
                    if let Some(slot) = ctx_timer.app.borrow_mut().names.iter_mut().find(|item| item.entity_id == entity.entity_id) {
                        *slot = entity;
                    }
                    if let Some(_popup) = popup_of(&ctx_timer.shell) {
                        refresh_popup(&ctx_timer.app, &ctx_timer.shell);
                    }
                }
                ClientEv::Notify { title, message, image } => {
                    let at = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
                    let id = uuid::Uuid::new_v4().simple().to_string();
                    let open = ctx_timer.app.borrow().popup_open;
                    let notes_up = notices_of(&ctx_timer.shell).is_some_and(|notes| notes.window().is_visible());
                    let limit = ctx_timer.app.borrow().cfg.notice_limit as usize;
                    {
                        let mut app = ctx_timer.app.borrow_mut();
                        let dropped = notices::push(&mut app.notes, notices::Note {
                            id: id.clone(),
                            title: title.clone(),
                            message: message.clone(),
                            at,
                            image: String::new(),
                            fade: if open && notes_up { 0.0 } else { 1.0 },
                            closing: false,
                        }, limit);
                        notices::forget(&dropped);
                        notices::save(&app.notes);
                    }
                    if let Some(_popup) = popup_of(&ctx_timer.shell) {
                        refresh_popup(&ctx_timer.app, &ctx_timer.shell);
                    }
                    if open && notes_up {
                        kick_notice_anim(&ctx_timer.app, &ctx_timer.shell);
                    }
                    let icon = icons::asset_path("icon.png");
                    let icon = icon.display().to_string();
                    let base = ctx_timer.app.borrow().cfg.url.clone();
                    let token = ctx_timer.app.borrow().cfg.token.clone();
                    let back = shot_tx.clone();
                    ctx_timer.rt.spawn(async move {
                        let photo = match image {
                            Some(image) => notify::fetch_image(&base, &token, &image).await,
                            None => None,
                        };
                        let stored = if limit > 0 {
                            photo.as_deref().and_then(|path| notices::keep_shot(std::path::Path::new(path)))
                        } else {
                            None
                        };
                        if let Some(path) = stored.clone() {
                            let _ = back.send(ClientEv::Shot { id, path });
                        }
                        let shown = stored.as_deref().or(photo.as_deref());
                        notify::announce(&title, &message, &icon, shown).await;
                    });
                }
                ClientEv::Shot { id, path } => {
                    let kept = {
                        let mut app = ctx_timer.app.borrow_mut();
                        if notices::attach(&mut app.notes, &id, path.clone()) {
                            notices::save(&app.notes);
                            true
                        } else {
                            false
                        }
                    };
                    if kept {
                        if let Some(_popup) = popup_of(&ctx_timer.shell) {
                            refresh_popup(&ctx_timer.app, &ctx_timer.shell);
                        }
                    } else {
                        notices::forget(&[path]);
                    }
                }
                ClientEv::Connection(id) => {
                    ctx_timer.app.borrow_mut().connection = id;
                    if id == 21 { note_status(&ctx_timer, String::new()); }
                    if let Some(settings) = settings_of(&ctx_timer.shell) {
                        fill_connection(&ctx_timer.app.borrow(), &settings);
                    }
                }
            }
        }
        if ctx_timer.app.borrow().close_popup {
            let waited = ctx_timer.app.borrow().blur_at.elapsed() >= Duration::from_millis(100);
            let inside = tray_has_focus(&ctx_timer.shell);
            if inside {
                let mut app = ctx_timer.app.borrow_mut();
                app.close_popup = false;
                app.popup_focused = true;
            } else if waited {
                ctx_timer.app.borrow_mut().close_popup = false;
                hide_popup(&ctx_timer);
            }
        }
        if ctx_timer.app.borrow().cfg.theme == "system" {
            let dark = theme::system_dark();
            if dark != ctx_timer.app.borrow().dark {
                paint_theme(&ctx_timer);
            }
        }
        if sharpen_left > 0 {
            if ctx_timer.app.borrow().popup_open {
                if let Some(popup) = popup_of(&ctx_timer.shell) {
                    sharpen_popup(&popup);
                }
            }
            sharpen_left -= 1;
        }
        if ctx_timer.app.borrow().popup_open && age_tick.elapsed() >= Duration::from_secs(60) {
            age_tick = Instant::now();
            if let Some(_popup) = popup_of(&ctx_timer.shell) {
                refresh_popup(&ctx_timer.app, &ctx_timer.shell);
            }
        }
    });
    // ksni is not a Slint tray icon, so an idle popup must not end the process.
    slint::run_event_loop_until_quit().ok();
}

fn single_instance() -> Option<File> {
    let dir = config::config_dir();
    let _ = std::fs::create_dir_all(&dir);
    let file = File::create(dir.join("yoin.lock")).ok()?;
    let rc = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if rc == 0 { Some(file) } else { None }
}

fn start_client(app: &Rc<RefCell<App>>, tx: &tokio::sync::mpsc::UnboundedSender<ClientCmd>) {
    let cfg = app.borrow().cfg.clone();
    if cfg.url.is_empty() || cfg.token.is_empty() {
        return;
    }
    let _ = tx.send(ClientCmd::Start(Session {
        url: cfg.url,
        token: cfg.token,
        webhook_id: cfg.webhook_id,
        device_id: cfg.device_id,
        device_name: cfg.device_name,
    }));
}

fn settings_of(shell: &RefCell<Shell>) -> Option<Settings> {
    shell.borrow().settings.as_ref().map(Settings::clone_strong)
}

fn popup_of(shell: &RefCell<Shell>) -> Option<Popup> {
    shell.borrow().popup.as_ref().map(Popup::clone_strong)
}

fn notices_of(shell: &RefCell<Shell>) -> Option<Notices> {
    shell.borrow().notices.as_ref().map(Notices::clone_strong)
}

fn hide_notices(shell: &RefCell<Shell>) {
    let Some(notices) = notices_of(shell) else { return };
    let was_open = notices.window().is_visible();
    shell.borrow().notices_visibility.hide(&notices);
    if !was_open {
        return;
    }
    if let Some(popup) = popup_of(shell) {
        if popup.window().is_visible() {
            let _ = popup.window().with_winit_window(|window| {
                window.focus_window();
            });
        }
    }
}

fn tray_has_focus(shell: &RefCell<Shell>) -> bool {
    let popup = popup_of(shell);
    let notices = notices_of(shell);
    let popup_focused = popup.as_ref().is_some_and(|popup| window_focused(popup.window()));
    let notes_focused = notices.as_ref().is_some_and(|notes| window_focused(notes.window()));
    popup_focused || notes_focused
}

fn window_focused(window: &slint::Window) -> bool {
    window.with_winit_window(|winit| winit.has_focus()).unwrap_or(false)
}

fn fill_connection(app: &App, settings: &Settings) {
    settings.set_connection_state(app.connection as i32);
    settings.set_connection_status(app.catalog.status(app.connection, &[]).into());
}

fn note_status(ctx: &Ctx, text: String) {
    ctx.app.borrow_mut().status = text.clone();
    if let Some(settings) = settings_of(&ctx.shell) {
        settings.set_status(text.into());
    }
}

fn paint_theme(ctx: &Ctx) {
    let settings = settings_of(&ctx.shell);
    let popup = popup_of(&ctx.shell);
    let notices = notices_of(&ctx.shell);
    apply_theme(&ctx.app, settings.as_ref(), popup.as_ref(), notices.as_ref(), &ctx.view, &ctx.tray, &ctx.rt);
}

fn open_settings(ctx: &Ctx) {
    if let Some(settings) = settings_of(&ctx.shell) {
        present_settings(ctx, &settings);
        return;
    }
    let ctx = ctx_from(ctx);
    let _ = slint::spawn_local(async move {
        windows::create("yoin", || {
            if settings_of(&ctx.shell).is_some() { None } else { Some(build_settings(&ctx)) }
        }).await;
        if let Some(settings) = settings_of(&ctx.shell) { present_settings(&ctx, &settings); }
    });
}

fn build_settings(ctx: &Ctx) -> Settings {
    if let Some(settings) = settings_of(&ctx.shell) {
        return settings;
    }
    let settings = Settings::new().unwrap();
    let visibility = ctx.shell.borrow().settings_visibility.clone();
    let settings_close = settings.as_weak();
    let _ = settings.window().on_close_requested(move || {
        if let Some(settings) = settings_close.upgrade() { settings.invoke_close_editor(); }
        visibility.cancel();
        slint::CloseRequestResponse::HideWindow
    });
    let resize_app = ctx.app.clone();
    let resize_settings = settings.as_weak();
    let settings_frames = ctx.shell.borrow().settings_visibility.clone();
    let _ = settings.window().on_winit_window_event(move |window, event| {
        if matches!(event, winit::event::WindowEvent::RedrawRequested) {
            settings_frames.redraw_requested();
        }
        if let winit::event::WindowEvent::Resized(size) = event {
            let Some(settings) = resize_settings.upgrade() else { return EventResult::Propagate };
            if window.is_visible() {
                let size = size.to_logical::<u32>(window.scale_factor() as f64);
                let mut app = resize_app.borrow_mut();
                if config::record_window_size(&mut app.cfg, size.width, size.height) {
                    let _ = config::save_config(&app.cfg, &config::config_path());
                    let (width, height) = (app.cfg.settings_width, app.cfg.settings_height);
                    drop(app);
                    settings.set_settings_width(width as i32);
                    settings.set_settings_height(height as i32);
                }
            }
        }
        EventResult::Propagate
    });
    ctx.shell.borrow_mut().settings = Some(settings.clone_strong());
    paint_theme(ctx);
    fill_text(&ctx.app, &settings);
    fill_rows(&ctx.app, &settings);
    if !ctx.app.borrow().status.is_empty() {
        settings.set_status(ctx.app.borrow().status.clone().into());
    }
    wire_settings(ctx, &settings);
    apply_metrics(&settings, &ctx.app.borrow().cfg);
    settings
}

fn build_popup(ctx: &Ctx) -> Popup {
    if let Some(popup) = popup_of(&ctx.shell) {
        return popup;
    }
    let popup = windows::new_panel(POPUP_CLASS, Popup::new).unwrap();
    let visibility = ctx.shell.borrow().popup_visibility.clone();
    let _ = popup.window().on_close_requested(move || {
        visibility.cancel();
        slint::CloseRequestResponse::HideWindow
    });
    let weak = popup.as_weak();
    let focus = ctx_from(ctx);
    let frames = ctx.shell.borrow().popup_visibility.clone();
    let _ = popup.window().on_winit_window_event(move |_window, event| {
        match event {
            winit::event::WindowEvent::RedrawRequested => frames.redraw_requested(),
            winit::event::WindowEvent::ScaleFactorChanged { .. } => {
                let weak = weak.clone();
                let focus = ctx_from(&focus);
                // The event hook runs before Slint has applied the new scale factor.
                slint::Timer::single_shot(Duration::ZERO, move || {
                    if let Some(popup) = weak.upgrade() {
                        sharpen_popup(&popup);
                        refresh_popup(&focus.app, &focus.shell);
                    }
                });
            }
            winit::event::WindowEvent::Focused(true) => {
                let mut app = focus.app.borrow_mut();
                app.popup_focused = true;
                app.popup_seen_focus = true;
                app.close_popup = false;
            }
            winit::event::WindowEvent::Focused(false) => {
                let mut app = focus.app.borrow_mut();
                let close = app.popup_seen_focus
                    && app.popup_open
                    && !app.pinned
                    && app.popup_at.elapsed() >= Duration::from_millis(350);
                app.popup_focused = false;
                if close {
                    app.close_popup = true;
                    app.blur_at = Instant::now();
                }
            }
            winit::event::WindowEvent::KeyboardInput { event, .. }
                if event.state == winit::event::ElementState::Pressed
                    && event.logical_key == winit::keyboard::Key::Named(winit::keyboard::NamedKey::Escape) =>
            {
                let mut app = focus.app.borrow_mut();
                if app.popup_open && !app.pinned {
                    app.close_popup = true;
                    app.blur_at = Instant::now().checked_sub(Duration::from_millis(200)).unwrap_or_else(Instant::now);
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
    ctx.shell.borrow_mut().popup = Some(popup.clone_strong());
    paint_theme(ctx);
    refresh_popup(&ctx.app, &ctx.shell);
    wire_popup(ctx, &popup);
    popup.set_slide(popup.get_layout_height());
    popup
}

fn ctx_from(ctx: &Ctx) -> Ctx {
    Ctx {
        app: ctx.app.clone(),
        shell: ctx.shell.clone(),
        client_tx: ctx.client_tx.clone(),
        view: ctx.view.clone(),
        tray: ctx.tray.clone(),
        rt: ctx.rt.clone(),
    }
}

fn sharpen_popup(popup: &Popup) {
    let _ = popup.window().with_winit_window(|window| {
        let scale = window.scale_factor();
        if !scale.is_finite() || scale <= 0.0 {
            return;
        }
        let snapped = (theme::system_font().size_px * scale as f32).round().max(1.0) / scale as f32;
        if (popup.get_ui_font_size() - snapped).abs() > 0.05 {
            popup.set_ui_font_size(snapped);
        }
    });
}

fn hide_popup(ctx: &Ctx) {
    if ctx.app.borrow().closing {
        return;
    }
    let Some(popup) = popup_of(&ctx.shell) else {
        finish_hide(ctx, None);
        return;
    };
    if !ctx.app.borrow().popup_open {
        ctx.shell.borrow().popup_visibility.hide(&popup);
        finish_hide(ctx, None);
        return;
    }
    ctx.app.borrow_mut().closing = true;
    ctx.app.borrow_mut().close_popup = false;
    slide_closed(ctx, &popup);
}

fn slide_closed(ctx: &Ctx, popup: &Popup) {
    if let Some(timer) = ctx.shell.borrow().slide_timer.clone() {
        timer.stop();
    }
    stop_notice_slide(&ctx.shell);
    let from = popup.get_slide();
    let target = popup.get_layout_height().max(from);
    let note_from = notices_of(&ctx.shell).map(|notes| notes.get_slide()).unwrap_or(0.0);
    let note_target = notices_of(&ctx.shell).map(|notes| notes.get_notice_h().max(note_from)).unwrap_or(0.0);
    if target < 2.0 && note_target < 2.0 {
        finish_hide(ctx, Some(popup));
        return;
    }
    let weak = popup.as_weak();
    let shell = ctx.shell.clone();
    let ctx_tick = ctx_from(ctx);
    let start = Rc::new(Cell::new(None::<Instant>));
    let timer = Rc::new(slint::Timer::default());
    let tick = timer.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(popup) = weak.upgrade() else {
            tick.stop();
            return;
        };
        if start.get().is_none() {
            start.set(Some(Instant::now()));
        }
        let elapsed = start.get().map(|at| at.elapsed().as_secs_f32()).unwrap_or(0.0);
        let t = (elapsed / 0.18).min(1.0);
        let ease = t * t * t;
        if target >= 2.0 {
            popup.set_slide(from + (target - from) * ease);
        }
        if note_target >= 2.0 {
            if let Some(notes) = notices_of(&shell) {
                notes.set_slide(note_from + (note_target - note_from) * ease);
            }
        }
        if t >= 1.0 {
            if target >= 2.0 {
                popup.set_slide(target);
            }
            if note_target >= 2.0 {
                if let Some(notes) = notices_of(&shell) {
                    notes.set_slide(note_target);
                }
            }
            tick.stop();
            ctx_tick.shell.borrow_mut().slide_timer = None;
            finish_hide(&ctx_tick, Some(&popup));
        }
    });
    ctx.shell.borrow_mut().slide_timer = Some(timer);
}

fn finish_hide(ctx: &Ctx, popup: Option<&Popup>) {
    hide_notices(&ctx.shell);
    if let Some(popup) = popup {
        ctx.shell.borrow().popup_visibility.hide(popup);
    }
    let mut app = ctx.app.borrow_mut();
    app.popup_open = false;
    app.closing = false;
    app.popup_focused = false;
    app.popup_seen_focus = false;
    app.close_popup = false;
}

fn start_slide(ctx: &Ctx, popup: &Popup) {
    if let Some(timer) = ctx.shell.borrow().slide_timer.clone() {
        timer.stop();
    }
    stop_notice_slide(&ctx.shell);
    let height = popup.get_layout_height();
    popup.set_slide(if height > 1.0 { height } else { 0.0 });
    let shell = ctx.shell.clone();
    let weak = popup.as_weak();
    let start = Rc::new(Cell::new(None::<Instant>));
    let timer = Rc::new(slint::Timer::default());
    let tick = timer.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(popup) = weak.upgrade() else {
            tick.stop();
            return;
        };
        let height = popup.get_layout_height();
        if height < 2.0 {
            return;
        }
        if start.get().is_none() {
            start.set(Some(Instant::now()));
        }
        let elapsed = start.get().map(|at| at.elapsed().as_secs_f32()).unwrap_or(0.0);
        let t = (elapsed / 0.18).min(1.0);
        let ease = 1.0 - (1.0 - t).powi(3);
        let left = 1.0 - ease;
        popup.set_slide(height * left);
        if t >= 1.0 {
            popup.set_slide(0.0);
            tick.stop();
            shell.borrow_mut().slide_timer = None;
        }
    });
    ctx.shell.borrow_mut().slide_timer = Some(timer);
}

fn present_settings(ctx: &Ctx, settings: &Settings) {
    dismiss_popup_if_loose(ctx);
    ctx.shell.borrow().settings_visibility.show(settings, "yoin");
    let _ = settings.window().with_winit_window(|window| {
        let scale = window.scale_factor() as f32;
        if scale.is_finite() && scale > 0.0 {
            let snapped = (theme::system_font().size_px * scale).round().max(1.0) / scale;
            settings.set_ui_font_size(snapped);
        }
    });
    if settings.get_dev_open() {
        settings.set_dev_report(dev_icon_report(&ctx.app.borrow()).into());
    }
    raise_settings(ctx, settings);
    let weak = settings.as_weak();
    let ctx_kick = ctx_from(ctx);
    let kick = slint::Timer::default();
    kick.start(slint::TimerMode::SingleShot, Duration::from_millis(50), move || {
        if let Some(settings) = weak.upgrade() {
            raise_settings(&ctx_kick, &settings);
        }
    });
    ctx.shell.borrow_mut().raise_timer = Some(kick);
}

fn apply_metrics(settings: &Settings, cfg: &Config) {
    settings.set_settings_width(cfg.settings_width as i32);
    settings.set_settings_height(cfg.settings_height as i32);
    settings.set_logo_size(cfg.logo_size as i32);
    settings.set_button_icon_scale(cfg.button_icon_scale as i32);
    settings.set_tile_content_offset(cfg.tile_content_offset);
    settings.set_lock_window_size(cfg.lock_window_size);
    settings.set_dev_open(cfg.dev_tab);
    let _ = settings.window().with_winit_window(|window| {
        window.set_min_inner_size(None::<winit::dpi::LogicalSize<f64>>);
        window.set_max_inner_size(None::<winit::dpi::LogicalSize<f64>>);
        window.set_resizable(!cfg.lock_window_size);
    });
    settings.window().set_size(slint::LogicalSize::new(cfg.settings_width as f32, cfg.settings_height as f32));
    let _ = settings.window().with_winit_window(|window| {
        let (minimum, maximum) = if cfg.lock_window_size {
            let size = winit::dpi::LogicalSize::new(cfg.settings_width, cfg.settings_height);
            (size, size)
        } else {
            (winit::dpi::LogicalSize::new(360, 240), winit::dpi::LogicalSize::new(2200, 1800))
        };
        window.set_min_inner_size(Some(minimum));
        window.set_max_inner_size(Some(maximum));
    });
}

fn apply_header_icons(popup: &Popup) {
    if let Some(icon) = icons::theme_icon("akonadi-phone-home") {
        popup.set_icon_open(icon.image);
        popup.set_tint_open(icon.tint);
    }
    if let Some(icon) = icons::theme_icon("configure") {
        popup.set_icon_configure(icon.image);
        popup.set_tint_configure(icon.tint);
    }
    if let Some(icon) = icons::theme_icon("window-pin") {
        popup.set_icon_pin(icon.image);
        popup.set_tint_pin(icon.tint);
    }
    if let Some(icon) = icons::theme_icon("arrow-up") {
        popup.set_icon_arrow_up(icon.image);
        popup.set_tint_arrow_up(icon.tint);
    }
    if let Some(icon) = icons::theme_icon("arrow-down") {
        popup.set_icon_arrow_down(icon.image);
        popup.set_tint_arrow_down(icon.tint);
    }
}

fn raise_settings(ctx: &Ctx, settings: &Settings) {
    let _ = settings.window().with_winit_window(|window| {
        window.set_minimized(false);
        window.focus_window();
    });
    ctx.rt.spawn(async {
        place::raise_settings().await;
    });
}

fn dismiss_popup_if_loose(ctx: &Ctx) {
    let loose = {
        let app = ctx.app.borrow();
        app.popup_open && !app.pinned
    };
    if loose {
        hide_popup(ctx);
    }
}

fn open_home(ctx: &Ctx) {
    let url = ctx.app.borrow().cfg.url.trim().to_string();
    if url.is_empty() {
        let text = ctx.app.borrow().catalog.status(19, &[]);
        note_status(ctx, text);
        return;
    }
    dismiss_popup_if_loose(ctx);
    let _ = std::process::Command::new("xdg-open").arg(url).spawn();
}

fn toggle_popup(ctx: &Ctx) -> bool {
    if ctx.app.borrow().popup_open {
        hide_popup(ctx);
        return false;
    }
    {
        let mut app = ctx.app.borrow_mut();
        app.popup_open = true;
        app.popup_focused = false;
        app.popup_seen_focus = false;
        app.close_popup = false;
        app.popup_at = Instant::now();
    }
    let opening = ctx_from(ctx);
    let _ = slint::spawn_local(async move {
        let ctx = opening;
        if popup_of(&ctx.shell).is_none() {
            windows::create(POPUP_CLASS, || {
                if popup_of(&ctx.shell).is_some() { None } else { Some(build_popup(&ctx)) }
            }).await;
        }
        let Some(popup) = popup_of(&ctx.shell) else { return };
        if !ctx.app.borrow().popup_open || ctx.app.borrow().closing { return; }
        refresh_popup(&ctx.app, &ctx.shell);
        popup.set_pinned(ctx.app.borrow().pinned);
        let height = popup.get_layout_height();
        popup.set_slide(if height > 1.0 { height } else { 0.0 });
        let ready = ctx_from(&ctx);
        let visibility = ctx.shell.borrow().popup_visibility.clone();
        visibility.show_ready(&popup, POPUP_CLASS, move |popup| {
            if !ready.app.borrow().popup_open || ready.app.borrow().closing { return; }
            ready.app.borrow_mut().popup_at = Instant::now();
            let _ = popup.window().with_winit_window(|window| {
                window.focus_window();
            });
            sharpen_popup(&popup);
            size_panel(popup.window(), popup.get_layout_width(), popup.get_layout_height());
            sync_notices(&ready.app, &ready.shell);
            start_slide(&ready, &popup);
        });
    });
    if !ctx.app.borrow().placer_ok && !ctx.app.borrow().place_warned {
        ctx.app.borrow_mut().place_warned = true;
        let text = ctx.app.borrow().catalog.status(23, &[]);
        note_status(ctx, text);
    }
    true
}

fn size_panel(window: &slint::Window, width: f32, height: f32) {
    let size = slint::LogicalSize::new(width, height);
    if window.size() != size.to_physical(window.scale_factor()) {
        window.set_size(size);
    }
}

fn icon_px(logical: f32, scale: f32) -> u32 {
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { 1.0 };
    (logical * scale).round().max(1.0) as u32
}

fn popup_scale(popup: &Popup) -> f32 {
    let scale = popup.window().scale_factor();
    if scale.is_finite() && scale > 0.0 { scale } else { 1.0 }
}

fn refresh_popup(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>) {
    let Some(popup) = popup_of(shell) else { return };
    refresh_popup_at(app, shell, popup_scale(&popup));
}

fn refresh_popup_at(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>, scale: f32) {
    let Some(popup) = popup_of(shell) else { return };
    let scale = if scale.is_finite() && scale > 0.0 { scale } else { popup_scale(&popup) };
    let (faces, tiles, button_size, pinned, notices_hidden, notice_limit) = {
        let app = app.borrow();
        let unset = app.catalog.tr(12);
        let tiles = app.cfg.layout == "tiles";
        let logical = config::button_icon_edge(&app.cfg);
        let edge = icon_px(logical, scale);
        let faces: Vec<Face> = app.cfg.buttons.iter().enumerate().map(|(index, id)| {
            let known = app.entities.get(id);
            let custom = app.cfg.labels.get(index).map(String::as_str).unwrap_or("");
            let on = ha::button_on(known);
            let automatic = ha::entity_kind(id, known);
            let kind = app.cfg.icons.get(index).filter(|kind| !kind.is_empty()).cloned().unwrap_or(automatic);
            let icon = icons::button_icon(&kind, on, edge);
            Face {
                text: ha::tray_label(id, known, custom, &unset, tiles).into(),
                on,
                kind: kind.into(),
                has_icon: icon.is_some(),
                tint: icon.as_ref().map(|icon| icon.tint).unwrap_or(false),
                icon: icon.map(|icon| icon.image).unwrap_or_default(),
            }
        }).collect();
        (faces, tiles, app.cfg.button_size as f32, app.pinned, app.cfg.notices_hidden, app.cfg.notice_limit as i32)
    };
    popup.set_tiles(tiles);
    popup.set_button_size(button_size);
    popup.set_icon_size(config::button_icon_edge(&app.borrow().cfg));
    popup.set_tile_content_offset(app.borrow().cfg.tile_content_offset);
    popup.set_pinned(pinned);
    popup.set_notices_hidden(notices_hidden);
    popup.set_notice_limit(notice_limit);
    apply_header_icons(&popup);
    popup.set_faces(ModelRc::new(VecModel::from(faces)));
    size_panel(popup.window(), popup.get_layout_width(), popup.get_layout_height());
    sync_notices(app, shell);
}

fn sync_notices(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>) {
    let Some(popup) = popup_of(shell) else {
        hide_notices(shell);
        return;
    };
    let (rows, notice_h, show_notes) = {
        let app = app.borrow();
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0);
        let language = app.catalog.language();
        let rows: Vec<Notice> = app.notes.iter().map(|note| {
            let loaded = if note.image.is_empty() {
                None
            } else {
                slint::Image::load_from_path(std::path::Path::new(&note.image)).ok()
            };
            Notice {
                title: note.title.clone().into(),
                message: note.message.clone().into(),
                when: notices::ago(note.at, now, language, &app.catalog).into(),
                has_image: loaded.is_some(),
                image: loaded.unwrap_or_default(),
                fade: note.fade,
            }
        }).collect();
        let notice_h = notice_block(&app.notes);
        let show_notes = app.popup_open && !app.closing
            && popup.window().is_visible() && !shell.borrow().popup_visibility.pending()
            && !app.cfg.notices_hidden && app.cfg.notice_limit > 0 && notice_h > 1.0;
        (rows, notice_h, show_notes)
    };
    present_notices(app, shell, &popup, rows, notice_h, show_notes);
}

fn present_notices(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>, popup: &Popup, rows: Vec<Notice>, notice_h: f32, show: bool) {
    if !show {
        if shell.borrow().notice_slide.is_some() {
            return;
        }
        hide_notices(shell);
        return;
    }
    let width = popup.get_layout_width();
    if notices_of(shell).is_none() {
        if shell.borrow().notices_creating { return; }
        shell.borrow_mut().notices_creating = true;
        let app = app.clone();
        let shell = shell.clone();
        let _ = slint::spawn_local(async move {
            windows::create(NOTICES_CLASS, || {
                let notices = build_notices(&app, &shell);
                notices.set_pane_width(width);
                notices.set_notice_h(notice_h);
                notices.set_notices(ModelRc::new(VecModel::from(rows)));
                notices.set_slide(notice_h);
                size_panel(notices.window(), width, notice_h);
                Some(notices)
            }).await;
            shell.borrow_mut().notices_creating = false;
            sync_notices(&app, &shell);
        });
        return;
    }
    let notices = notices_of(shell).unwrap();
    if (notices.get_pane_width() - width).abs() > 0.5 {
        notices.set_pane_width(width);
    }
    let revealed = !notices.window().is_visible();
    notices.set_notice_h(notice_h);
    notices.set_notices(ModelRc::new(VecModel::from(rows)));
    size_panel(notices.window(), width, notice_h);
    if !revealed {
        return;
    }
    notices.set_slide(notice_h);
    let app_ready = app.clone();
    let shell_ready = shell.clone();
    let visibility = shell.borrow().notices_visibility.clone();
    visibility.show_ready(&notices, NOTICES_CLASS, move |notices| {
        let show = {
            let app = app_ready.borrow();
            app.popup_open && !app.closing && !app.cfg.notices_hidden && app.cfg.notice_limit > 0
        };
        if !show {
            hide_notices(&shell_ready);
            return;
        }
        size_panel(notices.window(), notices.get_pane_width(), notices.get_notice_h());
        if let Some(popup) = popup_of(&shell_ready) {
            let _ = popup.window().with_winit_window(|window| window.focus_window());
        }
        slide_notices(&shell_ready, true);
    });
}

fn stop_notice_slide(shell: &RefCell<Shell>) {
    if let Some(timer) = shell.borrow().notice_slide.clone() {
        timer.stop();
    }
    shell.borrow_mut().notice_slide = None;
}

fn slide_notices(shell: &Rc<RefCell<Shell>>, open: bool) {
    stop_notice_slide(shell);
    let Some(notices) = notices_of(shell) else { return };
    if !notices.window().is_visible() {
        return;
    }
    let height = notices.get_notice_h().max(notices.get_slide());
    if height < 2.0 {
        if !open {
            hide_notices(shell);
        }
        return;
    }
    let from = notices.get_slide();
    let target = if open { 0.0 } else { height };
    if (from - target).abs() < 1.0 {
        notices.set_slide(target);
        if !open {
            hide_notices(shell);
        }
        return;
    }
    let weak = notices.as_weak();
    let shell_tick = shell.clone();
    let start = Rc::new(Cell::new(None::<Instant>));
    let timer = Rc::new(slint::Timer::default());
    let tick = timer.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        let Some(notices) = weak.upgrade() else {
            tick.stop();
            return;
        };
        if start.get().is_none() {
            start.set(Some(Instant::now()));
        }
        let elapsed = start.get().map(|at| at.elapsed().as_secs_f32()).unwrap_or(0.0);
        let t = (elapsed / 0.18).min(1.0);
        let ease = if open { 1.0 - (1.0 - t).powi(3) } else { t * t * t };
        let span = notices.get_notice_h().max(height);
        let target = if open { 0.0 } else { span };
        notices.set_slide(from + (target - from) * ease);
        if t >= 1.0 {
            notices.set_slide(target);
            tick.stop();
            shell_tick.borrow_mut().notice_slide = None;
            if !open {
                hide_notices(&shell_tick);
            }
        }
    });
    shell.borrow_mut().notice_slide = Some(timer);
}

fn build_notices(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>) -> Notices {
    if let Some(existing) = notices_of(shell) {
        return existing;
    }
    let notices = windows::new_panel(NOTICES_CLASS, Notices::new).unwrap();
    let visibility = shell.borrow().notices_visibility.clone();
    let _ = notices.window().on_close_requested(move || {
        visibility.cancel();
        slint::CloseRequestResponse::HideWindow
    });
    bind_notice_focus(&notices, app.clone(), shell.borrow().notices_visibility.clone());
    wire_notices(app, shell, &notices);
    let choice = app.borrow().cfg.theme.clone();
    let dark = app.borrow().dark;
    notices.set_dark(dark);
    if let Some(popup) = popup_of(shell) {
        notices.set_ui_font_family(popup.get_ui_font_family());
        notices.set_ui_font_size(popup.get_ui_font_size());
        notices.set_ui_font_weight(popup.get_ui_font_weight());
    }
    paint_breeze(&notices.global::<Breeze>(), &theme::system_palette(&choice));
    shell.borrow_mut().notices = Some(notices.clone_strong());
    notices
}

fn bind_notice_focus(notices: &Notices, app: Rc<RefCell<App>>, frames: windows::Visibility) {
    let _ = notices.window().on_winit_window_event(move |_window, event| {
        match event {
            winit::event::WindowEvent::RedrawRequested => frames.redraw_requested(),
            winit::event::WindowEvent::Focused(true) => {
                let mut app = app.borrow_mut();
                app.popup_focused = true;
                app.popup_seen_focus = true;
                app.close_popup = false;
            }
            winit::event::WindowEvent::Focused(false) => {
                let mut app = app.borrow_mut();
                let close = app.popup_seen_focus
                    && app.popup_open
                    && !app.pinned
                    && app.popup_at.elapsed() >= Duration::from_millis(350);
                if close {
                    app.close_popup = true;
                    app.blur_at = Instant::now();
                }
            }
            _ => {}
        }
        EventResult::Propagate
    });
}

fn wire_notices(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>, notices: &Notices) {
    let app_shot = app.clone();
    notices.on_open_shot(move |index| {
        let path = app_shot.borrow().notes.get(index as usize).map(|note| note.image.clone()).unwrap_or_default();
        if std::path::Path::new(&path).is_file() {
            let _ = std::process::Command::new("xdg-open").arg(path).spawn();
        }
    });
    let app_x = app.clone();
    let shell_x = shell.clone();
    notices.on_dismiss_note(move |index| {
        let index = index as usize;
        {
            let mut app = app_x.borrow_mut();
            let Some(note) = app.notes.get_mut(index) else { return };
            if note.closing {
                return;
            }
            note.closing = true;
        }
        kick_notice_anim(&app_x, &shell_x);
    });
}

fn loaded_notes(limit: u32) -> Vec<notices::Note> {
    let mut notes = notices::load();
    let dropped = notices::trim(&mut notes, limit as usize);
    notices::forget(&dropped);
    if !dropped.is_empty() {
        notices::save(&notes);
    }
    notes
}

fn notice_block(notes: &[notices::Note]) -> f32 {
    let count = notes.len();
    if count == 0 {
        return 0.0;
    }
    let n = count as f32;
    16.0 + n * 71.0 + (n - 1.0)
}

fn kick_notice_anim(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>) {
    if shell.borrow().notice_timer.is_some() {
        return;
    }
    let timer = Rc::new(slint::Timer::default());
    let tick = timer.clone();
    let app_tick = app.clone();
    let shell_tick = shell.clone();
    timer.start(slint::TimerMode::Repeated, Duration::from_millis(16), move || {
        if !step_notices(&app_tick, &shell_tick) {
            tick.stop();
            shell_tick.borrow_mut().notice_timer = None;
        }
    });
    shell.borrow_mut().notice_timer = Some(timer);
}

fn step_notices(app: &Rc<RefCell<App>>, shell: &Rc<RefCell<Shell>>) -> bool {
    let open = app.borrow().popup_open;
    let mut dropped = Vec::new();
    let mut changed = false;
    {
        let mut state = app.borrow_mut();
        let mut index = 0;
        while index < state.notes.len() {
            if state.notes[index].closing {
                if !open || state.notes[index].fade <= 0.0 {
                    dropped.push(state.notes.remove(index).image);
                    changed = true;
                    continue;
                }
                state.notes[index].fade = (state.notes[index].fade - (0.016 / 0.18)).max(0.0);
                changed = true;
            } else if state.notes[index].fade < 1.0 {
                state.notes[index].fade = if open { (state.notes[index].fade + (0.016 / 0.18)).min(1.0) } else { 1.0 };
                changed = true;
            }
            index += 1;
        }
        if !dropped.is_empty() {
            notices::save(&state.notes);
        }
    }
    if !dropped.is_empty() {
        notices::forget(&dropped);
    }
    if changed {
        sync_notices(app, shell);
    }
    app.borrow().notes.iter().any(|note| note.closing || note.fade < 1.0)
}

#[derive(serde::Deserialize)]
struct GhRelease {
    tag_name: String,
    #[serde(default)]
    draft: bool,
    #[serde(default)]
    prerelease: bool,
}

#[derive(Debug)]
enum ReleaseLook {
    Latest,
    Newer(String),
    Failed(u32, String),
}

fn parse_version(text: &str) -> Option<(u64, u64, u64)> {
    let text = text.strip_prefix('v').unwrap_or(text);
    let mut parts = text.split('.');
    let major = parts.next()?.parse().ok()?;
    let minor = parts.next()?.parse().ok()?;
    let patch = parts.next()?.parse().ok()?;
    if parts.next().is_some() {
        return None;
    }
    Some((major, minor, patch))
}

fn release_status(current: &str, body: &str) -> Result<ReleaseLook, ()> {
    let releases: Vec<GhRelease> = serde_json::from_str(body).map_err(|_| ())?;
    let current = parse_version(current).ok_or(())?;
    let mut best: Option<(u64, u64, u64)> = None;
    for release in releases {
        if release.draft || release.prerelease {
            continue;
        }
        let Some(version) = parse_version(&release.tag_name) else { continue };
        if best.is_none_or(|have| version > have) {
            best = Some(version);
        }
    }
    let Some(best) = best else { return Ok(ReleaseLook::Latest) };
    if best > current {
        Ok(ReleaseLook::Newer(format!("{}.{}.{}", best.0, best.1, best.2)))
    } else {
        Ok(ReleaseLook::Latest)
    }
}

fn release_page(version: &str) -> Option<String> {
    let (major, minor, patch) = parse_version(version)?;
    if format!("{major}.{minor}.{patch}") != version {
        return None;
    }
    Some(format!("https://github.com/yrmuq/yoin/releases/tag/v{version}"))
}

async fn fetch_latest() -> ReleaseLook {
    let client = match reqwest::Client::builder().timeout(Duration::from_secs(8)).use_rustls_tls().build() {
        Ok(client) => client,
        Err(error) => return ReleaseLook::Failed(120, error.to_string()),
    };
    let response = match client
        .get("https://api.github.com/repos/yrmuq/yoin/releases?per_page=100")
        .header("User-Agent", "yoin")
        .header("Accept", "application/vnd.github+json")
        .send()
        .await
    {
        Ok(response) => response,
        Err(error) => return ReleaseLook::Failed(121, error.to_string()),
    };
    if !response.status().is_success() {
        return ReleaseLook::Failed(122, response.status().as_u16().to_string());
    }
    let text = match response.text().await {
        Ok(text) => text,
        Err(error) => return ReleaseLook::Failed(123, error.to_string()),
    };
    release_status(env!("CARGO_PKG_VERSION"), &text)
        .unwrap_or_else(|()| ReleaseLook::Failed(124, String::new()))
}

fn show_release(settings: &Settings, catalog: &Catalog, look: ReleaseLook) {
    match look {
        ReleaseLook::Failed(id, detail) => {
            settings.set_update_ok(false);
            settings.set_update_has_download(false);
            let detail_args = [detail.as_str()];
            let args = if detail.is_empty() { &detail_args[..0] } else { &detail_args[..] };
            settings.set_update_note(catalog.status(id, args).into());
        }
        ReleaseLook::Latest => {
            settings.set_update_ok(true);
            settings.set_update_has_download(false);
            settings.set_update_note(format!("✓ {}", catalog.tr(59)).into());
        }
        ReleaseLook::Newer(version) => {
            settings.set_update_ok(false);
            settings.set_update_has_download(true);
            settings.set_update_version(version.as_str().into());
            settings.set_update_note(catalog.trf(60, &[&version]).into());
        }
    }
}

fn version_burst(count: &mut u8, last: &mut Option<Instant>, now: Instant) -> bool {
    if last.is_some_and(|at| now.saturating_duration_since(at) > Duration::from_millis(2000)) {
        *count = 0;
    }
    *last = Some(now);
    *count = count.saturating_add(1);
    if *count >= 5 {
        *count = 0;
        *last = None;
        true
    } else {
        false
    }
}

#[cfg(test)]
mod version_burst_tests {
    use super::*;

    #[test]
    fn five_quick_taps_toggle_once() {
        let start = Instant::now();
        let mut count = 0;
        let mut last = None;
        for step in 0..4 {
            assert!(!version_burst(&mut count, &mut last, start + Duration::from_millis(step * 200)));
        }
        assert!(version_burst(&mut count, &mut last, start + Duration::from_millis(800)));
        assert_eq!(count, 0);
        assert!(last.is_none());
    }

    #[test]
    fn a_pause_starts_the_count_over() {
        let start = Instant::now();
        let mut count = 0;
        let mut last = None;
        assert!(!version_burst(&mut count, &mut last, start));
        assert!(!version_burst(&mut count, &mut last, start + Duration::from_millis(2500)));
        assert_eq!(count, 1);
    }
}

#[cfg(test)]
mod release_tests {
    use super::*;

    #[test]
    fn a_newer_stable_release_is_the_one_offered() {
        let body = r#"[{"tag_name":"v0.2.0","draft":true,"prerelease":false},{"tag_name":"v0.9.0","draft":false,"prerelease":true},{"tag_name":"v0.1.5","draft":false,"prerelease":false},{"tag_name":"v0.1.4","draft":false,"prerelease":false}]"#;
        match release_status("0.1.0", body) {
            Ok(ReleaseLook::Newer(version)) => assert_eq!(version, "0.1.5"),
            other => panic!("expected 0.1.5, got {other:?}"),
        }
        assert!(matches!(release_status("0.1.5", body), Ok(ReleaseLook::Latest)));
        assert!(matches!(release_status("0.2.0", body), Ok(ReleaseLook::Latest)));
        assert!(release_page("0.1.5").as_deref() == Some("https://github.com/yrmuq/yoin/releases/tag/v0.1.5"));
        assert!(release_page("v0.1.5").is_none());
        assert!(release_status("0.1.0", "not json").is_err());
    }
}

fn dev_icon_report(app: &App) -> String {
    let mut lines = Vec::new();
    let mut seen = Vec::new();
    for name in ["akonadi-phone-home", "configure", "window-pin", "arrow-up", "arrow-down"] {
        if seen.contains(&name) {
            continue;
        }
        seen.push(name);
        lines.push(icons::describe_icon(name));
    }
    for (index, id) in app.cfg.buttons.iter().enumerate() {
        if id.is_empty() {
            continue;
        }
        let known = app.entities.get(id);
        let on = ha::button_on(known);
        let automatic = ha::entity_kind(id, known);
        let kind = app.cfg.icons.get(index).filter(|kind| !kind.is_empty()).cloned().unwrap_or(automatic);
        match icons::chosen_icon_name(&kind, on) {
            Some(name) if !seen.contains(&name) => {
                seen.push(name);
                lines.push(format!("{name} - svg (Breeze)"));
            }
            Some(_) => {}
            None => {
                let line = format!("{kind} - нет");
                if !lines.contains(&line) {
                    lines.push(line);
                }
            }
        }
    }
    lines.join("\n")
}

fn fill_text(app: &Rc<RefCell<App>>, settings: &Settings) {
    let app_ref = app.borrow();
    let cat = &app_ref.catalog;
    fill_connection(&app_ref, settings);
    settings.set_auto_check_updates(app_ref.cfg.auto_check_updates);
    settings.set_t_auto_check_updates(cat.tr(101).into());
    settings.set_t_check_update(cat.tr(102).into());
    settings.set_t_icon_sources(cat.tr(103).into());
    settings.set_t_button_icon_scale(cat.tr(104).into());
    settings.set_t_button_icon_hint(cat.tr(105).into());
    settings.set_t_tile_content_offset(cat.tr(106).into());
    settings.set_t_tile_content_hint(cat.tr(107).into());
    settings.set_t_connection(cat.tr(10).into());
    settings.set_t_devices(cat.tr(11).into());
    settings.set_t_general(cat.tr(18).into());
    settings.set_t_address(cat.tr(3).into());
    settings.set_t_token(cat.tr(4).into());
    settings.set_t_token_hint(cat.tr(25).into());
    settings.set_t_show_token(cat.tr(108).into());
    settings.set_t_hide_token(cat.tr(109).into());
    settings.set_t_device(cat.tr(5).into());
    settings.set_t_device_hint(cat.tr(6).into());
    settings.set_t_autostart(cat.tr(7).into());
    settings.set_t_connect(cat.tr(8).into());
    settings.set_t_save(cat.tr(9).into());
    settings.set_t_language(cat.tr(13).into());
    settings.set_t_theme(cat.tr(14).into());
    settings.set_t_layout(cat.tr(34).into());
    settings.set_t_size(cat.tr(37).into());
    settings.set_t_notices(cat.tr(57).into());
    settings.set_t_rename(cat.tr(38).into());
    settings.set_t_about(cat.tr(51).into());
    settings.set_t_repository(cat.tr(53).into());
    settings.set_t_version_label(cat.tr(54).into());
    settings.set_t_download(cat.tr(62).into());
    settings.set_t_reset(cat.tr(63).into());
    settings.set_t_window_width(cat.tr(64).into());
    settings.set_t_window_height(cat.tr(65).into());
    settings.set_t_logo_size(cat.tr(66).into());
    settings.set_t_lock_size(cat.tr(67).into());
    settings.set_t_add(cat.tr(68).into());
    settings.set_t_edit(cat.tr(69).into());
    settings.set_t_entity(cat.tr(70).into());
    settings.set_t_icon(cat.tr(71).into());
    settings.set_t_cancel(cat.tr(72).into());
    settings.set_t_remove(cat.tr(73).into());
    settings.set_t_reorder(cat.tr(74).into());
    settings.set_t_license(cat.tr(75).into());
    settings.set_t_component(cat.tr(76).into());
    settings.set_t_upstream(cat.tr(77).into());
    settings.set_t_integration(cat.tr(78).into());
    settings.set_icon_names(ModelRc::new(VecModel::from(icons::BUTTON_ICONS.iter().map(|(_, id)| cat.tr(*id).into()).collect::<Vec<_>>())));
    settings.set_part_details(ModelRc::new(VecModel::from((97..=100).map(|id| cat.tr(id).into()).collect::<Vec<_>>())));
    settings.set_t_source("https://github.com/yrmuq/yoin".into());
    settings.set_version(env!("CARGO_PKG_VERSION").into());
    settings.set_address(app_ref.cfg.url.clone().into());
    settings.set_token(app_ref.cfg.token.clone().into());
    settings.set_device(app_ref.cfg.device_name.clone().into());
    settings.set_autostart(app_ref.cfg.autostart);
    let names = i18n::languages(&i18n::language_dir());
    let index = names.iter().position(|n| n == &app_ref.cfg.language).map_or(0, |index| index as i32 + 1);
    let language_names: Vec<slint::SharedString> = std::iter::once(cat.tr(15)).chain(names).map(Into::into).collect();
    let theme_names = vec![cat.tr(15).into(), cat.tr(16).into(), cat.tr(17).into()];
    let theme_index = match app_ref.cfg.theme.as_str() {
        "light" => 1,
        "dark" => 2,
        _ => 0,
    };
    let layout_names = vec![cat.tr(35).into(), cat.tr(36).into()];
    let layout_index = if app_ref.cfg.layout == "tiles" { 1 } else { 0 };
    let button_size = app_ref.cfg.button_size as f32;
    drop(app_ref);
    settings.set_language_names(ModelRc::new(VecModel::from(language_names)));
    settings.set_language_index(index);
    settings.set_theme_names(ModelRc::new(VecModel::from(theme_names)));
    settings.set_theme_index(theme_index);
    settings.set_layout_names(ModelRc::new(VecModel::from(layout_names)));
    settings.set_layout_index(layout_index);
    settings.set_button_size_value(button_size);
    settings.set_notice_limit_value(app.borrow().cfg.notice_limit as f32);
}

fn fill_rows(app: &Rc<RefCell<App>>, settings: &Settings) {
    let app = app.borrow();
    let unset = app.catalog.tr(12);
    let rows: Vec<Choice> = app.cfg.buttons.iter().enumerate().map(|(slot, id)| {
        let known = app.entities.get(id);
        let custom = app.cfg.labels.get(slot).map(String::as_str).unwrap_or("");
        let automatic = ha::entity_kind(id, known);
        let kind = app.cfg.icons.get(slot).filter(|kind| !kind.is_empty()).cloned().unwrap_or(automatic);
        let on = ha::button_on(known);
        let icon = icons::button_icon(&kind, on, icon_px(22.0, settings.window().scale_factor()));
        Choice {
            label: ha::tray_label(id, known, custom, &unset, true).into(),
            entity: id.clone().into(),
            state: if id.is_empty() { unset.clone() } else { known.map(|entity| entity.state.clone()).unwrap_or_else(|| app.catalog.tr(79)) }.into(),
            kind: kind.into(), on,
            has_icon: icon.is_some(),
            tint: icon.as_ref().map(|icon| icon.tint).unwrap_or(false),
            icon: icon.map(|icon| icon.image).unwrap_or_default(),
        }
    }).collect();
    let model = settings.get_rows();
    if let Some(model) = model.as_any().downcast_ref::<VecModel<Choice>>() {
        if model.row_count() == rows.len() {
            for (index, row) in rows.into_iter().enumerate() { model.set_row_data(index, row); }
        } else {
            model.set_vec(rows);
        }
    } else {
        settings.set_rows(ModelRc::new(VecModel::from(rows)));
    }
}

fn open_button_editor(state: &Rc<RefCell<App>>, settings: &Settings, index: Option<usize>) {
    let mut app = state.borrow_mut();
    if index.is_some_and(|index| index >= app.cfg.buttons.len()) || (index.is_none() && app.cfg.buttons.len() >= config::MAX_BUTTONS) { return; }
    let current = index.map(|index| app.cfg.buttons[index].clone()).unwrap_or_default();
    let mut ids = vec![String::new()];
    let mut names = vec![app.catalog.tr(12).into()];
    for entity in &app.names {
        ids.push(entity.entity_id.clone());
        names.push(format!("{} ({})", entity.name, entity.entity_id).into());
    }
    if !ids.contains(&current) {
        ids.push(current.clone());
        names.push(current.clone().into());
    }
    let entity = ids.iter().position(|id| id == &current).unwrap_or(0) as i32;
    let kind = index.and_then(|index| app.cfg.icons.get(index)).map(String::as_str).unwrap_or("");
    let icon = icons::BUTTON_ICONS.iter().position(|(key, _)| *key == kind).unwrap_or(0) as i32;
    let label = index.and_then(|index| app.cfg.labels.get(index)).cloned().unwrap_or_default();
    app.editing = index;
    app.editor_ids = ids;
    drop(app);
    settings.set_entity_names(ModelRc::new(VecModel::from(names)));
    settings.set_edit_entity(entity);
    settings.set_edit_icon(icon);
    settings.set_edit_name(label.into());
    settings.set_adding(index.is_none());
    preview_button_icon(state, settings, entity, icon);
    settings.invoke_open_editor();
}

fn preview_button_icon(app: &Rc<RefCell<App>>, settings: &Settings, entity: i32, icon: i32) {
    let app = app.borrow();
    let Some(id) = app.editor_ids.get(entity as usize) else { return };
    let known = app.entities.get(id);
    let Some((kind, _)) = icons::BUTTON_ICONS.get(icon as usize) else { return };
    let automatic = ha::entity_kind(id, known);
    let kind = if kind.is_empty() { automatic.as_str() } else { kind };
    let image = icons::button_icon(kind, ha::button_on(known), icon_px(32.0, settings.window().scale_factor()));
    settings.set_edit_preview_tint(image.as_ref().map(|image| image.tint).unwrap_or(false));
    settings.set_edit_preview(image.map(|image| image.image).unwrap_or_default());
}

fn apply_theme(
    app: &Rc<RefCell<App>>,
    settings: Option<&Settings>,
    popup: Option<&Popup>,
    notices: Option<&Notices>,
    view: &Arc<Mutex<TrayView>>,
    tray: &TrayHandle,
    rt: &tokio::runtime::Handle,
) {
    let choice = app.borrow().cfg.theme.clone();
    let dark = theme::resolved(&choice, theme::system_dark()) == "dark";
    app.borrow_mut().dark = dark;
    let colors = theme::system_palette(&choice);
    let font = theme::system_font();
    let family = slint::SharedString::from(font.family);
    if let Some(settings) = settings {
        settings.set_dark(dark);
        settings.set_ui_font_family(family.clone());
        settings.set_ui_font_size(font.size_px);
        settings.set_ui_font_weight(font.weight);
        paint_breeze(&settings.global::<Breeze>(), &colors);
    }
    if let Some(popup) = popup {
        popup.set_dark(dark);
        popup.set_ui_font_family(family.clone());
        popup.set_ui_font_size(font.size_px);
        popup.set_ui_font_weight(font.weight);
        paint_breeze(&popup.global::<Breeze>(), &colors);
    }
    if let Some(notices) = notices {
        notices.set_dark(dark);
        notices.set_ui_font_family(family);
        notices.set_ui_font_size(font.size_px);
        notices.set_ui_font_weight(font.weight);
        paint_breeze(&notices.global::<Breeze>(), &colors);
    }
    let file = if dark { "tray-light.png" } else { "tray-dark.png" };
    let mut path = icons::asset_path(file);
    if !path.is_file() {
        path = icons::asset_path("icon.png");
    }
    if let Some(icon) = icons::load_tray_icon(&path) {
        if let Ok(mut view) = view.lock() {
            view.icon = vec![icon];
        }
        rt.block_on(tray.update(|_| ()));
    }
}

fn paint_breeze(breeze: &Breeze, colors: &theme::UiPalette) {
    let rgb = |color: theme::Rgb| slint::Color::from_rgb_u8(color.r, color.g, color.b);
    breeze.set_window(rgb(colors.window));
    breeze.set_button(rgb(colors.button));
    breeze.set_button_hover(rgb(colors.button_hover));
    breeze.set_fg(rgb(colors.text));
    breeze.set_inactive(rgb(colors.inactive));
    breeze.set_selection(rgb(colors.accent));
    breeze.set_selection_fg(rgb(colors.accent_text));
    breeze.set_frame(rgb(colors.frame));
    breeze.set_outline(rgb(colors.outline));
}

fn wire_settings(ctx: &Ctx, settings: &Settings) {
    let app_c = ctx.app.clone();
    let tx = ctx.client_tx.clone();
    let settings_c = settings.as_weak();
    settings.on_connect(move || {
        if let Some(settings) = settings_c.upgrade() {
            store(&app_c, &settings, &tx, false);
        }
    });
    let app_s = ctx.app.clone();
    let tx = ctx.client_tx.clone();
    let settings_s = settings.as_weak();
    let visibility_s = ctx.shell.borrow().settings_visibility.clone();
    settings.on_save(move || {
        if let Some(settings) = settings_s.upgrade() {
            if store(&app_s, &settings, &tx, true) {
                visibility_s.hide(&settings);
            }
        }
    });
    let app_a = ctx.app.clone();
    let settings_a = settings.as_weak();
    settings.on_add(move || {
        if let Some(settings) = settings_a.upgrade() { open_button_editor(&app_a, &settings, None); }
    });
    let ctx_move = ctx_from(ctx);
    let settings_move = settings.as_weak();
    settings.on_move_button(move |from, to| {
        if !config::move_button(&mut ctx_move.app.borrow_mut().cfg, from as usize, to as usize) { return; }
        let _ = config::save_config(&ctx_move.app.borrow().cfg, &config::config_path());
        if let Some(settings) = settings_move.upgrade() { fill_rows(&ctx_move.app, &settings); }
        refresh_popup(&ctx_move.app, &ctx_move.shell);
    });
    let ctx_remove = ctx_from(ctx);
    let settings_remove = settings.as_weak();
    settings.on_remove(move |index| {
        let mut app = ctx_remove.app.borrow_mut();
        let index = index as usize;
        if app.cfg.buttons.len() <= 1 || index >= app.cfg.buttons.len() { return; }
        config::align_buttons(&mut app.cfg);
        app.cfg.buttons.remove(index);
        app.cfg.labels.remove(index);
        app.cfg.icons.remove(index);
        app.editing = None;
        let _ = config::save_config(&app.cfg, &config::config_path());
        drop(app);
        if let Some(settings) = settings_remove.upgrade() { fill_rows(&ctx_remove.app, &settings); }
        refresh_popup(&ctx_remove.app, &ctx_remove.shell);
    });
    let app_l = ctx.app.clone();
    let settings_l = settings.as_weak();
    let view_l = ctx.view.clone();
    let tray_l = ctx.tray.clone();
    let rt_l = ctx.rt.clone();
    settings.on_language(move |index| {
        let names = i18n::languages(&i18n::language_dir());
        let name = match index {
            0 => "system",
            index if index > 0 => match names.get(index as usize - 1) {
                Some(name) => name.as_str(),
                None => return,
            },
            _ => return,
        };
        if app_l.borrow().cfg.language == name {
            return;
        }
        app_l.borrow_mut().cfg.language = name.to_owned();
        app_l.borrow_mut().catalog = Catalog::load(&i18n::language_dir(), name);
        let _ = config::save_config(&app_l.borrow().cfg, &config::config_path());
        if let Ok(mut view) = view_l.lock() {
            view.settings = app_l.borrow().catalog.tr(1);
            view.quit = app_l.borrow().catalog.tr(2);
        }
        rt_l.block_on(tray_l.update(|_| ()));
        if let Some(settings) = settings_l.upgrade() {
            fill_text(&app_l, &settings);
            fill_connection(&app_l.borrow(), &settings);
            fill_rows(&app_l, &settings);
        }
    });
    let ctx_t = ctx_from(ctx);
    settings.on_theme(move |index| {
        let theme = match index {
            1 => "light",
            2 => "dark",
            _ => "system",
        };
        if ctx_t.app.borrow().cfg.theme == theme {
            return;
        }
        ctx_t.app.borrow_mut().cfg.theme = theme.into();
        let _ = config::save_config(&ctx_t.app.borrow().cfg, &config::config_path());
        paint_theme(&ctx_t);
    });
    let app_e = ctx.app.clone();
    let settings_e = settings.as_weak();
    settings.on_edit(move |index| {
        if let Some(settings) = settings_e.upgrade() { open_button_editor(&app_e, &settings, Some(index as usize)); }
    });
    let app_preview = ctx.app.clone();
    let settings_preview = settings.as_weak();
    settings.on_editor_choice(move |entity, icon| {
        if let Some(settings) = settings_preview.upgrade() { preview_button_icon(&app_preview, &settings, entity, icon); }
    });
    let ctx_edit = ctx_from(ctx);
    let settings_edit = settings.as_weak();
    settings.on_apply_button(move |entity, label, icon| {
        let mut app = ctx_edit.app.borrow_mut();
        let Some(id) = app.editor_ids.get(entity as usize).cloned() else { return };
        let Some((kind, _)) = icons::BUTTON_ICONS.get(icon as usize) else { return };
        let index = match app.editing {
            Some(index) if index < app.cfg.buttons.len() => index,
            None if app.cfg.buttons.len() < config::MAX_BUTTONS => {
                app.cfg.buttons.push(String::new());
                app.cfg.buttons.len() - 1
            }
            _ => return,
        };
        config::align_buttons(&mut app.cfg);
        app.cfg.buttons[index] = id;
        app.cfg.labels[index] = label.trim().chars().take(80).collect();
        app.cfg.icons[index] = (*kind).into();
        app.editing = None;
        let _ = config::save_config(&app.cfg, &config::config_path());
        drop(app);
        if let Some(settings) = settings_edit.upgrade() {
            settings.invoke_close_editor();
            fill_rows(&ctx_edit.app, &settings);
        }
        refresh_popup(&ctx_edit.app, &ctx_edit.shell);
    });
    let ctx_y = ctx_from(ctx);
    settings.on_layout(move |index| {
        let layout = if index == 1 { "tiles" } else { "list" };
        if ctx_y.app.borrow().cfg.layout == layout {
            return;
        }
        ctx_y.app.borrow_mut().cfg.layout = layout.into();
        let _ = config::save_config(&ctx_y.app.borrow().cfg, &config::config_path());
        if let Some(_popup) = popup_of(&ctx_y.shell) {
            refresh_popup(&ctx_y.app, &ctx_y.shell);
        }
    });
    let ctx_z = ctx_from(ctx);
    settings.on_size_changed(move |value| {
        let size = value.round().clamp(32.0, 80.0) as u32;
        if ctx_z.app.borrow().cfg.button_size == size {
            return;
        }
        ctx_z.app.borrow_mut().cfg.button_size = size;
        let _ = config::save_config(&ctx_z.app.borrow().cfg, &config::config_path());
        if let Some(_popup) = popup_of(&ctx_z.shell) {
            refresh_popup(&ctx_z.app, &ctx_z.shell);
        }
    });
    let ctx_count = ctx_from(ctx);
    let settings_count = settings.as_weak();
    settings.on_notice_limit(move |value| {
        let limit = value.round().clamp(0.0, 11.0) as u32;
        if let Some(settings) = settings_count.upgrade() {
            settings.set_notice_limit_value(limit as f32);
        }
        if ctx_count.app.borrow().cfg.notice_limit == limit {
            return;
        }
        let dropped = {
            let mut app = ctx_count.app.borrow_mut();
            app.cfg.notice_limit = limit;
            let dropped = notices::trim(&mut app.notes, limit as usize);
            let _ = config::save_config(&app.cfg, &config::config_path());
            notices::save(&app.notes);
            dropped
        };
        notices::forget(&dropped);
        if limit == 0 {
            stop_notice_slide(&ctx_count.shell);
        }
        if let Some(_popup) = popup_of(&ctx_count.shell) {
            refresh_popup(&ctx_count.app, &ctx_count.shell);
        }
    });
    settings.on_open_source(move || {
        let _ = std::process::Command::new("xdg-open").arg("https://github.com/yrmuq/yoin").spawn();
    });
    settings.on_open_link(move |url| {
        let url = url.to_string();
        let allowed = [
            "https://github.com/yrmuq/yoin/blob/main/LICENSE",
            "https://github.com/slint-ui/slint",
            "https://github.com/iovxw/ksni",
            "https://github.com/linebender/resvg",
            "https://github.com/KDE/breeze-icons",
        ]
        .contains(&url.as_str());
        if allowed {
            let _ = std::process::Command::new("xdg-open").arg(url).spawn();
        }
    });
    let taps = Rc::new(Cell::new(0u8));
    let tap_at = Rc::new(Cell::new(None::<Instant>));
    let app_dev = ctx.app.clone();
    let settings_dev = settings.as_weak();
    let ctx_logo = ctx_from(ctx);
    settings.on_logo_tapped(move || {
        let mut count = taps.get();
        let mut last = tap_at.get();
        if !version_burst(&mut count, &mut last, Instant::now()) {
            taps.set(count);
            tap_at.set(last);
            return;
        }
        taps.set(0);
        tap_at.set(None);
        let Some(settings) = settings_dev.upgrade() else { return };
        let open = !settings.get_dev_open();
        settings.set_dev_open(open);
        if !open && settings.get_page() == 4 {
            settings.set_page(3);
        }
        ctx_logo.app.borrow_mut().cfg.dev_tab = open;
        let _ = config::save_config(&ctx_logo.app.borrow().cfg, &config::config_path());
        if open {
            settings.set_dev_report(dev_icon_report(&app_dev.borrow()).into());
        }
    });
    let ctx_metrics = ctx_from(ctx);
    let settings_metrics = settings.as_weak();
    settings.on_metrics_changed(move || {
        let Some(settings) = settings_metrics.upgrade() else { return };
        let width = settings.get_settings_width().clamp(360, 2200) as u32;
        let height = settings.get_settings_height().clamp(240, 1800) as u32;
        let logo = settings.get_logo_size().clamp(32, 256) as u32;
        let icon_scale = settings.get_button_icon_scale().clamp(50, 200) as u32;
        let tile_offset = settings.get_tile_content_offset().clamp(-100, 100);
        let changed = {
            let cfg = &ctx_metrics.app.borrow().cfg;
            cfg.settings_width != width || cfg.settings_height != height || cfg.logo_size != logo || cfg.button_icon_scale != icon_scale || cfg.tile_content_offset != tile_offset
        };
        if !changed {
            return;
        }
        {
            let mut app = ctx_metrics.app.borrow_mut();
            app.cfg.settings_width = width;
            app.cfg.settings_height = height;
            app.cfg.logo_size = logo;
            app.cfg.button_icon_scale = icon_scale;
            app.cfg.tile_content_offset = tile_offset;
            let _ = config::save_config(&app.cfg, &config::config_path());
        }
        apply_metrics(&settings, &ctx_metrics.app.borrow().cfg);
        refresh_popup(&ctx_metrics.app, &ctx_metrics.shell);
    });
    let ctx_lock = ctx_from(ctx);
    let settings_lock = settings.as_weak();
    settings.on_lock_window_size_changed(move |locked| {
        ctx_lock.app.borrow_mut().cfg.lock_window_size = locked;
        let _ = config::save_config(&ctx_lock.app.borrow().cfg, &config::config_path());
        if let Some(settings) = settings_lock.upgrade() { apply_metrics(&settings, &ctx_lock.app.borrow().cfg); }
    });
    let ctx_reset = ctx_from(ctx);
    let settings_reset = settings.as_weak();
    settings.on_reset_general(move || {
        let Some(settings) = settings_reset.upgrade() else { return };
        let dropped = {
            let mut app = ctx_reset.app.borrow_mut();
            app.cfg.language = "system".into();
            app.cfg.theme = "system".into();
            app.cfg.layout = "list".into();
            app.cfg.button_size = 40;
            app.cfg.notice_limit = 3;
            app.cfg.settings_width = config::DEFAULT_SETTINGS_WIDTH;
            app.cfg.settings_height = config::DEFAULT_SETTINGS_HEIGHT;
            app.cfg.logo_size = config::DEFAULT_LOGO_SIZE;
            app.cfg.button_icon_scale = config::DEFAULT_BUTTON_ICON_SCALE;
            app.cfg.tile_content_offset = config::DEFAULT_TILE_CONTENT_OFFSET;
            app.cfg.lock_window_size = true;
            app.cfg.dev_tab = false;
            let dropped = notices::trim(&mut app.notes, 3);
            let _ = config::save_config(&app.cfg, &config::config_path());
            notices::save(&app.notes);
            dropped
        };
        notices::forget(&dropped);
        let name = ctx_reset.app.borrow().cfg.language.clone();
        ctx_reset.app.borrow_mut().catalog = Catalog::load(&i18n::language_dir(), &name);
        if let Ok(mut view) = ctx_reset.view.lock() {
            view.settings = ctx_reset.app.borrow().catalog.tr(1);
            view.quit = ctx_reset.app.borrow().catalog.tr(2);
        }
        ctx_reset.rt.block_on(ctx_reset.tray.update(|_| ()));
        apply_metrics(&settings, &ctx_reset.app.borrow().cfg);
        fill_text(&ctx_reset.app, &settings);
        fill_connection(&ctx_reset.app.borrow(), &settings);
        fill_rows(&ctx_reset.app, &settings);
        paint_theme(&ctx_reset);
        if let Some(_popup) = popup_of(&ctx_reset.shell) {
            refresh_popup(&ctx_reset.app, &ctx_reset.shell);
        }
    });
    let ctx_dev = ctx_from(ctx);
    let settings_dev_reset = settings.as_weak();
    settings.on_reset_dev(move || {
        let Some(settings) = settings_dev_reset.upgrade() else { return };
        {
            let mut app = ctx_dev.app.borrow_mut();
            app.cfg.settings_width = config::DEFAULT_SETTINGS_WIDTH;
            app.cfg.settings_height = config::DEFAULT_SETTINGS_HEIGHT;
            app.cfg.logo_size = config::DEFAULT_LOGO_SIZE;
            app.cfg.button_icon_scale = config::DEFAULT_BUTTON_ICON_SCALE;
            app.cfg.tile_content_offset = config::DEFAULT_TILE_CONTENT_OFFSET;
            app.cfg.lock_window_size = true;
            app.cfg.auto_check_updates = true;
            let _ = config::save_config(&app.cfg, &config::config_path());
        }
        settings.set_auto_check_updates(true);
        apply_metrics(&settings, &ctx_dev.app.borrow().cfg);
        refresh_popup(&ctx_dev.app, &ctx_dev.shell);
    });
    let app_auto = ctx.app.clone();
    settings.on_auto_check_updates_changed(move |enabled| {
        app_auto.borrow_mut().cfg.auto_check_updates = enabled;
        let _ = config::save_config(&app_auto.borrow().cfg, &config::config_path());
    });
    let settings_about = settings.as_weak();
    settings.on_about_opened(move || {
        if let Some(settings) = settings_about.upgrade() {
            if settings.get_auto_check_updates() { settings.invoke_check_update(); }
        }
    });
    let settings_check = settings.as_weak();
    let app_check = ctx.app.clone();
    let rt_check = ctx.rt.clone();
    settings.on_check_update(move || {
        let Some(settings) = settings_check.upgrade() else { return };
        if settings.get_checking_update() { return; }
        settings.set_checking_update(true);
        settings.set_update_note("".into());
        settings.set_update_ok(false);
        settings.set_update_has_download(false);
        let settings_check = settings_check.clone();
        let catalog = app_check.borrow().catalog.clone();
        rt_check.spawn(async move {
            let found = fetch_latest().await;
            let _ = slint::invoke_from_event_loop(move || {
                let Some(settings) = settings_check.upgrade() else { return };
                settings.set_checking_update(false);
                show_release(&settings, &catalog, found);
            });
        });
    });
    let app_autostart = ctx.app.clone();
    let settings_autostart = settings.as_weak();
    settings.on_autostart_changed(move |enabled| {
        let Some(settings) = settings_autostart.upgrade() else { return };
        if let Err(err) = config::apply_autostart(enabled, &config::autostart_path()) {
            settings.set_autostart(app_autostart.borrow().cfg.autostart);
            settings.set_status(app_autostart.borrow().catalog.status(20, &[&err.to_string()]).into());
            return;
        }
        app_autostart.borrow_mut().cfg.autostart = enabled;
        let _ = config::save_config(&app_autostart.borrow().cfg, &config::config_path());
        settings.set_status("".into());
    });
    let settings_download = settings.as_weak();
    settings.on_open_download(move || {
        let Some(settings) = settings_download.upgrade() else { return };
        let Some(url) = release_page(&settings.get_update_version()) else { return };
        let _ = std::process::Command::new("xdg-open").arg(url).spawn();
    });
}

fn wire_popup(ctx: &Ctx, popup: &Popup) {
    let app_p = ctx.app.clone();
    let tx = ctx.client_tx.clone();
    let ctx_p = ctx_from(ctx);
    popup.on_pressed(move |index| {
        let entity = app_p.borrow().cfg.buttons.get(index as usize).cloned().unwrap_or_default();
        if entity.is_empty() {
            open_settings(&ctx_p);
            return;
        }
        let state = app_p.borrow().entities.get(&entity).map(|e| e.state.clone()).unwrap_or_default();
        let _ = tx.send(ClientCmd::Call { entity, state });
    });
    let ctx_c = ctx_from(ctx);
    popup.on_configure(move || {
        open_settings(&ctx_c);
    });
    let ctx_h = ctx_from(ctx);
    popup.on_open_home(move || open_home(&ctx_h));
    let ctx_pin = ctx_from(ctx);
    popup.on_pin_toggled(move || {
        let next = !ctx_pin.app.borrow().pinned;
        ctx_pin.app.borrow_mut().pinned = next;
        if let Some(popup) = popup_of(&ctx_pin.shell) {
            popup.set_pinned(next);
        }
    });
    let ctx_notes = ctx_from(ctx);
    popup.on_notices_toggled(move || {
        if ctx_notes.app.borrow().cfg.notice_limit == 0 {
            return;
        }
        let hide = !ctx_notes.app.borrow().cfg.notices_hidden;
        {
            let mut app = ctx_notes.app.borrow_mut();
            app.cfg.notices_hidden = hide;
            let _ = config::save_config(&app.cfg, &config::config_path());
        }
        if let Some(popup) = popup_of(&ctx_notes.shell) {
            popup.set_notices_hidden(hide);
        }
        if hide {
            slide_notices(&ctx_notes.shell, false);
            return;
        }
        stop_notice_slide(&ctx_notes.shell);
        sync_notices(&ctx_notes.app, &ctx_notes.shell);
        let popup_ready = popup_of(&ctx_notes.shell).is_some_and(|popup| {
            popup.window().is_visible() && popup.get_slide() < 1.0 && ctx_notes.shell.borrow().slide_timer.is_none()
        });
        let parting = notices_of(&ctx_notes.shell).is_some_and(|notes| notes.window().is_visible() && notes.get_slide() > 1.0);
        if popup_ready && parting && ctx_notes.shell.borrow().notice_slide.is_none() {
            slide_notices(&ctx_notes.shell, true);
        }
    });
}

fn store(app: &Rc<RefCell<App>>, settings: &Settings, tx: &tokio::sync::mpsc::UnboundedSender<ClientCmd>, close: bool) -> bool {
    let mut cfg = app.borrow().cfg.clone();
    cfg.url = settings.get_address().to_string();
    cfg.token = settings.get_token().to_string();
    cfg.device_name = settings.get_device().trim().to_string();
    if cfg.device_name.is_empty() {
        cfg.device_name = config::hostname();
        settings.set_device(cfg.device_name.clone().into());
    }
    if cfg.url.is_empty() || cfg.token.is_empty() {
        settings.set_status(app.borrow().catalog.status(19, &[]).into());
        return false;
    }
    let changed = cfg.url != app.borrow().cfg.url || cfg.token != app.borrow().cfg.token || cfg.device_name != app.borrow().cfg.device_name;
    if changed {
        cfg.webhook_id.clear();
    }
    if cfg.device_id.is_empty() {
        cfg.device_id = uuid::Uuid::new_v4().simple().to_string();
    }
    if let Err(error) = config::save_config(&cfg, &config::config_path()) {
        settings.set_status(app.borrow().catalog.status(125, &[&error.to_string()]).into());
        return false;
    }
    app.borrow_mut().cfg = cfg;
    app.borrow_mut().status.clear();
    app.borrow_mut().connection = 21;
    fill_connection(&app.borrow(), settings);
    settings.set_status("".into());
    start_client(app, tx);
    close
}
