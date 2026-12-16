use super::*;
use client::{ClientCmd, ClientEv, Session};

impl App {
    pub fn start_client(&mut self) {
        let c = &self.ui.config;
        self.generation += 1;
        self.checking_connection = false;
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
            && !self.checking_connection
    }

    pub fn check_connection(&mut self) {
        if !self.can_check_connection() {
            return;
        }
        if self.ui.connection == 22
            && self
                .client
                .as_ref()
                .is_some_and(|tx| tx.send(ClientCmd::Check).is_ok())
        {
            self.checking_connection = true;
        } else {
            self.start_client();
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
        if !reqwest::Url::parse(&next.url)
            .is_ok_and(|url| matches!(url.scheme(), "http" | "https") && url.has_host())
        {
            self.error = self.ui.catalog.status(110, &[]);
            return Task::none();
        }
        let current = &self.ui.config;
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
        self.error.clear();
        self.reveal = false;
        self.start_client();
        Task::none()
    }

    pub fn remove_notice(&mut self, index: usize) {
        let notes = &mut self.ui.config.history;
        if let Some(path) = notices::dismiss(notes, index) {
            notices::save(notes);
            notices::forget(&[path]);
        }
    }

    pub fn client_event(&mut self, ev: ClientEv) -> bool {
        let cfg = &mut self.ui.config;
        match ev {
            ClientEv::Checked => self.checking_connection = false,
            ClientEv::Connection(code) => {
                self.checking_connection = false;
                self.ui.connection = code;
                if code == 21 || code == 22 {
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
            ClientEv::State(entity) => {
                Arc::make_mut(&mut self.ui.entities).insert(entity.entity_id.clone(), entity);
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
                if limit > 0 {
                    let dropped = notices::push(&mut cfg.history, note, limit);
                    notices::save(&cfg.history);
                    notices::forget(&dropped);
                }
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
                        let stored = photo
                            .as_deref()
                            .filter(|_| limit > 0)
                            .and_then(|p| notices::keep_shot(std::path::Path::new(p)));
                        if let Some(path) = stored.clone() {
                            let _ = back.send(Message::Event(Event::Client(
                                generation,
                                ClientEv::Shot { id, path },
                            )));
                        }
                        let icon = icons::asset_path("icon.png");
                        notify::announce(
                            &title,
                            &message,
                            &icon.to_string_lossy(),
                            stored.as_deref().or(photo.as_deref()),
                        )
                        .await;
                    },
                    &self.runtime,
                );
            }
            ClientEv::Shot { id, path } => {
                if notices::attach(&mut cfg.history, &id, path.clone()) {
                    notices::save(&cfg.history);
                } else {
                    notices::forget(&[path]);
                }
            }
        }
        false
    }
}
