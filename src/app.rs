//! App — the platform-agnostic state machine.
//!
//! Inputs: `Key`, text, cursor (down / drag / up / wheel) and `Action`s.
//! Outputs: state changes, `dirty`, and `Effect`s for the OS (clipboard,
//! open/reveal, Terminal, agent launch, quit). Nothing here knows about
//! AppKit or pixels, so headless runs exercise exactly the GUI code paths.

use crate::agents::{self, Org, SetSource, Timer, Workspace};
use crate::clock::{self, Local};
use crate::ai::{self, AiEvent, Provider, Snippet};
use crate::config::{
    self, APP_VERSION, AppConfig, FONT_FAMILIES, FONT_SIZE_MAX, FONT_SIZE_MIN, InitOutcome, LINE_SPACING_MAX,
    LINE_SPACING_MIN, Paths,
};
use crate::editor::TextBuffer;
use crate::fsindex::{self, Category, Indexer, ROOT, Tree};
use crate::orders::{self, Order, OrderAction, Recur};
use crate::identity::HardwareAnchor;
use crate::query::{self, LayoutHint, Query, SetOp};
use crate::shortcuts::{BINDABLE, Layout, Shortcuts};
use crate::sysinfo::SystemSpecs;
use crate::theme::{BG_PRESETS, Palette, Theme};
use std::collections::HashMap;
use std::io;
use std::path::PathBuf;
use std::sync::mpsc::Receiver;

pub const WELCOME: &str = "Notes — Zorganic\n\nThis page is a free-form scratchpad saved with your workspace.\nNavigate files with the mouse: drag to orbit, scroll to zoom or spin,\nclick to inspect, double-click to open, ◀ to go back.";

pub const CARET_BLINK_S: f64 = 0.53;
pub const TOAST_S: f64 = 2.6;
pub const MAX_VIEW_ITEMS: usize = 2000;
/// Height of one 2.5D list row in points (list scroll unit).
pub const LIST_ROW: f32 = 46.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Key {
    Enter,
    Backspace,
    Delete,
    Left,
    Right,
    Up,
    Down,
    Home,
    End,
    PageUp,
    PageDown,
    Escape,
    Tab,
}

impl Key {
    pub fn parse(s: &str) -> Option<Key> {
        Some(match s.trim().to_ascii_lowercase().as_str() {
            "enter" | "return" => Key::Enter,
            "backspace" => Key::Backspace,
            "delete" => Key::Delete,
            "left" => Key::Left,
            "right" => Key::Right,
            "up" => Key::Up,
            "down" => Key::Down,
            "home" => Key::Home,
            "end" => Key::End,
            "pageup" => Key::PageUp,
            "pagedown" => Key::PageDown,
            "escape" | "esc" => Key::Escape,
            "tab" => Key::Tab,
            _ => return None,
        })
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Mods {
    pub cmd: bool,
    pub shift: bool,
    pub alt: bool,
    pub ctrl: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum View {
    Globe,
    Rings,
    Carousel,
    List,
    Grid,
    Sets,
    Team,
    Results,
    Notes,
}

impl View {
    pub const TOOLBAR: [View; 8] = [View::Globe, View::Rings, View::Carousel, View::List, View::Grid, View::Sets, View::Team, View::Notes];

    pub fn name(self) -> &'static str {
        match self {
            View::Globe => "Globe",
            View::Rings => "Circles",
            View::Carousel => "Carousel",
            View::List => "List",
            View::Grid => "Grid",
            View::Sets => "Sets",
            View::Team => "Team",
            View::Results => "Results",
            View::Notes => "Notes",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            View::Globe => "🌐",
            View::Rings => "◎",
            View::Carousel => "🎞",
            View::List => "☰",
            View::Grid => "▦",
            View::Sets => "∩",
            View::Team => "🕐",
            View::Results => "🔎",
            View::Notes => "✎",
        }
    }

    pub fn id(self) -> &'static str {
        match self {
            View::Globe => "globe",
            View::Rings => "rings",
            View::Carousel => "carousel",
            View::List => "list",
            View::Grid => "grid",
            View::Sets => "sets",
            View::Team => "team",
            View::Results => "results",
            View::Notes => "notes",
        }
    }

    pub fn parse(s: &str) -> Option<View> {
        let s = s.trim().to_ascii_lowercase();
        [View::Globe, View::Rings, View::Carousel, View::List, View::Grid, View::Sets, View::Team, View::Results, View::Notes]
            .into_iter()
            .find(|v| v.id() == s || v.name().eq_ignore_ascii_case(&s))
    }

    /// Views that lay out the current folder / result items.
    pub fn is_spatial(self) -> bool {
        matches!(self, View::Globe | View::Rings | View::Carousel | View::List | View::Grid)
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Panel {
    None,
    Settings,
    Agents,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Tab {
    General,
    Shortcuts,
    Ai,
    Storage,
    System,
    Identity,
    Help,
}

impl Tab {
    pub const ALL: [Tab; 7] = [Tab::General, Tab::Shortcuts, Tab::Ai, Tab::Storage, Tab::System, Tab::Identity, Tab::Help];

    pub fn name(self) -> &'static str {
        match self {
            Tab::General => "General",
            Tab::Shortcuts => "Shortcuts",
            Tab::Ai => "AI",
            Tab::Storage => "Storage",
            Tab::System => "System",
            Tab::Identity => "Identity",
            Tab::Help => "Help",
        }
    }

    pub fn parse(s: &str) -> Option<Tab> {
        Tab::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(s.trim()))
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum AgentTab {
    Agents,
    Skills,
    Harness,
}

impl AgentTab {
    pub const ALL: [AgentTab; 3] = [AgentTab::Agents, AgentTab::Skills, AgentTab::Harness];

    pub fn name(self) -> &'static str {
        match self {
            AgentTab::Agents => "Agents",
            AgentTab::Skills => "Skills",
            AgentTab::Harness => "Harness",
        }
    }
}

/// Single-line text inputs.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Field {
    Search,
    AgentName,
    AgentCommand,
    SkillName,
    SkillDesc,
    AiEndpoint,
    AiModel,
    AiKey,
    RagEndpoint,
    Message,
    OrderText,
}

/// Right-hand column of the Team view.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum TeamTab {
    Calendar,
    Orders,
    Channel,
}

impl TeamTab {
    pub const ALL: [TeamTab; 3] = [TeamTab::Calendar, TeamTab::Orders, TeamTab::Channel];

    pub fn name(self) -> &'static str {
        match self {
            TeamTab::Calendar => "Calendar",
            TeamTab::Orders => "Orders",
            TeamTab::Channel => "Channel",
        }
    }
}

/// Frequency chips of the order composer.
pub const ORDER_FREQS: [&str; 6] = ["once", "every 15m", "hourly", "daily", "weekdays", "weekly"];
/// Period chips of the order composer.
pub const ORDER_PERIODS: [&str; 4] = ["no end", "today", "7 days", "30 days"];

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Focus {
    None,
    Notes,
    Field(Field),
}

/// Every user-reachable operation; each is bound to a control or shortcut.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Action {
    // typography & look
    FontDown,
    FontUp,
    LineDown,
    LineUp,
    CycleFont,
    CycleBackground,
    SetBackground(u8),
    CycleTheme,
    SetTheme(Theme),
    ToggleHud,
    ResetTypography,
    // chrome
    TogglePanel(Panel),
    OpenTab(Tab),
    OpenAgentTab(AgentTab),
    Save,
    Quit,
    FieldText,
    PanelBlock,
    Viewport,
    // identity
    RegenerateSecret,
    CopySecret,
    // navigation
    SetView(View),
    ToggleUnroll,
    NavUp,
    NavBack,
    NavTo(u32),
    Select(u32),
    OpenNode(u32),
    CloseResults,
    // node operations
    NodeOpen,
    NodeReveal,
    NodeTerminal,
    NodeCopyPath,
    NodeFlip,
    NodeToSet(u8),
    // search / AI
    FocusSearch,
    Focus(Field),
    DeepSearch,
    AskAi,
    ResultsToSet(u8),
    ClearSet(u8),
    SetOperator(SetOp),
    ShowSetResult,
    SetProvider(Provider),
    SaveKey,
    // agents
    AgentNew,
    SubagentNew,
    AgentSelect(u32),
    AgentDelete,
    AgentRight(u32, u8),
    AgentSkill(u32),
    AssignAgent(u32),
    LaunchAgent(u32),
    AgentToSet(u8),
    SkillNew,
    SkillSelect(u32),
    SkillDelete,
    Unassign(u32),
    ExportManifest,
    // team: calendars, timers, templates, sharing, messages
    SetOrg(Org),
    ToggleHour(u8, u8),
    SchedulePreset(u8),
    TimerStart(u32),
    TimerStop,
    ToggleShareCalendar,
    ShareSpace(u32),
    SaveTemplate,
    FromTemplate(u8),
    SpeakAs(u32),
    MessageTo(u32),
    SendMessage,
    AgentReply,
    // orders (agent ⇄ chrono ⇄ calendar)
    SetTeamTab(TeamTab),
    OrderFreq(u8),
    OrderTime(i16),
    OrderPeriod(u8),
    OrderDuty,
    OrderAct(OrderAction),
    OrderBox(u32),
    AddOrder,
    PauseOrder(u32),
    DeleteOrder(u32),
    FireOrder(u32),
    // storage & keyboard
    Rescan,
    ToggleHidden,
    SetLayout(Layout),
    ToggleKeyboardAuto,
    Rebind(u8),
    ResetShortcuts,
}

impl Action {
    /// Names accepted by `act:` in input scripts.
    pub fn parse(s: &str) -> Option<Action> {
        let (name, arg) = s.trim().split_once('=').map_or((s.trim(), ""), |(a, b)| (a.trim(), b.trim()));
        let n = || arg.parse::<u32>().ok();
        Some(match name {
            "FontDown" => Action::FontDown,
            "FontUp" => Action::FontUp,
            "LineDown" => Action::LineDown,
            "LineUp" => Action::LineUp,
            "CycleFont" => Action::CycleFont,
            "CycleBackground" => Action::CycleBackground,
            "SetBackground" => Action::SetBackground(n().filter(|i| (*i as usize) < BG_PRESETS.len())? as u8),
            "CycleTheme" => Action::CycleTheme,
            "SetTheme" => Action::SetTheme(Theme::parse(arg)?),
            "ToggleHud" => Action::ToggleHud,
            "ResetTypography" => Action::ResetTypography,
            "Settings" | "ToggleSettings" => Action::TogglePanel(Panel::Settings),
            "Agents" => Action::TogglePanel(Panel::Agents),
            "OpenTab" => Action::OpenTab(Tab::parse(arg)?),
            "AgentTab" => Action::OpenAgentTab(AgentTab::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(arg))?),
            "Save" => Action::Save,
            "Quit" => Action::Quit,
            "RegenerateSecret" => Action::RegenerateSecret,
            "CopySecret" => Action::CopySecret,
            "View" => Action::SetView(View::parse(arg)?),
            "Unroll" => Action::ToggleUnroll,
            "Up" => Action::NavUp,
            "Back" => Action::NavBack,
            "CloseResults" => Action::CloseResults,
            "Flip" => Action::NodeFlip,
            "ToSet" => Action::NodeToSet(n().filter(|i| *i < 2)? as u8),
            "ResultsToSet" => Action::ResultsToSet(n().filter(|i| *i < 2)? as u8),
            "Op" => Action::SetOperator(SetOp::parse(arg)?),
            "Search" => Action::FocusSearch,
            "DeepSearch" => Action::DeepSearch,
            "AskAi" => Action::AskAi,
            "AgentNew" => Action::AgentNew,
            "Assign" => Action::AssignAgent(n()?),
            "Org" => Action::SetOrg(if arg.eq_ignore_ascii_case("flat") { Org::Flat } else { Org::Hierarchy }),
            "Hour" => {
                let (d, h) = arg.split_once(',')?;
                Action::ToggleHour(d.trim().parse().ok()?, h.trim().parse().ok()?)
            }
            "Preset" => Action::SchedulePreset(n()? as u8),
            "Timer" => Action::TimerStart(n()?),
            "TimerStop" => Action::TimerStop,
            "Share" => Action::ShareSpace(n()?),
            "SaveTemplate" => Action::SaveTemplate,
            "Template" => Action::FromTemplate(n()? as u8),
            "SpeakAs" => Action::SpeakAs(n()?),
            "To" => Action::MessageTo(n()?),
            "Send" => Action::SendMessage,
            "Reply" => Action::AgentReply,
            "TeamTab" => Action::SetTeamTab(TeamTab::ALL.into_iter().find(|t| t.name().eq_ignore_ascii_case(arg))?),
            "Freq" => Action::OrderFreq(n()?.min(5) as u8),
            "Period" => Action::OrderPeriod(n()?.min(3) as u8),
            "Duty" => Action::OrderDuty,
            "OrderAct" => Action::OrderAct(OrderAction::parse(arg)),
            "Box" => Action::OrderBox(n()?),
            "AddOrder" => Action::AddOrder,
            "Fire" => Action::FireOrder(n()?),
            "AgentSelect" => Action::AgentSelect(n()?),
            "Launch" => Action::LaunchAgent(n()?),
            "SubagentNew" => Action::SubagentNew,
            "SkillNew" => Action::SkillNew,
            "Export" => Action::ExportManifest,
            "Layout" => Action::SetLayout(if arg.eq_ignore_ascii_case("azerty") { Layout::Azerty } else { Layout::Qwerty }),
            "Provider" => Action::SetProvider(Provider::parse(arg)),
            _ => return None,
        })
    }

    /// Clicks on these wait for mouse-up so a drag can orbit instead.
    fn defers_to_release(self) -> bool {
        matches!(self, Action::Select(_) | Action::Viewport)
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Effect {
    Quit,
    Copy(String),
    Paste,
    Open(PathBuf),
    Reveal(PathBuf),
    Terminal(PathBuf),
    Launch(PathBuf, String),
}

/// Rectangle in points, top-left origin.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Rect {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
}

impl Rect {
    pub fn contains(&self, px: f32, py: f32) -> bool {
        px >= self.x && py >= self.y && px < self.x + self.w && py < self.y + self.h
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Hit {
    pub rect: Rect,
    pub action: Action,
}

/// Field geometry from the last frame (pixels), used to map clicks → caret.
#[derive(Clone, Copy, Debug, Default)]
pub struct FieldLayout {
    pub text_px: Rect,
    pub line_h_px: f32,
    pub caret_pt: Rect,
}

/// Camera + kinetic animation state for the spatial views.
#[derive(Clone, Copy, Debug)]
pub struct Cam {
    pub yaw: f32,
    pub pitch: f32,
    pub zoom: f32,
    pub vyaw: f32,
    pub vpitch: f32,
    pub carousel: f32,
    pub vcar: f32,
    pub unroll: f32,
    pub unroll_target: f32,
    pub scroll: f32,
    pub vscroll: f32,
    pub scroll_max: f32,
    pub flip: f32,
    pub flip_target: f32,
    /// Globe / circles "dive": 0 → 1 as an opened folder flies to the centre.
    pub fly: f32,
    /// Screen point (pt) the opened folder started from.
    pub fly_from: (f32, f32),
    pub dragging: bool,
}

impl Default for Cam {
    fn default() -> Self {
        Cam {
            yaw: 0.6,
            pitch: 0.35,
            zoom: 1.0,
            vyaw: 0.0,
            vpitch: 0.0,
            carousel: 0.0,
            vcar: 0.0,
            unroll: 0.0,
            unroll_target: 0.0,
            scroll: 0.0,
            vscroll: 0.0,
            scroll_max: 0.0,
            flip: 0.0,
            flip_target: 0.0,
            fly: 1.0,
            fly_from: (0.0, 0.0),
            dragging: false,
        }
    }
}

impl Cam {
    /// Integrate inertia and easing; returns true while anything moves.
    pub fn step(&mut self, dt: f32, items: usize) -> bool {
        let dt = dt.clamp(0.0, 0.05);
        let ease = |v: &mut f32, target: f32, rate: f32| {
            let d = target - *v;
            *v += d * (1.0 - (-rate * dt).exp());
            if (target - *v).abs() < 0.001 {
                *v = target;
            }
            d.abs() >= 0.001
        };
        let mut moving = false;
        if !self.dragging {
            self.yaw += self.vyaw * dt;
            self.pitch = (self.pitch + self.vpitch * dt).clamp(-1.3, 1.3);
            self.vyaw *= (-2.5 * dt).exp();
            self.vpitch *= (-4.0 * dt).exp();
            self.carousel += self.vcar * dt;
            self.vcar *= (-4.5 * dt).exp();
            let max = items.saturating_sub(1) as f32;
            if self.carousel < 0.0 || self.carousel > max {
                self.vcar = 0.0;
            }
            let snap = self.carousel.round().clamp(0.0, max);
            if self.vcar.abs() < 1.5 {
                self.vcar = 0.0;
                moving |= ease(&mut self.carousel, snap, 12.0);
            }
            self.scroll = (self.scroll + self.vscroll * dt).clamp(0.0, self.scroll_max);
            self.vscroll *= (-5.0 * dt).exp();
            for v in [&mut self.vyaw, &mut self.vpitch, &mut self.vscroll] {
                if v.abs() < 0.01 {
                    *v = 0.0;
                }
            }
            moving |= self.vyaw != 0.0 || self.vpitch != 0.0 || self.vcar != 0.0 || self.vscroll != 0.0;
        }
        moving |= ease(&mut self.unroll, self.unroll_target, 7.0);
        moving |= ease(&mut self.flip, self.flip_target, 8.0);
        moving |= ease(&mut self.fly, 1.0, 5.5);
        moving
    }
}

#[derive(Clone, Copy, Debug)]
struct Press {
    x: f32,
    y: f32,
    lx: f32,
    ly: f32,
    hit: Option<Action>,
    clicks: u32,
    moved: bool,
}

#[derive(Debug)]
pub struct Ui {
    pub panel: Panel,
    pub tab: Tab,
    pub agent_tab: AgentTab,
    pub view: View,
    pub focus: Focus,
    pub hover: Option<Action>,
    pub scroll_x: f32,
    pub scroll_y: f32,
    pub follow_caret: bool,
    pub focused: bool,
    pub blink_epoch: f64,
    pub caret_drawn: bool,
    pub toast: Option<(String, f64)>,
    pub field: FieldLayout,
    pub marked: String,
    pub key_draft: String,
    pub capture: Option<u8>,
    pub scale: f32,
    pub speak_as: u32,
    pub msg_to: u32,
    pub msg_draft: String,
    pub team_tab: TeamTab,
    pub order_draft: String,
    pub order_freq: u8,
    pub order_minute: u16,
    pub order_period: u8,
    pub order_duty: bool,
    pub order_action: OrderAction,
    pub order_box: u32,
    zoom_acc: f32,
}

/// Fixed ring of recent frame times — no heap after construction.
#[derive(Debug)]
pub struct FrameStats {
    ring: [f32; 128],
    next: usize,
    len: usize,
    pub last_ms: f32,
    pub last_allocs: u64,
    pub frames: u64,
}

impl FrameStats {
    fn new() -> FrameStats {
        FrameStats { ring: [0.0; 128], next: 0, len: 0, last_ms: 0.0, last_allocs: 0, frames: 0 }
    }

    pub fn record(&mut self, ms: f32, allocs: u64) {
        self.ring[self.next] = ms;
        self.next = (self.next + 1) % self.ring.len();
        self.len = (self.len + 1).min(self.ring.len());
        self.last_ms = ms;
        self.last_allocs = allocs;
        self.frames += 1;
    }

    /// (p50, p99, max) over the window; sorts a stack copy.
    pub fn percentiles(&self) -> (f32, f32, f32) {
        if self.len == 0 {
            return (0.0, 0.0, 0.0);
        }
        let mut tmp = [0f32; 128];
        tmp[..self.len].copy_from_slice(&self.ring[..self.len]);
        let s = &mut tmp[..self.len];
        s.sort_unstable_by(f32::total_cmp);
        let at = |q: f32| s[((s.len() - 1) as f32 * q).round() as usize];
        (at(0.5), at(0.99), s[s.len() - 1])
    }
}

/// Search bar + results + AI answer.
#[derive(Default)]
pub struct Search {
    pub text: String,
    pub quick: Vec<u32>,
    pub query: Query,
    pub active: bool,
    pub results: Vec<u32>,
    pub snippets: Vec<Snippet>,
    pub answer: Option<String>,
    pub status: String,
    pub busy: bool,
    rx: Option<Receiver<AiEvent>>,
    quick_gen: u64,
}

/// Named spaces A / B and the operator between them.
pub struct Spaces {
    pub members: [Vec<u32>; 2],
    pub op: SetOp,
    pub result: Vec<u32>,
    /// Venn region sizes (only A, both, only B) — computed on change, not per frame.
    pub counts: (usize, usize, usize),
    key: (u64, u64),
}

/// Strings the inspector shows, rebuilt only when the selection changes.
#[derive(Default)]
pub struct InspectCache {
    pub path: String,
    key: (u32, u64),
}

pub struct App {
    /// Composer preview, rebuilt only when its inputs change.
    pub order_pv: Option<Order>,
    order_pv_key: u64,
    #[cfg(target_os = "macos")]
    pub globe: crate::scene::GlobeLayout,
    globe_key: (u64, u32, usize),
    pub inspect: InspectCache,
    pub cfg: AppConfig,
    pub specs: SystemSpecs,
    pub paths: Paths,
    pub anchor: HardwareAnchor,
    pub buf: TextBuffer,
    pub ui: Ui,
    pub hits: Vec<Hit>,
    pub effects: Vec<Effect>,
    pub dirty: bool,
    pub stats: FrameStats,
    pub spec_rows: Vec<(&'static str, String)>,
    pub id_rows: Vec<(&'static str, String)>,
    pub init_outcome: InitOutcome,
    pub now: f64,
    pub persist: bool,
    // explorer
    pub tree: Tree,
    pub indexer: Option<Indexer>,
    pub cwd: u32,
    pub selected: Option<u32>,
    history: Vec<u32>,
    pub items: Vec<u32>,
    pub item_visits: Vec<u32>,
    items_key: (u32, u64, bool, u64),
    pub cam: Cam,
    press: Option<Press>,
    last_tick: f64,
    last_index_paint: f64,
    // search, sets, agents
    pub search: Search,
    pub spaces: Spaces,
    pub ws: Workspace,
    ws_dirty: bool,
    sets_gen: u64,
    pub agent_sel: Option<u32>,
    pub skill_sel: Option<u32>,
    /// Local wall clock, refreshed every tick.
    pub local: Local,
    pub chat_busy: bool,
    chat_rx: Option<Receiver<AiEvent>>,
    chat_agent: u32,
}

impl App {
    /// Boot with the real storages of this Mac (Home, iCloud, cloud, volumes).
    pub fn new(paths: Paths, specs: SystemSpecs, persist: bool) -> io::Result<App> {
        App::with_roots(paths, specs, persist, fsindex::discover_storages())
    }

    pub fn with_roots(paths: Paths, specs: SystemSpecs, persist: bool, roots: Vec<(String, PathBuf, Category)>) -> io::Result<App> {
        let anchor = HardwareAnchor::from_specs(&specs);
        let (cfg, outcome) = AppConfig::load_or_init(&paths, &anchor, persist)?;
        let doc = std::fs::read_to_string(&paths.document).unwrap_or_else(|_| WELCOME.to_string());
        let ws = Workspace::load(&paths.workspace);
        let threads = (specs.perf_cores.max(specs.physical_cores / 2)).clamp(2, 8) as usize;
        let mut tree = Tree::new();
        let mut indexer = Indexer::spawn(threads, cfg.show_hidden);
        for (i, (name, path, cat)) in roots.into_iter().enumerate() {
            let id = tree.add_storage(&name, path.clone(), cat);
            indexer.enqueue(id, path, i == 0);
        }
        let view = cfg.view;
        let mut app = App {
            order_pv: None,
            order_pv_key: 0,
            #[cfg(target_os = "macos")]
            globe: Default::default(),
            globe_key: (0, u32::MAX, 0),
            inspect: InspectCache::default(),
            cfg,
            specs,
            paths,
            anchor,
            buf: TextBuffer::new(&doc),
            ui: Ui {
                panel: Panel::None,
                tab: Tab::General,
                agent_tab: AgentTab::Agents,
                view,
                focus: Focus::None,
                hover: None,
                scroll_x: 0.0,
                scroll_y: 0.0,
                follow_caret: true,
                focused: false,
                blink_epoch: 0.0,
                caret_drawn: false,
                toast: None,
                field: FieldLayout::default(),
                marked: String::with_capacity(16),
                key_draft: String::new(),
                capture: None,
                scale: 2.0,
                speak_as: 0,
                msg_to: 0,
                msg_draft: String::new(),
                team_tab: TeamTab::Calendar,
                order_draft: String::new(),
                order_freq: 1,
                order_minute: 9 * 60,
                order_period: 0,
                order_duty: false,
                order_action: OrderAction::Message,
                order_box: 0,
                zoom_acc: 0.0,
            },
            hits: Vec::with_capacity(512),
            effects: Vec::with_capacity(8),
            dirty: true,
            stats: FrameStats::new(),
            spec_rows: Vec::new(),
            id_rows: Vec::new(),
            init_outcome: outcome.clone(),
            now: 0.0,
            persist,
            tree,
            indexer: Some(indexer),
            cwd: ROOT,
            selected: None,
            history: Vec::new(),
            items: Vec::new(),
            item_visits: Vec::new(),
            items_key: (u32::MAX, 0, false, 0),
            cam: Cam::default(),
            press: None,
            last_tick: 0.0,
            last_index_paint: 0.0,
            search: Search::default(),
            spaces: Spaces { members: [Vec::new(), Vec::new()], op: SetOp::And, result: Vec::new(), counts: (0, 0, 0), key: (0, 0) },
            agent_sel: ws.agents.first().map(|a| a.id),
            skill_sel: ws.skills.first().map(|s| s.id),
            ws,
            ws_dirty: false,
            sets_gen: 1,
            local: clock::now(),
            chat_busy: false,
            chat_rx: None,
            chat_agent: 0,
        };
        if app.ui.view == View::Notes {
            app.ui.focus = Focus::Notes;
        }
        app.refresh_rows();
        match outcome {
            InitOutcome::FirstInstall => app.toast("Welcome — Secret_ID minted for this machine".into()),
            InitOutcome::Upgraded { from } => app.toast(format!("Upgraded from v{from} to v{APP_VERSION}")),
            InitOutcome::Regenerated(why) => app.toast(format!("Secret_ID re-minted: {why}")),
            InitOutcome::Recovered { .. } => app.toast("Config was unreadable — backed up and reset".into()),
            InitOutcome::Loaded => {}
        }
        Ok(app)
    }

    pub fn palette(&self) -> Palette {
        self.cfg.theme.palette(self.cfg.background)
    }

    pub fn refresh_rows(&mut self) {
        self.spec_rows = self.specs.rows();
        let c = &self.cfg;
        let build = if cfg!(debug_assertions) { "debug" } else { "release" };
        self.id_rows = vec![
            ("Version", format!("v{APP_VERSION} ({build})")),
            ("Secret_ID", c.secret_id.clone()),
            ("Digest", c.secret_digest.get(..32).unwrap_or("").to_string()),
            ("", c.secret_digest.get(32..).unwrap_or("").to_string()),
            ("HW anchor", c.hw_fingerprint.clone()),
            ("Minted", format!("v{} · {}", c.minted_version, config::format_utc(c.minted_unix))),
            ("Installed", config::format_utc(c.created_unix)),
            ("Launches", c.launch_count.to_string()),
        ];
    }

    pub fn toast(&mut self, msg: String) {
        self.ui.toast = Some((msg, self.now + TOAST_S));
        self.dirty = true;
    }

    fn persist_cfg(&mut self) {
        if self.persist {
            if let Err(e) = self.cfg.save(&self.paths) {
                self.toast(format!("Could not save settings: {e}"));
            }
        }
    }

    fn persist_ws(&mut self) {
        self.ws_dirty = true;
        self.sets_gen += 1;
    }

    pub fn save_all(&mut self) -> io::Result<()> {
        if !self.persist {
            return Ok(());
        }
        self.cfg.save(&self.paths)?;
        self.ws.save(&self.paths.workspace)?;
        self.ws_dirty = false;
        config::atomic_write(&self.paths.document, self.buf.text().as_bytes())
    }

    // ───────────────────────── explorer model ─────────────────────────

    pub fn now_unix(&self) -> u64 {
        config::unix_now()
    }

    /// Items laid out by the spatial views: search results or folder children.
    pub fn refresh_items(&mut self) {
        let key = (self.cwd, self.tree.generation, self.search.active, self.search.results.len() as u64);
        if key == self.items_key {
            return;
        }
        self.items_key = key;
        self.items.clear();
        if self.search.active {
            self.items.extend(self.search.results.iter().take(MAX_VIEW_ITEMS));
        } else {
            self.items.extend(self.tree.node(self.cwd).children.iter().take(MAX_VIEW_ITEMS));
        }
        let visits: HashMap<&str, u32> = self.ws.visits.iter().map(|(p, n)| (p.as_str(), *n)).collect();
        self.item_visits.clear();
        for &id in &self.items {
            let n = if visits.is_empty() { 0 } else { self.tree.path_of(id).and_then(|p| visits.get(p.to_str()?).copied()).unwrap_or(0) };
            self.item_visits.push(n);
        }
        let max = self.items.len().saturating_sub(1) as f32;
        self.cam.carousel = self.cam.carousel.clamp(0.0, max);
    }

    /// Recompute the globe layout only when the shown items change.
    #[cfg(target_os = "macos")]
    pub fn refresh_globe(&mut self) {
        let key = (self.tree.generation ^ ((self.search.active as u64) << 63) ^ self.search.results.len() as u64, self.cwd, self.items.len());
        if key != self.globe_key {
            self.globe_key = key;
            self.globe = crate::scene::globe_layout(self);
        }
    }

    /// Keep the inspector's strings in sync (allocates only on change).
    pub fn refresh_inspect(&mut self) {
        let key = (self.selected.map_or(u32::MAX, |i| i), self.tree.generation);
        if key != self.inspect.key {
            self.inspect.key = key;
            self.inspect.path = self.selected.and_then(|id| self.path_string(id)).unwrap_or_default();
        }
    }

    pub fn path_string(&self, id: u32) -> Option<String> {
        self.tree.path_of(id).map(|p| p.to_string_lossy().into_owned())
    }

    fn enter(&mut self, id: u32) {
        if id == self.cwd {
            return;
        }
        self.history.push(self.cwd);
        self.cwd = id;
        self.selected = None;
        self.search.active = false;
        self.cam.carousel = 0.0;
        self.cam.vcar = 0.0;
        self.cam.scroll = 0.0;
        self.cam.flip_target = 0.0;
        self.cam.flip = 0.0;
        let n = self.tree.node(id);
        if n.is_dir && !n.scanned {
            if let (Some(ix), Some(p)) = (self.indexer.as_mut(), self.tree.path_of(id)) {
                ix.enqueue(id, p, true);
            }
        }
        if let Some(p) = self.path_string(id) {
            self.ws.bump_visit(&p);
            self.ws_dirty = true;
        }
        if !self.ui.view.is_spatial() {
            self.ui.view = View::Carousel;
        }
        self.refresh_items();
    }

    fn select(&mut self, id: u32) {
        if self.selected != Some(id) {
            self.cam.flip_target = 0.0;
        }
        self.selected = Some(id);
        if let Some(i) = self.items.iter().position(|&x| x == id) {
            self.cam.vcar = 0.0;
            if self.ui.view == View::Carousel && self.cam.unroll_target < 0.5 {
                self.cam.carousel = self.cam.carousel.clamp(i as f32 - 40.0, i as f32 + 40.0);
                // glide to it
                self.cam.vcar = (i as f32 - self.cam.carousel) * 4.5;
            }
        }
    }

    fn open_node(&mut self, id: u32) {
        let n = self.tree.node(id);
        if n.is_dir && n.cat != Category::App {
            self.enter(id);
        } else if let Some(p) = self.tree.path_of(id) {
            if let Some(s) = p.to_str() {
                let s = s.to_string();
                self.ws.bump_visit(&s);
                self.ws_dirty = true;
            }
            self.effects.push(Effect::Open(p));
        }
    }

    fn selected_path(&self) -> Option<PathBuf> {
        self.selected.and_then(|id| self.tree.path_of(id))
    }

    // ───────────────────────── search ─────────────────────────

    fn update_quick(&mut self) {
        self.search.query = Query::parse(&self.search.text);
        self.search.quick = query::search(&self.tree, &self.search.query, ROOT, self.now_unix(), 12);
        self.search.quick_gen = self.tree.generation;
    }

    fn deep_search(&mut self) {
        let q = Query::parse(&self.search.text);
        if q.is_empty() {
            self.toast("Type something to search — names, kind:video, size>1gb, mod<7d…".into());
            return;
        }
        let scope = ROOT;
        self.search.results = query::search(&self.tree, &q, scope, self.now_unix(), MAX_VIEW_ITEMS);
        self.search.active = true;
        self.search.answer = None;
        self.search.snippets.clear();
        self.selected = None;
        self.cam.scroll = 0.0;
        self.cam.carousel = 0.0;
        // Content retrieval over text files (offline), plus remote RAG if set.
        let mut files = Vec::new();
        let mut stack = vec![scope];
        while let Some(n) = stack.pop() {
            let node = self.tree.node(n);
            if node.is_dir {
                stack.extend_from_slice(&node.children);
            } else if node.cat.is_text() && node.size <= 512 * 1024 {
                if let Some(p) = self.tree.path_of(n) {
                    files.push((n, p));
                }
            }
            if files.len() >= 4000 {
                break;
            }
        }
        let terms = q.terms.clone();
        self.search.status = format!("{} name matches · scanning {} text files…", self.search.results.len(), files.len());
        self.search.busy = !terms.is_empty() || !self.cfg.ai.rag_endpoint.is_empty();
        self.search.rx = self.search.busy.then(|| ai::spawn_retrieval(self.cfg.ai.clone(), self.search.text.clone(), terms, files));
        self.search.query = q.clone();
        self.ui.view = match q.layout {
            Some(LayoutHint::Grid) => View::Grid,
            Some(LayoutHint::Globe) => View::Globe,
            Some(LayoutHint::Rings) => View::Rings,
            Some(LayoutHint::Carousel) => View::Carousel,
            Some(LayoutHint::List) => View::List,
            Some(LayoutHint::Sets) => View::Sets,
            None => View::Results,
        };
        self.ui.focus = Focus::None;
        self.items_key.0 = u32::MAX;
        self.refresh_items();
    }

    fn ask_ai(&mut self) {
        if !self.cfg.ai.ready() {
            self.toast("No AI provider set — search works offline. Configure one in Settings › AI.".into());
            return;
        }
        if self.search.text.trim().is_empty() {
            self.toast("Type a question in the search bar first".into());
            return;
        }
        let key = ai::keychain_get(self.cfg.ai.provider.id());
        self.search.answer = None;
        self.search.busy = true;
        self.search.status = format!("Asking {}…", self.cfg.ai.provider.name());
        self.search.rx = Some(ai::spawn_answer(self.cfg.ai.clone(), key, self.search.text.clone(), self.search.snippets.clone()));
        self.ui.view = View::Results;
        self.search.active = true;
    }

    fn poll_ai(&mut self) {
        let Some(rx) = &self.search.rx else { return };
        let mut done = false;
        while let Ok(ev) = rx.try_recv() {
            match ev {
                AiEvent::Retrieved(s) => {
                    self.search.status = format!(
                        "{} name matches · {} content hits{}",
                        self.search.results.len(),
                        s.len(),
                        if s.iter().any(|x| x.remote) { " (incl. RAG)" } else { "" }
                    );
                    self.search.snippets = s;
                    done = true;
                }
                AiEvent::Answer(a) => {
                    self.search.answer = Some(a);
                    self.search.status = format!("Answer from {}", self.cfg.ai.provider.name());
                    done = true;
                }
                AiEvent::Error(e) => {
                    self.search.status = format!("⚠ {e}");
                    done = true;
                }
            }
            self.dirty = true;
        }
        if done {
            self.search.busy = false;
            self.search.rx = None;
        }
    }

    // ───────────────────────── spaces (A, B) ─────────────────────────

    fn members_of(&self, src: &SetSource) -> Vec<u32> {
        let mut v = Vec::new();
        match src {
            SetSource::Path(p) => {
                if let Some(id) = self.tree.find_path(std::path::Path::new(p)) {
                    self.tree.collect_subtree(id, true, &mut v);
                }
            }
            SetSource::Query(q) => {
                v = query::search(&self.tree, &Query::parse(q), ROOT, self.now_unix(), 200_000);
                v.retain(|&id| !self.tree.node(id).is_dir);
            }
            SetSource::Agent(a) => {
                for t in self.ws.territory(*a) {
                    if let Some(id) = self.tree.find_path(std::path::Path::new(t)) {
                        self.tree.collect_subtree(id, true, &mut v);
                    }
                }
            }
        }
        v.sort_unstable();
        v.dedup();
        v
    }

    pub fn refresh_spaces(&mut self) {
        let key = (self.tree.generation, self.sets_gen);
        if key == self.spaces.key {
            return;
        }
        self.spaces.key = key;
        for i in 0..2 {
            self.spaces.members[i] = self.ws.sets[i].clone().map_or_else(Vec::new, |s| self.members_of(&s));
        }
        let mut universe = Vec::new();
        if self.spaces.op == SetOp::NotA {
            self.tree.collect_subtree(self.cwd, true, &mut universe);
            universe.sort_unstable();
        }
        self.spaces.result = self.spaces.op.apply(&self.spaces.members[0], &self.spaces.members[1], &universe);
        self.spaces.counts = query::venn_counts(&self.spaces.members[0], &self.spaces.members[1]);
    }

    fn set_space(&mut self, i: u8, src: SetSource) {
        let label = src.label(&self.ws);
        self.ws.sets[i as usize & 1] = Some(src);
        self.persist_ws();
        self.toast(format!("Space {} ← {label}", if i == 0 { 'A' } else { 'B' }));
    }

    // ───────────────────────── text fields ─────────────────────────

    pub fn field_text(&self, f: Field) -> &str {
        match f {
            Field::Search => &self.search.text,
            Field::AgentName => self.agent_sel.and_then(|id| self.ws.agent(id)).map_or("", |a| &a.name),
            Field::AgentCommand => self.agent_sel.and_then(|id| self.ws.agent(id)).map_or("", |a| &a.command),
            Field::SkillName => self.skill_sel.and_then(|id| self.ws.skill(id)).map_or("", |s| &s.name),
            Field::SkillDesc => self.skill_sel.and_then(|id| self.ws.skill(id)).map_or("", |s| &s.description),
            Field::AiEndpoint => &self.cfg.ai.endpoint,
            Field::AiModel => &self.cfg.ai.model,
            Field::AiKey => &self.ui.key_draft,
            Field::RagEndpoint => &self.cfg.ai.rag_endpoint,
            Field::Message => &self.ui.msg_draft,
            Field::OrderText => &self.ui.order_draft,
        }
    }

    fn field_mut(&mut self, f: Field) -> Option<&mut String> {
        Some(match f {
            Field::Search => &mut self.search.text,
            Field::AgentName => &mut self.ws.agent_mut(self.agent_sel?)?.name,
            Field::AgentCommand => &mut self.ws.agent_mut(self.agent_sel?)?.command,
            Field::SkillName => &mut self.ws.skill_mut(self.skill_sel?)?.name,
            Field::SkillDesc => &mut self.ws.skill_mut(self.skill_sel?)?.description,
            Field::AiEndpoint => &mut self.cfg.ai.endpoint,
            Field::AiModel => &mut self.cfg.ai.model,
            Field::AiKey => &mut self.ui.key_draft,
            Field::RagEndpoint => &mut self.cfg.ai.rag_endpoint,
            Field::Message => &mut self.ui.msg_draft,
            Field::OrderText => &mut self.ui.order_draft,
        })
    }

    fn field_changed(&mut self, f: Field) {
        match f {
            Field::Search => self.update_quick(),
            Field::AgentName | Field::AgentCommand | Field::SkillName | Field::SkillDesc => self.ws_dirty = true,
            _ => {}
        }
        self.ui.blink_epoch = self.now;
        self.dirty = true;
    }

    fn set_focus(&mut self, f: Focus) {
        let leaving = self.ui.focus;
        if leaving == f {
            return;
        }
        if let Focus::Field(Field::AiEndpoint | Field::AiModel | Field::RagEndpoint) = leaving {
            self.persist_cfg();
        }
        self.ui.focus = f;
        self.ui.blink_epoch = self.now;
        if f == Focus::Field(Field::Search) {
            self.update_quick();
        }
        self.dirty = true;
    }

    // ───────────────────────── dispatch ─────────────────────────

    pub fn dispatch(&mut self, action: Action) {
        let mut save_cfg = false;
        match action {
            Action::FontUp | Action::FontDown => {
                self.cfg.font_size = step_font(self.cfg.font_size, action == Action::FontUp);
                self.ui.follow_caret = true;
                save_cfg = true;
            }
            Action::LineUp | Action::LineDown => {
                let d = if action == Action::LineUp { 1.0 } else { -1.0 };
                let c = &mut self.cfg;
                c.line_spacing = (((c.line_spacing * 10.0).round() + d) / 10.0).clamp(LINE_SPACING_MIN, LINE_SPACING_MAX);
                self.ui.follow_caret = true;
                save_cfg = true;
            }
            Action::CycleFont => {
                let c = &mut self.cfg;
                let i = FONT_FAMILIES.iter().position(|f| *f == c.font_family).map_or(0, |i| (i + 1) % FONT_FAMILIES.len());
                c.font_family = FONT_FAMILIES[i].to_string();
                save_cfg = true;
            }
            Action::CycleBackground => {
                let c = &mut self.cfg;
                let i = BG_PRESETS.iter().position(|(_, bg)| *bg == c.background).map_or(0, |i| (i + 1) % BG_PRESETS.len());
                c.background = BG_PRESETS[i].1;
                save_cfg = true;
            }
            Action::SetBackground(i) => {
                self.cfg.background = BG_PRESETS[(i as usize).min(BG_PRESETS.len() - 1)].1;
                save_cfg = true;
            }
            Action::CycleTheme => {
                self.cfg.theme = self.cfg.theme.next();
                save_cfg = true;
            }
            Action::SetTheme(t) => {
                self.cfg.theme = t;
                save_cfg = true;
            }
            Action::ToggleHud => {
                self.cfg.show_hud = !self.cfg.show_hud;
                save_cfg = true;
            }
            Action::ResetTypography => {
                self.cfg.reset_typography();
                save_cfg = true;
            }
            Action::TogglePanel(p) => {
                self.ui.panel = if self.ui.panel == p { Panel::None } else { p };
                self.ui.capture = None;
            }
            Action::OpenTab(t) => {
                self.ui.panel = Panel::Settings;
                self.ui.tab = t;
                self.ui.capture = None;
            }
            Action::OpenAgentTab(t) => {
                self.ui.panel = Panel::Agents;
                self.ui.agent_tab = t;
            }
            Action::Save => match self.save_all() {
                Ok(()) if self.persist => self.toast("Saved".into()),
                Ok(()) => self.toast("Read-only session — nothing written".into()),
                Err(e) => self.toast(format!("Save failed: {e}")),
            },
            Action::Quit => self.effects.push(Effect::Quit),
            Action::FieldText => {
                self.set_focus(Focus::Notes);
                self.ui.follow_caret = true;
            }
            Action::PanelBlock => return,
            Action::Viewport => {
                self.selected = None;
                self.set_focus(Focus::None);
            }
            Action::RegenerateSecret => {
                let previous: String = self.cfg.secret_id.chars().take(8).collect();
                match self.cfg.regenerate_secret(&self.anchor) {
                    Ok(()) => {
                        self.refresh_rows();
                        save_cfg = true;
                        self.toast(format!("New Secret_ID minted (was {previous}…)"));
                    }
                    Err(e) => self.toast(format!("Entropy source failed: {e}")),
                }
            }
            Action::CopySecret => {
                self.effects.push(Effect::Copy(self.cfg.secret_id.clone()));
                self.toast("Secret_ID copied to clipboard".into());
            }
            Action::SetView(v) => {
                if v == View::List && self.ui.view == View::Carousel {
                    self.cam.unroll_target = 1.0;
                    self.cam.scroll = (self.cam.carousel * LIST_ROW - 2.0 * LIST_ROW).max(0.0);
                } else if v == View::Carousel && self.ui.view == View::List {
                    self.cam.unroll_target = 0.0;
                    self.cam.carousel = (self.cam.scroll / LIST_ROW + 2.0).round().min(self.items.len().saturating_sub(1) as f32);
                } else {
                    self.cam.unroll = if v == View::List { 1.0 } else { 0.0 };
                    self.cam.unroll_target = self.cam.unroll;
                }
                self.ui.view = v;
                self.cfg.view = if v == View::Results { self.cfg.view } else { v };
                self.set_focus(if v == View::Notes { Focus::Notes } else { Focus::None });
                save_cfg = true;
            }
            Action::ToggleUnroll => {
                let to_list = self.cam.unroll_target < 0.5;
                self.dispatch(Action::SetView(if to_list { View::List } else { View::Carousel }));
                return;
            }
            Action::NavUp => {
                if self.search.active {
                    self.search.active = false;
                } else if self.cwd != ROOT {
                    let from = self.cwd;
                    self.enter(self.tree.node(from).parent);
                    self.select(from);
                }
                self.refresh_items();
            }
            Action::NavBack => {
                if self.search.active {
                    self.search.active = false;
                    self.refresh_items();
                } else if let Some(prev) = self.history.pop() {
                    let from = self.cwd;
                    self.enter(prev);
                    self.history.pop(); // enter() pushed `from`
                    self.select(from);
                }
            }
            Action::NavTo(id) => {
                self.search.active = false;
                self.enter(id);
            }
            Action::CloseResults => {
                self.search.active = false;
                self.items_key.0 = u32::MAX;
                self.refresh_items();
                if self.ui.view == View::Results {
                    self.ui.view = self.cfg.view;
                }
            }
            Action::Select(id) => self.select(id),
            Action::OpenNode(id) => self.open_node(id),
            Action::NodeOpen => {
                if let Some(id) = self.selected {
                    self.open_node(id);
                }
            }
            Action::NodeReveal => {
                if let Some(p) = self.selected_path() {
                    self.effects.push(Effect::Reveal(p));
                }
            }
            Action::NodeTerminal => {
                if let Some(id) = self.selected {
                    let dir = if self.tree.node(id).is_dir { id } else { self.tree.node(id).parent };
                    if let Some(p) = self.tree.path_of(dir) {
                        self.effects.push(Effect::Terminal(p));
                    }
                }
            }
            Action::NodeCopyPath => {
                if let Some(p) = self.selected_path() {
                    self.effects.push(Effect::Copy(p.to_string_lossy().into_owned()));
                    self.toast("Path copied".into());
                }
            }
            Action::NodeFlip => self.cam.flip_target = if self.cam.flip_target > 0.5 { 0.0 } else { 1.0 },
            Action::NodeToSet(i) => {
                if let Some(p) = self.selected.and_then(|id| self.path_string(id)) {
                    self.set_space(i, SetSource::Path(p));
                }
            }
            Action::FocusSearch => self.set_focus(Focus::Field(Field::Search)),
            Action::Focus(f) => self.set_focus(Focus::Field(f)),
            Action::DeepSearch => self.deep_search(),
            Action::AskAi => self.ask_ai(),
            Action::ResultsToSet(i) => {
                if !self.search.text.trim().is_empty() {
                    self.set_space(i, SetSource::Query(self.search.text.trim().to_string()));
                }
            }
            Action::ClearSet(i) => {
                self.ws.sets[i as usize & 1] = None;
                self.persist_ws();
            }
            Action::SetOperator(op) => {
                self.spaces.op = op;
                self.sets_gen += 1;
            }
            Action::ShowSetResult => {
                self.refresh_spaces();
                self.search.results = self.spaces.result.clone();
                self.search.text = format!("{} result", self.spaces.op.symbol());
                self.search.snippets.clear();
                self.search.answer = None;
                self.search.status = format!("{} items from {}", self.search.results.len(), self.spaces.op.words());
                self.search.active = true;
                self.items_key.0 = u32::MAX;
                self.refresh_items();
                self.ui.view = View::Grid;
            }
            Action::SetProvider(p) => {
                self.cfg.ai.set_provider(p);
                self.ui.key_draft.clear();
                save_cfg = true;
            }
            Action::SaveKey => {
                let key = std::mem::take(&mut self.ui.key_draft);
                if key.trim().is_empty() {
                    self.toast("Paste or type the API key first".into());
                } else if !self.persist {
                    self.toast("Read-only session — key not stored".into());
                } else {
                    match ai::keychain_set(self.cfg.ai.provider.id(), key.trim()) {
                        Ok(()) => self.toast(format!("{} key stored in the macOS Keychain", self.cfg.ai.provider.name())),
                        Err(e) => self.toast(format!("Keychain: {e}")),
                    }
                }
                self.set_focus(Focus::None);
            }
            Action::AgentNew => {
                let id = self.ws.add_agent(None);
                self.agent_sel = Some(id);
                self.persist_ws();
            }
            Action::SubagentNew => {
                if let Some(p) = self.agent_sel {
                    let id = self.ws.add_agent(Some(p));
                    self.agent_sel = Some(id);
                    self.persist_ws();
                }
            }
            Action::AgentSelect(id) => {
                self.agent_sel = Some(id);
                self.ui.agent_tab = AgentTab::Agents;
            }
            Action::AgentDelete => {
                if let Some(id) = self.agent_sel {
                    let name = self.ws.agent(id).map(|a| a.name.clone()).unwrap_or_default();
                    self.ws.remove_agent(id);
                    self.agent_sel = self.ws.agents.first().map(|a| a.id);
                    self.persist_ws();
                    self.toast(format!("Removed {name} and its sub-agents"));
                }
            }
            Action::AgentRight(id, bit) => {
                self.ws.toggle_right(id, bit);
                self.persist_ws();
            }
            Action::AgentSkill(skill) => {
                if let Some(id) = self.agent_sel {
                    self.ws.toggle_skill(id, skill);
                    self.persist_ws();
                }
            }
            Action::AssignAgent(agent) => {
                if let Some(p) = self.selected.and_then(|id| self.path_string(id)) {
                    let on = self.ws.toggle_assignment(&p, agent);
                    let name = self.ws.agent(agent).map(|a| a.name.clone()).unwrap_or_default();
                    self.persist_ws();
                    self.toast(if on { format!("{name} now governs {p}") } else { format!("{name} released {p}") });
                }
            }
            Action::LaunchAgent(agent) => {
                let Some(a) = self.ws.agent(agent) else { return };
                let (name, cmd) = (a.name.clone(), a.command.trim().to_string());
                match self.ws.launch_target(agent) {
                    Err(d) => self.toast(format!("{name} cannot launch: {}", d.explain())),
                    Ok(t) => {
                        let dir = PathBuf::from(t);
                        let dir = if dir.is_dir() { dir } else { dir.parent().map(PathBuf::from).unwrap_or(dir) };
                        self.effects.push(Effect::Launch(dir, if cmd.is_empty() { "claude".into() } else { cmd }));
                    }
                }
            }
            Action::AgentToSet(i) => {
                if let Some(a) = self.agent_sel {
                    self.set_space(i, SetSource::Agent(a));
                }
            }
            Action::SkillNew => {
                let n = self.ws.skills.len() + 1;
                let id = self.ws.add_skill(&format!("skill-{n}"), "Describe what this shared skill lets an agent do");
                self.skill_sel = Some(id);
                self.persist_ws();
            }
            Action::SkillSelect(id) => self.skill_sel = Some(id),
            Action::SkillDelete => {
                if let Some(id) = self.skill_sel {
                    self.ws.remove_skill(id);
                    self.skill_sel = self.ws.skills.first().map(|s| s.id);
                    self.persist_ws();
                }
            }
            Action::Unassign(i) => {
                if (i as usize) < self.ws.assignments.len() {
                    self.ws.assignments.remove(i as usize);
                    self.persist_ws();
                }
            }
            Action::ExportManifest => {
                let text = self.ws.manifest(&self.cfg.secret_id).to_pretty();
                if !self.persist {
                    self.effects.push(Effect::Copy(text));
                    self.toast("Manifest copied (read-only session)".into());
                } else {
                    match config::atomic_write(&self.paths.harness, text.as_bytes()) {
                        Ok(()) => self.toast(format!("Harness manifest → {}", self.paths.harness.display())),
                        Err(e) => self.toast(format!("Export failed: {e}")),
                    }
                }
            }
            Action::SetOrg(o) => {
                self.ws.org = o;
                self.persist_ws();
                self.toast(format!("Organisation: {} — {}", o.name(), match o {
                    Org::Hierarchy => "rights capped by parents, chain-of-command messaging",
                    Org::Flat => "own rights, open messaging",
                }));
            }
            Action::ToggleHour(d, h) => {
                if let Some(id) = self.agent_sel {
                    self.ws.toggle_hour(id, d, h);
                    self.persist_ws();
                }
            }
            Action::SchedulePreset(p) => {
                if let Some(a) = self.agent_sel.and_then(|id| self.ws.agent_mut(id)) {
                    a.schedule = match p {
                        0 => agents::WEEK_OFFICE,
                        1 => agents::WEEK_NIGHT,
                        2 => agents::WEEK_ALWAYS,
                        _ => agents::WEEK_NONE,
                    };
                    self.persist_ws();
                }
            }
            Action::TimerStart(secs) => {
                let now = self.now_unix();
                if let Some(a) = self.agent_sel.and_then(|id| self.ws.agent_mut(id)) {
                    a.timer = Some(Timer { start: now, secs });
                    self.persist_ws();
                }
            }
            Action::TimerStop => {
                if let Some(a) = self.agent_sel.and_then(|id| self.ws.agent_mut(id)) {
                    a.timer = None;
                    self.persist_ws();
                }
            }
            Action::ToggleShareCalendar => {
                if let Some(a) = self.agent_sel.and_then(|id| self.ws.agent_mut(id)) {
                    a.share_calendar = !a.share_calendar;
                    self.persist_ws();
                }
            }
            Action::ShareSpace(to) => {
                let Some(from) = self.agent_sel else { return };
                // Share the selected node if any, else the sharer's first territory.
                let path = self
                    .selected
                    .and_then(|id| self.path_string(id))
                    .or_else(|| self.ws.assignments.iter().find(|s| s.agent == from).map(|s| s.path.clone()));
                let names = (self.ws.agent(from).map(|a| a.name.clone()), self.ws.agent(to).map(|a| a.name.clone()));
                match (path, names) {
                    (Some(p), (Some(f), Some(t))) => match self.ws.share_space(from, to, &p, agents::R | agents::W) {
                        Ok(r) => {
                            self.persist_ws();
                            let tail = p.rsplit('/').next().unwrap_or(&p).to_string();
                            self.toast(format!("{f} shared “{tail}” with {t} ({})", if r & agents::W != 0 { "read + write" } else { "read" }));
                        }
                        Err(d) => self.toast(format!("{f} cannot share: {}", d.explain())),
                    },
                    _ => self.toast("Select a sharing agent with a territory first".into()),
                }
            }
            Action::SaveTemplate => {
                if let Some(i) = self.agent_sel.and_then(|id| self.ws.save_template(id)) {
                    let n = self.ws.templates[i].name.clone();
                    self.persist_ws();
                    self.toast(format!("Template “{n}” saved — reuse it from the Team view"));
                }
            }
            Action::FromTemplate(i) => {
                let parent = if self.ws.org == Org::Hierarchy { self.agent_sel } else { None };
                if let Some(id) = self.ws.from_template(i as usize, parent) {
                    self.agent_sel = Some(id);
                    self.persist_ws();
                }
            }
            Action::SpeakAs(id) => self.ui.speak_as = id,
            Action::MessageTo(id) => self.ui.msg_to = id,
            Action::SendMessage => {
                let text = std::mem::take(&mut self.ui.msg_draft);
                let now = self.now_unix();
                match self.ws.post(self.ui.speak_as, self.ui.msg_to, &text, now) {
                    Ok(()) => self.persist_ws(),
                    Err(d) => {
                        self.ui.msg_draft = text;
                        self.toast(format!("Not sent: {}", d.explain()));
                    }
                }
            }
            Action::AgentReply => self.agent_reply(),
            Action::SetTeamTab(t) => self.ui.team_tab = t,
            Action::OrderFreq(f) => self.ui.order_freq = f,
            Action::OrderTime(d) => self.ui.order_minute = ((self.ui.order_minute as i32 + d as i32).rem_euclid(1440)) as u16,
            Action::OrderPeriod(p) => self.ui.order_period = p,
            Action::OrderDuty => self.ui.order_duty = !self.ui.order_duty,
            Action::OrderAct(a) => self.ui.order_action = a,
            Action::OrderBox(b) => self.ui.order_box = if self.ui.order_box == b { 0 } else { b },
            Action::AddOrder => self.add_order(),
            Action::PauseOrder(id) => {
                if let Some(o) = self.ws.order_mut(id) {
                    o.paused = !o.paused;
                    self.persist_ws();
                }
            }
            Action::DeleteOrder(id) => {
                self.ws.orders.retain(|o| o.id != id);
                self.persist_ws();
            }
            Action::FireOrder(id) => {
                let now = self.now_unix();
                self.fire_order(id, now);
            }
            Action::Rescan => self.rescan(),
            Action::ToggleHidden => {
                self.cfg.show_hidden = !self.cfg.show_hidden;
                save_cfg = true;
                self.rescan();
            }
            Action::SetLayout(l) => {
                self.cfg.shortcuts = Shortcuts::defaults(l);
                self.cfg.keyboard_auto = false;
                save_cfg = true;
                self.toast(format!("Shortcut preset: {}", l.name()));
            }
            Action::ToggleKeyboardAuto => {
                self.cfg.keyboard_auto = !self.cfg.keyboard_auto;
                save_cfg = true;
            }
            Action::Rebind(i) => {
                self.ui.capture = if self.ui.capture == Some(i) { None } else { Some(i) };
            }
            Action::ResetShortcuts => {
                self.cfg.shortcuts = Shortcuts::defaults(self.cfg.shortcuts.layout);
                save_cfg = true;
            }
        }
        if save_cfg {
            self.persist_cfg();
        }
        self.dirty = true;
    }

    /// System prompt describing who the agent is and what it may touch.
    pub fn agent_brief(&self, id: u32) -> Option<String> {
        let a = self.ws.agent(id)?;
        let eff = self.ws.effective_rights(id);
        let rights: Vec<&str> = agents::RIGHTS.iter().filter(|(b, _, _)| eff & b != 0).map(|(_, _, n)| *n).collect();
        let skills: Vec<&str> = a.skills.iter().filter_map(|s| self.ws.skill(*s)).map(|s| s.name.as_str()).collect();
        // Only paths the agent can actually read are disclosed to the model.
        let readable: Vec<&str> = self.ws.territory(id).into_iter().filter(|p| self.ws.can_access(id, p, agents::R).is_ok()).collect();
        let duty = if self.ws.on_duty(id, &self.local) { "on duty" } else { "off duty" };
        let parent = a.parent.and_then(|p| self.ws.agent(p)).map_or("none", |p| p.name.as_str());
        Some(format!(
            "You are {name}, an agent in a {org} managed by Zorganic (local time {time}, you are {duty}). \
             Parent: {parent}. Effective rights: {rights}. Skills: {skills}. \
             Territory you may read: {terr}. Never claim to read or change anything outside it, \
             and refuse actions your rights do not allow. Reply in 1–4 sentences, in the language used by the team.",
            name = a.name,
            org = self.ws.org.name(),
            time = self.local,
            rights = if rights.is_empty() { "none".into() } else { rights.join(", ") },
            skills = if skills.is_empty() { "none".into() } else { skills.join(", ") },
            terr = if readable.is_empty() { "none".into() } else { readable.join(", ") },
        ))
    }

    /// The agent's view of the conversation: messages it sent, received or that were broadcast.
    pub fn agent_transcript(&self, id: u32) -> String {
        let mut out = String::new();
        let name = |who: u32| if who == 0 { "User".to_string() } else { self.ws.agent(who).map_or("?".into(), |a| a.name.clone()) };
        let visible: Vec<&agents::Message> = self.ws.messages.iter().filter(|m| m.to == 0 || m.to == id || m.from == id).collect();
        for m in visible.iter().rev().take(15).rev() {
            let to = if m.to == 0 { "all".to_string() } else { name(m.to) };
            out.push_str(&format!("{} → {}: {}\n", name(m.from), to, m.text));
        }
        if out.is_empty() {
            out.push_str("(no messages yet — introduce yourself and your plan)\n");
        }
        out
    }

    fn agent_reply(&mut self) {
        let Some(id) = (if self.ui.speak_as != 0 { Some(self.ui.speak_as) } else { self.agent_sel }) else {
            self.toast("Pick an agent to reply as".into());
            return;
        };
        if !self.cfg.ai.ready() {
            self.toast("Agent replies need an AI provider (Settings › AI). Messaging works offline.".into());
            return;
        }
        self.ask_agent(id);
    }

    fn ask_agent(&mut self, id: u32) {
        let Some(system) = self.agent_brief(id) else { return };
        let user = self.agent_transcript(id);
        let key = ai::keychain_get(self.cfg.ai.provider.id());
        self.chat_busy = true;
        self.chat_agent = id;
        self.chat_rx = Some(ai::spawn_chat(self.cfg.ai.clone(), key, system, user));
    }

    /// Refresh the cached composer preview when draft, chips, agent or minute change.
    pub fn refresh_order_preview(&mut self) {
        let u = &self.ui;
        let mut h = 0xcbf2_9ce4_8422_2325u64;
        let mut eat = |v: u64| h = (h ^ v).wrapping_mul(0x0000_0100_0000_01b3);
        for b in u.order_draft.bytes() {
            eat(b as u64);
        }
        for v in [
            u.order_freq as u64,
            u.order_minute as u64,
            u.order_period as u64,
            u.order_duty as u64,
            u.order_action as u64,
            u.order_box as u64,
            self.agent_sel.map_or(u64::MAX, |a| a as u64),
            self.local.minute_of_day() as u64,
        ] {
            eat(v);
        }
        if h != self.order_pv_key {
            self.order_pv_key = h;
            self.order_pv = self.order_preview();
        }
    }

    /// The order the composer would create right now (chips + plain language).
    pub fn order_preview(&self) -> Option<Order> {
        let agent = self.agent_sel?;
        let now = self.now_unix();
        let u = &self.ui;
        let parsed = orders::parse(&u.order_draft, now);
        let today = self.local.wday;
        let daily_at = |days: u8| Recur::Daily { minute: u.order_minute, days };
        let chip = match u.order_freq {
            0 => {
                // "once" at the composer time: today if still ahead, else tomorrow.
                let mut at = orders::midnight(now) + u.order_minute as u64 * 60;
                if at <= now {
                    at = orders::midnight(at + 86_400 + 4 * 3600) + u.order_minute as u64 * 60;
                }
                Recur::Once { at }
            }
            1 => Recur::Every { secs: 900 },
            2 => Recur::Every { secs: 3600 },
            3 => daily_at(orders::ALL_DAYS),
            4 => daily_at(orders::WEEKDAYS),
            _ => daily_at(1 << today),
        };
        let end = parsed.end.or(match u.order_period {
            1 => Some(orders::midnight(now) + 86_400 - 1),
            2 => Some(now + 7 * 86_400),
            3 => Some(now + 30 * 86_400),
            _ => None,
        });
        Some(Order {
            id: 0,
            agent,
            text: u.order_draft.trim().to_string(),
            recur: parsed.recur.unwrap_or(chip),
            start: now,
            end,
            on_duty_only: u.order_duty || parsed.on_duty_only,
            action: parsed.action.unwrap_or(u.order_action),
            timebox: if parsed.timebox > 0 { parsed.timebox } else { u.order_box },
            last: 0,
            fires: 0,
            paused: false,
        })
    }

    fn add_order(&mut self) {
        let Some(o) = self.order_preview() else {
            self.toast("Select an agent first".into());
            return;
        };
        if o.text.is_empty() {
            self.toast("Write the order first (plain language works: “every 15 min during work hours”)".into());
            return;
        }
        let duty = |t: u64| self.ws.duty_at(o.agent, t);
        if orders::next_after(&o, 0, &duty).is_none() {
            self.toast("This schedule never fires (check the period / duty hours)".into());
            return;
        }
        if self.ws.add_order(o.agent, &o.text, o.recur, o.start, o.end, o.on_duty_only, o.action, o.timebox).is_some() {
            self.ui.order_draft.clear();
            self.persist_ws();
            let name = self.ws.agent(o.agent).map(|a| a.name.clone()).unwrap_or_default();
            self.toast(format!("Order for {name}: {}", orders::Describe(&o)));
        }
    }

    /// Orders whose next fire time has passed.
    fn fire_due_orders(&mut self, now: u64) {
        let mut due = Vec::new();
        for o in &self.ws.orders {
            let duty = |t: u64| self.ws.duty_at(o.agent, t);
            if orders::next_fire(o, &duty).is_some_and(|t| t <= now) {
                due.push(o.id);
            }
        }
        for id in due {
            self.fire_order(id, now);
        }
    }

    /// Deliver an order: channel message, optional time-box timer, then the
    /// action — each through the rights gate.
    pub fn fire_order(&mut self, id: u32, now: u64) {
        let Some(o) = self.ws.order_mut(id) else { return };
        o.last = now;
        o.fires += 1;
        let o = o.clone();
        let Some(agent) = self.ws.agent(o.agent) else { return };
        let (name, cmd) = (agent.name.clone(), agent.command.trim().to_string());
        let sched = format!("{}", orders::Describe(&o));
        let _ = self.ws.post(0, o.agent, &format!("⏰ {} [{sched}]", o.text), now);
        if o.timebox > 0 {
            if let Some(a) = self.ws.agent_mut(o.agent) {
                a.timer = Some(Timer { start: now, secs: o.timebox });
            }
        }
        match o.action {
            OrderAction::Message => {}
            OrderAction::Launch => match self.ws.launch_target(o.agent) {
                Ok(t) => {
                    let dir = PathBuf::from(t);
                    let dir = if dir.is_dir() { dir } else { dir.parent().map(PathBuf::from).unwrap_or(dir) };
                    let base = if cmd.is_empty() { "claude".to_string() } else { cmd };
                    let quoted = format!("'{}'", o.text.replace('\'', r"'\''"));
                    self.effects.push(Effect::Launch(dir, format!("{base} {quoted}")));
                }
                Err(d) => {
                    let _ = self.ws.post(0, o.agent, &format!("✗ {name} was not launched: {}", d.explain()), now);
                }
            },
            OrderAction::AskAi => {
                if self.cfg.ai.ready() && !self.chat_busy {
                    self.ask_agent(o.agent);
                } else {
                    let _ = self.ws.post(0, o.agent, "(AI offline or busy — order delivered as a message)", now);
                }
            }
        }
        self.persist_ws();
        self.toast(format!("⏰ {name}: {}", o.text));
    }

    /// Soonest pending order across the team (unix seconds).
    pub fn next_order_due(&self) -> Option<u64> {
        self.ws
            .orders
            .iter()
            .filter_map(|o| {
                let duty = |t: u64| self.ws.duty_at(o.agent, t);
                orders::next_fire(o, &duty)
            })
            .min()
    }

    fn poll_chat(&mut self) {
        let Some(rx) = &self.chat_rx else { return };
        let Ok(ev) = rx.try_recv() else { return };
        self.chat_busy = false;
        self.chat_rx = None;
        match ev {
            AiEvent::Answer(text) => {
                let id = self.chat_agent;
                // Reply to whoever spoke last to this agent, within the rules.
                let last = self.ws.messages.iter().rev().find(|m| m.to == id || m.to == 0).map_or(0, |m| m.from);
                let to = if last != id && self.ws.can_message(id, last).is_ok() { last } else { 0 };
                let now = self.now_unix();
                if let Err(d) = self.ws.post(id, to, &text, now) {
                    self.toast(format!("Reply blocked: {}", d.explain()));
                } else {
                    self.persist_ws();
                }
            }
            AiEvent::Error(e) => self.toast(format!("Agent reply failed: {e}")),
            AiEvent::Retrieved(_) => {}
        }
        self.dirty = true;
    }

    fn rescan(&mut self) {
        let roots: Vec<(String, PathBuf, Category)> =
            self.tree.storages().iter().map(|(id, p)| (self.tree.node(*id).name.to_string(), p.clone(), self.tree.node(*id).cat)).collect();
        if let Some(ix) = self.indexer.as_mut() {
            ix.clear();
        }
        let threads = self.indexer.as_ref().map_or(4, |i| i.threads);
        let mut ix = Indexer::spawn(threads, self.cfg.show_hidden);
        self.tree = Tree::new();
        for (i, (name, path, cat)) in roots.into_iter().enumerate() {
            let id = self.tree.add_storage(&name, path.clone(), cat);
            ix.enqueue(id, path, i == 0);
        }
        self.indexer = Some(ix);
        self.cwd = ROOT;
        self.selected = None;
        self.history.clear();
        self.search.active = false;
        self.toast("Re-indexing storages…".into());
    }

    // ───────────────────────── keyboard ─────────────────────────

    fn edited(&mut self) {
        self.ui.follow_caret = true;
        self.ui.blink_epoch = self.now;
        self.dirty = true;
    }

    pub fn on_text(&mut self, s: &str) {
        match self.ui.focus {
            Focus::Notes => {
                if self.buf.insert_str(s) > 0 {
                    self.edited();
                }
            }
            Focus::Field(f) => {
                let clean: String = s.chars().filter(|c| !c.is_control()).collect();
                if let Some(t) = self.field_mut(f) {
                    if t.len() + clean.len() <= 2048 {
                        t.push_str(&clean);
                    }
                }
                self.field_changed(f);
            }
            Focus::None => {
                // Type-to-chat in the Team view, type-to-search everywhere else.
                if s.chars().any(|c| !c.is_control() && !c.is_whitespace()) {
                    if self.ui.view == View::Team {
                        let f = if self.ui.team_tab == TeamTab::Orders { Field::OrderText } else { Field::Message };
                        if f == Field::Message {
                            self.ui.team_tab = TeamTab::Channel;
                        }
                        self.set_focus(Focus::Field(f));
                    } else {
                        self.set_focus(Focus::Field(Field::Search));
                        self.search.text.clear();
                    }
                    self.on_text(s);
                }
            }
        }
    }

    pub fn set_marked(&mut self, s: &str) {
        self.ui.marked.clear();
        self.ui.marked.push_str(s);
        self.dirty = true;
    }

    pub fn on_key(&mut self, key: Key, m: Mods) {
        match self.ui.focus {
            Focus::Notes => self.notes_key(key, m),
            Focus::Field(f) => self.field_key(f, key, m),
            Focus::None => self.explorer_key(key, m),
        }
        self.dirty = true;
    }

    fn notes_key(&mut self, key: Key, m: Mods) {
        let b = &mut self.buf;
        match key {
            Key::Enter => {
                b.insert_str("\n");
            }
            Key::Tab => {
                b.insert_str("    ");
            }
            Key::Backspace if m.cmd => {
                b.delete_to_line_start();
            }
            Key::Backspace if m.alt => {
                b.delete_word_left();
            }
            Key::Backspace => {
                b.backspace();
            }
            Key::Delete => {
                b.delete_forward();
            }
            Key::Left if m.cmd => b.line_home(),
            Key::Left if m.alt => b.word_left(),
            Key::Left => b.move_left(),
            Key::Right if m.cmd => b.line_end(),
            Key::Right if m.alt => b.word_right(),
            Key::Right => b.move_right(),
            Key::Up if m.cmd => b.doc_start(),
            Key::Up => b.move_vertical(-1),
            Key::Down if m.cmd => b.doc_end(),
            Key::Down => b.move_vertical(1),
            Key::Home => b.line_home(),
            Key::End => b.line_end(),
            Key::PageUp => b.move_vertical(-10),
            Key::PageDown => b.move_vertical(10),
            Key::Escape => {
                self.set_focus(Focus::None);
                return;
            }
        }
        self.edited();
    }

    fn field_key(&mut self, f: Field, key: Key, m: Mods) {
        match key {
            Key::Backspace => {
                if let Some(t) = self.field_mut(f) {
                    if m.alt || m.cmd {
                        let keep = t.trim_end().rfind(' ').map_or(0, |i| i + 1);
                        t.truncate(if m.cmd { 0 } else { keep });
                    } else {
                        t.pop();
                    }
                }
                self.field_changed(f);
            }
            Key::Enter => match f {
                Field::Search => self.deep_search(),
                Field::AiKey => self.dispatch(Action::SaveKey),
                Field::Message => self.dispatch(Action::SendMessage),
                Field::OrderText => self.dispatch(Action::AddOrder),
                _ => self.set_focus(Focus::None),
            },
            Key::Escape => {
                if f == Field::Search && !self.search.text.is_empty() {
                    self.search.text.clear();
                    self.update_quick();
                } else {
                    self.set_focus(Focus::None);
                }
            }
            Key::Down if f == Field::Search => {
                if let Some(&first) = self.search.quick.first() {
                    self.reveal_in_place(first);
                }
            }
            _ => {}
        }
    }

    fn explorer_key(&mut self, key: Key, m: Mods) {
        let n = self.items.len();
        let idx = self.selected.and_then(|s| self.items.iter().position(|&x| x == s));
        let step = |d: isize| idx.map_or(0, |i| (i as isize + d).clamp(0, n as isize - 1) as usize);
        let cols = if self.ui.view == View::Grid { 6 } else { 1 };
        let target = match key {
            Key::Left => Some(step(-1)),
            Key::Right => Some(step(1)),
            Key::Up if m.cmd => {
                self.dispatch(Action::NavUp);
                None
            }
            Key::Up => Some(step(-(cols as isize))),
            Key::Down if m.cmd => {
                if let Some(s) = self.selected {
                    self.open_node(s);
                }
                None
            }
            Key::Down => Some(step(cols as isize)),
            Key::Enter => {
                if let Some(s) = self.selected {
                    self.open_node(s);
                }
                None
            }
            Key::Backspace => {
                self.dispatch(Action::NavBack);
                None
            }
            Key::Escape => {
                if self.ui.panel != Panel::None {
                    self.ui.panel = Panel::None;
                } else if self.search.active {
                    self.dispatch(Action::CloseResults);
                } else if self.selected.is_some() {
                    self.selected = None;
                } else {
                    self.dispatch(Action::NavUp);
                }
                None
            }
            Key::Home => Some(0),
            Key::End => Some(n.saturating_sub(1)),
            _ => None,
        };
        if let Some(t) = target.filter(|_| n > 0) {
            let id = self.items[t];
            self.select(id);
            self.cam.carousel = t as f32;
            self.cam.vcar = 0.0;
        }
    }

    /// Resolve a path (absolute, or relative to the first storage).
    pub fn resolve(&self, p: &str) -> Option<u32> {
        let path = std::path::Path::new(p);
        if path.is_absolute() {
            return self.tree.find_path(path);
        }
        let (root_id, root) = self.tree.storages().first()?;
        if p.is_empty() || p == "." { Some(*root_id) } else { self.tree.find_path(&root.join(path)) }
    }

    pub fn cd(&mut self, p: &str) -> bool {
        match self.resolve(p) {
            Some(id) => {
                self.search.active = false;
                self.enter(id);
                true
            }
            None => false,
        }
    }

    /// Navigate to a node's folder and select it (search result click).
    pub fn reveal_in_place(&mut self, id: u32) {
        let parent = if id == ROOT { ROOT } else { self.tree.node(id).parent };
        self.search.active = false;
        self.enter(parent);
        self.items_key.0 = u32::MAX;
        self.refresh_items();
        self.select(id);
        if let Some(i) = self.items.iter().position(|&x| x == id) {
            self.cam.carousel = i as f32;
            self.cam.vcar = 0.0;
        }
        self.set_focus(Focus::None);
    }

    /// ⌘-shortcuts. `key` is the character with modifiers stripped.
    pub fn on_shortcut(&mut self, key: &str, m: Mods) {
        if let Some(slot) = self.ui.capture.take() {
            if !key.is_empty() {
                self.cfg.shortcuts.bind(slot as usize, key);
                self.cfg.keyboard_auto = false;
                self.persist_cfg();
                self.toast(format!("{} → {}", BINDABLE[slot as usize].label, self.cfg.shortcuts.display(slot as usize)));
            }
            self.dirty = true;
            return;
        }
        match key.to_lowercase().as_str() {
            "q" | "w" => return self.dispatch(Action::Quit),
            "c" => {
                let text = match self.ui.focus {
                    Focus::Field(f) => self.field_text(f).to_string(),
                    Focus::Notes => self.buf.text().to_string(),
                    Focus::None => match self.selected_path() {
                        Some(p) => p.to_string_lossy().into_owned(),
                        None => return,
                    },
                };
                self.effects.push(Effect::Copy(text));
                self.toast("Copied".into());
                return;
            }
            "v" => {
                if self.ui.focus == Focus::None {
                    self.set_focus(Focus::Field(Field::Search));
                }
                self.effects.push(Effect::Paste);
                return;
            }
            "a" if self.ui.focus == Focus::Field(Field::Search) => {
                self.search.text.clear();
                self.update_quick();
                self.dirty = true;
                return;
            }
            _ => {}
        }
        if let Some(a) = self.cfg.shortcuts.lookup(key) {
            self.dispatch(a);
        } else if m.cmd {
            self.dirty = true;
        }
    }

    // ───────────────────────── mouse ─────────────────────────

    pub fn hit_test(&self, x: f32, y: f32) -> Option<Action> {
        self.hits.iter().rev().find(|h| h.rect.contains(x, y)).map(|h| h.action)
    }

    /// Button down. Controls fire immediately; viewport items wait for
    /// release so the same gesture can become a drag.
    pub fn on_mouse_down(&mut self, x: f32, y: f32, clicks: u32) {
        let hit = self.hit_test(x, y);
        self.press = Some(Press { x, y, lx: x, ly: y, hit, clicks, moved: false });
        match hit {
            Some(a) if a.defers_to_release() => {
                self.cam.dragging = true;
                self.cam.vyaw = 0.0;
                self.cam.vpitch = 0.0;
                self.cam.vcar = 0.0;
                self.cam.vscroll = 0.0;
            }
            Some(Action::FieldText) | None => {}
            Some(a) => {
                let keeps_focus = matches!(a, Action::Focus(_) | Action::SaveKey | Action::DeepSearch | Action::AskAi | Action::PanelBlock | Action::SendMessage | Action::AgentReply | Action::SpeakAs(_) | Action::MessageTo(_) | Action::AddOrder | Action::OrderFreq(_) | Action::OrderTime(_) | Action::OrderPeriod(_) | Action::OrderDuty | Action::OrderAct(_) | Action::OrderBox(_));
                if !keeps_focus && matches!(self.ui.focus, Focus::Field(_)) {
                    self.set_focus(Focus::None);
                }
                self.dispatch(a);
            }
        }
    }

    pub fn on_mouse_drag(&mut self, x: f32, y: f32) {
        let Some(mut p) = self.press else { return };
        let (dx, dy) = (x - p.lx, y - p.ly);
        p.lx = x;
        p.ly = y;
        if (x - p.x).abs() + (y - p.y).abs() > 4.0 {
            p.moved = true;
        }
        self.press = Some(p);
        if !p.moved || !p.hit.is_some_and(Action::defers_to_release) {
            return;
        }
        let c = &mut self.cam;
        match self.ui.view {
            View::Globe | View::Rings => {
                c.yaw += dx * 0.008;
                c.pitch = (c.pitch + dy * 0.006).clamp(-1.3, 1.3);
                c.vyaw = dx * 0.008 * 60.0;
                c.vpitch = dy * 0.006 * 30.0;
            }
            View::Carousel if c.unroll < 0.5 => {
                c.carousel -= dx / 110.0;
                c.vcar = -dx / 110.0 * 60.0;
            }
            _ => {
                c.scroll = (c.scroll - dy).clamp(0.0, c.scroll_max);
                c.vscroll = -dy * 60.0;
            }
        }
        self.dirty = true;
    }

    pub fn on_mouse_up(&mut self, x: f32, y: f32) {
        let Some(p) = self.press.take() else { return };
        self.cam.dragging = false;
        if p.moved {
            self.dirty = true;
            return;
        }
        match p.hit.filter(|_| self.hit_test(x, y) == p.hit) {
            Some(Action::Select(id)) => {
                self.set_focus(Focus::None);
                let node = self.tree.node(id);
                let diveable = node.is_dir && node.cat != Category::App && id != self.cwd;
                if matches!(self.ui.view, View::Globe | View::Rings) && diveable && !self.search.active {
                    // Fly the folder to the centre and open its children around it.
                    self.cam.fly_from = (x, y);
                    self.enter(id);
                    self.selected = Some(id);
                    self.cam.fly = 0.0;
                    self.dirty = true;
                    return;
                }
                if p.clicks >= 2 {
                    if self.search.active && self.ui.view == View::Results {
                        self.reveal_in_place(id);
                    } else {
                        self.open_node(id);
                    }
                } else {
                    self.select(id);
                }
            }
            Some(Action::Viewport) => self.dispatch(Action::Viewport),
            _ => {}
        }
        self.dirty = true;
    }

    /// Mouse "back" button (button 3 on most mice).
    pub fn on_mouse_back(&mut self) {
        self.dispatch(Action::NavBack);
    }

    /// Wheel / trackpad deltas in points. ⌘+scroll zooms the type.
    pub fn on_scroll(&mut self, dx: f32, dy: f32, m: Mods) {
        if m.cmd {
            self.ui.zoom_acc += dy;
            while self.ui.zoom_acc.abs() >= 12.0 {
                let up = self.ui.zoom_acc > 0.0;
                self.ui.zoom_acc -= 12.0f32.copysign(self.ui.zoom_acc);
                self.dispatch(if up { Action::FontUp } else { Action::FontDown });
            }
            return;
        }
        let c = &mut self.cam;
        match self.ui.view {
            View::Globe | View::Rings => c.zoom = (c.zoom * (dy * 0.004).exp()).clamp(0.35, 4.0),
            View::Carousel if c.unroll < 0.5 => {
                let d = if dx.abs() > dy.abs() { -dx } else { -dy };
                c.carousel += d / 60.0;
                c.vcar = 0.0;
            }
            View::Notes => {
                let s = self.ui.scale;
                self.ui.scroll_x = (self.ui.scroll_x - dx * s).max(0.0);
                self.ui.scroll_y = (self.ui.scroll_y - dy * s).max(0.0);
            }
            _ => c.scroll = (c.scroll - dy).clamp(0.0, c.scroll_max),
        }
        self.dirty = true;
    }

    /// Hover tracking; returns true when the cursor is over editable text.
    pub fn on_mouse_move(&mut self, x: f32, y: f32) -> bool {
        let hit = self.hit_test(x, y);
        if hit != self.ui.hover {
            self.ui.hover = hit;
            self.dirty = true;
        }
        matches!(hit, Some(Action::FieldText | Action::Focus(_)))
    }

    pub fn set_focused(&mut self, focused: bool) {
        if focused != self.ui.focused {
            self.ui.focused = focused;
            self.ui.blink_epoch = self.now;
            self.dirty = true;
        }
    }

    pub fn caret_on(&self) -> bool {
        self.ui.focused
            && self.ui.focus != Focus::None
            && ((self.now - self.ui.blink_epoch).max(0.0) / CARET_BLINK_S) as u64 % 2 == 0
    }

    // ───────────────────────── time ─────────────────────────

    pub fn animating(&self) -> bool {
        self.cam.vyaw != 0.0
            || self.cam.vpitch != 0.0
            || self.cam.vcar != 0.0
            || self.cam.vscroll != 0.0
            || self.cam.unroll != self.cam.unroll_target
            || self.cam.flip != self.cam.flip_target
            || self.cam.fly < 1.0
            || (self.cam.carousel - self.cam.carousel.round()).abs() > 0.001
    }

    /// Advance time: index results, AI events, animation. Returns redraw need.
    pub fn tick(&mut self, now: f64) -> bool {
        let dt = (now - self.last_tick) as f32;
        self.last_tick = now;
        self.now = now;
        if let Some(ix) = self.indexer.as_mut() {
            if ix.drain(&mut self.tree, 512) > 0 {
                // Repaint at most ~8×/s while the index grows.
                if now - self.last_index_paint > 0.12 || !ix.busy() {
                    self.last_index_paint = now;
                    self.dirty = true;
                }
            }
        }
        if self.search.quick_gen != self.tree.generation && self.ui.focus == Focus::Field(Field::Search) && now - self.last_index_paint < 0.01 {
            self.update_quick();
        }
        self.refresh_items();
        self.poll_ai();
        self.poll_chat();
        let unix = self.now_unix();
        if !self.ws.orders.is_empty() {
            self.fire_due_orders(unix);
        }
        let local = clock::local(unix);
        if local.min != self.local.min || (self.ui.view == View::Team && local.sec != self.local.sec) {
            self.dirty = true;
        }
        self.local = local;
        if self.cam.step(dt, self.items.len()) {
            self.dirty = true;
        }
        if self.ws_dirty && self.persist && self.ui.focus == Focus::None {
            if self.ws.save(&self.paths.workspace).is_ok() {
                self.ws_dirty = false;
            }
        }
        if self.ui.toast.as_ref().is_some_and(|(_, until)| now >= *until) {
            self.ui.toast = None;
            self.dirty = true;
        }
        if self.caret_on() != self.ui.caret_drawn {
            self.dirty = true;
        }
        self.dirty
    }

    /// Seconds until something must change on screen (event-loop sleep).
    pub fn next_wake(&self, now: f64) -> f64 {
        if self.dirty || self.animating() {
            return 0.0;
        }
        let mut t = 30.0f64;
        if self.indexer.as_ref().is_some_and(Indexer::busy) {
            t = t.min(0.03);
        }
        if self.search.busy || self.chat_busy {
            t = t.min(0.1);
        }
        // Clock: next minute; Team view ticks every second for timers/needles.
        let secs = if self.ui.view == View::Team { 1 } else { self.local.secs_to_next_minute().max(1) };
        t = t.min(secs as f64);
        if let Some(due) = self.next_order_due() {
            t = t.min(due.saturating_sub(self.now_unix()).max(1) as f64);
        }
        if self.ui.focused && self.ui.focus != Focus::None {
            let phase = (now - self.ui.blink_epoch).max(0.0) / CARET_BLINK_S;
            t = t.min((phase.floor() + 1.0 - phase) * CARET_BLINK_S);
        }
        if let Some((_, until)) = &self.ui.toast {
            t = t.min(until - now);
        }
        t.max(0.001)
    }

    /// Block until the index has settled (tests, headless snapshots).
    pub fn wait_for_index(&mut self, timeout_s: f64) {
        let t0 = std::time::Instant::now();
        while self.indexer.as_ref().is_some_and(Indexer::busy) && t0.elapsed().as_secs_f64() < timeout_s {
            if self.indexer.as_mut().map_or(0, |ix| ix.drain(&mut self.tree, 4096)) == 0 {
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        }
        self.refresh_items();
        self.dirty = true;
    }

    /// Block until a background search / AI job reports (headless).
    pub fn wait_for_search(&mut self, timeout_s: f64) {
        let t0 = std::time::Instant::now();
        while self.search.busy && t0.elapsed().as_secs_f64() < timeout_s {
            self.poll_ai();
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
    }

    /// Settle every animation instantly (deterministic snapshots).
    pub fn settle(&mut self) {
        for _ in 0..600 {
            if !self.cam.step(1.0 / 60.0, self.items.len()) {
                break;
            }
        }
        self.dirty = true;
    }

    pub fn shutdown(&mut self, window_pt: Option<(u32, u32)>) -> io::Result<()> {
        if let Some((w, h)) = window_pt {
            self.cfg.window_w = w;
            self.cfg.window_h = h;
            self.cfg.sanitize();
        }
        self.save_all()
    }
}

pub fn step_font(size: f32, up: bool) -> f32 {
    let step = if size < 24.0 {
        1.0
    } else if size < 48.0 {
        2.0
    } else if size < 96.0 {
        4.0
    } else {
        8.0
    };
    let next = if up { size + step } else { size - step };
    next.round().clamp(FONT_SIZE_MIN, FONT_SIZE_MAX)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::config::tests::temp_paths;
    use crate::fsindex::tests::fixture;

    fn app_on(tag: &str) -> (App, PathBuf) {
        let root = fixture(tag);
        let specs = SystemSpecs { host_uuid: [3; 16], model: "T".into(), ..Default::default() };
        let mut a = App::with_roots(temp_paths(tag), specs, false, vec![("Fixture".into(), root.clone(), Category::Storage)]).unwrap();
        a.wait_for_index(5.0);
        (a, root)
    }

    #[test]
    fn typography_actions_stay_in_bounds() {
        let (mut a, root) = app_on("typo");
        for _ in 0..200 {
            a.dispatch(Action::FontUp);
            a.dispatch(Action::LineUp);
        }
        assert_eq!(a.cfg.font_size, FONT_SIZE_MAX);
        assert_eq!(a.cfg.line_spacing, LINE_SPACING_MAX);
        a.dispatch(Action::ResetTypography);
        assert_eq!(a.cfg.font_size, config::DEFAULT_FONT_SIZE);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn mouse_navigation_select_open_back() {
        let (mut a, root) = app_on("nav");
        assert_eq!(a.items.len(), 1, "one storage at the root");
        let storage = a.items[0];
        a.dispatch(Action::OpenNode(storage));
        assert_eq!(a.cwd, storage);
        let names: Vec<&str> = a.items.iter().map(|&i| &*a.tree.node(i).name).collect();
        assert_eq!(names, vec!["docs", "media", "node_modules", "src"]);
        let media = a.items[1];
        a.dispatch(Action::OpenNode(media));
        assert_eq!(a.items.len(), 2);
        a.dispatch(Action::NavBack);
        assert_eq!(a.cwd, storage);
        assert_eq!(a.selected, Some(media), "coming back re-selects where we were");
        a.dispatch(Action::NavUp);
        assert_eq!(a.cwd, ROOT);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn type_to_search_and_deep_search_with_layout_hint() {
        let (mut a, root) = app_on("search");
        a.on_text("e");
        assert_eq!(a.ui.focus, Focus::Field(Field::Search));
        a.on_text("ngine");
        assert_eq!(a.search.quick.len(), 1);
        a.search.text = "code files as grid".into();
        a.on_key(Key::Enter, Mods::default());
        assert_eq!(a.ui.view, View::Grid, "layout hint from natural language");
        assert!(a.search.active);
        let names: Vec<&str> = a.items.iter().map(|&i| &*a.tree.node(i).name).collect();
        assert!(names.contains(&"engine.rs") && names.contains(&"main.rs"));
        a.dispatch(Action::CloseResults);
        assert!(!a.search.active);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn spaces_intersect_paths_and_queries() {
        let (mut a, root) = app_on("spaces");
        a.ws.sets = [None, None];
        let src = a.tree.find_path(&root.join("src")).unwrap();
        a.selected = Some(src);
        a.dispatch(Action::NodeToSet(0));
        a.search.text = "kind:code".into();
        a.dispatch(Action::ResultsToSet(1));
        a.dispatch(Action::SetOperator(SetOp::And));
        a.refresh_spaces();
        assert_eq!(a.spaces.result.len(), 2, "src ∩ code = main.rs + engine.rs");
        a.dispatch(Action::SetOperator(SetOp::BMinusA));
        a.refresh_spaces();
        assert_eq!(a.spaces.result.len(), 0, "all code lives in src (node_modules not indexed)");
        a.dispatch(Action::ShowSetResult);
        assert_eq!(a.ui.view, View::Grid);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn agents_assign_and_launch_needs_execute_right() {
        let (mut a, root) = app_on("agents");
        let lead = a.ws.agents[0].id;
        a.dispatch(Action::AgentRight(lead, agents::X | agents::ADMIN));
        let src = a.tree.find_path(&root.join("src")).unwrap();
        a.selected = Some(src);
        a.dispatch(Action::AssignAgent(lead));
        a.dispatch(Action::LaunchAgent(lead));
        assert!(a.effects.is_empty(), "no X right → refused");
        a.dispatch(Action::AgentRight(lead, agents::X));
        a.dispatch(Action::LaunchAgent(lead));
        assert_eq!(a.effects, vec![Effect::Launch(root.join("src"), "claude".into())]);
        a.dispatch(Action::SubagentNew);
        assert_eq!(a.ws.agents.len(), 2);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn rebinding_captures_the_next_shortcut() {
        let (mut a, root) = app_on("rebind");
        a.dispatch(Action::SetLayout(Layout::Azerty));
        a.on_shortcut("&", Mods { cmd: true, ..Mods::default() });
        assert_eq!(a.ui.view, View::Globe);
        let slot = BINDABLE.iter().position(|b| b.id == "view_grid").unwrap() as u8;
        a.dispatch(Action::Rebind(slot));
        a.on_shortcut("k", Mods { cmd: true, ..Mods::default() });
        a.on_shortcut("k", Mods { cmd: true, ..Mods::default() });
        assert_eq!(a.ui.view, View::Grid);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn carousel_unrolls_into_list_and_settles() {
        let (mut a, root) = app_on("unroll");
        a.dispatch(Action::OpenNode(a.items[0]));
        a.dispatch(Action::SetView(View::Carousel));
        a.dispatch(Action::ToggleUnroll);
        assert_eq!(a.ui.view, View::List);
        assert_eq!(a.cam.unroll_target, 1.0);
        a.settle();
        assert_eq!(a.cam.unroll, 1.0);
        let _ = std::fs::remove_dir_all(root);
    }

    #[test]
    fn frame_stats_percentiles() {
        let mut s = FrameStats::new();
        for i in 1..=200 {
            s.record(i as f32, 0);
        }
        let (p50, p99, max) = s.percentiles();
        assert_eq!(max, 200.0);
        assert!(p50 > 130.0 && p50 < 140.0);
        assert!(p99 >= 198.0);
    }
}
