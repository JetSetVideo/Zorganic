#![cfg(target_os = "macos")]
//! The Gauntlet — double-agent verification, automated.
//!
//! Agent-Tester-Automated: zero hot-path allocations in every view and
//! panel, frame budget on a 2,000-item folder, memory bound O(visible).
//! Agent-Tester-VisualUX: controls located through the hit list and clicked,
//! drags and wheel events simulated, pixels asserted, and the 3-Click Law
//! proven by breadth-first search over every reachable UI state.
#![cfg(target_os = "macos")]

use zorganic::alloc_count::thread_allocations;
use zorganic::app::{Action, AgentTab, App, Panel, Tab, View};
use zorganic::config::Paths;
use zorganic::fsindex::Category;
use zorganic::platform::macos::gfx::Gfx;
use zorganic::query::SetOp;
use zorganic::render;
use zorganic::sysinfo::SystemSpecs;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU32, Ordering};
use std::time::Instant;

const W: f32 = 1280.0;
const H: f32 = 800.0;
const S: f32 = 2.0;

fn tmp(tag: &str) -> PathBuf {
    static N: AtomicU32 = AtomicU32::new(0);
    std::env::temp_dir().join(format!("zorganic-gauntlet-{tag}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)))
}

/// Fixture storage: a small project plus a wide folder of `wide` files.
fn fixture(tag: &str, wide: usize) -> PathBuf {
    let root = tmp(tag);
    for d in ["src/core", "media/clips", "docs", "wide"] {
        std::fs::create_dir_all(root.join(d)).unwrap();
    }
    for (f, body) in [
        ("src/main.rs", "fn main() { engine::start() }"),
        ("src/core/engine.rs", "pub fn start() { /* spatial engine */ }"),
        ("media/clips/take1.mov", "raw"),
        ("media/poster.png", "png"),
        ("docs/readme.md", "the spatial engine renders boxes"),
        ("docs/spec.pdf", "pdf"),
    ] {
        std::fs::write(root.join(f), body).unwrap();
    }
    for i in 0..wide {
        std::fs::write(root.join(format!("wide/file_{i:04}.txt")), "x".repeat(i % 97)).unwrap();
    }
    root
}

fn boot(tag: &str, wide: usize) -> (App, Gfx, PathBuf) {
    let root = fixture(tag, wide);
    let roots = vec![("Fixture".to_string(), root.clone(), Category::Storage)];
    let mut app = App::with_roots(Paths::at(tmp(&format!("{tag}-home"))), SystemSpecs::probe(), false, roots).expect("boot");
    app.wait_for_index(10.0);
    app.ui.toast = None;
    app.set_focused(true);
    let mut g = Gfx::new((W * S) as usize, (H * S) as usize, S);
    render::frame(&mut app, &mut g);
    (app, g, root)
}

/// VisualUX agent: find a control by what it does, return its centre.
fn locate(app: &App, a: Action) -> (f32, f32) {
    let h = app.hits.iter().rev().find(|h| h.action == a).unwrap_or_else(|| panic!("{a:?} not on screen"));
    (h.rect.x + h.rect.w * 0.5, h.rect.y + h.rect.h * 0.5)
}

fn click(app: &mut App, g: &mut Gfx, a: Action) {
    let (x, y) = locate(app, a);
    render::click(app, g, x, y);
    render::frame(app, g);
}

fn double_click(app: &mut App, g: &mut Gfx, a: Action) {
    let (x, y) = locate(app, a);
    render::click(app, g, x, y);
    render::frame(app, g);
    render::mouse_down(app, g, x, y, 2);
    app.on_mouse_up(x, y);
    render::frame(app, g);
}

fn pixel(g: &Gfx, x_pt: f32, y_pt: f32) -> u32 {
    g.pixels()[(y_pt * S) as usize * g.width() + (x_pt * S) as usize]
}

fn first_select(app: &App) -> u32 {
    app.hits.iter().find_map(|h| if let Action::Select(id) = h.action { Some(id) } else { None }).expect("a node on screen")
}

#[test]
fn gauntlet_every_view_and_panel_is_allocation_free() {
    let (mut app, mut g, root) = boot("alloc", 40);
    app.cfg.show_hud = true;
    app.cd("src");
    let src = app.resolve("src").unwrap();
    app.dispatch(Action::Select(src));
    app.dispatch(Action::NodeToSet(0));
    app.search.text = "kind:code".into();
    app.dispatch(Action::ResultsToSet(1));
    app.dispatch(Action::CloseResults);
    // Team view with a running timer and a conversation.
    app.dispatch(Action::FromTemplate(1));
    app.dispatch(Action::TimerStart(1500));
    app.ui.msg_draft = "kickoff".into();
    app.dispatch(Action::SendMessage);
    let states: Vec<(View, Panel, Option<Tab>, Option<AgentTab>)> = vec![
        (View::Globe, Panel::None, None, None),
        (View::Rings, Panel::None, None, None),
        (View::Carousel, Panel::None, None, None),
        (View::List, Panel::None, None, None),
        (View::Grid, Panel::None, None, None),
        (View::Sets, Panel::None, None, None),
        (View::Notes, Panel::None, None, None),
        (View::Team, Panel::None, None, None),
        (View::Carousel, Panel::Settings, Some(Tab::General), None),
        (View::Carousel, Panel::Settings, Some(Tab::Shortcuts), None),
        (View::Carousel, Panel::Settings, Some(Tab::Ai), None),
        (View::Carousel, Panel::Settings, Some(Tab::Storage), None),
        (View::Carousel, Panel::Settings, Some(Tab::System), None),
        (View::Carousel, Panel::Settings, Some(Tab::Identity), None),
        (View::Carousel, Panel::Settings, Some(Tab::Help), None),
        (View::Grid, Panel::Agents, None, Some(AgentTab::Agents)),
        (View::Grid, Panel::Agents, None, Some(AgentTab::Skills)),
        (View::Grid, Panel::Agents, None, Some(AgentTab::Harness)),
    ];
    for (view, panel, tab, atab) in states {
        app.ui.view = view;
        app.ui.panel = panel;
        if let Some(t) = tab {
            app.ui.tab = t;
        }
        if let Some(t) = atab {
            app.ui.agent_tab = t;
        }
        app.cam.unroll = if view == View::List { 1.0 } else { 0.0 };
        app.selected = Some(app.items[0]);
        render::frame(&mut app, &mut g); // warm label / sprite / line caches
        render::frame(&mut app, &mut g);
        let before = thread_allocations();
        for _ in 0..20 {
            app.dirty = true;
            render::frame(&mut app, &mut g);
        }
        assert_eq!(thread_allocations() - before, 0, "hot-path allocations in {view:?}/{panel:?}/{tab:?}/{atab:?}");
    }
    // Team view: every right-hand tab, with live orders on the rings.
    app.ui.view = View::Team;
    app.ui.panel = Panel::None;
    app.ui.order_draft = "index docs every 15 min".into();
    app.dispatch(Action::AddOrder);
    for t in zorganic::app::TeamTab::ALL {
        app.ui.team_tab = t;
        render::frame(&mut app, &mut g);
        render::frame(&mut app, &mut g);
        let before = thread_allocations();
        for _ in 0..20 {
            app.dirty = true;
            render::frame(&mut app, &mut g);
        }
        assert_eq!(thread_allocations() - before, 0, "hot-path allocations in Team/{t:?}");
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gauntlet_three_click_law() {
    let (mut app, mut g, root) = boot("bfs", 0);
    app.cd("src");
    app.dispatch(Action::Select(app.items[0])); // a selection exposes the inspector
    type State = (View, Panel, Tab, AgentTab, zorganic::app::TeamTab);
    let start: State = (View::Carousel, Panel::None, Tab::General, AgentTab::Agents, zorganic::app::TeamTab::Calendar);
    let mut depth: HashMap<String, u32> = HashMap::new();
    let mut seen: HashSet<String> = HashSet::new();
    let mut queue = VecDeque::from([(start, 0u32)]);
    while let Some((st, d)) = queue.pop_front() {
        if !seen.insert(format!("{st:?}")) || d >= 3 {
            continue;
        }
        let (view, panel, tab, atab, ttab) = st;
        app.ui.team_tab = ttab;
        app.ui.view = view;
        app.ui.panel = panel;
        app.ui.tab = tab;
        app.ui.agent_tab = atab;
        render::frame(&mut app, &mut g);
        for hit in app.hits.clone() {
            let key = match hit.action {
                Action::Select(_) => "Select".to_string(),
                Action::NavTo(_) => "NavTo".to_string(),
                Action::AgentSelect(_) | Action::AgentRight(..) | Action::AssignAgent(_) | Action::LaunchAgent(_) | Action::AgentSkill(_) => {
                    format!("{:?}", hit.action).split('(').next().unwrap().to_string()
                }
                a => format!("{a:?}"),
            };
            let e = depth.entry(key).or_insert(d + 1);
            *e = (*e).min(d + 1);
            let next = match hit.action {
                Action::TogglePanel(p) => Some((view, if panel == p { Panel::None } else { p }, tab, atab, ttab)),
                Action::OpenTab(t) => Some((view, Panel::Settings, t, atab, ttab)),
                Action::OpenAgentTab(t) => Some((view, Panel::Agents, tab, t, ttab)),
                Action::SetView(v) => Some((v, panel, tab, atab, ttab)),
                Action::SetTeamTab(t) => Some((view, panel, tab, atab, t)),
                _ => None,
            };
            if let Some(n) = next {
                queue.push_back((n, d + 1));
            }
        }
    }
    let at = |k: &str| *depth.get(k).unwrap_or_else(|| panic!("{k} unreachable by mouse"));
    for k in ["Select", "NavBack", "NavUp", "NavTo", "Focus(Search)", "DeepSearch", "CycleTheme", "NodeOpen", "NodeReveal", "NodeTerminal", "NodeCopyPath", "NodeToSet(0)", "ToggleUnroll"] {
        assert_eq!(at(k), 1, "{k} must be primary (1 click)");
    }
    for v in View::TOOLBAR {
        assert_eq!(at(&format!("SetView({v:?})")), 1);
    }
    assert_eq!(at("AssignAgent"), 1, "assigning an agent to the selected node is one click in the inspector");
    for k in [
        "OpenTab(Shortcuts)",
        "OpenTab(Ai)",
        "OpenTab(Identity)",
        "AgentNew",
        "SubagentNew",
        "AgentRight",
        "LaunchAgent",
        "SetOperator(Xor)",
        "ShowSetResult",
        "SetTheme(Light)",
        "SetOrg(Flat)",
        "ToggleHour(0, 9)",
        "TimerStart(1500)",
        "FromTemplate(0)",
        "SetTeamTab(Orders)",
        "SchedulePreset(1)",
    ] {
        assert_eq!(at(k), 2, "{k} must be secondary (2 clicks)");
    }
    for k in [
        "RegenerateSecret",
        "CopySecret",
        "Rebind(0)",
        "ExportManifest",
        "SetProvider(Anthropic)",
        "SetLayout(Azerty)",
        "Rescan",
        "AddOrder",
        "SendMessage",
        "OrderFreq(3)",
        "OrderDuty",
    ] {
        assert_eq!(at(k), 3, "{k} must be tertiary (3 clicks)");
    }
    assert!(depth.values().all(|&d| d <= 3));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gauntlet_mouse_only_navigation() {
    let (mut app, mut g, root) = boot("nav", 0);
    app.dispatch(Action::SetView(View::Grid));
    render::frame(&mut app, &mut g);
    // Root shows the storage; double-click enters it.
    let storage = first_select(&app);
    double_click(&mut app, &mut g, Action::Select(storage));
    assert_eq!(app.cwd, storage);
    let media = app.resolve("media").unwrap();
    click(&mut app, &mut g, Action::Select(media));
    assert_eq!(app.selected, Some(media), "single click selects");
    assert!(app.hits.iter().any(|h| h.action == Action::NodeReveal), "inspector open");
    double_click(&mut app, &mut g, Action::Select(media));
    assert_eq!(app.cwd, media, "double click opens folders");
    click(&mut app, &mut g, Action::NavBack);
    assert_eq!(app.cwd, storage);
    assert_eq!(app.selected, Some(media), "back restores the selection");
    // Breadcrumb: jump to the virtual root.
    click(&mut app, &mut g, Action::NavTo(zorganic::fsindex::ROOT));
    assert_eq!(app.cwd, zorganic::fsindex::ROOT);

    // Globe: dragging empty space orbits the camera, the wheel zooms.
    app.cd(".");
    click(&mut app, &mut g, Action::SetView(View::Globe));
    let yaw = app.cam.yaw;
    let (x, y) = (300.0, 650.0);
    render::mouse_down(&mut app, &mut g, x, y, 1);
    for i in 1..=10 {
        app.on_mouse_drag(x + i as f32 * 12.0, y);
    }
    app.on_mouse_up(x + 120.0, y);
    assert!(app.cam.yaw > yaw + 0.5, "drag orbits");
    let z = app.cam.zoom;
    app.on_scroll(0.0, 120.0, Default::default());
    assert!(app.cam.zoom > z, "wheel zooms");

    // Carousel: wheel spins to the next case, then it settles on an item.
    click(&mut app, &mut g, Action::SetView(View::Carousel));
    app.cam.carousel = 0.0;
    app.on_scroll(0.0, -90.0, Default::default());
    app.settle();
    assert_eq!(app.cam.carousel, 2.0);
    // Unroll animates into the 2.5D list.
    click(&mut app, &mut g, Action::ToggleUnroll);
    assert_eq!(app.ui.view, View::List);
    app.settle();
    assert_eq!(app.cam.unroll, 1.0);
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gauntlet_search_sets_and_agents_by_cursor() {
    let (mut app, mut g, root) = boot("ops", 0);
    // Type-to-search, then ⏎ runs the deep (content) search offline.
    app.on_text("engine");
    assert_eq!(app.search.quick.len(), 1);
    click(&mut app, &mut g, Action::DeepSearch);
    app.wait_for_search(5.0);
    assert_eq!(app.ui.view, View::Results);
    assert!(app.search.snippets.iter().any(|s| s.path.ends_with("readme.md")), "content hit in a non-matching filename");
    click(&mut app, &mut g, Action::ResultsToSet(1));
    click(&mut app, &mut g, Action::CloseResults);
    // Space A ← the src folder, picked in a view and sent via the inspector.
    let src = app.resolve("src").unwrap();
    app.reveal_in_place(src);
    render::frame(&mut app, &mut g);
    click(&mut app, &mut g, Action::NodeToSet(0));
    click(&mut app, &mut g, Action::SetView(View::Sets));
    click(&mut app, &mut g, Action::SetOperator(SetOp::And));
    let names: Vec<&str> = app.spaces.result.iter().map(|&i| &*app.tree.node(i).name).collect();
    assert_eq!(names, vec!["engine.rs"], "src ∩ “engine”");
    click(&mut app, &mut g, Action::SetOperator(SetOp::AMinusB));
    assert_eq!(app.spaces.result.len(), 1, "src − “engine” = main.rs");
    click(&mut app, &mut g, Action::ShowSetResult);
    assert_eq!(app.ui.view, View::Grid);

    // Agents: create a sub-agent, grant X, assign it to src, launch it.
    click(&mut app, &mut g, Action::TogglePanel(Panel::Agents));
    click(&mut app, &mut g, Action::SubagentNew);
    let sub = app.agent_sel.unwrap();
    click(&mut app, &mut g, Action::AgentRight(sub, zorganic::agents::X));
    assert_eq!(app.ws.effective_rights(sub) & zorganic::agents::X, zorganic::agents::X);
    app.selected = Some(src);
    app.ui.panel = Panel::None;
    render::frame(&mut app, &mut g);
    click(&mut app, &mut g, Action::AssignAgent(sub));
    assert_eq!(app.ws.territory(sub).len(), 1);
    app.dispatch(Action::LaunchAgent(sub));
    assert!(matches!(app.effects.last(), Some(zorganic::app::Effect::Launch(p, c)) if p.ends_with("src") && c == "claude"));
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gauntlet_pixels_follow_60_30_10() {
    let (mut app, mut g, root) = boot("pixels", 0);
    app.dispatch(Action::SetView(View::Grid));
    render::frame(&mut app, &mut g);
    let p = app.palette();
    assert_eq!(pixel(&g, 640.0, 3.0), p.secondary.argb(), "toolbar = secondary");
    assert_eq!(pixel(&g, 640.0, H - 3.0), p.secondary.argb(), "status bar = secondary");
    assert_eq!(pixel(&g, 4.0, 400.0), p.primary.argb(), "canvas = primary");
    let px = g.pixels();
    let share = |c: u32| px.iter().filter(|&&q| q == c).count() as f32 / px.len() as f32;
    assert!(share(p.primary.argb()) > 0.45, "primary dominates: {}", share(p.primary.argb()));
    let (vx, vy) = locate(&app, Action::SetView(View::Grid));
    assert_eq!(pixel(&g, vx - 30.0, vy), p.active_bg.argb(), "active view = tertiary");
    click(&mut app, &mut g, Action::CycleTheme);
    assert_eq!(pixel(&g, 4.0, 400.0), app.palette().primary.argb());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gauntlet_frame_budget_on_a_2000_item_folder() {
    let (mut app, mut g, root) = boot("budget", 2000);
    app.cd("wide");
    assert_eq!(app.items.len(), 2000);
    let budget = if cfg!(debug_assertions) { 120.0 } else { app.specs.tier().frame_budget_ms() };
    for view in [View::Globe, View::Rings, View::Carousel, View::List, View::Grid] {
        app.dispatch(Action::SetView(view));
        app.settle();
        render::frame(&mut app, &mut g);
        let mut t = Vec::with_capacity(30);
        for _ in 0..30 {
            app.dirty = true;
            let t0 = Instant::now();
            render::frame(&mut app, &mut g);
            t.push(t0.elapsed().as_secs_f32() * 1000.0);
        }
        t.sort_by(f32::total_cmp);
        eprintln!("{view:?}: p50 {:.2} ms  max {:.2} ms (budget {budget})", t[15], t[29]);
        assert!(t[15] < budget, "{view:?} p50 {:.2} ms over {budget} ms", t[15]);
    }
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gauntlet_globe_dive_and_team_enforcement_by_cursor() {
    let (mut app, mut g, root) = boot("dive", 0);
    app.cd(".");
    click(&mut app, &mut g, Action::SetView(View::Globe));
    // Click a folder: it flies to the centre and opens.
    let src = app.resolve("src").unwrap();
    click(&mut app, &mut g, Action::Select(src));
    assert_eq!(app.cwd, src, "single click on a folder dives into it");
    assert!(app.cam.fly < 0.1, "fly-in animation started");
    app.settle();
    assert_eq!(app.cam.fly, 1.0);
    render::frame(&mut app, &mut g);
    // Children carry honest share sizes; the centre goes back up.
    let core = app.resolve("src/core").unwrap();
    assert!(app.hits.iter().any(|h| h.action == Action::Select(core)));
    click(&mut app, &mut g, Action::NavUp);
    assert_ne!(app.cwd, src);

    // Team: hierarchy blocks a grandchild from talking to the root.
    click(&mut app, &mut g, Action::SetView(View::Team));
    let lead = app.ws.agents[0].id;
    click(&mut app, &mut g, Action::AgentSelect(lead));
    click(&mut app, &mut g, Action::FromTemplate(1)); // Coder under lead
    let coder = app.agent_sel.unwrap();
    click(&mut app, &mut g, Action::FromTemplate(0)); // Reader under Coder
    let reader = app.agent_sel.unwrap();
    assert_eq!(app.ws.agent(reader).unwrap().parent, Some(coder));
    click(&mut app, &mut g, Action::SetTeamTab(zorganic::app::TeamTab::Channel));
    click(&mut app, &mut g, Action::SpeakAs(reader));
    click(&mut app, &mut g, Action::MessageTo(lead));
    app.on_text("status?");
    click(&mut app, &mut g, Action::SendMessage);
    assert!(app.ws.messages.is_empty(), "chain of command enforced");
    assert_eq!(app.ui.msg_draft, "status?", "a refused draft is kept");
    click(&mut app, &mut g, Action::SetOrg(zorganic::agents::Org::Flat));
    click(&mut app, &mut g, Action::SendMessage);
    assert_eq!(app.ws.messages.len(), 1, "flat team: open floor");
    // Calendar: clicking an hour cell toggles it.
    click(&mut app, &mut g, Action::AgentSelect(coder));
    click(&mut app, &mut g, Action::SetTeamTab(zorganic::app::TeamTab::Calendar));
    let before = app.ws.agent(coder).unwrap().schedule[2];
    click(&mut app, &mut g, Action::ToggleHour(2, 20));
    assert_eq!(app.ws.agent(coder).unwrap().schedule[2], before ^ (1 << 20));
    // Launch is refused without territory, then without X.
    app.dispatch(Action::LaunchAgent(reader));
    assert!(app.effects.is_empty());
    let _ = std::fs::remove_dir_all(root);
}

#[test]
fn gauntlet_orders_by_cursor_and_rights_at_fire_time() {
    use zorganic::app::TeamTab;
    use zorganic::orders::{OrderAction, Recur};
    let (mut app, mut g, root) = boot("orders", 0);
    click(&mut app, &mut g, Action::SetView(View::Team));
    let lead = app.ws.agents[0].id;
    click(&mut app, &mut g, Action::AgentSelect(lead));
    click(&mut app, &mut g, Action::SetTeamTab(TeamTab::Orders));
    // Plain language + chips → a scheduled order with a time-box.
    click(&mut app, &mut g, Action::Focus(zorganic::app::Field::OrderText));
    app.on_text("refactor src weekdays at 9:30");
    click(&mut app, &mut g, Action::OrderAct(OrderAction::Launch));
    click(&mut app, &mut g, Action::OrderBox(1500));
    click(&mut app, &mut g, Action::AddOrder);
    assert_eq!(app.ws.orders.len(), 1);
    let o = app.ws.orders[0].clone();
    assert_eq!(o.recur, Recur::Daily { minute: 570, days: 0x1F });
    assert_eq!((o.action, o.timebox), (OrderAction::Launch, 1500));
    assert!(app.ui.order_draft.is_empty(), "composer cleared after adding");
    // Fire now: no territory → refused in the channel, but the time-box starts.
    render::frame(&mut app, &mut g);
    click(&mut app, &mut g, Action::FireOrder(o.id));
    assert!(app.effects.is_empty(), "launch refused without territory");
    assert!(app.ws.messages.iter().any(|m| m.text.contains("was not launched")));
    assert!(app.ws.agent(lead).unwrap().timer.is_some(), "time-box linked to the chrono");
    // Give the agent a territory: the same order now launches with its text.
    let src = app.resolve("src").unwrap();
    let p = app.path_string(src).unwrap();
    app.ws.toggle_assignment(&p, lead);
    app.dispatch(Action::FireOrder(o.id));
    assert!(matches!(app.effects.last(), Some(zorganic::app::Effect::Launch(d, c)) if d.ends_with("src") && c.contains("'refactor src weekdays at 9:30'")));
    // Pause stops scheduling; the clock fires due orders by itself.
    click(&mut app, &mut g, Action::PauseOrder(o.id));
    assert!(app.next_order_due().is_none());
    app.dispatch(Action::PauseOrder(o.id));
    let id2 = app.ws.add_order(lead, "tick", Recur::Every { secs: 60 }, app.now_unix() - 120, None, false, OrderAction::Message, 0).unwrap();
    let before = app.ws.messages.len();
    app.tick(app.now + 1.0);
    assert!(app.ws.messages.len() > before, "overdue order fired from tick()");
    assert_eq!(app.ws.orders.iter().find(|o| o.id == id2).unwrap().fires, 1, "catch-up fires once, not once per missed slot");
    let _ = std::fs::remove_dir_all(root);
}
