mod about;
mod app;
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
        println!("yoin [--window | --settings | --background]");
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
    let Some(_lock) = single_instance().map_err(|error| {
        catalog.failure("YOIN-INSTANCE", "Could not lock the application: {}", error)
    })?
    else {
        return Ok(());
    };

    let backend = shell::backend();
    let (sender, commands) = unbounded_channel();
    if cfg.notifications {
        cfg.history = notices::load();
        if cfg.history.len() > cfg.notice_limit as usize {
            cfg.set_history_count(cfg.notice_limit);
        }
    } else if let Err(e) = notices::clear() {
        eprintln!(
            "{}",
            catalog.failure(
                "YOIN-HISTORY",
                "Could not clear notification history: {}",
                e
            )
        );
    }
    if cfg.autostart {
        if let Err(e) = config::apply_autostart(true, &config::autostart_path()) {
            eprintln!("{}", catalog.status(20, &[&e.to_string()]));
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
        id: Some("io.github.yrmuq.yoin".into()),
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

            error: String::new(),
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
                "yoin-buttons".to_string()
            } else {
                "yoin".to_string()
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
        eprintln!("yoin: {error}");
        std::process::exit(1);
    }
}
