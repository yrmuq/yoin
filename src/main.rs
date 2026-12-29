mod about;
mod app;
mod channel;
mod client;
mod config;
mod ha;
mod i18n;
mod icons;
mod layer;
mod motion;
mod notices;
mod notify;

mod connection;
mod shell;
mod theme;
mod tray;
mod ui;
mod updates;
mod viewport;

use iced::{
    window::{self, Id},
    Size, Subscription, Task,
};
use iced_exwlshell::{
    settings::{ExWlSettings, LayerShellSettings, StartMode},
    shell::ShellEvent,
    to_exwlshell_message,
};
use motion::{Kind as Transition, Motion};
use shell::{Backend, Layout, Screen};
use std::{
    collections::HashMap,
    fs::File,
    os::fd::AsRawFd,
    sync::Arc,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Dialog {
    Edit,
}
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Number {
    PanelScale,
    TileColumns,
    History,
    IconScale,
    Offset,
    SettingsWidth,
    SettingsHeight,
    Logo,
}

#[to_exwlshell_message]
#[derive(Debug, Clone)]
enum Message {
    Toggle(Option<(i32, i32)>, Option<String>),
    OpenWindow,
    Resize(Id, iced::window::Direction),
    PhotoFailed,
    Pin,
    SaveAndConnect,
    CheckConnection,
    CheckFrame,
    Address(String),
    Token(String),
    DeviceName(String),
    Reveal,
    Autostart(bool),
    Notifications(bool),
    Call(usize),
    Home,
    Shot(String),
    Settings,
    Quit,
    CheckUpdate,

    AutoCheckUpdates(bool),
    OpenLink(String),
    LogoTapped,
    ResetAppearance,
    ResetDev,
    LockWindowSize(bool),
    Add,
    Select(String),
    Edit(usize),
    Remove(usize),
    SaveEdit,
    EditName(String),
    EditKind(usize),
    Language(usize),
    Theme(usize),
    Tiles(bool),

    Position(usize),
    TrayAnimations(bool),
    ToggleHistory,
    DismissNotice(String),
    Tab(usize),
    CloseDialog,

    Icons,
    Change(Number, i32),
    Input(Number, String),
    CommitInput,
    CheckInput,
    CheckBlur(Id, Instant),
    InputFocus(Number, bool),
    LayerStopped(String),
    Press(usize),
    Hover(usize),
    Release,
    Mapped(Id),
    Window(Id, iced::window::Event),
    Key(Id, iced::keyboard::Key, bool),
    Render(Option<Arc<Panel>>),
    Shell(ShellEvent),
    Event(Event),
    Frame(Id),
    Tick,
    ThemePoll,
    SystemPalette(Option<theme::UiPalette>),
}

#[derive(Clone, Debug)]
enum Event {
    Client(u64, client::ClientEv),
    UpdateChecked(Result<Option<String>, updates::Failure>),
    LinkOpened(Result<(), String>),
}
fn single_instance() -> std::io::Result<Option<File>> {
    std::fs::create_dir_all(config::config_dir())?;
    let file = File::create(config::config_dir().join("yoin.lock"))?;
    let result = unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) };
    if result == 0 {
        Ok(Some(file))
    } else {
        let error = std::io::Error::last_os_error();
        if error.kind() == std::io::ErrorKind::WouldBlock {
            Ok(None)
        } else {
            Err(error)
        }
    }
}

fn receive_activation(socket: tokio::net::UnixDatagram, sender: UnboundedSender<Message>) {
    tokio::spawn(async move {
        let mut buf = [0; 16];
        while let Ok(n) = socket.recv(&mut buf).await {
            let msg = match &buf[..n] {
                b"--window" => Message::OpenWindow,
                b"--settings" => Message::Settings,
                _ => continue,
            };
            if sender.send(msg).is_err() {
                break;
            }
        }
    });
}

fn activate_existing(socket: &std::path::Path, command: &str) -> std::io::Result<()> {
    let client = std::os::unix::net::UnixDatagram::unbound()?;
    client.set_write_timeout(Some(Duration::from_secs(1)))?;
    for _ in 0..20 {
        match client.send_to(command.as_bytes(), socket) {
            Ok(_) => return Ok(()),
            Err(e)
                if matches!(
                    e.kind(),
                    std::io::ErrorKind::ConnectionRefused | std::io::ErrorKind::NotFound
                ) =>
            {
                std::thread::sleep(Duration::from_millis(25))
            }
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::from(std::io::ErrorKind::TimedOut))
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}
#[derive(Clone)]
struct Panel {
    font: iced::Font,
    font_size: iced::Pixels,
    activation: Option<Arc<str>>,
    panel: Option<Id>,
    layout: Option<Layout>,
    config: config::Config,
    entities: Arc<HashMap<String, ha::Entity>>,
    connection: u32,
    action_error: Option<(String, u32, String)>,
    catalog: Arc<i18n::Catalog>,
    pinned: bool,
    palette: theme::UiPalette,
    graphics: HashMap<&'static str, icons::ThemeIcon>,
    motion: Option<Motion>,
    keyboard_index: Option<usize>,
}
impl Panel {
    fn surface(&self) -> Option<Layout> {
        self.layout.map(|l| match self.motion {
            Some(m) if m.height > 0 => l.cropped(m.height),
            _ => l,
        })
    }
    fn closing(&self) -> bool {
        self.motion.is_some_and(|m| m.kind == Transition::Close)
    }
}
impl std::fmt::Debug for Panel {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Panel")
            .field("layout", &self.layout)
            .finish_non_exhaustive()
    }
}

struct App {
    portal_palette: Option<theme::UiPalette>,
    backend: Backend,
    ui: Panel,
    settings: Option<Id>,
    languages: Vec<(String, String)>,
    layer: Option<tokio::sync::watch::Sender<Option<Arc<Panel>>>>,
    click: Option<(i32, i32)>,
    screens: Vec<Screen>,
    client: Option<UnboundedSender<client::ClientCmd>>,
    generation: u64,
    connection_check: connection::ConnectionCheck,
    address: String,
    token: String,
    token_target: Option<String>,
    device_name: String,
    reveal: bool,
    tray: ksni::Handle<tray::Tray>,

    notification_tasks: tokio::task::JoinSet<()>,
    runtime: tokio::runtime::Handle,
    sender: UnboundedSender<Message>,
    update: updates::Status,
    logo_taps: about::LogoTaps,

    tab: usize,
    dialog: Option<Dialog>,
    editing: usize,
    edit_entity: String,
    edit_name: String,
    edit_kind: usize,

    error: String,
    icons_expanded: bool,
    input: Option<(Number, String)>,
    drag: Option<(usize, usize)>,
    last_blur: Option<Instant>,
    panel_focused: bool,
    last_toggle: Option<Instant>,
}

fn run() -> Result<(), Box<dyn std::error::Error>> {
    let mut cfg = config::load_config(&config::config_path()).map_err(|e| {
        i18n::Catalog::current("system").failure(
            "YOIN-CONFIG-READ",
            "Could not read settings: {}",
            e,
        )
    })?;
    let catalog = i18n::Catalog::current(&cfg.language);
    if cfg.device_id.is_empty() {
        cfg.device_id = uuid::Uuid::new_v4().simple().to_string();
    }
    if cfg.device_name.is_empty() {
        cfg.device_name = config::hostname();
    }
    let args: Vec<_> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "--help") {
        println!(
            "{} [--window | --settings | --background]",
            crate::channel::NAME
        );
        return Ok(());
    }
    if args
        .iter()
        .any(|a| !matches!(a.as_str(), "--window" | "--settings" | "--background"))
    {
        return Err(format!(
            "[YOIN-ARGUMENT] {}",
            catalog.text("Unknown argument. See --help")
        )
        .into());
    }
    let runtime = tokio::runtime::Runtime::new().map_err(|error| {
        catalog.failure("YOIN-E002", "Could not start background work: {}", error)
    })?;
    let control = config::config_dir().join("control.sock");
    let Some(_lock) = single_instance().map_err(|error| {
        catalog.failure("YOIN-INSTANCE", "Could not lock the application: {}", error)
    })?
    else {
        if let Some(command) = args
            .iter()
            .find(|s| matches!(s.as_str(), "--window" | "--settings"))
        {
            activate_existing(&control, command)
                .map_err(|e| catalog.status(202, &[&e.to_string()]))?;
        }
        return Ok(());
    };

    let (sender, commands) = unbounded_channel();
    {
        use std::os::unix::fs::{FileTypeExt, PermissionsExt};
        let _entered = runtime.enter();
        let listen = || -> std::io::Result<()> {
            std::fs::set_permissions(config::config_dir(), std::fs::Permissions::from_mode(0o700))?;
            if control
                .symlink_metadata()
                .is_ok_and(|m| m.file_type().is_socket())
            {
                std::fs::remove_file(&control)?;
            }
            receive_activation(tokio::net::UnixDatagram::bind(&control)?, sender.clone());
            Ok(())
        };
        if let Err(e) = listen() {
            eprintln!("{}", catalog.status(206, &[&e.to_string()]));
        }
    }
    let backend = shell::backend();
    let mut startup_error = String::new();
    if cfg.notifications {
        match notices::load() {
            Ok(history) => {
                cfg.history = history;
                if let Err(e) = cfg.set_history_count(cfg.notice_limit) {
                    startup_error = catalog.status(200, &[&e.to_string()]);
                }
            }
            Err(e) => {
                cfg.history_blocked = true;
                startup_error = if e.kind() == std::io::ErrorKind::InvalidData {
                    catalog.status(205, &[])
                } else {
                    catalog.status(199, &[&e.to_string()])
                };
            }
        }
    } else if let Err(e) = notices::clear() {
        startup_error = catalog.failure(
            "YOIN-HISTORY",
            "Could not clear notification history: {}",
            e,
        );
    }
    if !startup_error.is_empty() {
        eprintln!("{startup_error}");
    }
    if cfg.autostart {
        match config::restore_autostart() {
            Ok(enabled) => cfg.autostart = enabled,
            Err(e) => eprintln!("{}", catalog.status(20, &[&e.to_string()])),
        }
    }
    let palette = theme::system_palette(&cfg.theme, None);
    let dark = palette.window.is_dark();
    let tray = runtime
        .block_on(async {
            use ksni::TrayMethods;
            tray::Tray {
                sender: sender.clone(),
                icons: icons::tray(dark),
                summary: catalog.tr(26),
                labels: [catalog.tr(1), catalog.tr(2)],
            }
            .assume_sni_available(true)
            .disable_dbus_name(config::in_flatpak())
            .spawn()
            .await
        })
        .map_err(|error| {
            catalog.failure("YOIN-E003", "Could not start the tray service: {}", error)
        })?;
    runtime.spawn(theme::portal::watch(sender.clone()));
    let font = theme::system_font();
    let settings = iced::Settings {
        id: Some(crate::channel::ID.into()),
        default_text_size: font.size_px.into(),
        default_font: iced::Font {
            family: iced::font::Family::Name(Box::leak(font.family.into_boxed_str())),
            weight: match font.weight {
                0..=349 => iced::font::Weight::Light,
                550.. => iced::font::Weight::Bold,
                _ => iced::font::Weight::Normal,
            },
            ..Default::default()
        },
        ..Default::default()
    };
    let font = settings.default_font;
    let font_size = settings.default_text_size;
    let layer = (backend == Backend::Layer).then(|| layer::start(settings.clone(), sender.clone()));
    let configured = !cfg.token.is_empty() && !cfg.url.is_empty();
    if args.iter().any(|a| a == "--window") {
        let _ = sender.send(Message::Toggle(None, None));
    } else if (!configured && !args.iter().any(|a| a == "--background"))
        || args.iter().any(|a| a == "--settings")
    {
        let _ = sender.send(Message::Settings);
    }
    let handle = runtime.handle().clone();
    let commands = std::cell::RefCell::new(Some(commands));
    let boot = move || {
        let commands = commands.take().expect("single event loop");
        let task = Task::run(
            iced::futures::stream::unfold(commands, |mut rx| async move {
                rx.recv().await.map(|msg| (msg, rx))
            }),
            std::convert::identity,
        );
        let mut app = App {
            backend,
            settings: None,
            languages: Vec::new(),
            click: None,
            screens: vec![],
            portal_palette: None,
            layer: layer.clone(),
            client: None,
            generation: 0,
            connection_check: Default::default(),
            address: cfg.url.clone(),
            token: cfg.token.clone(),
            token_target: None,
            device_name: cfg.device_name.clone(),
            reveal: false,
            ui: Panel {
                font,
                font_size,
                activation: None,
                panel: None,
                layout: None,
                pinned: false,
                config: cfg.clone(),
                entities: Default::default(),
                connection: 26,
                action_error: None,
                catalog: Arc::new(i18n::Catalog::current(&cfg.language)),
                palette: palette.clone(),
                graphics: HashMap::new(),
                motion: None,
                keyboard_index: None,
            },
            tray: tray.clone(),

            notification_tasks: Default::default(),
            runtime: handle.clone(),
            sender: sender.clone(),
            update: Default::default(),
            logo_taps: Default::default(),

            tab: 0,
            dialog: None,
            editing: 0,
            edit_entity: String::new(),
            edit_name: String::new(),
            edit_kind: 0,

            error: startup_error.clone(),
            icons_expanded: false,
            input: None,
            drag: None,
            last_blur: None,
            panel_focused: false,
            last_toggle: None,
        };
        if configured {
            app.start_client();
        }
        (app, task)
    };
    let result = iced::daemon(boot, App::update, App::view)
        .settings(settings)
        .title(|app: &App, id| {
            if app.ui.panel == Some(id) {
                crate::channel::TITLE.to_string()
            } else {
                crate::channel::NAME.to_string()
            }
        })
        .subscription(App::subscription)
        .scale_factor(|app: &App, id| app.ui.scale_factor(id))
        .theme(|app: &App, id| app.ui.theme(id))
        .style(|app: &App, t| app.ui.style(t))
        .run();
    result.map_err(|e| catalog.failure("YOIN-E001", "Could not run the event loop: {}", e))?;
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("{}: {error}", crate::channel::NAME);
        std::process::exit(1);
    }
}

#[cfg(test)]
mod activation_tests {
    use super::*;
    #[tokio::test]
    async fn secondary_launch_requests_windows_from_the_owner() {
        let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().simple().to_string());
        std::fs::create_dir(&dir).unwrap();
        let path = dir.join("control");
        let (tx, mut rx) = unbounded_channel();
        receive_activation(tokio::net::UnixDatagram::bind(&path).unwrap(), tx);
        activate_existing(&path, "--settings").unwrap();
        activate_existing(&path, "--window").unwrap();
        tokio::time::timeout(Duration::from_secs(2), async {
            assert!(matches!(rx.recv().await, Some(Message::Settings)));
            assert!(matches!(rx.recv().await, Some(Message::OpenWindow)));
        })
        .await
        .unwrap();
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
