use super::*;
use client::{ClientCmd, ClientEv, Session};

// A fast reply must not cut the animation short. A finished turn is not a reply.
#[derive(Default)]
pub struct ConnectionCheck {
    pending: bool,
    spin: Option<Instant>,
}

impl ConnectionCheck {
    const TURN: Duration = Duration::from_secs(1);

    pub fn active(&self) -> bool {
        self.pending || self.spinning()
    }

    pub fn spinning(&self) -> bool {
        self.spin.is_some()
    }

    pub fn angle(&self, now: Instant) -> f32 {
        self.spin.map_or(0., |start| {
            let elapsed = now.saturating_duration_since(start).min(Self::TURN);
            std::f32::consts::TAU * elapsed.div_duration_f32(Self::TURN)
        })
    }

    pub fn advance(&mut self, now: Instant) {
        if self
            .spin
            .is_some_and(|start| now.saturating_duration_since(start) >= Self::TURN)
        {
            self.spin = None;
        }
    }

    pub fn stop_spin(&mut self) {
        self.spin = None;
    }
}

fn token_matches_server(
    saved: &config::Config,
    typed_for: Option<&str>,
    destination: &str,
) -> bool {
    match typed_for {
        Some(origin) => ha::same_server(origin, destination),
        None => saved.token.is_empty() || ha::same_server(&saved.url, destination),
    }
}

impl App {
    pub fn start_client(&mut self) {
        let c = &self.ui.config;
        self.generation += 1;
        self.connection_check = ConnectionCheck::default();
        let generation = self.generation;
        let (tx, rx) = unbounded_channel();
        let (output, mut events) = unbounded_channel();
        self.ui.connection = 21;
        self.ui.entities = Default::default();
        self.client = Some(tx.clone());
        let sender = self.sender.clone();
        let _entered = self.runtime.enter();
        client::spawn(rx, output);
        let _ = tx.send(ClientCmd::Start(Session {
            url: c.url.clone(),
            token: c.token.clone(),
            device_id: c.device_id.clone(),
            device_name: c.device_name.clone(),
            webhook_id: c.webhook_id.clone(),
        }));
        self.runtime.spawn(async move {
            while let Some(event) = events.recv().await {
                if sender
                    .send(Message::Event(Event::Client(generation, event)))
                    .is_err()
                {
                    break;
                }
            }
        });
        self.update_tray();
    }

    pub fn can_check_connection(&self) -> bool {
        let cfg = &self.ui.config;
        !cfg.url.is_empty()
            && !cfg.token.is_empty()
            && self.ui.connection != 21
            && !self.connection_check.active()
    }

    pub fn check_connection(&mut self, manual: bool) {
        if !self.can_check_connection() {
            return;
        }
        if self.ui.connection == 22
            && self
                .client
                .as_ref()
                .is_some_and(|tx| tx.send(ClientCmd::Check).is_ok())
        {
            self.connection_check.pending = true;
        } else {
            self.start_client();
        }
        if manual {
            self.connection_check.spin = Some(Instant::now());
        }
    }

    pub fn needs_connection_save(&self) -> bool {
        let cfg = &self.ui.config;
        self.address.trim().is_empty()
            || self.token.trim().is_empty()
            || self.device_name.trim().is_empty()
            || self.address != cfg.url
            || self.token != cfg.token
            || self.device_name != cfg.device_name
    }

    pub fn save_and_connect(&mut self) -> Task<Message> {
        if !self.needs_connection_save() {
            return Task::none();
        }
        let mut next = self.ui.config.clone();
        next.url = self.address.trim().to_owned();
        next.token = self.token.trim().to_owned();
        next.device_name = self.device_name.trim().to_owned();
        if next.device_name.is_empty() {
            next.device_name = config::hostname();
            self.device_name = next.device_name.clone();
        }
        if next.url.is_empty() || next.token.is_empty() {
            self.error = self.ui.catalog.status(19, &[]);
            return Task::none();
        }
        let Ok(url) = ha::base_url(&next.url) else {
            self.error = self.ui.catalog.status(110, &[]);
            return Task::none();
        };
        next.url = url;
        let current = &self.ui.config;
        if !token_matches_server(current, self.token_target.as_deref(), &next.url) {
            self.error = self.ui.catalog.status(188, &[&next.url]);
            self.token.clear();
            self.reveal = false;
            return Task::none();
        }
        if current.url != next.url
            || current.token != next.token
            || current.device_name != next.device_name
        {
            next.webhook_id.clear();
        }
        if let Err(e) = config::save_config(&next, &config::config_path()) {
            self.error = self.ui.catalog.status(125, &[&e.to_string()]);
            return Task::none();
        }
        self.address.clone_from(&next.url);
        self.token.clone_from(&next.token);
        self.device_name.clone_from(&next.device_name);
        self.ui.config = next;
        self.token_target = None;
        self.ui.action_error = None;
        self.error.clear();
        self.reveal = false;
        self.start_client();
        Task::none()
    }

    pub fn remove_notice(&mut self, index: usize) {
        if let Err(e) = self
            .ui
            .config
            .change_history(|notes| notices::dismiss(notes, index).into_iter().collect())
        {
            if let Some(note) = self.ui.config.history.get_mut(index) {
                note.dismissed_at = None;
            }
            self.error = self.ui.catalog.status(200, &[&e.to_string()]);
        }
    }

    pub fn client_event(&mut self, ev: ClientEv) -> bool {
        let cfg = &mut self.ui.config;
        match ev {
            ClientEv::Checked => self.connection_check.pending = false,
            ClientEv::Connection(code) => {
                self.connection_check.pending = false;
                self.ui.connection = code;
                if matches!(code, 21 | 22) && self.error.starts_with("[YOIN-E117]") {
                    self.error.clear();
                }
                self.update_tray();
            }
            ClientEv::Status(code) => self.error = self.ui.catalog.status(code, &[]),
            ClientEv::StatusDetail(code, detail) => {
                self.error = self.ui.catalog.status(code, &[&detail])
            }
            ClientEv::Registered(id) => {
                cfg.webhook_id = id;
                return true;
            }
            ClientEv::Entities(list) => {
                self.ui.entities =
                    Arc::new(list.into_iter().map(|e| (e.entity_id.clone(), e)).collect())
            }
            ClientEv::State(change) => {
                let items = Arc::make_mut(&mut self.ui.entities);
                if let Some(entity) = change.entity {
                    items.insert(change.id, entity);
                } else {
                    items.remove(&change.id);
                }
            }
            ClientEv::Action { entity, result } => {
                match result {
                    Ok(())
                        if self
                            .ui
                            .action_error
                            .as_ref()
                            .is_some_and(|(id, _, _)| *id == entity) =>
                    {
                        self.ui.action_error = None
                    }
                    Ok(()) => return false,
                    Err((code, detail)) => self.ui.action_error = Some((entity, code, detail)),
                }
                self.update_tray();
            }
            ClientEv::Notify {
                title,
                message,
                image,
            } => {
                if !cfg.notifications {
                    return false;
                }
                let note = notices::Note::new(title.clone(), message.clone(), now() as i64);
                let id = note.id.clone();
                let limit = cfg.notice_limit as usize;
                let keep = limit > 0
                    && !cfg.history_blocked
                    && match cfg.change_history(|notes| notices::push(notes, note, limit)) {
                        Ok(()) => true,
                        Err(e) => {
                            self.error = self.ui.catalog.status(200, &[&e.to_string()]);
                            false
                        }
                    };
                let base = cfg.url.clone();
                let token = cfg.token.clone();
                let back = self.sender.clone();
                let generation = self.generation;
                while self.notification_tasks.try_join_next().is_some() {}
                self.notification_tasks.spawn_on(
                    async move {
                        let photo = match image {
                            Some(raw) => notify::fetch_image(&base, &token, &raw).await,
                            None => None,
                        };
                        let picture = photo.as_ref().map(|p| p.0.as_str());
                        if keep {
                            if let Some(path) = picture {
                                let _ = back.send(Message::Event(Event::Client(
                                    generation,
                                    ClientEv::Shot {
                                        id,
                                        path: path.into(),
                                    },
                                )));
                            }
                        }
                        let icon = icons::asset_path("icon.png");
                        if !notify::announce(&title, &message, &icon.to_string_lossy(), picture)
                            .await
                        {
                            let _ = back.send(Message::Event(Event::Client(
                                generation,
                                ClientEv::Status(197),
                            )));
                        }
                        if photo.is_some() {
                            tokio::time::sleep(Duration::from_secs(10)).await;
                        }
                    },
                    &self.runtime,
                );
            }
            ClientEv::Shot { id, path } => {
                if cfg.history.iter().any(|note| note.id == id) {
                    if let Some(saved) = notices::keep_shot(std::path::Path::new(&path)) {
                        if let Err(e) = cfg.change_history(|notes| {
                            notices::attach(notes, &id, saved.clone());
                            Vec::new()
                        }) {
                            notices::forget(&[saved]);
                            self.error = self.ui.catalog.status(200, &[&e.to_string()]);
                        }
                    } else {
                        self.error = self.ui.catalog.status(201, &[]);
                    }
                }
            }
        }
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_token_stays_with_its_intended_origin() {
        let saved = config::Config {
            url: "https://first.local".into(),
            token: "fixture".into(),
            ..Default::default()
        };
        let second = "https://second.local";
        assert!(token_matches_server(
            &saved,
            None,
            "https://FIRST.local:443/prefix"
        ));
        for url in [second, "http://first.local", "https://first.local:8123"] {
            assert!(!token_matches_server(&saved, None, url));
            assert!(token_matches_server(&saved, Some(url), url));
            assert!(!token_matches_server(&saved, Some(url), &saved.url));
        }
    }

    #[test]
    fn fast_reply_keeps_one_turn_and_slow_reply_keeps_checking() {
        let start = Instant::now();
        let mut check = ConnectionCheck {
            pending: true,
            spin: Some(start),
        };
        let quarter = start + Duration::from_millis(250);
        let end = start + Duration::from_secs(1);
        check.pending = false;
        check.advance(quarter);
        assert!(check.active());
        assert_eq!(check.angle(quarter), std::f32::consts::FRAC_PI_2);
        check.advance(end - Duration::from_millis(1));
        assert!(check.active());
        check.advance(end);
        assert!(!check.active());
        assert_eq!(check.angle(end), 0.);

        check.pending = true;
        check.spin = Some(start);
        check.advance(end);
        assert!(!check.spinning());
        assert!(check.active());
        check.pending = false;
        assert!(!check.active());
    }
}
