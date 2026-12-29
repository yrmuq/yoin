use super::*;
use iced::keyboard::{key::Named, Key};
use iced::window::Event as Win;
use Message::*;

impl App {
    pub fn subscription(&self) -> Subscription<Message> {
        let mut list = vec![iced::event::listen_with(|event, _, id| match event {
            iced::Event::Window(event) => Some(Window(id, event)),
            iced::Event::Keyboard(iced::keyboard::Event::KeyPressed { key, modifiers, .. }) => {
                Some(Message::Key(id, key, modifiers.shift()))
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonPressed(iced::mouse::Button::Left)) => {
                Some(CheckInput)
            }
            iced::Event::Mouse(iced::mouse::Event::ButtonReleased(iced::mouse::Button::Left)) => {
                Some(Release)
            }
            _ => None,
        })];
        if self.portal_palette.is_none() {
            list.push(iced::time::every(Duration::from_secs(2)).map(|_| ThemePoll));
        }

        // X11 resize events can coalesce and drop the last redraw of a transition.
        if self.backend == Backend::X11 && self.ui.motion.is_some_and(|m| m.height > 0) {
            if let Some(id) = self.ui.panel {
                list.push(
                    iced::time::every(Duration::from_millis(16))
                        .with(id)
                        .map(|(id, _)| Frame(id)),
                );
            }
        }
        if self.connection_check.spinning() {
            list.push(iced::time::every(Duration::from_millis(16)).map(|_| CheckFrame));
        }
        if self.ui.config.history.iter().any(notices::Note::closing) {
            list.push(iced::time::every(Duration::from_millis(16)).map(|_| Tick));
        }
        Subscription::batch(list)
    }

    fn dismiss(&mut self) -> Task<Message> {
        let Some(id) = self.ui.panel.filter(|_| !self.ui.closing()) else {
            return Task::none();
        };
        let animate = self.ui.config.tray_animations && self.backend != Backend::Wayland;
        let height = if animate {
            self.ui.surface().map_or(0, Layout::height)
        } else {
            0
        };
        self.ui.motion = Some(Motion::new(Transition::Close, height, 0));
        if height == 0 && self.layer.is_none() {
            return window::close(id);
        }
        Task::none()
    }

    fn open_panel(&mut self, click: Option<(i32, i32)>) -> Task<Message> {
        if self
            .last_toggle
            .is_some_and(|t| t.elapsed() < Duration::from_millis(220))
        {
            return Task::none();
        }
        self.last_toggle = Some(Instant::now());
        if self.ui.panel.is_some() {
            return self.dismiss();
        }
        if self
            .last_blur
            .is_some_and(|t| t.elapsed() < Duration::from_millis(220))
        {
            return Task::none();
        }

        self.ui.reload_graphics();
        self.click = click;
        self.ui.keyboard_index = None;
        if self.backend == Backend::X11 {
            self.screens = shell::x11_screens();
        }
        let layout = shell::layout(&self.ui.config, &self.screens, self.click);
        let animate = self.ui.config.tray_animations && self.backend != Backend::Wayland;
        let (id, task) = match self.backend {
            Backend::Layer => (Id::unique(), Task::none()),
            Backend::X11 if animate => layout.cropped(1).open(self.backend),
            _ => layout.open(self.backend),
        };
        self.ui.panel = Some(id);
        self.panel_focused = false;
        self.ui.layout = Some(layout);
        self.ui.motion = animate.then(|| Motion::new(Transition::Open, 1, layout.height()));
        task
    }

    fn open_settings(&mut self) -> Task<Message> {
        self.check_connection(false);
        let dismiss = if self.ui.pinned {
            Task::none()
        } else {
            self.dismiss()
        };
        self.ui.reload_graphics();
        if let Some(id) = self.settings {
            return Task::batch([dismiss, window::minimize(id, false), window::gain_focus(id)]);
        }
        self.languages = i18n::languages(&i18n::language_dir())
            .into_iter()
            .map(|name| {
                let label = name.clone();
                (name, label)
            })
            .collect();
        let (w, h) = (
            self.ui.config.settings_width,
            self.ui.config.settings_height,
        );
        let (id, task) = window::open(window::Settings {
            size: Size::new(w as f32, h as f32),
            min_size: Some(Size::new(360., 240.)),
            max_size: Some(Size::new(2200., 1800.)),
            resizable: !self.ui.config.lock_window_size,
            platform_specific: window::settings::PlatformSpecific {
                application_id: crate::channel::ID.into(),
                ..Default::default()
            },
            ..Default::default()
        });
        self.settings = Some(id);
        Task::batch([dismiss, task.discard()])
    }

    fn resize_settings(&mut self) -> Task<Message> {
        let Some(id) = self.settings else {
            return Task::none();
        };
        let cfg = &self.ui.config;
        let size = Size::new(cfg.settings_width as f32, cfg.settings_height as f32);
        let locked = cfg.lock_window_size;
        let minimum = if locked { size } else { Size::new(360., 240.) };
        let maximum = if locked {
            size
        } else {
            Size::new(2200., 1800.)
        };
        Task::batch([
            window::set_resizable(id, !locked),
            window::set_min_size(id, Some(minimum)),
            window::set_max_size(id, Some(maximum)),
            window::resize(id, size),
        ])
    }

    pub(crate) fn relayout(&mut self) -> Task<Message> {
        if let Some(id) = self.ui.panel.filter(|_| !self.ui.closing()) {
            let next = shell::layout(&self.ui.config, &self.screens, self.click);
            let stop = !self.ui.config.tray_animations && self.ui.motion.is_some();
            if self.ui.layout != Some(next) || stop {
                let before = self.ui.surface();
                let previous = self.ui.layout.replace(next);
                if self.backend == Backend::Wayland
                    || !self.ui.config.tray_animations
                    || previous.is_some_and(|p| {
                        p.width != next.width
                            || p.scale != next.scale
                            || (self.layer.is_some() && p.history > next.history)
                    })
                {
                    self.ui.motion = None;
                } else if let (Some(old), Some(previous)) = (before, previous) {
                    if previous.height() != next.height() {
                        let kind = if old.height() < next.devices {
                            Transition::Open
                        } else if self.layer.is_some() && next.history > previous.history {
                            Transition::Notice
                        } else {
                            Transition::History
                        };
                        self.ui.motion = (old.height() != next.height())
                            .then(|| Motion::new(kind, old.height(), next.height()));
                    }
                }
                if self.layer.is_none() {
                    return self.ui.surface().unwrap().resize(self.backend, id);
                }
            }
        }
        Task::none()
    }

    fn frame(&mut self, id: Id) -> Task<Message> {
        if self.ui.panel != Some(id) {
            return Task::none();
        }
        let Some(motion) = &mut self.ui.motion else {
            return Task::none();
        };
        let before = motion.height;
        if !self.ui.config.tray_animations || motion.advance(Instant::now()) {
            if motion.kind == Transition::Close {
                motion.height = 0;
                // Retain the last view and palette until the compositor confirms destruction.
                if self.layer.is_none() {
                    return window::close(id);
                }
                return Task::none();
            }
            self.ui.motion = None;
        }
        if self.layer.is_none() {
            if let Some(surface) = self.ui.surface().filter(|s| s.height() != before) {
                return surface.resize(self.backend, id);
            }
        }
        Task::none()
    }

    fn key(&mut self, id: Id, key: Key, shift: bool) -> Task<Message> {
        if self.ui.panel == Some(id) {
            let mut controls = vec![Home];
            if self.ui.config.history_enabled() {
                controls.push(ToggleHistory);
            }
            controls.extend([Settings, Pin]);
            controls.extend((0..self.ui.config.buttons.len()).map(Call));
            if !self.ui.config.notices_hidden {
                controls.extend(
                    self.ui
                        .config
                        .history
                        .iter()
                        .rev()
                        .map(|n| DismissNotice(n.id.clone())),
                );
            }
            match key {
                Key::Named(Named::Escape) if !self.ui.pinned => return self.dismiss(),
                Key::Named(Named::Tab) => {
                    let n = controls.len();
                    self.ui.keyboard_index = Some(match self.ui.keyboard_index {
                        Some(i) if shift => (i + n - 1) % n,
                        Some(i) => (i + 1) % n,
                        None if shift => n - 1,
                        None => 0,
                    });
                }
                Key::Named(Named::Enter | Named::Space) => {
                    if let Some(msg) = self.ui.keyboard_index.and_then(|i| controls.get(i)) {
                        return self.update(msg.clone());
                    }
                }
                _ => {}
            }
        } else if self.settings == Some(id) {
            match key {
                Key::Named(Named::Escape) if self.dialog.is_some() => {
                    return self.update(CloseDialog)
                }
                Key::Named(Named::Tab) if shift => {
                    return Task::batch([
                        self.handle(CommitInput),
                        iced::widget::operation::focus_previous(),
                    ])
                }
                Key::Named(Named::Tab) => {
                    return Task::batch([
                        self.handle(CommitInput),
                        iced::widget::operation::focus_next(),
                    ])
                }
                _ => {}
            }
        }
        Task::none()
    }

    fn selected_palette(&self) -> theme::UiPalette {
        let choice = self.ui.config.theme.as_str();
        if !matches!(choice, "light" | "dark") {
            if let Some(palette) = &self.portal_palette {
                return palette.clone();
            }
        }
        theme::system_palette(choice, None)
    }

    pub(crate) fn update_tray(&self) {
        let icons = icons::tray(self.ui.palette.window.is_dark());
        let mut summary = self.ui.catalog.status(self.ui.connection, &[]);
        if let Some(error) = self.ui.action_message() {
            summary.push('\n');
            summary.push_str(&error);
        }
        let labels = [self.ui.catalog.tr(1), self.ui.catalog.tr(2)];
        let tray = self.tray.clone();
        self.runtime.spawn(async move {
            tray.update(move |t| {
                t.icons = icons;
                t.summary = summary;
                t.labels = labels;
            })
            .await;
        });
    }

    fn check_updates(&mut self, automatic: bool) {
        if self
            .update
            .can_check(automatic, self.ui.config.auto_check_updates)
        {
            self.update = updates::Status::Checking;
            let tx = self.sender.clone();
            self.runtime.spawn(async move {
                let result = updates::check().await;
                let _ = tx.send(Event(crate::Event::UpdateChecked(result)));
            });
        }
    }

    fn background(&mut self, event: crate::Event) -> bool {
        use crate::Event::*;
        match event {
            Client(generation, event) => {
                if generation == self.generation {
                    return self.client_event(event);
                }
            }
            UpdateChecked(result) => {
                self.update = match result {
                    Ok(Some(v)) => updates::Status::Available(v),
                    Ok(None) => updates::Status::Current,
                    Err(e) => updates::Status::Failed(e),
                }
            }
            LinkOpened(result) => {
                self.error = result
                    .err()
                    .map(|e| {
                        format!(
                            "[YOIN-LINK] {} {e}",
                            self.ui.catalog.text("Could not open the link.")
                        )
                    })
                    .unwrap_or_default()
            }
        }
        false
    }

    fn commit(&mut self) -> Task<Message> {
        self.update_tray();
        self.save_and_relayout()
    }

    fn save_and_relayout(&mut self) -> Task<Message> {
        if let Err(e) = config::save_config(&self.ui.config, &config::config_path()) {
            self.error = self
                .ui
                .catalog
                .failure("YOIN-E125", "Could not save settings: {}", e);
            eprintln!("{}: {}", crate::channel::NAME, self.error);
        } else if self.error.starts_with("[YOIN-E125]") {
            self.error.clear();
        }
        self.relayout()
    }

    pub fn update(&mut self, msg: Message) -> Task<Message> {
        // Settings-only input must not rebuild a pinned layer.
        let settings_only = match &msg {
            CheckFrame
            | CheckInput
            | Input(_, _)
            | Tab(_)
            | Hover(_)
            | Press(_)
            | Change(Number::SettingsHeight | Number::SettingsWidth | Number::Logo, _) => true,
            Release => self.drag.is_none(),
            Window(id, Win::Resized(_) | Win::Moved(_)) => Some(*id) == self.settings,
            _ => false,
        };
        let was_open = self.ui.panel.is_some();
        let task = self.handle(msg);
        if let Some(layer) = &self.layer {
            if !settings_only && (was_open || self.ui.panel.is_some()) {
                layer.send_replace(self.ui.panel.map(|_| Arc::new(self.ui.clone())));
            }
        }
        task
    }

    fn handle(&mut self, msg: Message) -> Task<Message> {
        let mut resize = false;
        match msg {
            LayerStopped(error) => {
                self.error = self.ui.catalog.failure(
                    "YOIN-LAYER",
                    "Could not run the event loop: {}",
                    error,
                );
                eprintln!("{}: {}", crate::channel::NAME, self.error);
                self.layer = None;
                self.backend = Backend::Wayland;
                if self.ui.panel.take().is_some() {
                    self.last_toggle = None;
                    self.ui.motion = None;
                    return self.open_panel(self.click);
                }
                return Task::none();
            }
            OpenWindow => {
                if self.ui.panel.is_some() {
                    return Task::none();
                }
                self.last_toggle = None;
                self.last_blur = None;
                return self.open_panel(None);
            }
            Resize(id, direction)
                if self.settings == Some(id) && !self.ui.config.lock_window_size =>
            {
                return window::drag_resize(id, direction);
            }
            PhotoFailed => {
                self.error = self.ui.catalog.status(198, &[]);
                return self.open_settings();
            }
            Toggle(p, token) => {
                self.ui.activation = token.map(Arc::from);
                return self.open_panel(p);
            }
            Pin => {
                self.ui.pinned = !self.ui.pinned;
                return Task::none();
            }
            Settings => return self.open_settings(),
            Home => {
                let url = self.ui.config.url.clone();
                if url.is_empty() {
                    return self.open_settings();
                }
                let tx = self.sender.clone();
                self.runtime.spawn(async move {
                    let result = updates::open_uri(&url).await.map_err(|e| e.to_string());
                    let _ = tx.send(Event(crate::Event::LinkOpened(result)));
                });
                return if self.ui.pinned {
                    Task::none()
                } else {
                    self.dismiss()
                };
            }
            Shot(path) => {
                if self
                    .ui
                    .config
                    .history
                    .iter()
                    .any(|n| !path.is_empty() && n.image == path)
                {
                    let sender = self.sender.clone();
                    self.runtime.spawn_blocking(move || {
                        if !std::process::Command::new("xdg-open")
                            .arg(path)
                            .status()
                            .is_ok_and(|s| s.success())
                        {
                            let _ = sender.send(PhotoFailed);
                        }
                    });
                }
                return Task::none();
            }
            Call(index) => {
                let Some(entity) = self.ui.config.buttons.get(index) else {
                    return Task::none();
                };
                if entity.is_empty() {
                    self.tab = 2;
                    return self.open_settings();
                }
                if self.ui.connection == 22 {
                    if let (Some(client), Some(known)) =
                        (&self.client, self.ui.entities.get(entity))
                    {
                        if !known.ready(&self.ui.entities) {
                            return Task::none();
                        }
                        if client
                            .send(client::ClientCmd::Call {
                                entity: entity.clone(),
                                state: known.state.clone(),
                                pressed: Instant::now(),
                            })
                            .is_err()
                        {
                            self.ui.action_error = Some((entity.clone(), 194, String::new()));
                            self.update_tray();
                        }
                    }
                }
                return Task::none();
            }
            Address(v) => {
                self.address = v;
                return Task::none();
            }
            DeviceName(v) => {
                self.device_name = v;
                return Task::none();
            }
            Token(v) => {
                self.token_target = ha::base_url(&self.address).ok();
                self.token = v;
                return Task::none();
            }
            Reveal => {
                self.reveal = !self.reveal;
                return Task::none();
            }
            SaveAndConnect => return self.save_and_connect(),
            CheckConnection => {
                self.check_connection(true);
                return Task::none();
            }
            Notifications(enabled) => {
                self.ui.keyboard_index = None;
                self.ui.config.notifications = enabled;
                if !enabled {
                    self.ui.config.history.clear();
                    // Join cancelled downloads before deleting their files.
                    iced::futures::executor::block_on(self.notification_tasks.shutdown());
                    if let Err(e) = notices::clear() {
                        self.ui.config.history_blocked = true;
                        self.error = self.ui.catalog.failure(
                            "YOIN-HISTORY",
                            "Could not clear notification history: {}",
                            e,
                        );
                    } else {
                        self.ui.config.history_blocked = false;
                    }
                }
            }
            Autostart(enabled) => {
                if let Err(e) = config::apply_autostart(enabled, &config::autostart_path()) {
                    self.error = self.ui.catalog.status(20, &[&e.to_string()]);
                    return Task::none();
                }
                self.ui.config.autostart = enabled;
            }
            Quit => return iced::exit(),
            Shell(event) => {
                match event {
                    ShellEvent::OutputAdded(o) | ShellEvent::OutputUpdated(o) => {
                        self.screens.retain(|m| m.id != o.id);
                        let size = o.logical_size.or_else(|| {
                            o.modes.iter().find(|m| m.current).map(|m| {
                                let s = o.scale_factor.max(1);
                                (m.dimensions.0 / s, m.dimensions.1 / s)
                            })
                        });
                        if let Some(size) = size {
                            self.screens.push(Screen {
                                id: o.id,
                                origin: o.logical_position.unwrap_or(o.location),
                                size,
                            });
                        }
                    }
                    ShellEvent::OutputRemoved(o) => self.screens.retain(|m| m.id != o.id),
                    _ => return Task::none(),
                }
                return self.relayout();
            }
            Mapped(id) => {
                if self.ui.panel == Some(id) && self.backend == Backend::X11 {
                    return window::gain_focus(id);
                }
                return Task::none();
            }
            CheckBlur(id, at) => {
                if self.ui.panel == Some(id) && self.last_blur == Some(at) && !self.ui.pinned {
                    return self.dismiss();
                }
                return Task::none();
            }
            Window(id, event) => match event {
                Win::Focused if self.ui.panel == Some(id) => {
                    self.panel_focused = true;
                    self.last_blur = None;
                    return Task::none();
                }
                Win::Unfocused if self.settings == Some(id) => return self.handle(CommitInput),
                Win::Closed => {
                    if self.ui.panel == Some(id) {
                        self.ui.panel = None;
                        self.ui.motion = None;
                        self.ui.layout = None;
                    }
                    if self.settings == Some(id) {
                        self.settings = None;
                        self.connection_check.stop_spin();
                        self.reveal = false;
                        self.address = self.ui.config.url.clone();
                        self.token = self.ui.config.token.clone();
                        self.token_target = None;
                        self.device_name = self.ui.config.device_name.clone();
                        self.languages.clear();
                        self.dialog = None;
                        self.drag = None;
                        if self.ui.panel.is_none() {
                            self.ui.graphics.clear();
                        }
                        return self.handle(CommitInput);
                    }
                    if self.settings.is_none() && self.ui.panel.is_none() {
                        self.ui.graphics.clear();
                    }
                    return Task::none();
                }
                Win::Unfocused if self.ui.panel == Some(id) && !self.ui.pinned => {
                    // X11 may report the initial unfocused state before the WM grants focus.
                    if self.backend == Backend::X11 && !self.panel_focused {
                        return Task::none();
                    }
                    // Seat changes can produce a leave/enter pair on the same surface.
                    let at = Instant::now();
                    self.last_blur = Some(at);
                    return Task::perform(
                        async { tokio::time::sleep(Duration::from_millis(75)).await },
                        move |_| CheckBlur(id, at),
                    );
                }
                Win::Resized(size) if self.settings == Some(id) => {
                    if self.ui.config.lock_window_size {
                        return Task::none();
                    }
                    if config::record_window_size(
                        &mut self.ui.config,
                        size.width.round() as u32,
                        size.height.round() as u32,
                    ) {
                        return self.save_and_relayout();
                    }
                    return Task::none();
                }
                _ => return Task::none(),
            },
            Message::Key(id, k, shift) => return self.key(id, k, shift),
            ThemePoll | SystemPalette(_) => {
                if let SystemPalette(portal) = msg {
                    self.portal_palette = portal;
                }
                let palette = self.selected_palette();
                let changed = self.ui.palette != palette;
                self.ui.palette = palette;
                if changed {
                    self.update_tray();
                }
                if changed && (self.ui.panel.is_some() || self.settings.is_some()) {
                    self.ui.reload_graphics();
                }
                return Task::none();
            }
            CheckFrame => {
                self.connection_check.advance(Instant::now());
                return Task::none();
            }
            Frame(id) => return self.frame(id),
            Tick => {
                let mut changed = false;
                for index in (0..self.ui.config.history.len()).rev() {
                    if self.ui.config.history[index].progress() >= 1. {
                        self.remove_notice(index);
                        changed = true;
                    }
                }
                return if changed {
                    self.relayout()
                } else {
                    Task::none()
                };
            }
            Event(event) => {
                if !self.background(event) {
                    return self.relayout();
                }
            }
            Tab(tab) => {
                if tab != 0 {
                    self.connection_check.stop_spin();
                }
                self.tab = tab;
                self.drag = None;
                self.input = None;
                if tab == 0 {
                    self.check_connection(false);
                } else if tab == 3 {
                    self.check_updates(true);
                }
                return Task::none();
            }
            Add | Edit(_) => {
                let cfg = &self.ui.config;
                let index = if let Edit(i) = msg {
                    i
                } else {
                    cfg.buttons.len()
                };
                if index >= config::MAX_BUTTONS {
                    return Task::none();
                }
                self.editing = index;
                self.edit_entity = cfg.buttons.get(index).cloned().unwrap_or_default();
                self.edit_name = cfg.labels.get(index).cloned().unwrap_or_default();
                self.edit_kind = icons::BUTTON_ICONS
                    .iter()
                    .position(|(key, _)| cfg.icons.get(index).is_some_and(|s| s == key))
                    .unwrap_or(0);
                self.dialog = Some(Dialog::Edit);
                return Task::none();
            }
            Select(id) => {
                self.edit_entity = id;
                return Task::none();
            }
            Remove(index) => {
                let cfg = &mut self.ui.config;
                if cfg.buttons.len() > 1 && index < cfg.buttons.len() {
                    cfg.buttons.remove(index);
                    cfg.labels.remove(index);
                    cfg.icons.remove(index);
                }
            }
            Press(i) => {
                self.drag = Some((i, i));
                return Task::none();
            }
            Hover(i) => {
                if let Some((_, to)) = &mut self.drag {
                    *to = i;
                }
                return Task::none();
            }
            Release => {
                let Some((id, i)) = self.drag.take() else {
                    return Task::none();
                };
                if !config::move_button(&mut self.ui.config, id, i) {
                    return Task::none();
                }
            }
            CloseDialog => {
                self.dialog = None;
                return Task::none();
            }
            EditName(name) => {
                self.edit_name = name;
                return Task::none();
            }
            EditKind(index) => {
                self.edit_kind = index;
                return Task::none();
            }
            SaveEdit => {
                let cfg = &mut self.ui.config;
                if self.editing == cfg.buttons.len() && self.editing < config::MAX_BUTTONS {
                    cfg.buttons.push(String::new());
                    config::align_buttons(cfg);
                }
                if self.editing < cfg.buttons.len() {
                    cfg.buttons[self.editing] = self.edit_entity.clone();
                    cfg.labels[self.editing] = self.edit_name.trim().chars().take(80).collect();
                    cfg.icons[self.editing] = icons::BUTTON_ICONS[self.edit_kind].0.into();
                }
                self.dialog = None;
            }
            Language(i) => {
                self.ui.config.language = i
                    .checked_sub(1)
                    .and_then(|i| self.languages.get(i).map(|(name, _)| name.clone()))
                    .unwrap_or_default();
                self.ui.catalog = Arc::new(i18n::Catalog::current(&self.ui.config.language));
            }
            Theme(i) => {
                self.ui.config.theme = ["system", "light", "dark"][i.min(2)].into();
                self.ui.palette = self.selected_palette();
                self.ui.reload_graphics();
            }
            Tiles(v) => self.ui.config.layout = if v { "tiles" } else { "list" }.into(),
            TrayAnimations(enabled) => self.ui.config.tray_animations = enabled,
            Position(i) => self.ui.config.panel_position = i.min(8) as u8,
            CheckUpdate => {
                self.check_updates(false);
                return Task::none();
            }
            AutoCheckUpdates(v) => self.ui.config.auto_check_updates = v,
            OpenLink(url) => {
                let tx = self.sender.clone();
                self.runtime.spawn(async move {
                    let result = updates::open_link(&url).await.map_err(|e| e.to_string());
                    let _ = tx.send(Event(crate::Event::LinkOpened(result)));
                });
                return Task::none();
            }
            LogoTapped => {
                if !self.logo_taps.push(Instant::now()) {
                    return Task::none();
                }
                self.ui.config.dev_tab = !self.ui.config.dev_tab;
                if !self.ui.config.dev_tab && self.tab == 4 {
                    self.tab = 3;
                }
            }
            Icons => {
                self.icons_expanded = !self.icons_expanded;
                return Task::none();
            }
            Input(n, s) => {
                if s.len() <= 5
                    && (if n == Number::Offset {
                        s.strip_prefix('-').unwrap_or(&s)
                    } else {
                        &s
                    })
                    .bytes()
                    .all(|b| b.is_ascii_digit())
                {
                    self.input = Some((n, s));
                }
                return Task::none();
            }
            CheckInput => {
                if let Some((n, _)) = self.input {
                    return iced::widget::operation::is_focused(format!("{n:?}"))
                        .map(move |focused| InputFocus(n, focused));
                }
                return Task::none();
            }
            InputFocus(n, focused) => {
                if !focused && self.input.as_ref().is_some_and(|(key, _)| *key == n) {
                    return self.handle(CommitInput);
                }
                return Task::none();
            }
            CommitInput => {
                if let Some((n, s)) = self.input.take() {
                    if let Ok(v) = s.parse() {
                        return self.update(Change(n, v));
                    }
                }
                return Task::none();
            }
            Change(n, value) => {
                let v = value.max(0) as u32;
                self.input = None;
                match n {
                    Number::PanelScale => self.ui.config.set_panel_scale(v),
                    Number::TileColumns => self.ui.config.set_tile_columns(v),
                    Number::History => {
                        if let Err(e) = self.ui.config.set_history_count(v) {
                            self.error = self.ui.catalog.status(200, &[&e.to_string()]);
                            return Task::none();
                        }
                        self.ui.config.notices_hidden = false;
                    }
                    Number::IconScale => self.ui.config.button_icon_scale = v.clamp(50, 200),
                    Number::Offset => self.ui.config.tile_content_offset = value.clamp(-14, 14),
                    Number::SettingsWidth => {
                        self.ui.config.settings_width = v.clamp(360, 2200);
                        resize = true;
                    }
                    Number::SettingsHeight => {
                        self.ui.config.settings_height = v.clamp(240, 1800);
                        resize = true;
                    }
                    Number::Logo => self.ui.config.logo_size = v.clamp(32, 256),
                }
            }
            ResetAppearance => {
                self.ui.config.reset_appearance();
                self.ui.catalog = Arc::new(i18n::Catalog::current(&self.ui.config.language));
                self.ui.palette = self.selected_palette();
                self.ui.reload_graphics();
                self.input = None;
                resize = true;
            }
            ResetDev => {
                self.ui.config.reset_dev();
                self.input = None;
                resize = true;
            }
            LockWindowSize(v) => {
                self.ui.config.lock_window_size = v;
                resize = true;
            }
            ToggleHistory if !self.ui.config.history_enabled() => return Task::none(),
            ToggleHistory => {
                self.ui.config.notices_hidden = !self.ui.config.notices_hidden;
                return self.save_and_relayout();
            }
            DismissNotice(id) => {
                if let Some(i) = self.ui.config.history.iter().position(|n| n.id == id) {
                    if self.ui.config.tray_animations {
                        self.ui.config.history[i]
                            .dismissed_at
                            .get_or_insert_with(Instant::now);
                    } else {
                        self.remove_notice(i);
                        return self.relayout();
                    }
                }
                return Task::none();
            }
            _ => return Task::none(),
        }
        let save = self.commit();
        if resize {
            Task::batch([save, self.resize_settings()])
        } else {
            save
        }
    }
}
