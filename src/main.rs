mod boot;
mod cards;
mod chat;
mod bridge;
mod commit;
mod config;
mod cursor;
mod deck;
mod edit;
mod files;
mod editor;
mod icon;
mod inhibit;
mod kb;
mod lint;
mod graph;
mod keys;
mod math;
mod pdf;
mod render;
mod review;
mod rich;
mod sync;
mod theme;
mod tex;
mod typing;

use config::Config;
use eframe::egui::{self, Align2, Color32, CursorIcon, FontFamily, FontId, Pos2, Rect, RichText, Sense, Vec2};
use egui::viewport::ResizeDirection;
use kb::{DbCandidate, Kb};
use std::collections::HashSet;
use std::path::PathBuf;
use std::sync::mpsc;
use theme::*;

fn main() -> eframe::Result {
    // launched from the app grid there's no terminal: keep crash reports on disk
    let default_hook = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let p = kb::home().join(".local/state/m3m0/crash.log");
        if let Some(d) = p.parent() {
            let _ = std::fs::create_dir_all(d);
        }
        let t = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
        let bt = std::backtrace::Backtrace::force_capture();
        let entry = format!("--- {t} {}\n{info}\n{bt}\n", env!("CARGO_PKG_VERSION"));
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&p) {
            let _ = f.write_all(entry.as_bytes());
        }
        default_hook(info);
    }));
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).map(String::as_str) == Some("commit-test") {
        std::process::exit(commit_test(args.iter().any(|a| a == "--keep")));
    }
    if args.get(1).map(String::as_str) == Some("hide-remnote") {
        std::process::exit(!bridge::minimise_remnote(std::time::Duration::from_secs(60)) as i32);
    }
    if args.get(1).map(String::as_str) == Some("start-remnote") {
        // RemNote in the invisible compositor (the plugin needs m3m0 serving first)
        if let Err(e) = bridge::launch_remnote() {
            eprintln!("{e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if args.get(1).map(String::as_str) == Some("apply") {
        std::process::exit(apply_file(args.get(2).map(String::as_str).unwrap_or_default()));
    }
    if args.get(1).map(String::as_str) == Some("pairs") {
        std::process::exit(pairs_dump());
    }
    if args.get(1).map(String::as_str) == Some("sync") {
        std::process::exit(sync::run(&args[2..]));
    }
    if args.get(1).map(String::as_str) == Some("roundtrip") {
        std::process::exit(roundtrip());
    }
    if args.get(1).map(String::as_str) == Some("bridge-test") {
        if let Err(e) = bridge::test(&args[2..]) {
            eprintln!("bridge-test: {e}");
            std::process::exit(1);
        }
        return Ok(());
    }
    if std::env::args().any(|a| a == "--install") {
        if let Err(e) = icon::install() {
            eprintln!("install failed: {e}");
        }
        return Ok(());
    }
    // previews (M3M0_SHOTS): a fixed laptop-sized window (scripts/preview.sh runs
    // it in a headless gnome-shell)
    let preview = std::env::var("M3M0_SHOTS").is_ok();
    let mut vp = egui::ViewportBuilder::default()
        .with_title("m3m0")
        .with_app_id("m3m0")
        .with_decorations(false) // our own rice titlebar instead of the toolkit's
        .with_inner_size([1280.0, 820.0])
        .with_min_inner_size([520.0, 360.0])
        .with_maximized(!preview)
        .with_icon(std::sync::Arc::new(egui::IconData { rgba: icon::rgba(256), width: 256, height: 256 }));
    if preview {
        vp = vp.with_inner_size([1706.0, 1066.0]);
    }
    let opts = eframe::NativeOptions {
        viewport: vp,
        ..Default::default()
    };
    eframe::run_native("m3m0", opts, Box::new(|cc| Ok(Box::new(App::new(cc)))))
}

// --- sizes (points, before zoom) ---------------------------------------------
const BAR_H: f32 = 34.0;
const STATUS_H: f32 = 24.0;
const TREE_TEXT: f32 = 14.5;
const NOTE_TEXT: f32 = 15.0;
/// the page title banner
const TITLE_TEXT: f32 = 30.0;
const HEADINGS: [f32; 5] = [21.0, 18.5, 17.0, 16.0, 15.5];
/// Max width of the note column, so lines stay readable on wide windows.
const MEASURE: f32 = 860.0;
const SIDEBAR_MIN: f32 = 120.0;
const SIDEBAR_MAX: f32 = 480.0;
const BAR_LOGO: (Pos2, f32) = (Pos2::new(14.0, 10.0), 2.8);
const HALF_PAGE: usize = 12;

struct Loaded {
    kb: Kb,
    mods: Vec<String>,
    /// (staged version, staged count, extra modules) `mods` was worked out for
    mods_ver: Option<(u64, usize, usize)>,
    db: PathBuf,
    log: Vec<(bool, String)>,
}

#[derive(PartialEq, Clone, Copy)]
enum Focus {
    Tree,
    Notes,
    Pdf,
    Chat,
}

enum Overlay {
    None,
    Help { scroll: usize, tab: usize },
    /// ctrl-t: jump to any week or rem by name
    Find { q: String, items: Vec<(String, String)>, cur: usize, for_q: Option<String> },
    Db { list: Vec<DbCandidate>, cur: usize },
    Cmd(String),
    /// staged changes; enter commits
    /// `quit`: opened by :wq, so enter commits and then quits
    Diff { scroll: usize, quit: bool },
    Log { entries: Vec<commit::Entry>, cur: usize },
    Link(cards::LinkPick),
    /// list of the week's files (o in the files pane, :pdf); `q`: the fuzzy
    /// filter (`/` or `i`), `typing` while it takes keys. `cur` indexes the filtered list.
    Pdfs { cur: usize, q: String, typing: bool },
    /// gb: rems referencing the cursor bullet, then the page
    /// (id, text, page name, references the page rather than the bullet)
    Back { items: Vec<(String, String, String, bool)>, cur: usize, what: String },
    /// a name typed in the status line: new week / module, rename
    Prompt { what: Prompt, text: String, caret: usize },
}

/// What a name prompt is for.
#[derive(Clone)]
enum Prompt {
    /// tree o: a week under this module, at this position
    NewWeek { module: String, pos: usize },
    /// tree O / :module
    NewModule,
    /// tree r: rename this week or module
    Rename(String),
}

impl Prompt {
    fn label(&self) -> &'static str {
        match self {
            Prompt::NewWeek { .. } => "new week",
            Prompt::NewModule => "new module",
            Prompt::Rename(_) => "rename",
        }
    }
}

/// Actions that need the loaded data, queued during key handling (when the
/// data is borrowed out) and run right after.
enum Deferred {
    Revert(Vec<edit::Op>),
    Link(String, usize),
    Commit,
    Search(isize),
    Goto(String),
    Review(Option<String>),
    Stage(String),
    Prompt(Prompt, String),
    /// files pane `i`: markdown lines into the notes below the cursor bullet
    InsertMd(String),
    /// `:wl`: Claude proofreads the staged rems
    Lint,
}

#[derive(Clone, Copy, Debug)]
enum K {
    Ch(char),
    Ctrl(char),
    Alt(char),
    ShiftTab,
    Enter,
    Esc,
    Tab,
    Back,
    Up,
    Down,
    Left,
    Right,
}

struct App {
    boot: boot::Boot,
    rx: mpsc::Receiver<Result<Loaded, String>>,
    data: Option<Result<Loaded, String>>,
    cfg: Config,
    saved: Config,
    focus: Focus,
    open_mods: HashSet<String>,
    tree_cur: usize,
    week: Option<String>,
    note_cur: usize,
    folded: HashSet<String>,
    pending: String,
    overlay: Overlay,
    scroll_tree: bool,
    scroll_notes: bool,
    msg: Option<String>,
    reloaded: bool,
    replayed: bool,
    math: math::Math,
    /// vim jumplist for gd / ctrl-o: (page, cursor)
    jumps: Vec<(String, usize)>,
    changes: edit::Changes,
    editing: Option<editor::Editing>,
    bridge: bridge::Bridge,
    committing: Option<mpsc::Receiver<(commit::Outcome, Vec<edit::Op>)>>,
    /// `:wl` running: Claude's fixes, and each rem's text as sent (with its refs / clozes)
    linting: Option<(mpsc::Receiver<Result<Vec<lint::Fix>, String>>, std::collections::HashMap<String, rich::Side>)>,
    pdfs: pdf::Pdfs,
    graph: Option<graph::Graph>,
    view_graph: bool,
    cards: Option<cards::CardsView>,
    graph_anchor: Option<usize>,
    deferred: Vec<Deferred>,
    chat: chat::Chat,
    review: Option<review::Review>,
    quit_after_commit: bool,
    quit_now: bool,
    replay_chunk: usize,
    replay_at: f64,
    last_search: Option<String>,
    links: std::collections::HashMap<String, String>,
    /// staged ops as last written to disk (edit::Staged) and for which db;
    /// None until restored (once, on the first load)
    staged_disk: Option<(PathBuf, Option<u64>)>,
    /// y / d register (bullets or text)
    reg: Option<editor::Reg>,
    /// V over bullets: the anchor bullet
    visual: Option<String>,
    /// notes cursor column kept across j / k (vim's sticky column)
    want_col: usize,
    /// text to put on the system clipboard this frame (y in the files pane)
    clipboard: Option<String>,
    last_change: Option<editor::Repeat>,
    /// the bullet being typed came from o (false) / O (true), for `.`
    insert_from: Option<bool>,
    /// due cards per week for the sidebar, and when they were counted
    due: (f64, std::collections::HashMap<String, usize>),
    /// cards graded this session (the snapshot doesn't know yet)
    graded: HashSet<String>,
    /// GNOME logout inhibitor, held while anything is uncommitted
    inhibit: inhibit::Inhibit,
    /// grades still in flight after leaving review
    grading: Vec<mpsc::Receiver<(String, Result<serde_json::Value, String>)>>,
    /// the open week's module when it has no uni-git folder: week files, claude
    /// cards and chat are hidden. Worked out for (week, module name) `uni_for`.
    no_uni: Option<String>,
    uni_for: Option<(String, String)>,
    /// the notes cursor is on the page title (the banner above the bullets)
    on_title: bool,
    /// a page just opened: put the cursor back where it was last time
    restore_place: bool,
    /// zz / zt / zb: where the next notes scroll puts the cursor bullet
    scroll_align: Option<egui::Align>,
    /// a bullet (or the title) was clicked this frame: insert mode follows it
    row_clicked: bool,
    /// RemNote's db as last seen (mtime of the db and its -wal), when it was
    /// checked, whether it changed since the snapshot, and a fresh load in flight
    db_seen: Option<std::time::SystemTime>,
    db_checked: f64,
    db_stale: bool,
    refresh: Option<mpsc::Receiver<Result<Loaded, String>>>,
    /// titlebar flair: the red sweep after a commit, the logo glitch (commit,
    /// reload, remnote connecting), and the last bridge state seen
    swept: Option<std::time::Instant>,
    glitch: Option<std::time::Instant>,
    was_online: bool,
    /// bullets flashing red (a yank, where a search / jump landed, an undo)
    flash: Option<(HashSet<String>, std::time::Instant)>,
    /// notes rows as drawn last frame (rem id -> screen rect), for the dd dissolve
    row_rects: std::collections::HashMap<String, Rect>,
    /// deleted rows breaking into dots: (rect, start, seed)
    dust: Vec<(Rect, std::time::Instant, u32)>,
    /// a page just opened slides in: (start, from below = 1 / above = -1)
    slide: Option<(std::time::Instant, f32)>,
    /// titlebar crumbs typing out: (page id, start)
    crumbs: (String, f64),
    /// screen rects of the panes drawn this frame: tree, notes, pdf, chat
    panes: [Option<Rect>; 4],
}

fn load(db: Option<PathBuf>) -> Result<Loaded, String> {
    let db = db.ok_or("no RemNote database found under ~/remnote (try :db)")?;
    let kb = Kb::load(&db)?;
    let mods = kb.modules(&Config::load().modules);
    let files = walk(&kb::home().join("uni-git"));
    let pdfs = files.iter().filter(|p| p.extension().is_some_and(|e| e == "pdf")).count();
    let decks = files.iter().filter(|p| p.to_string_lossy().ends_with("-flashcards.md")).count();
    let names: Vec<String> = mods.iter().map(|m| kb.name(m).to_lowercase()).collect();
    let log = vec![
        (true, format!("snapshot remnote.db  {:.1} MB", kb.db_bytes as f64 / 1e6)),
        (true, format!("{} rems · {} cards", kb.q.len(), kb.cards)),
        (true, format!("modules  {}", names.join(" "))),
        (true, format!("uni-git  {pdfs} pdfs · {decks} claude decks")),
        (false, "sync bridge  offline (phase 0)".to_owned()),
    ];
    Ok(Loaded { kb, mods, mods_ver: None, db, log })
}

fn walk(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out = vec![];
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let p = e.path();
        if p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.')) {
            continue;
        }
        if p.is_dir() {
            out.extend(walk(&p));
        } else {
            out.push(p);
        }
    }
    out
}

fn bold() -> FontFamily {
    FontFamily::Name("bold".into())
}

/// Rows of the sidebar: (rem id, is_module).
fn tree_rows(d: &Loaded, open: &HashSet<String>) -> Vec<(String, bool)> {
    let mut v = vec![];
    for m in d.mods.iter().filter(|m| d.kb.q.contains_key(*m)) {
        v.push((m.clone(), true));
        if open.contains(m) {
            for w in d.kb.children(Some(m)) {
                if d.kb.is_week(w) {
                    v.push((w.clone(), false));
                }
            }
        }
    }
    v
}

/// Visible rows of the note pane: (rem id, depth), skipping folded subtrees and blank spacers.
fn note_rows(kb: &Kb, week: &str, folded: &HashSet<String>) -> Vec<(String, usize)> {
    fn go(kb: &Kb, id: &str, depth: usize, folded: &HashSet<String>, out: &mut Vec<(String, usize)>) {
        for k in kb.children(Some(id)) {
            let kids = kb.children(Some(k));
            // hide blank spacer rems, but never ones made in this session (being typed)
            if kids.is_empty() && !k.starts_with("tmp-") && kb.line(k).trim().is_empty() {
                continue;
            }
            out.push((k.clone(), depth));
            if !folded.contains(k) {
                go(kb, k, depth + 1, folded, out);
            }
        }
    }
    let mut out = vec![];
    go(kb, week, 0, folded, &mut out);
    out
}

impl App {
    fn new(cc: &eframe::CreationContext) -> App {
        theme::install(&cc.egui_ctx);
        // previews never touch the real config
        let preview = std::env::var("M3M0_SHOTS").is_ok();
        let cfg = if preview { Config { zoom: Some(1.15), ..Config::default() } } else { Config::load() };
        if let Some(z) = cfg.zoom {
            cc.egui_ctx.set_zoom_factor(z);
        }
        let rx = Self::spawn_load(&cc.egui_ctx, kb::resolve_db(cfg.db.as_deref()));
        let rc = cc.egui_ctx.clone();
        let bridge = bridge::Bridge::start(move || rc.request_repaint());
        let rc2 = cc.egui_ctx.clone();
        let pdfs = pdf::Pdfs::new(move || rc2.request_repaint());
        App {
            boot: boot::Boot::new(),
            rx,
            data: None,
            saved: cfg.clone(),
            cfg,
            focus: Focus::Tree,
            open_mods: HashSet::new(),
            tree_cur: 0,
            week: None,
            note_cur: 0,
            folded: HashSet::new(),
            pending: String::new(),
            overlay: Overlay::None,
            scroll_tree: false,
            scroll_notes: false,
            msg: None,
            reloaded: false,
            replayed: false,
            math: math::Math::default(),
            jumps: vec![],
            changes: edit::Changes::default(),
            editing: None,
            want_col: 0,
            clipboard: None,
            bridge,
            committing: None,
            linting: None,
            pdfs,
            graph: None,
            view_graph: false,
            cards: None,
            graph_anchor: None,
            deferred: vec![],
            chat: chat::Chat::default(),
            review: None,
            quit_after_commit: false,
            quit_now: false,
            replay_chunk: 0,
            replay_at: 0.0,
            last_search: None,
            links: deck::load_links(),
            staged_disk: None,
            reg: None,
            visual: None,
            last_change: None,
            insert_from: None,
            due: (f64::NEG_INFINITY, Default::default()),
            graded: HashSet::new(),
            grading: vec![],
            no_uni: None,
            uni_for: None,
            on_title: false,
            restore_place: false,
            scroll_align: None,
            row_clicked: false,
            db_seen: None,
            db_checked: 0.0,
            db_stale: false,
            refresh: None,
            swept: None,
            glitch: None,
            was_online: false,
            flash: None,
            row_rects: Default::default(),
            dust: vec![],
            slide: None,
            crumbs: (String::new(), 0.0),
            panes: [None; 4],
            inhibit: inhibit::Inhibit::default(),
        }
    }

    fn spawn_load(ctx: &egui::Context, db: Option<PathBuf>) -> mpsc::Receiver<Result<Loaded, String>> {
        let (tx, rx) = mpsc::channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(load(db));
            ctx.request_repaint();
        });
        rx
    }

    /// The module of tree row `self.tree_cur` (the row itself, or the module above a week).
    fn tree_module(&self, trows: &[(String, bool)]) -> Option<String> {
        let (id, is_mod) = trows.get(self.tree_cur)?.clone();
        if is_mod {
            return Some(id);
        }
        trows[..self.tree_cur].iter().rposition(|r| r.1).map(|p| trows[p].0.clone())
    }

    /// Tree `o`: prompt for the next "Week N - title" after the module's last
    /// week (number and title from uni-git/<module>/data/module.json when there
    /// is one, reading weeks skipped; editable), then stage it as a RemNote document.
    fn new_week(&mut self, d: &Loaded, trows: &[(String, bool)]) {
        if self.committing.is_some() {
            self.msg = Some("committing… try again when it's done".into());
            return;
        }
        let Some(m) = self.tree_module(trows) else { return };
        let kids = d.kb.children(Some(&m)).to_vec();
        let last = kids.iter().filter_map(|k| pdf::week_number(&d.kb.name(k))).max().unwrap_or(0);
        let pos = kids.iter().rposition(|k| d.kb.is_week(k)).map_or(kids.len(), |i| i + 1);
        // uni-git/<module>/data/module.json: skip reading weeks, take the title
        let mjson = pdf::uni_dir().join(d.kb.name(&m).to_lowercase()).join("data/module.json");
        let weeks: Vec<serde_json::Value> = std::fs::read_to_string(&mjson)
            .ok()
            .and_then(|t| serde_json::from_str::<serde_json::Value>(&t).ok())
            .and_then(|v| v.get("weeks").and_then(|w| w.as_array()).cloned())
            .unwrap_or_default();
        let entry = |n: u32| weeks.iter().find(|w| w.get("week").and_then(|x| x.as_u64()) == Some(n as u64));
        let mut next = last + 1;
        while entry(next).is_some_and(|w| w.get("reading_week").and_then(|x| x.as_bool()) == Some(true)) {
            next += 1;
        }
        let text = match entry(next).and_then(|w| w.get("title")).and_then(|t| t.as_str()) {
            Some(t) => format!("Week {next} - {t}"),
            None => format!("Week {next} - "),
        };
        self.prompt(Prompt::NewWeek { module: m, pos }, text);
    }

    /// Hide the uni-git panes for a module without a uni-git folder (looked up
    /// again when the week or the module's name changes).
    fn refresh_uni(&mut self, d: &Loaded) {
        let m = self.week.as_ref().and_then(|w| d.kb.module_of(w)).filter(|m| d.mods.contains(m));
        let key = self.week.clone().zip(m.map(|m| d.kb.name(&m)));
        if self.uni_for == key {
            return;
        }
        self.no_uni = key.as_ref().map(|k| k.1.clone()).filter(|n| !pdf::uni_dir().join(n.to_lowercase()).is_dir());
        self.uni_for = key;
        if self.no_uni.is_some() {
            if matches!(self.focus, Focus::Pdf | Focus::Chat) {
                self.focus = Focus::Notes;
            }
            self.cards = None;
        }
    }

    /// The uni-git panes are hidden here: say so (true = the key is used up).
    fn no_uni_says(&mut self) -> bool {
        match &self.no_uni {
            Some(m) => {
                self.msg = Some(format!("{m} has no uni-git folder, so no week files, claude cards or chat"));
                true
            }
            None => false,
        }
    }

    fn prompt(&mut self, what: Prompt, text: String) {
        let caret = text.chars().count();
        self.overlay = Overlay::Prompt { what, text, caret };
    }

    /// Enter in a name prompt. Err = what's wrong with the name (the prompt stays open).
    fn prompt_done(&mut self, d: &mut Loaded, what: &Prompt, text: &str) -> Result<(), String> {
        let text = text.trim();
        if self.committing.is_some() {
            return Err("committing… try again when it's done".into());
        }
        match what {
            Prompt::NewWeek { module, pos } => {
                // "Week 4 - " left untitled: just "Week 4"
                let text = text.trim_end_matches(" -").trim_end();
                week_name_problem(&d.kb, module, text, None).map_or(Ok(()), Err)?;
                let wid = self.changes.tmp_id();
                let line = edit::LineJson { kind: "plain".into(), front: serde_json::json!([text]), back: serde_json::json!([]), doc: true, list: None };
                self.changes.apply(&mut d.kb, edit::Op::Create { id: wid.clone(), parent: module.clone(), pos: *pos, line });
                self.open_mods.insert(module.clone());
                self.tree_cur = tree_rows(d, &self.open_mods).iter().position(|r| r.0 == wid).unwrap_or(self.tree_cur);
                self.scroll_tree = true;
                self.open_week(wid);
                self.msg = Some(format!("staged {text} · l / tab to the notes, o to start writing · :w to commit"));
            }
            Prompt::NewModule => {
                module_name_problem(d, text, None).map_or(Ok(()), Err)?;
                let top = d.kb.children(None);
                let pos = top.iter().rposition(|t| d.mods.contains(t)).map_or(top.len(), |i| i + 1);
                let id = self.changes.tmp_id();
                let line = edit::LineJson { kind: "plain".into(), front: serde_json::json!([text]), back: serde_json::json!([]), doc: true, list: None };
                self.changes.apply(&mut d.kb, edit::Op::Create { id: id.clone(), parent: String::new(), pos, line });
                self.cfg.modules.push(id.clone());
                d.mods = d.kb.modules(&self.cfg.modules);
                self.focus = Focus::Tree;
                self.tree_cur = tree_rows(d, &self.open_mods).iter().position(|r| r.0 == id).unwrap_or(self.tree_cur);
                self.scroll_tree = true;
                self.msg = Some(format!("staged module {text} · o for its first week · :w to commit"));
            }
            Prompt::Rename(id) => {
                if !d.kb.q.contains_key(id) {
                    return Ok(());
                }
                if d.kb.name(id) == text {
                    return Ok(());
                }
                rename_problem(d, id, text).map_or(Ok(()), Err)?;
                let before = edit::LineJson::of(&d.kb.line_of(id));
                let after = edit::LineJson { front: serde_json::json!([text]), ..before.clone() };
                self.changes.apply(&mut d.kb, edit::Op::Update { id: id.clone(), before, after });
                self.msg = Some(format!("renamed to {text} · u undoes · :w to commit"));
            }
        }
        Ok(())
    }

    fn open_week(&mut self, w: String) {
        if self.week.as_ref() != Some(&w) {
            self.week = Some(w);
            self.note_cur = 0;
            self.on_title = false;
            self.scroll_notes = true;
            self.restore_place = true;
            self.slide = Some((std::time::Instant::now(), 1.0));
        }
        self.focus = Focus::Notes;
    }

    /// The pane with the keys gets a 1px red line on the edges it shares with
    /// other panes.
    fn focus_edge(&self, ctx: &egui::Context) {
        let i = match self.focus {
            Focus::Tree => 0,
            Focus::Notes => 1,
            Focus::Pdf => 2,
            Focus::Chat => 3,
        };
        let Some(r) = self.panes[i] else { return };
        let screen = ctx.screen_rect();
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("focus-edge")));
        if r.left() > screen.left() + 1.0 {
            p.rect_filled(Rect::from_min_size(r.left_top() - Vec2::new(1.0, 0.0), Vec2::new(1.0, r.height())), 0.0, RED);
        }
        if r.right() < screen.right() - 1.0 {
            p.rect_filled(Rect::from_min_size(Pos2::new(r.right(), r.top()), Vec2::new(1.0, r.height())), 0.0, RED);
        }
    }

    /// Deleted rows breaking up: their area turns into red / white dots that
    /// drift and fade (~0.4 s).
    fn paint_dust(&mut self, ctx: &egui::Context) {
        self.dust.retain(|d| d.1.elapsed().as_secs_f32() < 0.42);
        if self.dust.is_empty() {
            return;
        }
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Foreground, egui::Id::new("dust")));
        let hash = |a: u32, b: u32| {
            let mut x = a.wrapping_mul(0x9E37_79B9) ^ b.wrapping_mul(0x85EB_CA6B);
            x ^= x >> 15;
            x = x.wrapping_mul(0x2C1B_3C6D);
            x ^= x >> 12;
            (x & 0xffff) as f32 / 65535.0
        };
        for (rect, t0, seed) in &self.dust {
            let k = t0.elapsed().as_secs_f32() / 0.42;
            let pitch = 5.0;
            let (cols, rows) = ((rect.width() / pitch) as u32, (rect.height() / pitch) as u32);
            for cy in 0..rows {
                for cx in 0..cols {
                    let i = cy * cols + cx;
                    let h = hash(i, *seed);
                    if h > 0.3 {
                        continue;
                    }
                    let (vx, vy) = (hash(i, seed ^ 1) - 0.5, hash(i, seed ^ 2) - 0.75);
                    let at = rect.min + Vec2::new(cx as f32 * pitch + vx * 60.0 * k, cy as f32 * pitch + vy * 50.0 * k);
                    let col = if h < 0.08 { FG_BRIGHT } else { RED };
                    p.rect_filled(Rect::from_min_size(at, Vec2::splat(2.6 * (1.0 - k * 0.5))), 0.0, col.gamma_multiply(1.0 - k));
                }
            }
        }
        ctx.request_repaint();
    }

    /// Flash these bullets red for a moment.
    fn flash_rows(&mut self, ids: impl IntoIterator<Item = String>) {
        self.flash = Some((ids.into_iter().collect(), std::time::Instant::now()));
    }

    /// The rows of rem `id` and everything under it, as drawn last frame:
    /// they break into red dots (dd, d in V).
    fn dissolve(&mut self, kb: &Kb, id: &str) {
        let now = std::time::Instant::now();
        for (i, r) in edit::subtree(kb, id).iter().enumerate() {
            if let Some(rect) = self.row_rects.get(r) {
                self.dust.push((*rect, now, (i as u32).wrapping_mul(2654435761) ^ rect.top() as u32));
            }
        }
    }

    /// RemNote changed its db (a phone edit synced, our own commit landed):
    /// re-snapshot in the background and swap it in, keeping the page and the
    /// cursor. Only while nothing is staged or being typed; otherwise it waits.
    fn watch_db(&mut self, ctx: &egui::Context) {
        // previews only watch a db they were pointed at (a scratch copy)
        if std::env::var("M3M0_SHOTS").is_ok() && std::env::var("M3M0_DB").is_err() {
            return;
        }
        let Some(Ok(d)) = &self.data else { return };
        let now = ctx.input(|i| i.time);
        if now - self.db_checked >= 3.0 {
            self.db_checked = now;
            let wal = PathBuf::from(format!("{}-wal", d.db.display()));
            let m = [&d.db, &wal].iter().filter_map(|p| std::fs::metadata(p).and_then(|m| m.modified()).ok()).max();
            if self.db_seen.is_some() && m != self.db_seen {
                self.db_stale = true;
            }
            self.db_seen = m;
        }
        ctx.request_repaint_after(std::time::Duration::from_secs(3));
        let quiet = self.changes.ops.is_empty()
            && !self.editing.as_ref().is_some_and(|e| e.unsaved() || e.mode == editor::LineMode::Insert)
            && self.committing.is_none()
            && self.review.is_none()
            && self.grading.is_empty()
            && self.visual.is_none()
            && self.cards.is_none()
            && matches!(self.overlay, Overlay::None);
        if self.db_stale && quiet && self.refresh.is_none() {
            self.db_stale = false;
            let (tx, rx) = mpsc::channel();
            let (db, c) = (d.db.clone(), ctx.clone());
            std::thread::spawn(move || {
                let _ = tx.send(load(Some(db)));
                c.request_repaint();
            });
            self.refresh = Some(rx);
        }
        let Some(rx) = &self.refresh else { return };
        let Ok(new) = rx.try_recv() else { return };
        self.refresh = None;
        let Ok(mut new) = new else { return };
        if !quiet {
            self.db_stale = true; // something got staged meanwhile: try again later
            return;
        }
        let Some(Ok(old)) = self.data.take() else { return };
        if new.kb.q == old.kb.q && new.kb.card_docs == old.kb.card_docs {
            self.data = Some(Ok(old));
            return;
        }
        // keep the page and the cursor bullet (by id)
        let cur = self.week.as_ref().and_then(|w| note_rows(&old.kb, w, &self.folded).get(self.note_cur).map(|r| r.0.clone()));
        new.log = old.log;
        new.mods_ver = None;
        self.editing = None;
        self.graded.clear();
        self.due.0 = f64::NEG_INFINITY;
        if self.week.as_ref().is_some_and(|w| !new.kb.q.contains_key(w)) {
            self.week = None;
            self.on_title = false;
        }
        if let (Some(w), Some(c)) = (&self.week, cur) {
            if let Some(i) = note_rows(&new.kb, w, &self.folded).iter().position(|r| r.0 == c) {
                self.note_cur = i;
            }
        }
        self.data = Some(Ok(new));
        self.glitch = Some(std::time::Instant::now());
    }

    /// Where the notes cursor is, per page, and which page is open (saved in the
    /// config so a relaunch reopens it); a page just opened gets its spot back.
    fn place(&mut self, d: &Loaded) {
        let Some(w) = self.week.clone() else { return };
        let rows = note_rows(&d.kb, &w, &self.folded);
        if std::mem::take(&mut self.restore_place) {
            match self.cfg.places.get(&w) {
                Some(p) if *p == w => self.on_title = true,
                Some(p) => {
                    if let Some(i) = rows.iter().position(|r| &r.0 == p) {
                        self.note_cur = i;
                        self.on_title = false;
                    }
                }
                None => {}
            }
            self.scroll_notes = true;
        }
        // tmp ids (staged creates) are no use after a restart
        let here = if self.on_title { Some(w.clone()) } else { rows.get(self.note_cur).map(|r| r.0.clone()) };
        if let Some(h) = here.filter(|h| !h.starts_with("tmp")) {
            if self.cfg.places.get(&w) != Some(&h) {
                self.cfg.places.insert(w.clone(), h);
            }
        }
        if !w.starts_with("tmp") && self.cfg.last_week.as_ref() != Some(&w) {
            self.cfg.last_week = Some(w);
        }
    }

    /// M3M0_OPEN="FC2/Week 8" opens a week on load (for previews).
    fn preselect(&mut self) {
        // M3M0_FX: play the commit sweep and logo glitch on load (previews)
        if std::env::var("M3M0_FX").is_ok() {
            self.swept = Some(std::time::Instant::now() + std::time::Duration::from_millis(4000));
            self.glitch = self.swept;
        }
        // M3M0_OPEN_ID=<rem id>: open any rem as the page (scratch-tree tests)
        if let (Some(id), Some(Ok(_))) = (std::env::var("M3M0_OPEN_ID").ok().filter(|s| !s.is_empty()), &self.data) {
            self.open_week(id);
            return;
        }
        let Ok(path) = std::env::var("M3M0_OPEN") else { return };
        let Some(Ok(d)) = &self.data else { return };
        let (m, w) = path.split_once('/').unwrap_or((&path, ""));
        let Some(mi) = d.mods.iter().find(|i| d.kb.name(i) == m).cloned() else { return };
        let wk = d.kb.children(Some(&mi)).iter().find(|k| !w.is_empty() && d.kb.name(k).starts_with(w)).cloned();
        self.open_mods.insert(mi.clone());
        let rows = tree_rows(d, &self.open_mods);
        if let Some(wk) = wk {
            self.tree_cur = rows.iter().position(|r| r.0 == wk).unwrap_or(0);
            self.open_week(wk);
        }
    }

    // --- keys -----------------------------------------------------------------

    fn keys(&mut self, ctx: &egui::Context) -> Vec<K> {
        let mut out = vec![];
        ctx.input_mut(|i| {
            for e in &i.events {
                match e {
                    egui::Event::Text(t) if !i.modifiers.alt => out.extend(t.chars().map(K::Ch)),
                    egui::Event::Key { key, pressed: true, modifiers, .. } => {
                        if (modifiers.ctrl || modifiers.alt) && !modifiers.shift {
                            let n = key.name();
                            if n.len() == 1 {
                                let c = n.to_ascii_lowercase().chars().next().unwrap();
                                out.push(if modifiers.ctrl { K::Ctrl(c) } else { K::Alt(c) });
                            }
                            continue;
                        }
                        out.push(match key {
                            egui::Key::Enter => K::Enter,
                            egui::Key::Escape => K::Esc,
                            egui::Key::Tab if modifiers.shift => K::ShiftTab,
                            egui::Key::Tab => K::Tab,
                            egui::Key::Backspace => K::Back,
                            egui::Key::ArrowUp => K::Up,
                            egui::Key::ArrowDown => K::Down,
                            egui::Key::ArrowLeft => K::Left,
                            egui::Key::ArrowRight => K::Right,
                            _ => continue,
                        });
                    }
                    _ => {}
                }
            }
            // stop egui from using Tab / arrows to move widget focus
            i.events.retain(|e| !matches!(e, egui::Event::Key { key: egui::Key::Tab, .. }));
        });
        out
    }

    fn handle(&mut self, ctx: &egui::Context, k: K) {
        if std::env::var("M3M0_DEBUG").is_ok() {
            eprintln!("key {k:?}");
        }
        let mut taken = self.data.take();
        self.reloaded = false;
        if let Some(Ok(d)) = &mut taken {
            let normal = self.editing.as_ref().is_some_and(|e| e.mode != editor::LineMode::Insert);
            if self.focus == Focus::Chat && self.cfg.chat_open && matches!(self.overlay, Overlay::None) {
                self.handle_chat(ctx, d, k);
            } else if normal && matches!(self.overlay, Overlay::None) {
                self.notes_normal(ctx, d, k);
            } else if self.editing.is_some() && matches!(self.overlay, Overlay::None) {
                self.handle_insert(d, k);
            } else {
                self.handle_loaded(ctx, d, k);
            }
            self.sync_cursor(d);
        } else {
            self.handle_loading(ctx, k);
        }
        if !self.reloaded {
            self.data = taken;
        }
    }

    /// NORMAL / VISUAL in the notes: the line takes motions and operators on the
    /// cursor bullet; anything else saves the bullet and runs as a bullet key.
    fn notes_normal(&mut self, ctx: &egui::Context, d: &mut Loaded, k: K) {
        let r = if self.pending.is_empty() { self.line_normal(d, k, true) } else { editor::Vim::Pass(1) };
        match r {
            editor::Vim::Done => {
                if let Some(e) = self.editing.as_ref().filter(|e| e.mode != editor::LineMode::Insert) {
                    self.want_col = e.sel.1;
                }
            }
            editor::Vim::Line(op, _) if self.on_title => {
                if op == 'y' {
                    if let Some(e) = &self.editing {
                        self.reg = Some(editor::Reg::Text(e.buf.clone()));
                        let w = e.id.clone();
                        self.flash_rows([w]);
                        self.msg = Some("yanked the title".into());
                    }
                } else {
                    self.msg = Some("the title stays: S or cc to retype it".into());
                }
            }
            editor::Vim::Line(op, n) => {
                self.msg = None;
                self.close_cursor(d);
                let rows = self.week.as_ref().map(|w| note_rows(&d.kb, w, &self.folded)).unwrap_or_default();
                let p = op.to_string();
                self.edit_key(d, &p, K::Ch(op), n, &rows);
            }
            editor::Vim::Pass(_) if matches!(k, K::Ch('*' | '#')) && self.pending.is_empty() => {
                // the word under the cursor, like vim's * / #
                let word = self.editing.as_ref().map(|e| {
                    let cs: Vec<char> = e.buf.chars().collect();
                    match cs.get(e.sel.1) {
                        Some(c) if c.is_alphanumeric() => {
                            let (a, z) = typing::inner_word(&cs, e.sel.1);
                            cs[a..z].iter().collect::<String>()
                        }
                        _ => String::new(),
                    }
                });
                match word.filter(|w| !w.is_empty()) {
                    Some(w) => {
                        self.close_cursor(d);
                        self.last_search = Some(w);
                        self.deferred.push(Deferred::Search(if matches!(k, K::Ch('*')) { 1 } else { -1 }));
                    }
                    None => self.msg = Some("no word under the cursor".into()),
                }
            }
            editor::Vim::Pass(n) => {
                self.msg = None;
                self.close_cursor(d);
                // saving the title can refuse a bad name: keep that message
                let said = self.msg.take();
                if n > 1 {
                    self.pending = format!("{n}{}", self.pending);
                }
                self.handle_loaded(ctx, d, k);
                if self.msg.is_none() {
                    self.msg = said;
                }
            }
        }
    }

    /// Save the notes cursor bullet (stages a change if its text changed) and close it.
    fn close_cursor(&mut self, d: &mut Loaded) {
        if self.editing.as_ref().is_some_and(|e| e.mode != editor::LineMode::Insert) {
            if let Some(id) = self.finish_edit(d) {
                if self.week.as_ref().is_some_and(|w| note_rows(&d.kb, w, &self.folded).iter().any(|r| r.0 == id)) {
                    self.cursor_to(d, &id);
                }
            }
        }
    }

    /// Keep the notes cursor open on the cursor bullet whenever the notes have
    /// the keys (NORMAL), and closed (saved) otherwise. Insert is left alone.
    fn sync_cursor(&mut self, d: &mut Loaded) {
        let clicked = std::mem::take(&mut self.row_clicked);
        if self.editing.as_ref().is_some_and(|e| e.mode == editor::LineMode::Insert) {
            // a click on another bullet while typing: keep typing there
            if clicked {
                let rows = self.week.as_ref().map(|w| note_rows(&d.kb, w, &self.folded)).unwrap_or_default();
                let want = match &self.week {
                    Some(w) if self.on_title => Some(w.clone()),
                    _ => rows.get(self.note_cur).map(|r| r.0.clone()),
                };
                if let Some(id) = want.filter(|id| self.editing.as_ref().is_some_and(|e| &e.id != id)) {
                    let cur = self.note_cur;
                    self.finish_edit(d);
                    // the old bullet may have been dropped (empty): find the clicked one again
                    let rows = self.week.as_ref().map(|w| note_rows(&d.kb, w, &self.folded)).unwrap_or_default();
                    self.note_cur = rows.iter().position(|r| r.0 == id).unwrap_or(cur);
                    self.start_edit(d, &id, true, false);
                }
            }
            return;
        }
        let rows = self.week.as_ref().map(|w| note_rows(&d.kb, w, &self.folded)).unwrap_or_default();
        let live = self.focus == Focus::Notes
            && self.cards.is_none()
            && self.review.is_none()
            && !self.view_graph
            && self.visual.is_none()
            && self.committing.is_none()
            && matches!(self.overlay, Overlay::None);
        // an empty page has only its title to stand on
        if rows.is_empty() {
            self.on_title = true;
        }
        let want = match &self.week {
            Some(w) if self.on_title => Some(w.clone()),
            _ => rows.get(self.note_cur.min(rows.len().saturating_sub(1))).map(|r| r.0.clone()),
        }
        .filter(|_| live);
        if self.editing.as_ref().map(|e| &e.id) == want.as_ref() {
            return;
        }
        if self.editing.is_some() {
            let cur = self.note_cur;
            self.finish_edit(d);
            self.note_cur = cur;
        }
        if let Some(id) = want {
            self.start_normal(d, &id, self.want_col);
        }
    }

    fn handle_loading(&mut self, ctx: &egui::Context, k: K) {
        {
            if let (K::Ch(':'), Overlay::None) = (k, &self.overlay) {
                self.overlay = Overlay::Cmd(String::new());
            } else if let Overlay::Cmd(_) | Overlay::Db { .. } = self.overlay {
                self.handle_overlay(ctx, k);
            }
        }
    }

    fn handle_loaded(&mut self, ctx: &egui::Context, d: &mut Loaded, k: K) {
        if !matches!(self.overlay, Overlay::None) {
            self.handle_overlay(ctx, k);
            return;
        }
        self.msg = None;
        // count prefix: 5j
        if let K::Ch(c @ '0'..='9') = k {
            if c != '0' || self.pending.chars().any(|c| c.is_ascii_digit()) {
                self.pending.push(c);
                return;
            }
        }
        let digits: String = self.pending.chars().filter(char::is_ascii_digit).collect();
        let n: usize = digits.parse().unwrap_or(1).max(1);
        let prefix: String = self.pending.chars().filter(|c| !c.is_ascii_digit()).collect();
        self.pending.clear();

        let trows = tree_rows(d, &self.open_mods);
        let nrows = self.week.as_ref().map(|w| note_rows(&d.kb, w, &self.folded)).unwrap_or_default();
        // on the title, bullet keys have no bullet (o / O start the first one)
        let title = self.on_title && self.focus == Focus::Notes && self.cards.is_none() && !self.view_graph && self.review.is_none();
        let nlen = nrows.len();
        let nrows = if title { vec![] } else { nrows };

        let uni_key = matches!(k, K::Ctrl('f' | 'a' | 'p')) || (prefix == "g" && matches!(k, K::Ch('a' | 'l')));
        if uni_key && self.focus != Focus::Chat && self.no_uni_says() {
            return;
        }
        if let K::Ctrl('f') = k {
            if self.cards.is_some() {
                self.cards = None;
            } else {
                self.view_graph = false;
                self.open_cards(d);
                self.focus = Focus::Notes;
            }
            return;
        }
        if self.review.is_some() && self.focus == Focus::Notes && !matches!(k, K::Ch(':') | K::Ch('?') | K::Tab | K::Ctrl(_)) && self.review_key(k) {
            return;
        }
        // gr review this page · gR this module
        if prefix == "g" && matches!(k, K::Ch('r') | K::Ch('R')) && self.cards.is_none() {
            let scope = match k {
                K::Ch('r') => self.week.clone(),
                _ => self.week.as_ref().and_then(|w| d.kb.module_of(w)),
            };
            self.start_review(d, scope);
            return;
        }
        if self.cards.is_some() && self.focus == Focus::Notes && self.cards_key(d, &prefix, k, n) {
            return;
        }
        // gb: what links here · ga: ask claude about this bullet
        if prefix == "g" && matches!(k, K::Ch('b') | K::Ch('a')) && self.focus == Focus::Notes && self.cards.is_none() && !self.view_graph {
            let cur = nrows.get(self.note_cur).map(|r| r.0.clone());
            if matches!(k, K::Ch('b')) {
                self.open_backlinks(d, cur.as_deref());
            } else if let Some(id) = cur {
                self.ask_about(d, &id);
            }
            return;
        }
        // gl on a bullet in the notes: link it to a Claude card
        if prefix == "g" && matches!(k, K::Ch('l')) && self.focus == Focus::Notes && self.cards.is_none() {
            if let Some((id, _)) = nrows.get(self.note_cur).cloned() {
                self.open_cards(d);
                self.link_picker(d, &id);
                self.cards = None;
            }
            return;
        }
        if let K::Ctrl('g') = k {
            self.toggle_graph(d, &nrows);
            return;
        }
        if self.view_graph && self.focus != Focus::Pdf && self.focus != Focus::Tree {
            if self.graph_key(d, k, n) {
                return;
            }
        }
        if let K::Ctrl('a') = k {
            self.cfg.chat_open = !self.cfg.chat_open;
            if self.cfg.chat_open {
                self.cfg.pdf_open = false;
                self.focus = Focus::Chat;
            } else {
                self.focus = Focus::Notes;
            }
            return;
        }
        if let K::Ctrl('p') = k {
            self.cfg.chat_open = false;
            self.cfg.pdf_open = !self.cfg.pdf_open;
            self.focus = if self.cfg.pdf_open { Focus::Pdf } else { Focus::Notes };
            return;
        }
        // ctrl keys are global (ctrl-h/l, ctrl-j/k...), except the files pane's own ctrl-d / ctrl-u
        if self.focus == Focus::Pdf && (matches!(k, K::Ctrl('d' | 'u')) || !matches!(k, K::Tab | K::Ch(':') | K::Ch('?') | K::Ctrl(_))) {
            if self.pdf_key(&prefix, k, n) {
                return;
            }
        }
        if self.edit_key(d, &prefix, k, n, &nrows) {
            return;
        }
        match (prefix.as_str(), k) {
            ("g", K::Ch('g')) => self.jump(0, trows.len(), nlen),
            ("g", K::Ch('d')) if self.focus == Focus::Notes => {
                // go to the [[ref]] on this line (the nth with a count)
                if let Some((id, _)) = nrows.get(self.note_cur) {
                    let l = d.kb.line_of(id);
                    let refs: Vec<String> = l.front.iter().chain(&l.back).filter_map(|s| if let rich::Span::Ref { id, .. } = s { Some(id.clone()) } else { None }).collect();
                    match refs.get(n.saturating_sub(1)).or(refs.first()) {
                        Some(r) => self.goto(d, r),
                        None => self.msg = Some("no [[ref]] on this line".into()),
                    }
                }
            }
            ("z", K::Ch(c @ ('z' | 't' | 'b'))) if self.focus == Focus::Notes => {
                self.scroll_align = Some(match c {
                    'z' => egui::Align::Center,
                    't' => egui::Align::Min,
                    _ => egui::Align::Max,
                });
                self.scroll_notes = true;
            }
            ("z", K::Ch(c)) => self.fold(d, &nrows, c),
            (_, K::Ch('g')) => self.pending = format!("{digits}g"),
            (_, K::Ch('z')) => self.pending.push('z'),
            (_, K::Ch(':')) => self.overlay = Overlay::Cmd(String::new()),
            (_, K::Ch('/')) => self.overlay = Overlay::Cmd("/".into()),
            (_, K::Ch('n')) if self.focus == Focus::Notes => self.deferred.push(Deferred::Search(1)),
            (_, K::Ch('N')) if self.focus == Focus::Notes => self.deferred.push(Deferred::Search(-1)),
            (_, K::Ch('?')) => self.overlay = Overlay::Help { scroll: 0, tab: keys::tab_for(self.context()) },
            (_, K::Ctrl('t')) => self.overlay = Overlay::Find { q: String::new(), items: vec![], cur: 0, for_q: None },
            (_, K::Ch('G')) => self.jump(usize::MAX, trows.len(), nlen),
            (_, K::Tab) => self.toggle_focus(),
            (_, K::Ctrl('h')) if self.cfg.sidebar_open => self.focus = Focus::Tree,
            (_, K::Ctrl('l')) => self.focus = Focus::Notes,
            (_, K::Ctrl('b')) => {
                self.cfg.sidebar_open = !self.cfg.sidebar_open;
                if !self.cfg.sidebar_open {
                    self.focus = Focus::Notes;
                }
            }
            (_, K::Ctrl('o')) => {
                if let Some((p, c)) = self.jumps.pop() {
                    self.week = Some(p);
                    self.note_cur = c;
                    self.on_title = false;
                    self.scroll_notes = true;
                    self.focus = Focus::Notes;
                }
            }
            (_, K::Ctrl('j')) => self.step_week(d, n as isize),
            (_, K::Ctrl('k')) => self.step_week(d, -(n as isize)),
            (_, K::Ctrl('d')) => self.mv(HALF_PAGE as isize * n as isize, trows.len(), nlen),
            (_, K::Ctrl('u')) => self.mv(-(HALF_PAGE as isize) * n as isize, trows.len(), nlen),
            (_, K::Ch('j') | K::Down) => self.mv(n as isize, trows.len(), nlen),
            (_, K::Ch('k') | K::Up) => self.mv(-(n as isize), trows.len(), nlen),
            (_, K::Ch('H')) if self.focus == Focus::Notes => {
                if let Some((_, depth)) = nrows.get(self.note_cur) {
                    if let Some(p) = nrows[..self.note_cur].iter().rposition(|r| r.1 < *depth) {
                        self.note_cur = p;
                        self.scroll_notes = true;
                    }
                }
            }
            (_, K::Ch('L')) if self.focus == Focus::Notes => {
                if let Some((id, depth)) = nrows.get(self.note_cur).cloned() {
                    if self.folded.remove(&id) {
                        let rows = note_rows(&d.kb, self.week.as_deref().unwrap_or_default(), &self.folded);
                        if rows.get(self.note_cur + 1).is_some_and(|r| r.1 > depth) {
                            self.note_cur += 1;
                        }
                    } else if nrows.get(self.note_cur + 1).is_some_and(|r| r.1 > depth) {
                        self.note_cur += 1;
                    }
                    self.scroll_notes = true;
                }
            }
            (_, K::Ch('o')) if self.focus == Focus::Tree => self.new_week(d, &trows),
            (_, K::Ch('O')) if self.focus == Focus::Tree => self.prompt(Prompt::NewModule, String::new()),
            (_, K::Ch('r')) if self.focus == Focus::Tree => {
                if let Some((id, _)) = trows.get(self.tree_cur) {
                    let name = d.kb.name(id);
                    self.prompt(Prompt::Rename(id.clone()), name);
                }
            }
            (_, K::Ch('<')) if self.focus == Focus::Tree => self.cfg.sidebar_w = (self.cfg.sidebar_w - 20.0 * n as f32).max(SIDEBAR_MIN),
            (_, K::Ch('>')) if self.focus == Focus::Tree => self.cfg.sidebar_w = (self.cfg.sidebar_w + 20.0 * n as f32).min(SIDEBAR_MAX),
            (_, K::Ch('l') | K::Right | K::Enter) => match self.focus {
                Focus::Tree => {
                    if let Some((id, is_mod)) = trows.get(self.tree_cur).cloned() {
                        if is_mod && !self.open_mods.contains(&id) {
                            self.open_mods.insert(id);
                        } else if is_mod {
                            self.tree_cur += 1;
                        } else {
                            self.open_week(id);
                        }
                        self.scroll_tree = true;
                    }
                }
                Focus::Pdf | Focus::Chat => {}
                Focus::Notes => {
                    if let Some((id, depth)) = nrows.get(self.note_cur).cloned() {
                        if self.folded.remove(&id) {
                        } else if matches!(k, K::Enter) {
                            if !d.kb.children(Some(&id)).is_empty() {
                                self.folded.insert(id);
                            }
                        } else if nrows.get(self.note_cur + 1).is_some_and(|r| r.1 > depth) {
                            self.note_cur += 1;
                            self.scroll_notes = true;
                        }
                    }
                }
            },
            (_, K::Ch('h') | K::Left) => match self.focus {
                Focus::Tree => {
                    if let Some((id, is_mod)) = trows.get(self.tree_cur).cloned() {
                        if is_mod {
                            self.open_mods.remove(&id);
                        } else if let Some(p) = trows[..self.tree_cur].iter().rposition(|r| r.1) {
                            self.tree_cur = p;
                        }
                        self.scroll_tree = true;
                    }
                }
                Focus::Pdf | Focus::Chat => self.focus = Focus::Notes,
                Focus::Notes => match nrows.get(self.note_cur) {
                    Some((_, 0)) | None => {
                        if self.cfg.sidebar_open {
                            self.focus = Focus::Tree;
                        }
                    }
                    Some((_, depth)) => {
                        if let Some(p) = nrows[..self.note_cur].iter().rposition(|r| r.1 < *depth) {
                            self.note_cur = p;
                            self.scroll_notes = true;
                        }
                    }
                },
            },
            (_, K::Esc) => {}
            _ => {}
        }
    }

    fn toggle_focus(&mut self) {
        self.focus = match self.focus {
            Focus::Tree => Focus::Notes,
            Focus::Notes if self.cfg.pdf_open && self.no_uni.is_none() => Focus::Pdf,
            Focus::Notes if self.cfg.chat_open && self.no_uni.is_none() => Focus::Chat,
            Focus::Chat if self.cfg.sidebar_open => Focus::Tree,
            Focus::Chat => Focus::Notes,
            Focus::Notes | Focus::Pdf if self.cfg.sidebar_open => Focus::Tree,
            Focus::Pdf => Focus::Notes,
            f => f,
        };
    }

    /// `toggle_focus` backwards: the pane whose next is the current one.
    fn focus_back(&mut self) {
        let start = self.focus;
        let mut prev = start;
        for _ in 0..4 {
            self.toggle_focus();
            if self.focus == start {
                break;
            }
            prev = self.focus;
        }
        self.focus = prev;
    }

    /// Jump to the next (dir 1) / previous (-1) bullet on the page containing the last search.
    fn search_notes(&mut self, dir: isize) {
        let (Some(q), Some(Ok(d)), Some(w)) = (self.last_search.clone(), &self.data, self.week.clone()) else { return };
        let ql = q.to_lowercase();
        // search folded rems too: unfold everything on the page first
        let all = note_rows(&d.kb, &w, &HashSet::new());
        let n = all.len() as isize;
        if n == 0 {
            return;
        }
        let rows = note_rows(&d.kb, &w, &self.folded);
        let cur_id = rows.get(self.note_cur).map(|r| r.0.clone());
        let start = cur_id.and_then(|c| all.iter().position(|r| r.0 == c)).unwrap_or(0) as isize;
        let name = |id: &str| d.kb.name(id);
        for k in 1..=n {
            let i = (start + dir * k).rem_euclid(n) as usize;
            let l = d.kb.line_of(&all[i].0);
            let text = format!("{} {}", rich::plain(&l.front, &name), rich::plain(&l.back, &name)).to_lowercase();
            if text.contains(&ql) {
                let id = all[i].0.clone();
                // unfold its ancestors
                let mut cur = id.clone();
                while let Some(p) = d.kb.q.get(&cur).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).map(str::to_owned) {
                    if p == w {
                        break;
                    }
                    self.folded.remove(&p);
                    cur = p;
                }
                let rows = note_rows(&d.kb, &w, &self.folded);
                self.note_cur = rows.iter().position(|r| r.0 == id).unwrap_or(0);
                self.on_title = false;
                self.scroll_notes = true;
                self.focus = Focus::Notes;
                self.flash_rows([id.clone()]);
                self.msg = Some(format!("/{q}"));
                return;
            }
        }
        self.msg = Some(format!("not found on this page: {q}"));
    }

    fn toggle_graph(&mut self, d: &Loaded, rows: &[(String, usize)]) {
        self.view_graph = !self.view_graph;
        if !self.view_graph {
            return;
        }
        self.focus = Focus::Notes;
        if self.graph.is_none() {
            self.graph = Some(graph::Graph::build(&d.kb, &d.mods));
        }
        // select the node nearest the cursor rem (or the open page)
        let g = self.graph.as_mut().unwrap();
        let mut cur = rows.get(self.note_cur).map(|r| r.0.clone()).or(self.week.clone());
        while let Some(c) = cur {
            if g.index.contains_key(&c) {
                g.select_id(&c);
                break;
            }
            cur = d.kb.q.get(&c).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).map(str::to_owned);
        }
    }

    fn graph_key(&mut self, d: &Loaded, k: K, n: usize) -> bool {
        if !matches!(k, K::Tab | K::ShiftTab) {
            self.graph_anchor = None;
        }
        let Some(g) = self.graph.as_mut() else { return false };
        let _ = n;
        match k {
            K::Ch('h') | K::Left => g.step(Vec2::new(-1.0, 0.0)),
            K::Ch('l') | K::Right => g.step(Vec2::new(1.0, 0.0)),
            K::Ch('j') | K::Down => g.step(Vec2::new(0.0, 1.0)),
            K::Ch('k') | K::Up => g.step(Vec2::new(0.0, -1.0)),
            K::Ch('L') => {
                let on = g.local.is_none();
                g.set_local(on);
            }
            K::Ch('f') => g.cycle_filter(),
            K::Tab => g.walk_neighbours(1, &mut self.graph_anchor),
            K::ShiftTab => g.walk_neighbours(-1, &mut self.graph_anchor),
            K::Ch('/') => self.overlay = Overlay::Cmd("/".into()),
            K::Ch('+') => {
                g.scale = (g.scale * 1.25).min(6.0);
                g.fit = false;
                g.follow = g.sel.is_some();
            }
            K::Ch('-') => {
                g.scale = (g.scale / 1.25).max(0.02);
                g.fit = false;
                g.follow = g.sel.is_some();
            }
            K::Ch('c') => {
                g.fit = false;
                g.follow = true;
            }
            K::Ch('=') => {
                g.fit = true;
                g.follow = false;
            }
            K::Ch('r') => {
                self.graph = Some(graph::Graph::build(&d.kb, &d.mods));
            }
            K::Enter => {
                if let Some(id) = g.sel.map(|s| g.nodes[s].id.clone()) {
                    self.view_graph = false;
                    self.goto(d, &id);
                }
            }
            K::Esc => self.view_graph = false,
            _ => return false,
        }
        true
    }

    /// Keys while the PDF panel has focus. Returns true if handled.
    fn pdf_key(&mut self, prefix: &str, k: K, n: usize) -> bool {
        // link hints: letters pick a link, esc cancels
        if self.pdfs.hinting.is_some() {
            match k {
                K::Ch(c) if c.is_ascii_lowercase() => self.pdfs.hint_key(c),
                _ => self.pdfs.hinting = None,
            }
            return true;
        }
        match k {
            K::Ch('f') if !self.pdfs.links.is_empty() => {
                self.pdfs.hinting = Some(String::new());
                return true;
            }
            // b is a word motion in text files (vim); backspace always goes back
            K::Ch('b') | K::Back if matches!(k, K::Back) || self.pdfs.cursor_lines().is_none() => {
                if !self.pdfs.go_back() {
                    self.msg = Some("nothing to go back to".into());
                }
                return true;
            }
            _ => {}
        }
        if self.file_cursor_key(prefix, k, n) {
            self.pdfs.follow = true;
            return true;
        }
        // non-PDF files scroll as text; a toggles quiz answers
        if self.pdfs.current_kind().is_some_and(|x| x != files::FileKind::Pdf) {
            let line = 60.0 * n as f32;
            match (prefix, k) {
                ("g", K::Ch('g')) => {
                    self.pdfs.text_scroll = 0.0;
                    self.pdfs.set_text_scroll = true;
                    return true;
                }
                (_, K::Ch('g')) => {
                    self.pending.push('g');
                    return true;
                }
                (_, K::Ch('G')) => {
                    self.pdfs.scroll_text(1.0e7);
                    return true;
                }
                (_, K::Ch('j') | K::Down) => {
                    self.pdfs.scroll_text(line);
                    return true;
                }
                (_, K::Ch('k') | K::Up) => {
                    self.pdfs.scroll_text(-line);
                    return true;
                }
                (_, K::Ctrl('d') | K::Ch('J')) => {
                    self.pdfs.scroll_text(400.0 * n as f32);
                    return true;
                }
                (_, K::Ctrl('u') | K::Ch('K')) => {
                    self.pdfs.scroll_text(-400.0 * n as f32);
                    return true;
                }
                (_, K::Ch('a')) => {
                    self.pdfs.show_answers = !self.pdfs.show_answers;
                    return true;
                }
                _ => {}
            }
        }
        let line = 60.0 * n as f32;
        let half = 400.0 * n as f32;
        let heights = self.pdfs.page_heights(self.cfg.pdf_w * self.pdfs.zoom);
        let page_top = |i: usize| heights.iter().take(i).map(|h| h + 10.0).sum::<f32>();
        let cur_page = {
            let mut acc = 0.0;
            let mut pg = 0;
            for (i, h) in heights.iter().enumerate() {
                if acc + h / 2.0 > self.pdfs.scroll {
                    pg = i;
                    break;
                }
                acc += h + 10.0;
                pg = i;
            }
            pg
        };
        match (prefix, k) {
            ("g", K::Ch('g')) => self.pdfs.scroll = 0.0,
            (_, K::Ch('g')) => self.pending.push('g'),
            (_, K::Ch('G')) => self.pdfs.scroll = f32::MAX,
            (_, K::Ch('j') | K::Down) => self.pdfs.scroll += line,
            (_, K::Ch('k') | K::Up) => self.pdfs.scroll = (self.pdfs.scroll - line).max(0.0),
            (_, K::Ctrl('d')) => self.pdfs.scroll += half,
            (_, K::Ctrl('u')) => self.pdfs.scroll = (self.pdfs.scroll - half).max(0.0),
            (_, K::Ch('J')) => self.pdfs.scroll = page_top((cur_page + n).min(heights.len().saturating_sub(1))),
            (_, K::Ch('K')) => self.pdfs.scroll = page_top(cur_page.saturating_sub(n)),
            (_, K::Ch(']')) => self.pdfs.step(n as isize),
            (_, K::Ch('[')) => self.pdfs.step(-(n as isize)),
            (_, K::Ch('+')) => self.pdfs.zoom = (self.pdfs.zoom * 1.15).min(4.0),
            (_, K::Ch('-')) => self.pdfs.zoom = (self.pdfs.zoom / 1.15).max(0.4),
            (_, K::Ch('=')) => self.pdfs.zoom = 1.0,
            (_, K::Ch('h') | K::Left) => self.focus = Focus::Notes,
            (_, K::Ch('o') | K::Enter) => self.overlay = Overlay::Pdfs { cur: self.pdfs.cur, q: String::new(), typing: false },
            (_, K::Ch('<')) => self.cfg.pdf_w = (self.cfg.pdf_w + 40.0 * n as f32).min(1400.0),
            (_, K::Ch('>')) => self.cfg.pdf_w = (self.cfg.pdf_w - 40.0 * n as f32).max(280.0),
            _ => return false,
        }
        true
    }

    /// The read-only cursor in a text file (or the question cursor in a quiz).
    fn file_cursor_key(&mut self, prefix: &str, k: K, n: usize) -> bool {
        use cursor::{Cur, Sel};
        if let Some(items) = self.pdfs.quiz_items() {
            let last = items.len().saturating_sub(1);
            let q = &mut self.pdfs.quiz_cur;
            match (prefix, k) {
                (_, K::Ch('j') | K::Down) => *q = (*q + n).min(last),
                (_, K::Ch('k') | K::Up) => *q = q.saturating_sub(n),
                (_, K::Ctrl('d') | K::Ch('J')) => *q = (*q + 3 * n).min(last),
                (_, K::Ctrl('u') | K::Ch('K')) => *q = q.saturating_sub(3 * n),
                ("g", K::Ch('g')) => *q = 0,
                (_, K::Ch('G')) => *q = last,
                ("y", K::Ch('y')) => {
                    if let Some(t) = items.get(*q) {
                        self.yank(t.clone(), "question");
                    }
                }
                ("", K::Ch('y')) => self.pending.push('y'),
                _ => return false,
            }
            return true;
        }
        let Some(lines) = self.pdfs.cursor_lines() else { return false };
        let p = &mut self.pdfs;
        let page = (HALF_PAGE * 2 * n) as isize;
        match (prefix, k) {
            (_, K::Esc) if p.tsel.is_some() => p.tsel = None,
            ("g", K::Ch('g')) => p.tc = Cur::default(),
            ("y", K::Ch('y')) => {
                let (a, z) = (p.tc.line, (p.tc.line + n - 1).min(lines.len().saturating_sub(1)));
                let t = lines.get(a..=z).map(|l| l.join("\n")).unwrap_or_default();
                p.flash = Some((cursor::Sel { line: z, col: 0, linewise: true }, p.tc, std::time::Instant::now()));
                self.yank(t, &plural(z + 1 - a, "line"));
            }
            ("", K::Ch('y' | 'd' | 'x')) if p.tsel.is_some() => {
                let t = cursor::selected(&lines, p.tsel.as_ref().unwrap(), &p.tc);
                p.flash = p.tsel.map(|s| (s, p.tc, std::time::Instant::now()));
                p.tsel = None;
                self.yank(t, "selection");
            }
            ("", K::Ch('y')) => self.pending.push('y'),
            // i: the selection (or this line) into the notes as bullets, below the notes cursor
            ("", K::Ch('i')) => {
                let t = match p.tsel {
                    Some(s) => cursor::selected(&lines, &Sel { linewise: true, ..s }, &p.tc),
                    None => lines.get(p.tc.line).cloned().unwrap_or_default(),
                };
                p.flash = Some((p.tsel.map(|s| Sel { linewise: true, ..s }).unwrap_or(Sel { line: p.tc.line, col: 0, linewise: true }), p.tc, std::time::Instant::now()));
                p.tsel = None;
                self.deferred.push(Deferred::InsertMd(t));
            }
            (_, K::Ch(c @ ('v' | 'V'))) => {
                let linewise = c == 'V';
                p.tsel = match p.tsel {
                    Some(s) if s.linewise == linewise => None,
                    Some(s) => Some(Sel { linewise, ..s }),
                    None => Some(Sel { line: p.tc.line, col: p.tc.col, linewise }),
                };
            }
            (_, K::Ctrl('d') | K::Ch('J')) => {
                let by = if matches!(k, K::Ch('J')) { page as usize } else { HALF_PAGE * n };
                cursor::step(&lines, &mut p.tc, 'j', by);
            }
            (_, K::Ctrl('u') | K::Ch('K')) => {
                let by = if matches!(k, K::Ch('K')) { page as usize } else { HALF_PAGE * n };
                cursor::step(&lines, &mut p.tc, 'k', by);
            }
            (_, K::Down | K::Up | K::Left | K::Right) => {
                let c = match k {
                    K::Down => 'j',
                    K::Up => 'k',
                    K::Left => 'h',
                    _ => 'l',
                };
                cursor::step(&lines, &mut p.tc, c, n);
            }
            ("", K::Ch(c)) if c != 'g' && cursor::step(&lines, &mut p.tc, c, n) => {}
            _ => return false,
        }
        true
    }

    /// y in a read-only pane: the register (p pastes it in a bullet or the chat box) and the clipboard.
    fn yank(&mut self, text: String, what: &str) {
        self.msg = Some(format!("yanked {what}"));
        self.clipboard = Some(text.clone());
        self.reg = Some(editor::Reg::Text(text));
    }

    fn mv(&mut self, by: isize, tn: usize, nn: usize) {
        // the title sits above the first bullet: k from the top reaches it
        if self.focus == Focus::Notes && self.week.is_some() && self.cards.is_none() && !self.view_graph && self.review.is_none() {
            if self.on_title {
                if by > 0 && nn > 0 {
                    self.on_title = false;
                    self.note_cur = (by as usize - 1).min(nn - 1);
                    self.scroll_notes = true;
                }
                return;
            }
            if by < 0 && (self.note_cur as isize + by) < 0 {
                self.on_title = true;
                self.scroll_notes = true;
                return;
            }
        }
        let (cur, len, flag) = match self.focus {
            Focus::Tree => (&mut self.tree_cur, tn, &mut self.scroll_tree),
            Focus::Notes | Focus::Pdf | Focus::Chat => (&mut self.note_cur, nn, &mut self.scroll_notes),
        };
        if len > 0 {
            *cur = (*cur as isize + by).clamp(0, len as isize - 1) as usize;
            *flag = true;
        }
    }

    fn jump(&mut self, to: usize, tn: usize, nn: usize) {
        match self.focus {
            Focus::Tree => self.tree_cur = to.min(tn.saturating_sub(1)),
            Focus::Notes | Focus::Pdf | Focus::Chat => {
                self.note_cur = to.min(nn.saturating_sub(1));
                self.on_title = false;
            }
        }
        self.scroll_tree = true;
        self.scroll_notes = true;
    }

    fn fold(&mut self, d: &Loaded, rows: &[(String, usize)], c: char) {
        let Some((id, _)) = rows.get(self.note_cur).cloned() else { return };
        let has_kids = !d.kb.children(Some(&id)).is_empty();
        match c {
            'a' if has_kids => {
                if !self.folded.remove(&id) {
                    self.folded.insert(id);
                }
            }
            'c' if has_kids => {
                self.folded.insert(id);
            }
            'o' => {
                self.folded.remove(&id);
            }
            'M' => {
                for (r, _) in rows {
                    if !d.kb.children(Some(r)).is_empty() {
                        self.folded.insert(r.clone());
                    }
                }
                // keep the cursor on the same rem's top-level ancestor
                let mut top = id.clone();
                while let Some(p) = d.kb.q[&top].get("parent").and_then(|p| p.as_str()) {
                    if Some(p) == self.week.as_deref() {
                        break;
                    }
                    top = p.to_owned();
                }
                let after = note_rows(&d.kb, self.week.as_deref().unwrap_or(""), &self.folded);
                self.note_cur = after.iter().position(|r| r.0 == top).unwrap_or(0);
            }
            'R' => self.folded.clear(),
            _ => {}
        }
        self.scroll_notes = true;
    }

    fn step_week(&mut self, d: &Loaded, by: isize) {
        // weeks across all modules, in sidebar order
        let all: Vec<(String, String)> = d
            .mods
            .iter()
            .flat_map(|m| d.kb.children(Some(m)).iter().filter(|w| d.kb.is_week(w)).map(move |w| (m.clone(), w.clone())))
            .collect();
        if all.is_empty() {
            return;
        }
        let i = self.week.as_ref().and_then(|w| all.iter().position(|x| &x.1 == w));
        let j = match i {
            Some(i) => (i as isize + by).clamp(0, all.len() as isize - 1) as usize,
            None => 0,
        };
        let (m, w) = all[j].clone();
        self.open_mods.insert(m);
        self.tree_cur = tree_rows(d, &self.open_mods).iter().position(|r| r.0 == w).unwrap_or(0);
        self.scroll_tree = true;
        let f = self.focus;
        self.open_week(w);
        self.focus = f;
        // ctrl-k: the earlier week comes in from above
        if let (true, Some(sl)) = (by < 0, &mut self.slide) {
            sl.1 = -1.0;
        }
    }

    fn handle_overlay(&mut self, ctx: &egui::Context, k: K) {
        match &mut self.overlay {
            Overlay::Help { scroll, tab } => match k {
                K::Ch('l') | K::Right | K::Tab => {
                    *tab = (*tab + 1) % keys::HELP.len();
                    *scroll = 0;
                }
                K::Ch('h') | K::Left | K::ShiftTab => {
                    *tab = (*tab + keys::HELP.len() - 1) % keys::HELP.len();
                    *scroll = 0;
                }
                K::Ch(c @ '1'..='9') => {
                    *tab = ((c as u8 - b'1') as usize).min(keys::HELP.len() - 1);
                    *scroll = 0;
                }
                K::Ch('j') | K::Down => *scroll += 1,
                K::Ch('k') | K::Up => *scroll = scroll.saturating_sub(1),
                K::Ctrl('d') => *scroll += 12,
                K::Ctrl('u') => *scroll = scroll.saturating_sub(12),
                K::Ch('G') => *scroll = 999,
                K::Ch('g') => *scroll = 0,
                K::Esc | K::Ch('q') | K::Ch('?') | K::Enter => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::Find { q, items, cur, .. } => match k {
                K::Ch(c) => {
                    q.push(c);
                    *cur = 0;
                }
                K::Back => {
                    q.pop();
                    *cur = 0;
                }
                K::Down | K::Ctrl('n') | K::Tab => *cur = (*cur + 1).min(items.len().saturating_sub(1)),
                K::Up | K::Ctrl('p') | K::ShiftTab => *cur = cur.saturating_sub(1),
                K::Enter => {
                    if let Some((id, _)) = items.get(*cur).cloned() {
                        self.overlay = Overlay::None;
                        self.deferred.push(Deferred::Goto(id));
                    }
                }
                K::Esc => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::Prompt { what, text, caret } => {
                self.msg = None;
                let mut cs: Vec<char> = text.chars().collect();
                let c = (*caret).min(cs.len());
                match k {
                    K::Ch(ch) => {
                        cs.insert(c, ch);
                        *caret = c + 1;
                    }
                    K::Back if c > 0 => {
                        cs.remove(c - 1);
                        *caret = c - 1;
                    }
                    K::Left | K::Ctrl('b') => *caret = c.saturating_sub(1),
                    K::Right | K::Ctrl('f') => *caret = (c + 1).min(cs.len()),
                    K::Ctrl('a') | K::Up => *caret = 0,
                    K::Ctrl('e') | K::Down => *caret = cs.len(),
                    K::Ctrl('u') => {
                        cs.drain(..c);
                        *caret = 0;
                    }
                    K::Ctrl('w') => {
                        let mut a = c;
                        while a > 0 && cs[a - 1] == ' ' {
                            a -= 1;
                        }
                        while a > 0 && cs[a - 1] != ' ' {
                            a -= 1;
                        }
                        cs.drain(a..c);
                        *caret = a;
                    }
                    K::Esc => {
                        self.overlay = Overlay::None;
                        return;
                    }
                    K::Enter => {
                        let job = Deferred::Prompt(what.clone(), text.clone());
                        self.overlay = Overlay::None;
                        self.deferred.push(job);
                        return;
                    }
                    _ => {}
                }
                *text = cs.into_iter().collect();
            }
            Overlay::Cmd(s) => match k {
                K::Ch(c) => s.push(c),
                K::Back => {
                    if s.pop().is_none() {
                        self.overlay = Overlay::None;
                    }
                }
                K::Esc => self.overlay = Overlay::None,
                K::Enter => {
                    let cmd = s.trim().to_owned();
                    self.overlay = Overlay::None;
                    self.run(ctx, &cmd);
                }
                _ => {}
            },
            Overlay::Db { list, cur } => match k {
                K::Ch('j') | K::Down => *cur = (*cur + 1).min(list.len().saturating_sub(1)),
                K::Ch('k') | K::Up => *cur = cur.saturating_sub(1),
                K::Esc | K::Ch('q') => self.overlay = Overlay::None,
                K::Enter | K::Ch('l') if !self.changes.ops.is_empty() => {
                    self.overlay = Overlay::None;
                    self.msg = Some("staged changes belong to this database: :w or :e! first".into());
                }
                K::Enter | K::Ch('l') => {
                    if let Some(c) = list.get(*cur) {
                        let p = c.path.clone();
                        self.cfg.db = Some(p.clone());
                        self.overlay = Overlay::None;
                        self.reload(ctx, Some(p));
                    }
                }
                _ => {}
            },
            Overlay::Diff { scroll, quit } => match k {
                K::Ch('j') | K::Down => *scroll += 1,
                K::Ch('k') | K::Up => *scroll = scroll.saturating_sub(1),
                K::Enter => {
                    self.quit_after_commit = *quit;
                    self.overlay = Overlay::None;
                    self.deferred.push(Deferred::Commit);
                }
                K::Esc | K::Ch('q') => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::Log { entries, cur } => match k {
                K::Ch('j') | K::Down => *cur = (*cur + 1).min(entries.len().saturating_sub(1)),
                K::Ch('k') | K::Up => *cur = cur.saturating_sub(1),
                K::Enter => {
                    if let Some(e) = entries.get(*cur) {
                        let ops = e.ops.clone();
                        self.overlay = Overlay::None;
                        self.deferred.push(Deferred::Revert(ops));
                    }
                }
                K::Esc | K::Ch('q') => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::Link(lp) => match k {
                K::Ch('j') | K::Down | K::Ctrl('n') => lp.cur = (lp.cur + 1).min(lp.items.len().saturating_sub(1)),
                K::Ch('k') | K::Up | K::Ctrl('p') => lp.cur = lp.cur.saturating_sub(1),
                K::Enter => {
                    let (rem, card) = (lp.rem.clone(), lp.items.get(lp.cur).map(|x| x.0));
                    self.overlay = Overlay::None;
                    if let Some(card) = card {
                        self.deferred.push(Deferred::Link(rem, card));
                    }
                }
                K::Esc | K::Ch('q') => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::Pdfs { cur, q, typing } => {
                let shown = file_matches(&self.pdfs.files, q);
                let n = shown.len();
                match k {
                // typing the filter: letters go in, enter opens the top / picked match
                K::Ch(c) if *typing => {
                    q.push(c);
                    *cur = 0;
                }
                K::Back if *typing => {
                    if q.pop().is_none() {
                        *typing = false;
                    }
                    *cur = 0;
                }
                K::Esc if *typing => *typing = false,
                K::Esc if !q.is_empty() => {
                    q.clear();
                    *cur = 0;
                }
                K::Ch('/' | 'i') => *typing = true,
                K::Ch('j') | K::Down | K::Ctrl('n') => *cur = (*cur + 1).min(n.saturating_sub(1)),
                K::Ch('k') | K::Up | K::Ctrl('p') => *cur = cur.saturating_sub(1),
                K::Ch('g') => *cur = 0,
                K::Ch('G') => *cur = n.saturating_sub(1),
                K::Enter | K::Ch('l') => {
                    let c = shown.get(*cur).copied().unwrap_or(usize::MAX);
                    self.overlay = Overlay::None;
                    if c < self.pdfs.files.len() {
                        self.pdfs.cur = c;
                        self.pdfs.open_cur();
                        self.cfg.pdf_open = true;
                        self.cfg.chat_open = false;
                        self.focus = Focus::Pdf;
                    }
                }
                K::Esc | K::Ch('q') | K::Ch('o') => self.overlay = Overlay::None,
                _ => {}
                }
            }
            Overlay::Back { items, cur, .. } => match k {
                K::Ch('j') | K::Down | K::Ctrl('n') => *cur = (*cur + 1).min(items.len().saturating_sub(1)),
                K::Ch('k') | K::Up | K::Ctrl('p') => *cur = cur.saturating_sub(1),
                K::Ch('g') => *cur = 0,
                K::Ch('G') => *cur = items.len().saturating_sub(1),
                K::Enter | K::Ch('l') => {
                    if let Some((id, ..)) = items.get(*cur).cloned() {
                        self.overlay = Overlay::None;
                        self.deferred.push(Deferred::Goto(id));
                    }
                }
                K::Esc | K::Ch('q') => self.overlay = Overlay::None,
                _ => {}
            },
            Overlay::None => {}
        }
    }

    /// gb: every rem whose text references the cursor bullet, then the page.
    fn open_backlinks(&mut self, d: &Loaded, cur: Option<&str>) {
        let Some(page) = self.week.clone() else { return };
        let targets: Vec<(String, bool)> = cur.map(|c| (c.to_owned(), false)).into_iter().chain([(page.clone(), true)]).collect();
        let needles: Vec<(String, bool)> = targets.iter().map(|(t, p)| (format!("\"_id\":\"{t}\""), *p)).collect();
        let name = |id: &str| d.kb.name(id);
        let mut items: Vec<(String, String, String, bool)> = vec![];
        for (id, doc) in &d.kb.q {
            if d.kb.is_hidden(id) {
                continue;
            }
            let text = format!("{}{}", doc.get("key").map(|v| v.to_string()).unwrap_or_default(), doc.get("value").map(|v| v.to_string()).unwrap_or_default());
            for (n, is_page) in &needles {
                if text.contains(n.as_str()) && !items.iter().any(|x| &x.0 == id) {
                    let l = d.kb.line_of(id);
                    let t = rich::readable(&l.front, &name);
                    let where_ = page_of(d, id).map(|p| d.kb.name(&p)).unwrap_or_default();
                    items.push((id.clone(), t, where_, *is_page));
                }
            }
        }
        items.sort_by(|a, b| (a.3, &a.2, &a.1).cmp(&(b.3, &b.2, &b.1)));
        let what = cur.map(|c| d.kb.name(c)).unwrap_or_else(|| d.kb.name(&page));
        if items.is_empty() {
            self.msg = Some("nothing links to this bullet or page".into());
            return;
        }
        self.overlay = Overlay::Back { items, cur: 0, what };
    }

    /// ga: open the chat with the cursor bullet and its children quoted.
    fn ask_about(&mut self, d: &Loaded, id: &str) {
        let name = |r: &str| d.kb.name(r);
        // deck syntax, so claude sees the card markers and the latex
        let text = |r: &str| rich::line_to_text(&d.kb.line_of(r), &name, &mut rich::Side::default()).replace('\n', " ");
        let rows = note_rows(&d.kb, id, &HashSet::new());
        let mut q = format!("> {}\n", text(id));
        for (r, depth) in rows {
            q.push_str(&format!("> {}- {}\n", "  ".repeat(depth), text(&r)));
        }
        q.push('\n');
        self.chat.input = q;
        self.chat.focus_input = true;
        self.cfg.chat_open = true;
        self.cfg.pdf_open = false;
        self.focus = Focus::Chat;
    }

    /// Stage the inverse of a past commit (newest op first) for review with :w.
    fn stage_revert(&mut self, ops: &[edit::Op]) {
        if self.committing.is_some() {
            self.msg = Some("committing… try again when it's done".into());
            return;
        }
        let Some(Ok(d)) = &mut self.data else { return };
        let mut n = 0;
        self.changes.begin();
        for op in ops.iter().rev() {
            let inv = match op {
                // undoing a create = deleting it now, with a snapshot so undo works
                edit::Op::Create { id, .. } => {
                    let Some(p) = d.kb.q.get(id).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).map(str::to_owned) else { continue };
                    let pos = d.kb.children(Some(&p)).iter().position(|k| k == id).unwrap_or(0);
                    edit::Op::Delete { id: id.clone(), parent: p, pos, docs: edit::snapshot(&d.kb, id) }
                }
                other => edit::inverse(other),
            };
            self.changes.apply(&mut d.kb, inv);
            n += 1;
        }
        self.changes.end();
        self.msg = Some(format!("staged {n} ops reverting that commit: :w to review and commit"));
    }

    fn start_commit(&mut self) {
        if self.committing.is_some() {
            self.msg = Some("a commit is already running".into());
            return;
        }
        let ops = self.changes.ops.clone();
        if ops.is_empty() {
            self.msg = Some("nothing staged".into());
            return;
        }
        if let Err(e) = commit::validate(&ops) {
            self.msg = Some(e);
            return;
        }
        let Some(Ok(d)) = &self.data else { return };
        // children of rems becoming >>> cards, as they are now
        // children of rems becoming (or stopping being) >>> cards, and rems
        // created or moved under a >>> card: they're its items
        let mut children = std::collections::HashMap::new();
        let mut items = HashSet::new();
        // a parent can be gone by now (created, then deleted later in the session)
        let multi = |p: &str| d.kb.q.contains_key(p) && d.kb.line_of(p).kind == rich::Kind::MultiLine;
        for op in &ops {
            match op {
                edit::Op::Update { id, before, after } if (after.kind == "multiline") != (before.kind == "multiline") => {
                    children.insert(id.clone(), d.kb.children(Some(id)).to_vec());
                }
                edit::Op::Create { id, parent, line, .. } if line.kind != "__restore__" && multi(parent) => {
                    items.insert(id.clone());
                }
                edit::Op::Move { id, to, .. } if multi(&to.0) => {
                    items.insert(id.clone());
                }
                _ => {}
            }
        }
        let bridge = self.bridge.clone();
        let (tx, rx) = mpsc::channel();
        std::thread::spawn(move || {
            if !bridge.is_online() {
                // RemNote loads the plugin from us at its startup: start it if it isn't running
                let started = !bridge::remnote_running() && bridge::launch_remnote().is_ok();
                if !bridge.wait_online(if started { 120 } else { 75 }) {
                    let err = if started {
                        "started RemNote but the bridge plugin didn't connect within 2 min".to_string()
                    } else {
                        "RemNote is running without the bridge: restart RemNote so it loads the plugin from m3m0".to_string()
                    };
                    let _ = tx.send((commit::Outcome { done: 0, idmap: Default::default(), err: Some(err) }, ops));
                    return;
                }
            }
            let out = commit::run(&bridge, &ops, &children, &items);
            let _ = tx.send((out, ops));
        });
        self.committing = Some(rx);
        self.msg = Some("committing…".into());
    }

    /// Apply a finished commit: log what went through, map temporary ids to real ones.
    fn finish_commit(&mut self, out: commit::Outcome, ops: Vec<edit::Op>) {
        let m = &out.idmap;
        let done: Vec<edit::Op> = ops[..out.done].iter().map(|o| commit::rename_op(o, m)).collect();
        if !done.is_empty() {
            commit::append_log(&done);
        }
        let rest: Vec<edit::Op> = self.changes.ops.drain(..).skip(out.done).map(|o| commit::rename_op(&o, m)).collect();
        self.changes.ops = rest;
        self.changes.reset_steps();
        if let Some(Ok(d)) = &mut self.data {
            rename_ids(&mut d.kb, m);
        }
        self.folded = self.folded.iter().map(|f| m.get(f).cloned().unwrap_or_else(|| f.clone())).collect();
        self.open_mods = self.open_mods.iter().map(|f| m.get(f).cloned().unwrap_or_else(|| f.clone())).collect();
        for x in &mut self.cfg.modules {
            if let Some(r) = m.get(x) {
                *x = r.clone();
            }
        }
        if let Some(Ok(d)) = &mut self.data {
            d.mods_ver = None;
        }
        // claude-card links staged on new rems: move them to the real ids
        if self.links.keys().any(|k| m.contains_key(k)) {
            self.links = std::mem::take(&mut self.links).into_iter().map(|(k, v)| (m.get(&k).cloned().unwrap_or(k), v)).collect();
            deck::save_links(&self.links);
        }
        if let Some(w) = &self.week {
            if let Some(r) = m.get(w) {
                self.week = Some(r.clone());
            }
        }
        if self.quit_after_commit && out.err.is_none() {
            self.changes = edit::Changes::default();
            self.quit_after_commit = false;
            self.quit_now = true;
        }
        self.quit_after_commit = false;
        if out.done > 0 {
            self.swept = Some(std::time::Instant::now());
            self.glitch = self.swept;
        }
        self.msg = Some(match out.err {
            None => format!("committed {} changes to RemNote", out.done),
            Some(e) => format!("committed {} of {}; stopped: {e} (the rest stay staged)", out.done, ops.len()),
        });
    }

    /// Staged ops left from a crash or a killed session: re-apply them.
    /// Only on the first load: a later :e / :db must never bring back ops that
    /// were just dropped. Ops whose rems are gone, or whose text changed in
    /// RemNote since (a stale `before`), are skipped rather than overwrite it.
    fn restore_staged(&mut self) {
        if std::env::var("M3M0_SHOTS").is_ok() || self.staged_disk.is_some() {
            return;
        }
        let Some(Ok(d)) = &mut self.data else { return };
        self.staged_disk = Some((d.db.clone(), None));
        let Some(st) = edit::Staged::load().filter(|st| st.db == d.db && !st.ops.is_empty() && self.changes.ops.is_empty()) else { return };
        let (mut kept, mut skipped) = (0, 0);
        let mut made: HashSet<String> = HashSet::new();
        for op in st.ops {
            // "" = top level (a new module)
            let here = |id: &str, made: &HashSet<String>| id.is_empty() || made.contains(id) || d.kb.q.contains_key(id);
            // a rem moved in RemNote since: its staged delete / move would leave it
            // listed under two parents (or under one with no doc)
            let under = |id: &str, p: &str| d.kb.q.get(id).and_then(|x| x.get("parent")).and_then(serde_json::Value::as_str) == Some(p);
            let ok = match &op {
                // only creates that were kept count as made, or their children
                // would be staged under a parent that never exists
                edit::Op::Create { id, parent, .. } => here(parent, &made) && made.insert(id.clone()),
                edit::Op::Update { id, before, .. } => here(id, &made) && (made.contains(id) || edit::LineJson::of(&d.kb.line_of(id)).front == before.front),
                edit::Op::Delete { id, parent, .. } => here(id, &made) && under(id, parent),
                edit::Op::Move { id, from, to } => here(id, &made) && here(&to.0, &made) && under(id, &from.0),
            };
            if ok {
                self.changes.apply(&mut d.kb, op);
                kept += 1;
            } else {
                skipped += 1;
            }
        }
        self.changes.reset_steps();
        self.changes.next_tmp = self.changes.next_tmp.max(st.next_tmp);
        let skip = if skipped > 0 { format!(" ({skipped} skipped: changed in RemNote since)") } else { String::new() };
        self.msg = Some(format!("restored {kept} staged {}{skip} · :diff to look, :w to commit, :e! to drop", plural(kept, "change")));
    }

    /// Write the staged ops to disk whenever they change (never in previews).
    fn persist_staged(&mut self) {
        let Some((db, last)) = &self.staged_disk else { return };
        // `version` changes with every op change (and resets with the ops)
        let now = Some(self.changes.version);
        // nothing staged yet this session: leave any other db's file alone
        if last.is_none() && self.changes.ops.is_empty() {
            self.staged_disk = Some((db.clone(), now));
            return;
        }
        if *last != now {
            let st = edit::Staged { db: db.clone(), next_tmp: self.changes.next_tmp, ops: self.changes.ops.clone() };
            match st.save() {
                // not marked saved on failure, so the next frame retries
                Err(e) => self.msg = Some(format!("couldn't save staged edits: {e}")),
                Ok(()) => self.staged_disk = Some((db.clone(), now)),
            }
        }
    }

    fn reload(&mut self, ctx: &egui::Context, db: Option<PathBuf>) {
        self.rx = Self::spawn_load(ctx, db);
        self.data = None;
        self.reloaded = true;
        self.week = None;
        self.open_mods.clear();
        self.tree_cur = 0;
        self.note_cur = 0;
        self.on_title = false;
        self.folded.clear();
    }

    fn run(&mut self, ctx: &egui::Context, cmd: &str) {
        if let Some(q) = cmd.strip_prefix('/') {
            if q.is_empty() {
                return;
            }
            self.last_search = Some(q.to_owned());
            if self.view_graph {
                if let Some(g) = self.graph.as_mut() {
                    if !g.search(q) {
                        self.msg = Some(format!("no node matches {q}"));
                    }
                }
            } else {
                self.deferred.push(Deferred::Search(1));
            }
            return;
        }
        let mut it = cmd.split_whitespace();
        match (it.next(), it.next()) {
            (Some("q!"), _) => {
                self.changes = edit::Changes::default();
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            (Some("q" | "quit"), _) => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            // review the staged changes, then enter commits and quits
            (Some("wq" | "x"), _) => {
                if self.changes.ops.is_empty() {
                    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                } else {
                    self.overlay = Overlay::Diff { scroll: 0, quit: true };
                }
            }
            (Some("wq!" | "x!"), _) if self.changes.ops.is_empty() => ctx.send_viewport_cmd(egui::ViewportCommand::Close),
            (Some("wq!" | "x!"), _) => {
                self.quit_after_commit = true;
                self.deferred.push(Deferred::Commit);
            }
            (Some("db"), _) => {
                let list = kb::find_dbs();
                let cur = self
                    .data
                    .as_ref()
                    .and_then(|d| d.as_ref().ok())
                    .and_then(|d| list.iter().position(|c| c.path == d.db))
                    .unwrap_or(0);
                self.overlay = Overlay::Db { list, cur };
            }
            (Some("reload" | "e"), _) if !self.changes.ops.is_empty() => {
                self.msg = Some(format!("{} staged {} would be lost: :w first, or :e! to drop them", self.changes.ops.len(), plural(self.changes.ops.len(), "change")));
            }
            (Some("reload" | "e" | "e!"), _) => {
                self.changes = edit::Changes::default();
                let db = kb::resolve_db(self.cfg.db.as_deref());
                self.reload(ctx, db);
            }
            (Some("scroll"), arg) => match arg.map(str::parse::<f32>) {
                Some(Ok(v)) if v > 0.0 => {
                    self.cfg.scroll = v.min(10.0);
                    self.msg = Some(format!("scroll speed {}", self.cfg.scroll));
                }
                None => self.msg = Some(format!("scroll speed {} (:scroll 1.5 to change)", self.cfg.scroll)),
                _ => self.msg = Some("scroll: give a number like 1.5".into()),
            },
            (Some("rnu" | "relnum"), _) => {
                self.cfg.relnum = !self.cfg.relnum;
                self.msg = Some(format!("relative numbers {}", if self.cfg.relnum { "on" } else { "off" }));
            }
            (Some("zoom"), Some(z)) => match z.trim_end_matches('%').parse::<f32>() {
                Ok(z) => {
                    let z = if z > 4.0 { z / 100.0 } else { z };
                    ctx.set_zoom_factor(z.clamp(0.6, 3.0));
                }
                Err(_) => self.msg = Some(format!("zoom: not a number: {z}")),
            },
            (Some("w" | "diff"), _) => {
                if self.changes.ops.is_empty() {
                    self.msg = Some("nothing staged".into());
                } else {
                    self.overlay = Overlay::Diff { scroll: 0, quit: false };
                }
            }
            (Some("w!"), _) => self.deferred.push(Deferred::Commit),
            (Some("wl"), _) => self.deferred.push(Deferred::Lint),
            (Some("stage"), Some(path)) => self.deferred.push(Deferred::Stage(path.to_owned())),
            (Some("log"), _) => self.overlay = Overlay::Log { entries: commit::read_log(), cur: 0 },
            (Some("help" | "h"), _) => self.overlay = Overlay::Help { scroll: 0, tab: 0 },
            (Some("review"), arg) => {
                if let Some(Ok(d)) = &self.data {
                    let _ = d;
                }
                self.deferred.push(Deferred::Review(arg.map(str::to_owned)));
            }
            (Some("module"), arg) => {
                let name = cmd.split_once(char::is_whitespace).map(|x| x.1.trim().to_owned()).unwrap_or_default();
                match arg {
                    Some(_) => self.deferred.push(Deferred::Prompt(Prompt::NewModule, name)),
                    None => self.prompt(Prompt::NewModule, String::new()),
                }
            }
            (Some("pdf" | "pdfs"), _) if self.no_uni_says() => {}
            (Some("pdf" | "pdfs"), _) => {
                self.cfg.chat_open = false;
                self.cfg.pdf_open = true;
                self.focus = Focus::Pdf;
                self.overlay = Overlay::Pdfs { cur: self.pdfs.cur, q: String::new(), typing: false };
            }
            (Some("remnote"), arg) => {
                let restart = arg == Some("restart");
                if restart && bridge::remnote_running() {
                    bridge::stop_remnote();
                    std::thread::sleep(std::time::Duration::from_millis(4000));
                }
                self.msg = Some(match (bridge::remnote_running(), bridge::launch_remnote()) {
                    (true, _) => "RemNote is already running (:remnote restart to reload the plugin)".into(),
                    (false, Ok(())) => "starting RemNote: the bridge comes online when it has loaded".into(),
                    (false, Err(e)) => e,
                });
            }
            (Some("find" | "f"), _) => self.overlay = Overlay::Find { q: String::new(), items: vec![], cur: 0, for_q: None },
            (Some(""), _) | (None, _) => {}
            (Some(c), _) => self.msg = Some(format!("not a command: {c}")),
        }
    }
}

impl eframe::App for App {
    /// egui turns touchpad pixel deltas into points by dividing by the display
    /// scale (GNOME 1.5x) times our zoom, so scrolling crawls: scale point
    /// deltas back up (and by the `:scroll` setting).
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        let f = ctx.pixels_per_point() * self.cfg.scroll.clamp(0.1, 10.0);
        for e in &mut raw.events {
            if let egui::Event::MouseWheel { unit: egui::MouseWheelUnit::Point, delta, .. } = e {
                *delta *= f;
            }
        }
    }

    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 1.0]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        // word autocomplete picks up staged rems (once a frame, not once an op)
        if let Some(Ok(d)) = &mut self.data {
            if d.kb.words_stale {
                d.kb.words = d.kb.vocab();
                d.kb.tex = tex::used(&d.kb);
                d.kb.words_stale = false;
            }
        }
        if self.data.is_none() {
            if let Ok(d) = self.rx.try_recv() {
                self.data = Some(d);
                self.restore_staged();
                // modules made here that are gone (deleted in RemNote, or a create dropped)
                if let Some(Ok(d)) = &self.data {
                    self.cfg.modules.retain(|m| d.kb.q.contains_key(m));
                    self.cfg.places.retain(|p, _| d.kb.q.contains_key(p));
                }
                self.preselect();
                // reopen the page open last time (also after :e)
                if let (None, Some(Ok(d))) = (&self.week, &self.data) {
                    if let Some(w) = self.cfg.last_week.clone().filter(|w| d.kb.q.contains_key(w)) {
                        if let Some(m) = d.kb.q[&w].get("parent").and_then(|p| p.as_str()).filter(|p| d.mods.iter().any(|m| m == p)) {
                            self.open_mods.insert(m.to_owned());
                            self.tree_cur = tree_rows(d, &self.open_mods).iter().position(|r| r.0 == w).unwrap_or(0);
                            self.scroll_tree = true;
                        }
                        self.open_week(w);
                    }
                }
            }
        }
        // first run: pick a zoom from the monitor (the laptop is 2560x1600 at 1.5x)
        if self.cfg.zoom.is_none() {
            let z = match ctx.input(|i| i.viewport().monitor_size) {
                Some(m) if m.x > 2200.0 => (m.x / 1706.0 * 1.15).clamp(1.0, 2.5),
                Some(_) => 1.15,
                None => 1.15,
            };
            ctx.set_zoom_factor(z);
            self.cfg.zoom = Some(z);
        }

        // ctrl-tab / ctrl-shift-tab: cycle panes from anywhere, insert mode included
        // (tab itself indents while typing)
        if self.boot.finished && matches!(self.overlay, Overlay::None) {
            // shift first: a plain ctrl pattern would match ctrl-shift too
            let (back, fwd) = ctx.input_mut(|i| (i.consume_key(egui::Modifiers::CTRL | egui::Modifiers::SHIFT, egui::Key::Tab), i.consume_key(egui::Modifiers::CTRL, egui::Key::Tab)));
            if fwd || back {
                if let Some(e) = self.editing.as_mut().filter(|e| e.mode == editor::LineMode::Insert) {
                    // like esc: the bullet is staged once the cursor leaves the notes
                    e.mode = editor::LineMode::Normal;
                    e.slash = None;
                    e.ac = None;
                    e.undo = None;
                }
                if fwd {
                    self.toggle_focus();
                } else {
                    self.focus_back();
                }
            }
        }
        if self.boot.finished {
            let mut ks = if self.focus == Focus::Chat && self.cfg.chat_open && matches!(self.overlay, Overlay::None) {
                self.chat_keys(ctx)
            } else if self.editing.is_some() && matches!(self.overlay, Overlay::None) {
                self.insert_keys(ctx)
            } else {
                self.keys(ctx)
            };
            if std::env::var("M3M0_SHOTS").is_ok() {
                ks.clear(); // previews: only replayed keys
            }
            // M3M0_KEYS replays keys after boot, for previews ("~b" = ctrl-b,
            // "\n" = enter, "\x1b" = esc, "\x08" = backspace, "|" = wait ~0.6 s for the UI to settle)
            if let (Ok(s), false) = (std::env::var("M3M0_KEYS"), self.replayed) {
                let now = ctx.input(|i| i.time);
                if self.data.as_ref().is_some_and(|d| d.is_ok()) && now >= self.replay_at {
                    let chunks: Vec<&str> = s.split('|').collect();
                    if let Some(chunk) = chunks.get(self.replay_chunk) {
                        let mut it = chunk.chars();
                        while let Some(c) = it.next() {
                            ks.push(match c {
                                '~' => K::Ctrl(it.next().unwrap_or(' ')),
                                '\n' => K::Enter,
                                '\t' => K::Tab,
                                '\u{8}' => K::Back,
                                '\u{1b}' => K::Esc,
                                c => K::Ch(c),
                            });
                        }
                        self.replay_chunk += 1;
                        self.replay_at = now + 0.6;
                    }
                    if self.replay_chunk >= chunks.len() {
                        self.replayed = true;
                    }
                }
                ctx.request_repaint();
            }
            for k in ks {
                self.handle(ctx, k);
            }
        }
        for job in std::mem::take(&mut self.deferred) {
            match job {
                Deferred::Revert(ops) => self.stage_revert(&ops),
                Deferred::Commit => self.start_commit(),
                Deferred::Stage(path) => self.stage_file(&path),
                Deferred::Search(dir) => self.search_notes(dir),
                Deferred::Prompt(what, text) => {
                    if let Some(Ok(mut d)) = self.data.take() {
                        if let Err(e) = self.prompt_done(&mut d, &what, &text) {
                            self.msg = Some(e);
                            self.prompt(what, text);
                        }
                        self.data = Some(Ok(d));
                    }
                }
                Deferred::Review(arg) => {
                    if let Some(Ok(d)) = self.data.take() {
                        let scope = match arg.as_deref() {
                            Some("all") => None,
                            Some("module") => self.week.as_ref().and_then(|w| d.kb.module_of(w)),
                            _ => self.week.clone(),
                        };
                        self.start_review(&d, scope);
                        self.data = Some(Ok(d));
                    }
                }
                Deferred::Goto(id) => {
                    if let Some(Ok(d)) = self.data.take() {
                        self.view_graph = false;
                        self.cards = None;
                        if d.mods.contains(&id) {
                            self.open_mods.insert(id.clone());
                            self.focus = Focus::Tree;
                            self.tree_cur = tree_rows(&d, &self.open_mods).iter().position(|r| r.0 == id).unwrap_or(0);
                            self.scroll_tree = true;
                        } else if d.kb.q.get(&id).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).is_some_and(|p| d.mods.iter().any(|m| m == p)) {
                            // a week: open it as the page
                            if let Some(w) = &self.week {
                                self.jumps.push((w.clone(), self.note_cur));
                            }
                            let m = d.kb.q[&id]["parent"].as_str().unwrap_or_default().to_owned();
                            self.open_mods.insert(m);
                            self.tree_cur = tree_rows(&d, &self.open_mods).iter().position(|r| r.0 == id).unwrap_or(0);
                            self.scroll_tree = true;
                            self.open_week(id);
                        } else {
                            self.goto(&d, &id);
                        }
                        self.data = Some(Ok(d));
                    }
                }
                Deferred::Lint => {
                    if let Some(Ok(mut d)) = self.data.take() {
                        self.start_lint(ctx, &mut d);
                        self.data = Some(Ok(d));
                    }
                }
                Deferred::InsertMd(text) => {
                    if let Some(Ok(mut d)) = self.data.take() {
                        self.insert_md(&mut d, &text);
                        self.data = Some(Ok(d));
                    }
                }
                Deferred::Link(rem, card) => {
                    if let Some(Ok(d)) = self.data.take() {
                        let reopen = self.cards.is_some();
                        if !reopen {
                            self.open_cards(&d);
                        }
                        self.do_link(&d, &rem, card);
                        if !reopen {
                            self.cards = None;
                        }
                        self.data = Some(Ok(d));
                    }
                }
            }
        }
        if let Some(t) = self.clipboard.take() {
            ctx.copy_text(t);
        }
        // clicks, focus changes and a finished commit move the notes cursor too
        if let Some(Ok(mut d)) = self.data.take() {
            // staged module creates / weeks (and their undo) change the module list
            let v = (self.changes.version, self.changes.ops.len(), self.cfg.modules.len());
            if d.mods_ver != Some(v) {
                d.mods = d.kb.modules(&self.cfg.modules);
                d.mods_ver = Some(v);
            }
            self.refresh_uni(&d);
            self.place(&d);
            self.sync_cursor(&mut d);
            self.data = Some(Ok(d));
        }
        // don't lose edits: closing with anything uncommitted refuses (a bullet
        // still being typed is staged first, so it's kept too)
        if ctx.input(|i| i.viewport().close_requested()) {
            if self.editing.is_some() {
                if let Some(Ok(mut d)) = self.data.take() {
                    if let Some(id) = self.finish_edit(&mut d) {
                        self.cursor_to(&d, &id);
                    }
                    self.data = Some(Ok(d));
                }
                self.persist_staged();
            }
            if !self.changes.ops.is_empty() {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
                self.msg = Some(format!("not closing: {} uncommitted {} · :w to commit · :wq commit and quit · :q! quit and drop them", self.changes.ops.len(), plural(self.changes.ops.len(), "change")));
            }
        }
        if let Some((rx, _)) = &self.linting {
            if let Ok(r) = rx.try_recv() {
                let sides = self.linting.take().map(|l| l.1).unwrap_or_default();
                self.finish_lint(r, sides);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        if let Some(rx) = &self.committing {
            if let Ok((out, ops)) = rx.try_recv() {
                self.committing = None;
                self.finish_commit(out, ops);
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(200));
        }
        // after keys, deferred jobs and a finished commit, before any quit
        self.persist_staged();
        if std::env::var("M3M0_SHOTS").is_err() {
            let typing = self.editing.as_ref().is_some_and(|e| e.unsaved());
            self.inhibit.set(!self.changes.ops.is_empty() || typing);
        }
        if !self.grading.is_empty() {
            let mut failed = 0;
            self.grading.retain(|rx| match rx.try_recv() {
                Ok((_, r)) => {
                    failed += r.is_err() as usize;
                    false
                }
                Err(mpsc::TryRecvError::Empty) => true,
                Err(_) => false,
            });
            if failed > 0 {
                self.msg = Some(format!("{failed} review {} didn't save to RemNote", plural(failed, "grade")));
            }
            ctx.request_repaint_after(std::time::Duration::from_millis(300));
        }
        // the open page went away (undo of a new week, a revert): close it
        if let (Some(w), Some(Ok(d))) = (&self.week, &self.data) {
            if !d.kb.q.contains_key(w) {
                self.week = None;
                self.editing = None;
                self.visual = None;
            }
        }
        self.watch_db(ctx);
        if self.quit_now {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        edge_resize(ctx);

        self.titlebar(ctx);
        self.statusbar(ctx);

        let taken = self.data.take();
        let data = match &taken {
            Some(Ok(d)) => d,
            other => {
                let err = match other {
                    Some(Err(e)) => Some(e.clone()),
                    _ => None,
                };
                egui::CentralPanel::default().frame(egui::Frame::new().fill(BG).inner_margin(24.0)).show(ctx, |ui| {
                    match err {
                        Some(e) => ui.colored_label(RED_BRIGHT, format!("{e}\n\n:db to pick another database")),
                        None => ui.label(RichText::new("loading…").color(COMMENT)),
                    };
                });
                self.data = taken;
                self.overlays(ctx);
                self.boot.show(ctx, None, BAR_LOGO);
                return;
            }
        };

        self.panes = [None; 4];
        self.sidebar(ctx, data);
        self.pdf_panel(ctx, data);
        self.chat_panel(ctx, data);
        self.notes(ctx, data);
        self.focus_edge(ctx);
        self.paint_dust(ctx);
        self.boot.show(ctx, Some(&data.log), BAR_LOGO);
        self.data = taken;
        self.overlays(ctx);

        self.cfg.zoom = Some(ctx.zoom_factor());
        if self.cfg != self.saved && !ctx.input(|i| i.pointer.any_down()) && std::env::var("M3M0_SHOTS").is_err() {
            self.cfg.save();
            self.saved = self.cfg.clone();
        }
        shots(ctx);
    }
}

// --- panels ---------------------------------------------------------------------

impl App {
    fn titlebar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::top("bar").exact_height(BAR_H).frame(egui::Frame::new().fill(BG)).show(ctx, |ui| {
            let r = ui.max_rect();
            // drag anywhere on the bar to move, double-click to maximise
            let bar = ui.interact(r, egui::Id::new("bar-drag"), Sense::CLICK | Sense::DRAG);
            let maxed = ctx.input(|i| i.viewport().maximized.unwrap_or(false));
            if bar.drag_started() {
                ctx.send_viewport_cmd(egui::ViewportCommand::StartDrag);
            }
            if bar.double_clicked() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Maximized(!maxed));
            }
            let p = ui.painter();
            let online = self.bridge.is_online();
            if online && !self.was_online {
                self.glitch = Some(std::time::Instant::now());
            }
            self.was_online = online;
            if self.boot.finished {
                match self.glitch.map(|t| t.elapsed().as_secs_f32() / 0.6) {
                    Some(k) if k < 1.0 => {
                        boot::paint_logo_glitch(p, BAR_LOGO.0, BAR_LOGO.1, k);
                        ctx.request_repaint();
                    }
                    _ => boot::paint_logo(p, BAR_LOGO.0, BAR_LOGO.1, 1.0),
                }
            }
            p.line_segment([r.left_bottom(), r.right_bottom()], (1.0, GREY0));
            // after a commit a red line runs along the bar's bottom edge, then fades
            if let Some(e) = self.swept.map(|t| t.elapsed().as_secs_f32()) {
                if e < 0.9 {
                    let run = 1.0 - (1.0 - (e / 0.45).min(1.0)).powi(3);
                    let fade = 1.0 - ((e - 0.45) / 0.45).clamp(0.0, 1.0);
                    let x = r.left() + r.width() * run;
                    p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), r.bottom() - 2.0), Pos2::new(x, r.bottom())), 0.0, RED_BRIGHT.gamma_multiply(fade));
                    ctx.request_repaint();
                }
            }
            if let Some(Ok(d)) = &self.data {
                let m = self.week.as_ref().and_then(|w| d.kb.q.get(w)?.get("parent").and_then(|p| p.as_str())).map(|m| d.kb.name(m));
                let w = self.week.as_ref().map(|w| d.kb.name(w));
                let crumbs: Vec<String> = [m, w].into_iter().flatten().collect();
                let full = crumbs.join("  /  ");
                // a new page: its crumbs type out, a red block caret ahead of them
                let now = ctx.input(|i| i.time);
                // keyed by the page, so retyping its title doesn't replay it
                let page = self.week.clone().unwrap_or_default();
                if self.crumbs.0 != page {
                    self.crumbs = (page, now);
                }
                let n = ((now - self.crumbs.1) * 110.0) as usize;
                let shown: String = full.chars().take(n).collect();
                let f = FontId::monospace(13.0);
                let t = p.text(Pos2::new(92.0, r.center().y), Align2::LEFT_CENTER, shown, f.clone(), FG_DIM);
                if n < full.chars().count() {
                    let x = if t.width() > 0.0 { t.right() + 1.0 } else { 92.0 };
                    p.rect_filled(Rect::from_min_size(Pos2::new(x, r.center().y - 7.0), Vec2::new(7.5, 14.0)), 0.0, RED_CURSOR);
                    ctx.request_repaint();
                }
            }
            // two dots left of the window buttons: RemNote connected, then staged edits
            let staged = self.changes.ops.len();
            let typing = self.editing.as_ref().is_some_and(|e| e.unsaved());
            let online = self.bridge.is_online();
            let dots: [(bool, Color32, String); 2] = [
                (online, FG, if online { "remnote connected: :w and review grades go through".into() } else { "remnote not connected: :w or :remnote starts it".into() }),
                (
                    staged > 0 || typing,
                    RED_BRIGHT,
                    match (staged, typing) {
                        (0, false) => "nothing staged".into(),
                        (0, true) => "typing: the bullet is staged when the cursor leaves it".into(),
                        (n, _) => format!("{n} staged {} · :diff to look, :w to commit", plural(n, "change")),
                    },
                ),
            ];
            let x0 = r.right() - 40.0 * 3.0 - 34.0;
            for (i, (on, col, tip)) in dots.into_iter().enumerate() {
                let c = Pos2::new(x0 + i as f32 * 16.0, r.center().y);
                // clickable, so it sits above the bar's drag area and gets the hover
                let hit = ui.interact(Rect::from_center_size(c, Vec2::new(16.0, BAR_H)), egui::Id::new(("dot", i)), Sense::click());
                let sq = Rect::from_center_size(c, Vec2::splat(8.0));
                if on {
                    ui.painter().rect_filled(sq, 0.0, col);
                } else {
                    ui.painter().rect_stroke(sq, 0.0, (1.0, GREY1), egui::StrokeKind::Inside);
                }
                if hit.hovered() {
                    ctx.set_cursor_icon(CursorIcon::PointingHand);
                }
                if hit.clicked() && i == 1 && !self.changes.ops.is_empty() {
                    self.overlay = Overlay::Diff { scroll: 0, quit: false };
                }
                hit.on_hover_text(RichText::new(tip).size(12.0));
            }
            // window buttons
            let bw = 40.0;
            let buttons: [(&str, egui::ViewportCommand, bool); 3] = [
                ("\u{f00d}", egui::ViewportCommand::Close, true),
                (if maxed { "\u{f2d2}" } else { "\u{f2d0}" }, egui::ViewportCommand::Maximized(!maxed), false),
                ("\u{f2d1}", egui::ViewportCommand::Minimized(true), false),
            ];
            for (i, (glyph, cmd, danger)) in buttons.into_iter().enumerate() {
                let br = Rect::from_min_size(Pos2::new(r.right() - bw * (i as f32 + 1.0), r.top()), Vec2::new(bw, BAR_H - 1.0));
                let resp = ui.interact(br, egui::Id::new(("winbtn", i)), Sense::CLICK);
                if resp.hovered() {
                    ui.painter().rect_filled(br, 0.0, if danger { RED } else { SELECTION });
                }
                let col = if resp.hovered() { FG_BRIGHT } else { FG_DIM };
                ui.painter().text(br.center(), Align2::CENTER_CENTER, glyph, FontId::monospace(13.0), col);
                if resp.clicked() {
                    ctx.send_viewport_cmd(cmd);
                }
            }
        });
    }

    fn statusbar(&mut self, ctx: &egui::Context) {
        egui::TopBottomPanel::bottom("status").exact_height(STATUS_H).frame(egui::Frame::new().fill(BG_ALT)).show(ctx, |ui| {
            let r = ui.max_rect();
            let p = ui.painter();
            let f = FontId::monospace(12.5);
            if let Overlay::Prompt { what, text, caret } = &self.overlay {
                // label pill, the name with a block caret, and what went wrong last enter
                let lab = format!(" {} ", what.label());
                let pill = p.text(Pos2::new(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, &lab, f.clone(), BG);
                p.rect_filled(pill.expand2(Vec2::new(2.0, 3.0)), 0.0, RED_BRIGHT);
                p.text(Pos2::new(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, &lab, f.clone(), BG);
                let x0 = pill.right() + 12.0;
                let before: String = text.chars().take(*caret).collect();
                let at: String = text.chars().nth(*caret).map(String::from).unwrap_or_default();
                let wb = ctx.fonts(|fo| fo.layout_no_wrap(before.clone(), f.clone(), FG).size().x);
                let wc = ctx.fonts(|fo| fo.layout_no_wrap(if at.is_empty() { " ".into() } else { at.clone() }, f.clone(), FG).size().x);
                p.rect_filled(Rect::from_min_size(Pos2::new(x0 + wb, r.top() + 4.0), Vec2::new(wc.max(7.5), r.height() - 8.0)), 0.0, RED_CURSOR);
                p.text(Pos2::new(x0, r.center().y), Align2::LEFT_CENTER, text, f.clone(), FG_BRIGHT);
                if !at.is_empty() {
                    p.text(Pos2::new(x0 + wb, r.center().y), Align2::LEFT_CENTER, &at, f.clone(), BG);
                }
                let hint = match &self.msg {
                    Some(m) => m.clone(),
                    None => "enter ok · esc cancel".into(),
                };
                let col = if self.msg.is_some() { RED_BRIGHT } else { COMMENT };
                p.text(Pos2::new(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, hint, f.clone(), col);
                return;
            }
            if let Overlay::Cmd(s) = &self.overlay {
                let shown = if s.starts_with('/') { s.clone() } else { format!(":{s}") };
                let t = p.text(Pos2::new(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, shown, f.clone(), FG_BRIGHT);
                p.rect_filled(Rect::from_min_size(Pos2::new(t.right() + 1.0, r.top() + 4.0), Vec2::new(8.0, r.height() - 8.0)), 0.0, RED_CURSOR);
                return;
            }
            // the pill is the vim mode; the pane the keys drive sits next to it
            let (mode, pane) = self.mode_pane();
            let col = if mode == "NORMAL" { RED } else { RED_BRIGHT };
            let mode = format!(" {mode} ");
            let pill = p.text(Pos2::new(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, &mode, f.clone(), BG);
            p.rect_filled(pill.expand2(Vec2::new(2.0, 3.0)), 0.0, col);
            p.text(Pos2::new(r.left() + 8.0, r.center().y), Align2::LEFT_CENTER, &mode, f.clone(), BG);
            let pane = p.text(Pos2::new(pill.right() + 10.0, r.center().y), Align2::LEFT_CENTER, pane, f.clone(), FG);
            let pill = pane;
            let left = match (&self.msg, &self.data) {
                (Some(m), _) => m.clone(),
                // staged edits: the red titlebar dot
                (None, Some(Ok(_))) => keys::hint(self.context()).to_owned(),
                (None, Some(Err(_))) => "load failed".into(),
                (None, None) => "loading…".into(),
            };

            let db = match &self.data {
                Some(Ok(d)) => d.db.parent().and_then(|p| p.file_name()).map(|n| short_db(&n.to_string_lossy())).unwrap_or_default(),
                _ => String::new(),
            };
            let err = self.bridge.error.lock().ok().and_then(|e| e.clone());
            // online / offline is the titlebar dot; only what it can't say goes here
            let br = if self.committing.is_some() {
                "committing  ·  ".to_owned()
            } else if self.bridge.is_online() {
                String::new()
            } else if let Some(e) = err {
                if e.contains("busy") { "bridge: in use by another m3m0  ·  ".to_owned() } else { format!("bridge: {}  ·  ", e.chars().take(40).collect::<String>()) }
            } else {
                String::new()
            };
            let right = format!("{}  {br}{db}  {:.0}%  ? keys", self.pending, ctx.zoom_factor() * 100.0);
            let rr = p.text(Pos2::new(r.right() - 10.0, r.center().y), Align2::RIGHT_CENTER, right, f.clone(), COMMENT);
            // left text never runs under the right-hand status
            let clip = Rect::from_min_max(Pos2::new(pill.right() + 14.0, r.top()), Pos2::new(rr.left() - 16.0, r.bottom()));
            // drop whole " · " items from the end until it fits, never cut a word
            let fits = |t: &str| ctx.fonts(|fo| fo.layout_no_wrap(t.to_owned(), f.clone(), FG_DIM).size().x) <= clip.width();
            let mut left = left;
            while !fits(&left) {
                match left.rfind(" · ") {
                    Some(i) => left.truncate(i),
                    None => break,
                }
            }
            p.with_clip_rect(clip).text(Pos2::new(pill.right() + 14.0, r.center().y), Align2::LEFT_CENTER, left, f.clone(), FG_DIM);

        });
    }

    /// Due cards per week (sidebar), recounted every 30 s; cards graded in this
    /// session don't count (the snapshot still has their old due date).
    fn count_due(&mut self, ctx: &egui::Context, d: &Loaded) {
        let t = ctx.input(|i| i.time);
        if t - self.due.0 < 30.0 {
            return;
        }
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_millis() as f64).unwrap_or(0.0);
        let mut week_of: std::collections::HashMap<String, String> = Default::default();
        for m in &d.mods {
            for w in d.kb.children(Some(m)) {
                if d.kb.is_week(w) {
                    for r in edit::subtree(&d.kb, w) {
                        week_of.insert(r, w.clone());
                    }
                }
            }
        }
        let mut due: std::collections::HashMap<String, usize> = Default::default();
        for c in &d.kb.card_docs {
            let (Some(rem), Some(id)) = (c.get("rId").and_then(|v| v.as_str()), c.get("_id").and_then(|v| v.as_str())) else { continue };
            if c.get("n").and_then(|v| v.as_f64()).unwrap_or(0.0) > now || self.graded.contains(id) {
                continue;
            }
            if let Some(w) = week_of.get(rem) {
                *due.entry(w.clone()).or_default() += 1;
            }
        }
        self.due = (t, due);
        ctx.request_repaint_after(std::time::Duration::from_secs(31));
    }

    fn sidebar(&mut self, ctx: &egui::Context, d: &Loaded) {
        self.count_due(ctx, d);
        let rows = tree_rows(d, &self.open_mods);
        self.tree_cur = self.tree_cur.min(rows.len().saturating_sub(1));
        let focused = self.focus == Focus::Tree;
        let panel = egui::SidePanel::left("tree")
            .resizable(false)
            .exact_width(self.cfg.sidebar_w)
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 6, right: 6, top: 8, bottom: 8 }))
            .show_animated(ctx, self.cfg.sidebar_open, |ui| {
                self.panes[0] = Some(ui.clip_rect());
                egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, (id, is_mod)) in rows.iter().enumerate() {
                        let sel = i == self.tree_cur;
                        let active = self.week.as_ref() == Some(id);
                        let (text, indent) = if *is_mod {
                            let chev = if self.open_mods.contains(id) { "\u{f078}" } else { "\u{f054}" };
                            (RichText::new(format!("{chev}  {}", d.kb.name(id))).family(bold()).size(TREE_TEXT).color(FG), 0.0)
                        } else {
                            let col = if active { RED_BRIGHT } else if sel && focused { FG } else { FG_DIM };
                            (RichText::new(d.kb.name(id)).size(TREE_TEXT - 0.5).color(col), 18.0)
                        };
                        let due = if *is_mod { 0 } else { self.due.1.get(id).copied().unwrap_or(0) };
                        let resp = row(ui, ("t", id), sel, focused, indent, |ui| {
                            if due > 0 {
                                // leave room for the due count on the right
                                let w = (ui.available_width() - 34.0).max(20.0);
                                ui.allocate_ui_with_layout(Vec2::new(w, 18.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.set_width(w);
                                    ui.add(egui::Label::new(text).truncate().selectable(false));
                                });
                            } else {
                                ui.add(egui::Label::new(text).truncate().selectable(false));
                            }
                        });
                        if due > 0 {
                            let n = if due > 999 { "999+".to_owned() } else { due.to_string() };
                            ui.painter().text(resp.rect.right_center() - Vec2::new(8.0, 0.0), Align2::RIGHT_CENTER, n, FontId::monospace(TREE_TEXT - 3.0), if active { RED_BRIGHT } else { FG_DIM });
                        }
                        if sel && self.scroll_tree {
                            resp.scroll_to_me(None);
                        }
                        if resp.clicked() {
                            self.tree_cur = i;
                            self.focus = Focus::Tree;
                            if *is_mod {
                                if !self.open_mods.remove(id) {
                                    self.open_mods.insert(id.clone());
                                }
                            } else {
                                self.open_week(id.clone());
                            }
                        }
                    }
                });
            });
        self.scroll_tree = false;

        // our own resize handle: the panel follows the pointer exactly, no drift
        if let Some(ir) = panel {
            let pr = ir.response.rect;
            if self.cfg.sidebar_open && (pr.width() - self.cfg.sidebar_w).abs() < 1.0 {
                let h = Rect::from_min_max(Pos2::new(pr.right() - 3.0, pr.top()), Pos2::new(pr.right() + 3.0, pr.bottom()));
                egui::Area::new(egui::Id::new("sb-handle")).order(egui::Order::Foreground).fixed_pos(h.min).show(ctx, |ui| {
                    let (rect, resp) = ui.allocate_exact_size(h.size(), Sense::DRAG);
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                        ui.painter().rect_filled(Rect::from_center_size(rect.center(), Vec2::new(2.0, rect.height())), 0.0, RED);
                    }
                    if resp.dragged() {
                        if let Some(x) = ctx.pointer_interact_pos() {
                            self.cfg.sidebar_w = (x.x - pr.left()).clamp(SIDEBAR_MIN, SIDEBAR_MAX);
                        }
                    }
                });
            }
        }
    }

    /// Keys while typing in the chat box: ours are esc / enter / scroll / new chat.
    fn chat_keys(&mut self, ctx: &egui::Context) -> Vec<K> {
        if self.chat.vim.is_some() {
            return editor::vim_keys(ctx);
        }
        let mut out = vec![];
        ctx.input_mut(|i| {
            i.events.retain(|e| {
                let egui::Event::Key { key, pressed, modifiers, .. } = e else { return true };
                let k = match key {
                    egui::Key::Escape => Some(K::Esc),
                    egui::Key::Enter if !modifiers.shift => Some(K::Enter),
                    egui::Key::Tab if !modifiers.shift => Some(K::Tab),
                    egui::Key::D | egui::Key::U | egui::Key::N | egui::Key::A | egui::Key::P | egui::Key::B | egui::Key::G | egui::Key::F | egui::Key::T if modifiers.ctrl => {
                        Some(K::Ctrl(key.name().to_ascii_lowercase().chars().next().unwrap()))
                    }
                    _ => None,
                };
                match k {
                    Some(k) => {
                        if *pressed {
                            out.push(k);
                        }
                        false
                    }
                    None => true,
                }
            });
        });
        out
    }

    /// NORMAL / VISUAL in the chat box: the same vim line as a bullet.
    fn chat_normal(&mut self, ctx: &egui::Context, d: &mut Loaded, k: K) {
        let Some(vim) = self.chat.vim.take() else { return };
        let saved = self.editing.replace(vim);
        let r = self.line_normal(d, k, false);
        let mut vim = std::mem::replace(&mut self.editing, saved).expect("chat line");
        match r {
            editor::Vim::Done => {}
            editor::Vim::Line('d', _) => {
                vim.hist.push((vim.buf.clone(), vim.sel.1));
                vim.buf.clear();
                vim.sel = (0, 0);
            }
            editor::Vim::Line(_, _) => {
                self.reg = Some(editor::Reg::Text(vim.buf.clone()));
                self.msg = Some("yanked the message".into());
            }
            editor::Vim::Pass(n) => {
                self.chat.input = vim.buf.clone();
                match k {
                    K::Esc => {
                        self.focus = Focus::Notes;
                        return;
                    }
                    K::Ch('j' | 'k') | K::Down | K::Up => {
                        let by = if matches!(k, K::Ch('j') | K::Down) { 60.0 } else { -60.0 } * n as f32;
                        self.scroll_chat(ctx, by);
                    }
                    K::Ch('G') => self.chat.scroll_end = true,
                    K::Ch(':' | '?') => self.handle_loaded(ctx, d, k),
                    K::Enter | K::Tab | K::Ctrl(_) => {
                        self.chat.vim = Some(vim);
                        return self.handle_chat(ctx, d, k);
                    }
                    _ => {}
                }
            }
        }
        self.chat.input = vim.buf.clone();
        if vim.mode == editor::LineMode::Insert {
            self.chat.caret = Some(vim.sel.1);
        } else {
            self.chat.vim = Some(vim);
        }
    }

    fn scroll_chat(&mut self, ctx: &egui::Context, by: f32) {
        ctx.data_mut(|m| {
            let v: f32 = m.get_temp(egui::Id::new("chat-scroll")).unwrap_or(0.0);
            m.insert_temp(egui::Id::new("chat-scroll"), (v + by).max(0.0));
        });
        self.chat.scroll_end = false;
    }

    fn handle_chat(&mut self, ctx: &egui::Context, d: &mut Loaded, k: K) {
        if self.chat.vim.is_some() && !matches!(k, K::Enter | K::Tab | K::Ctrl(_)) {
            return self.chat_normal(ctx, d, k);
        }
        // leaving the chat by a key: next time it starts typing again
        if matches!(k, K::Tab | K::Ctrl('a' | 'p' | 'b' | 'g' | 'f' | 't')) {
            if let Some(v) = self.chat.vim.take() {
                self.chat.input = v.buf;
            }
        }
        match k {
            // only replayed keys (M3M0_KEYS) arrive as Ch here: type them
            K::Ch(c) => self.chat.input.push(c),
            // esc: NORMAL in the box (vim), caret on the last char typed
            K::Esc => {
                let caret = egui::TextEdit::load_state(ctx, egui::Id::new("chat-input"))
                    .and_then(|s| s.cursor.char_range())
                    .map(|r| r.primary.index)
                    .unwrap_or(self.chat.input.chars().count());
                self.chat.vim = Some(editor::Editing::plain(&self.chat.input, caret.saturating_sub(1)));
            }
            K::Tab => self.toggle_focus(),
            K::Enter => {
                let Some(w) = self.week.clone() else {
                    self.msg = Some("open a week first: the chat is about its module".into());
                    return;
                };
                let module = d.kb.module_of(&w).map(|m| d.kb.name(&m)).or_else(|| d.mods.contains(&w).then(|| d.kb.name(&w))).unwrap_or_default();
                if module.is_empty() {
                    self.msg = Some("this page isn't under a module".into());
                    return;
                }
                let context = page_text(&d.kb, &w);
                let rc = ctx.clone();
                if let Some(v) = &mut self.chat.vim {
                    self.chat.input = v.buf.clone();
                }
                self.chat.send(&module, &context, move || rc.request_repaint());
                // sent from NORMAL: back to typing in the (now empty) box
                if self.chat.vim.take().is_some() {
                    self.chat.caret = Some(0);
                }
            }
            K::Ctrl('n') => {
                self.chat.reset();
                self.msg = Some("new chat".into());
            }
            K::Ctrl('d') | K::Ctrl('u') => self.scroll_chat(ctx, if matches!(k, K::Ctrl('d')) { 300.0 } else { -300.0 }),
            // global toggles still work from the chat box
            K::Ctrl('a') | K::Ctrl('p') | K::Ctrl('b') | K::Ctrl('g') | K::Ctrl('f') | K::Ctrl('t') => {
                self.focus = Focus::Notes;
                self.handle_loaded(ctx, d, k);
            }
            _ => {}
        }
    }

    fn chat_panel(&mut self, ctx: &egui::Context, d: &Loaded) {
        self.chat.poll();
        let focused = self.focus == Focus::Chat;
        let math = &mut self.math;
        let chat = &mut self.chat;
        let w = self.cfg.chat_w;
        let panel = egui::SidePanel::right("chat")
            .resizable(false)
            .exact_width(w)
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 10, right: 10, top: 8, bottom: 8 }))
            .show_animated(ctx, self.cfg.chat_open && self.no_uni.is_none(), |ui| {
                self.panes[3] = Some(ui.clip_rect());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("\u{f075} claude").color(if focused { RED_BRIGHT } else { FG_DIM }).family(bold()).size(13.5));
                    let m = chat.module.clone().unwrap_or_else(|| "asks about the open module".into());
                    ui.label(RichText::new(format!("  {m}")).color(COMMENT).size(12.0));
                });
                ui.add_space(6.0);
                let input_h = 84.0;
                let avail = ui.available_height() - input_h - 10.0;
                let mut sa = egui::ScrollArea::vertical().id_salt("chat-msgs").max_height(avail).auto_shrink(false);
                if chat.scroll_end {
                    sa = sa.vertical_scroll_offset(1.0e9);
                    chat.scroll_end = false;
                } else if let Some(off) = ui.ctx().data(|m| m.get_temp::<f32>(egui::Id::new("chat-scroll"))) {
                    sa = sa.vertical_scroll_offset(off);
                    ui.ctx().data_mut(|m| m.remove::<f32>(egui::Id::new("chat-scroll")));
                }
                sa.show(ui, |ui| {
                    if chat.msgs.is_empty() {
                        ui.label(RichText::new("ask about this week: claude sees the page you're on and the module's slides, pdfs and decks. ga on a bullet quotes it here.").color(COMMENT).size(12.5));
                    }
                    for m in &chat.msgs {
                        ui.add_space(8.0);
                        ui.label(RichText::new(if m.user { "you" } else { "claude" }).color(if m.user { RED } else { FG_DIM }).size(11.5).family(bold()));
                        if m.user {
                            ui.add(egui::Label::new(RichText::new(&m.text).color(FG_BRIGHT).size(NOTE_TEXT - 1.0)).wrap());
                        } else {
                            answer(ui, &d.kb, math, &m.text);
                        }
                    }
                });
                ui.add_space(6.0);
                let status = chat.status.clone().unwrap_or_default();
                if !status.is_empty() {
                    ui.label(RichText::new(status).color(RED_BRIGHT).size(11.5));
                }
                let id = egui::Id::new("chat-input");
                if !focused {
                    if let Some(v) = chat.vim.take() {
                        chat.input = v.buf;
                    }
                }
                if let Some(v) = &mut chat.vim {
                    let resp = editor::vim_box(ui, id, v, FontId::monospace(NOTE_TEXT - 1.0), 3, true);
                    if resp.clicked() {
                        chat.focus_input = true;
                    }
                    return;
                }
                if let Some(c) = chat.caret.take() {
                    if let Some(mut st) = egui::TextEdit::load_state(ui.ctx(), id) {
                        let c = egui::text::CCursor::new(c.min(chat.input.chars().count()));
                        st.cursor.set_char_range(Some(egui::text::CCursorRange::one(c)));
                        st.store(ui.ctx(), id);
                    }
                }
                let out = egui::TextEdit::multiline(&mut chat.input)
                    .id(id)
                    .hint_text(RichText::new("ask claude…").color(COMMENT))
                    .font(FontId::monospace(NOTE_TEXT - 1.0))
                    .desired_rows(3)
                    .desired_width(f32::INFINITY)
                    .show(ui);
                if focused && !out.response.has_focus() {
                    out.response.request_focus();
                }
                if !focused && out.response.has_focus() {
                    out.response.surrender_focus();
                }
                if out.response.clicked() {
                    // clicking the box focuses the chat
                    chat.focus_input = true;
                }
            });
        if self.chat.focus_input {
            self.chat.focus_input = false;
            self.focus = Focus::Chat;
        }
        if let Some(ir) = panel {
            let pr = ir.response.rect;
            if self.cfg.chat_open {
                let h = Rect::from_min_max(Pos2::new(pr.left() - 3.0, pr.top()), Pos2::new(pr.left() + 3.0, pr.bottom()));
                egui::Area::new(egui::Id::new("chat-handle")).order(egui::Order::Foreground).fixed_pos(h.min).show(ctx, |ui| {
                    let (rect, resp) = ui.allocate_exact_size(h.size(), Sense::DRAG);
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                        ui.painter().rect_filled(Rect::from_center_size(rect.center(), Vec2::new(2.0, rect.height())), 0.0, RED);
                    }
                    if resp.dragged() {
                        if let Some(x) = ctx.pointer_interact_pos() {
                            self.cfg.chat_w = (pr.right() - x.x).clamp(320.0, 1200.0);
                        }
                    }
                });
            }
        }
    }

    fn pdf_panel(&mut self, ctx: &egui::Context, d: &Loaded) {
        self.pdfs.focused = self.focus == Focus::Pdf;
        // follow the open week: module rem name -> uni-git folder, "Week N" -> week-NN
        if let Some(w) = &self.week {
            if let Some(m) = d.kb.q.get(w).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).filter(|p| d.mods.iter().any(|m| m == p)) {
                self.pdfs.set_week(&d.kb.name(m), &d.kb.name(w));
            }
        }
        let focused = self.focus == Focus::Pdf;
        let panel = egui::SidePanel::right("pdf")
            .resizable(false)
            .exact_width(self.cfg.pdf_w)
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 8, right: 8, top: 8, bottom: 8 }))
            .show_animated(ctx, self.cfg.pdf_open && self.no_uni.is_none(), |ui| {
                self.panes[2] = Some(ui.clip_rect());
                // file switcher: [ / ] in the panel
                let n = self.pdfs.files.len();
                ui.horizontal(|ui| {
                    let name = self.pdfs.files.get(self.pdfs.cur).and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "no files".into());
                    let scope = if self.pdfs.cur < self.pdfs.n_week { "this week" } else { "module-wide" };
                    let ic = self.pdfs.current_kind().map(files::icon).unwrap_or("txt ");
                    ui.label(RichText::new(format!("{ic} ")).size(12.0).color(if focused { RED_BRIGHT } else { FG_DIM }));
                    ui.add(egui::Label::new(RichText::new(name).color(FG_BRIGHT).size(13.0)).truncate());
                    ui.label(RichText::new(format!("  file {}/{} · {scope}", (self.pdfs.cur + 1).min(n), n)).color(COMMENT).size(12.0));
                });
                ui.add_space(4.0);
                self.pdfs.show(ui, &d.kb, &mut self.math);
            });
        if let Some(ir) = panel {
            let pr = ir.response.rect;
            if self.cfg.pdf_open && (pr.width() - self.cfg.pdf_w).abs() < 1.0 {
                let h = Rect::from_min_max(Pos2::new(pr.left() - 3.0, pr.top()), Pos2::new(pr.left() + 3.0, pr.bottom()));
                egui::Area::new(egui::Id::new("pdf-handle")).order(egui::Order::Foreground).fixed_pos(h.min).show(ctx, |ui| {
                    let (rect, resp) = ui.allocate_exact_size(h.size(), Sense::DRAG);
                    if resp.hovered() || resp.dragged() {
                        ctx.set_cursor_icon(CursorIcon::ResizeHorizontal);
                        ui.painter().rect_filled(Rect::from_center_size(rect.center(), Vec2::new(2.0, rect.height())), 0.0, RED);
                    }
                    if resp.dragged() {
                        if let Some(x) = ctx.pointer_interact_pos() {
                            self.cfg.pdf_w = (pr.right() - x.x).clamp(280.0, 1400.0);
                        }
                    }
                });
            }
        }
    }

    fn notes(&mut self, ctx: &egui::Context, d: &Loaded) {
        let focused = self.focus == Focus::Notes;
        if self.review.is_some() {
            self.review_ui(ctx, d);
            return;
        }
        if self.cards.is_some() {
            self.cards_ui(ctx, d);
            return;
        }
        if self.view_graph {
            let mut open = None;
            egui::CentralPanel::default().frame(egui::Frame::new().fill(BG)).show(ctx, |ui| {
                if let Some(g) = self.graph.as_mut() {
                    open = g.show(ui);
                }
            });
            if let Some(id) = open.filter(|i| !i.starts_with("hub:")) {
                self.view_graph = false;
                self.goto(d, &id);
            }
            return;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(BG).inner_margin(egui::Margin { left: 24, right: 12, top: 16, bottom: 0 }))
            .show(ctx, |ui| {
                self.panes[1] = Some(ui.clip_rect());
                let Some(w) = self.week.clone() else {
                    ui.centered_and_justified(|ui| {
                        ui.label(RichText::new("pick a week  ·  j/k to move, l to open, ? for keys").color(COMMENT).size(NOTE_TEXT))
                    });
                    return;
                };
                let rows = note_rows(&d.kb, &w, &self.folded);
                self.note_cur = self.note_cur.min(rows.len().saturating_sub(1));
                self.row_rects.clear();
                let mut clicked_ref: Option<String> = None;
                // V over bullets: the selected row range
                let vis = self.visual.as_ref().and_then(|a| rows.iter().position(|r| &r.0 == a)).map(|a| (a.min(self.note_cur), a.max(self.note_cur)));
                let mut editing = self.editing.take();
                let slide = self.slide.map(|(t, dir)| (t.elapsed().as_secs_f32() / 0.12, dir)).filter(|s| s.0 < 1.0);
                if slide.is_none() {
                    self.slide = None;
                }
                let so = egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                    // a page just opened slides in (from below, or above for ctrl-k)
                    if let Some((k, dir)) = slide {
                        let e = 1.0 - (1.0 - k).powi(3);
                        ui.add_space(dir * (1.0 - e) * 36.0);
                        ui.multiply_opacity(0.35 + 0.65 * e);
                        ui.ctx().request_repaint();
                    }
                    let width = (ui.available_width() - 12.0).min(MEASURE);
                    let pad = ((ui.available_width() - width) / 2.0).max(0.0);
                    ui.horizontal_top(|ui| {
                        ui.add_space(pad);
                        ui.vertical(|ui| {
                            ui.set_width(width);
                            ui.spacing_mut().item_spacing.y = 0.0;
                            // the page title: a banner, editable like a bullet (k from the top)
                            let on_title = self.on_title && focused;
                            let kicker = d.kb.module_of(&w).filter(|m| d.mods.contains(m)).map(|m| d.kb.name(&m)).unwrap_or_default();
                            let fill = if on_title { SELECTION } else { BG_ALT };
                            let banner = egui::Frame::new().fill(fill).inner_margin(egui::Margin { left: 10, right: 10, top: 12, bottom: 14 }).show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                // the module in the logo's dot-matrix style (digits red)
                                let k = if kicker.is_empty() { "PAGE".to_owned() } else { kicker.to_uppercase() };
                                let (kr, _) = ui.allocate_exact_size(Vec2::new(boot::dots_width(&k, 2.0), 2.0 * 7.0), Sense::hover());
                                boot::paint_dots(ui.painter(), kr.min, &k, 2.0, FG);
                                ui.add_space(4.0);
                                match editing.as_mut().filter(|e| e.id == w) {
                                    Some(e) => editor::edit_ui_font(ui, e, &d.kb, FontId::new(TITLE_TEXT, bold())),
                                    None => {
                                        let st = render::Style { size: TITLE_TEXT, color: FG_BRIGHT, bold: true, bullet: None };
                                        render::line_base(ui, &d.kb, &mut self.math, &d.kb.line_of(&w), &st);
                                    }
                                }
                            });
                            let br = banner.response.rect;
                            ui.painter().rect_filled(Rect::from_min_max(Pos2::new(br.left(), br.bottom() - 2.0), br.right_bottom()), 0.0, if on_title { RED } else { GREY1 });
                            let click = ui.interact(br, egui::Id::new("title-banner"), Sense::click());
                            if click.clicked() {
                                self.on_title = true;
                                self.focus = Focus::Notes;
                                self.row_clicked = true;
                            }
                            if on_title && self.scroll_notes {
                                click.scroll_to_me(self.scroll_align);
                            }
                            ui.add_space(18.0);
                            let mut rects: Vec<Rect> = Vec::with_capacity(rows.len());
                            let mut bases: Vec<Option<f32>> = Vec::with_capacity(rows.len());
                            for (i, (id, depth)) in rows.iter().enumerate() {
                                let sel = i == self.note_cur && !self.on_title;
                                let kids = !d.kb.children(Some(id)).is_empty();
                                let folded = self.folded.contains(id);
                                // the bullet being typed shows its heading as it will be (`## ` typed)
                                let heading = match editing.as_ref().filter(|e| &e.id == id) {
                                    Some(e) => e.heading,
                                    None => d.kb.heading(id),
                                };
                                if heading.is_some() && i > 0 {
                                    ui.add_space(8.0);
                                }
                                let math = &mut self.math;
                                let mut refs = vec![];
                                let mut base = None;
                                let marked = vis.is_some_and(|(a, b)| i >= a && i <= b);
                                let resp = row_ext(ui, ("n", id), sel, focused, *depth as f32 * 22.0, marked, |ui| {
                                    if let Some(e) = editing.as_mut().filter(|e| &e.id == id) {
                                        // keep the bullet (red) so the line doesn't jump; headings have none
                                        match heading {
                                            None => {
                                                let num = e.list.unwrap_or_else(|| d.kb.is_list_item(id)).then(|| list_number(&d.kb, id)).flatten();
                                                editor::edit_bullet(ui, num);
                                                editor::edit_ui(ui, e, &d.kb);
                                            }
                                            Some(h) => {
                                                editor::edit_ui_font(ui, e, &d.kb, FontId::new(HEADINGS[h.min(4) as usize], bold()));
                                                let hr = ui.min_rect();
                                                ui.painter().rect_filled(Rect::from_min_size(Pos2::new(hr.left() - 12.0, hr.top() + hr.height() * 0.22), Vec2::new(3.0, hr.height() * 0.56)), 0.0, RED);
                                            }
                                        }
                                        return;
                                    }
                                    let line = d.kb.line_of(id);
                                    match heading {
                                        Some(h) => {
                                            let st = render::Style { size: HEADINGS[h.min(4) as usize], color: FG_BRIGHT, bold: true, bullet: None };
                                            (refs, base) = render::line_base(ui, &d.kb, math, &line, &st);
                                            // a short red bar in the margin marks each heading
                                            let hr = ui.min_rect();
                                            ui.painter().rect_filled(Rect::from_min_size(Pos2::new(hr.left() - 12.0, hr.top() + hr.height() * 0.22), Vec2::new(3.0, hr.height() * 0.56)), 0.0, RED);
                                            if folded {
                                                ui.label(RichText::new(" …").color(RED).size(NOTE_TEXT));
                                            }
                                        }
                                        None => {
                                            let (b, c) = match (kids, folded) {
                                                (true, true) => ("\u{f054}", RED),
                                                (true, false) => ("•", RED),
                                                _ => ("•", COMMENT),
                                            };
                                            // ordered >>> card items show their number
                                            let b = if d.kb.is_list_item(id) { list_number(&d.kb, id).unwrap_or(b) } else { b };
                                            let st = render::Style { size: NOTE_TEXT, color: FG_BRIGHT, bold: false, bullet: Some((b, c)) };
                                            (refs, base) = render::line_base(ui, &d.kb, math, &line, &st);
                                        }
                                    }
                                });
                                if resp.clicked() {
                                    let at = resp.interact_pointer_pos();
                                    if let Some((_, rid)) = refs.iter().find(|(r, _)| at.is_some_and(|p| r.contains(p))) {
                                        clicked_ref = Some(rid.clone());
                                    }
                                }
                                rects.push(resp.rect);
                                bases.push(base);
                                self.row_rects.insert(id.clone(), resp.rect);
                                if let Some(k) = self.flash.as_ref().filter(|f| f.0.contains(id)).map(|f| f.1.elapsed().as_secs_f32() / 0.35) {
                                    if k < 1.0 {
                                        ui.painter().rect_filled(resp.rect, 0.0, RED_BRIGHT.gamma_multiply(0.28 * (1.0 - k)));
                                        ui.ctx().request_repaint();
                                    }
                                }
                                if sel && self.scroll_notes {
                                    resp.scroll_to_me(self.scroll_align);
                                }
                                if resp.clicked() {
                                    self.note_cur = i;
                                    self.on_title = false;
                                    self.focus = Focus::Notes;
                                    self.row_clicked = true;
                                }
                                if resp.double_clicked() && kids {
                                    if !self.folded.remove(id) {
                                        self.folded.insert(id.clone());
                                    }
                                }
                            }
                            indent_guides(ui, &rows, &rects, self.note_cur);
                            if self.cfg.relnum {
                                gutter_numbers(ui, &rects, &bases, (!self.on_title).then_some(self.note_cur), focused);
                            }
                            ui.add_space(ui.ctx().screen_rect().height() * 0.4);
                        });
                    });
                });
                // how far down the page: a 1px red line along the pane's top edge
                let (view, full) = (so.inner_rect.height(), so.content_size.y);
                if full > view + 1.0 {
                    let k = (so.state.offset.y / (full - view)).clamp(0.0, 1.0);
                    let r = ui.clip_rect();
                    ui.painter().rect_filled(Rect::from_min_size(r.left_top(), Vec2::new(r.width() * k, 1.0)), 0.0, RED);
                }
                self.scroll_notes = false;
                self.scroll_align = None;
                self.editing = editing;
                if let Some(r) = clicked_ref {
                    self.goto(d, &r);
                }
            });
    }

    /// Open the page holding rem `id` (its week, else its parent) with the cursor on it.
    fn goto(&mut self, d: &Loaded, id: &str) {
        if let Some(w) = &self.week {
            self.jumps.push((w.clone(), self.note_cur));
        }
        let mut chain = vec![];
        let mut cur = id.to_owned();
        let mut page = None;
        while let Some(p) = d.kb.q.get(&cur).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).map(str::to_owned) {
            if d.mods.contains(&p) {
                page = Some(cur.clone());
                break;
            }
            chain.push(p.clone());
            cur = p;
        }
        // not under a module week: show its parent (or itself if top-level)
        let page = page.unwrap_or_else(|| d.kb.q.get(id).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).map(str::to_owned).unwrap_or(id.to_owned()));
        for c in &chain {
            self.folded.remove(c);
        }
        self.week = Some(page.clone());
        let rows = note_rows(&d.kb, &page, &self.folded);
        self.note_cur = rows.iter().position(|r| r.0 == id).unwrap_or(0);
        self.on_title = false;
        self.scroll_notes = true;
        self.focus = Focus::Notes;
        self.flash_rows([id.to_owned()]);
        if let Some(m) = d.kb.module_of(&page).or_else(|| d.mods.iter().find(|m| **m == page).cloned()) {
            self.open_mods.insert(m);
        }
        self.tree_cur = tree_rows(d, &self.open_mods).iter().position(|r| r.0 == page).unwrap_or(self.tree_cur);
        self.scroll_tree = true;
    }

    /// (vim mode, pane) for the status pill.
    fn mode_pane(&self) -> (&'static str, &'static str) {
        let pane = match self.focus {
            Focus::Tree => "tree",
            Focus::Pdf => "files",
            Focus::Chat => "chat",
            Focus::Notes if self.review.is_some() => "review",
            Focus::Notes if self.cards.is_some() => "cards",
            Focus::Notes if self.view_graph => "graph",
            Focus::Notes => "notes",
        };
        let mode = match self.context() {
            "insert" | "title-insert" | "chat" => "INSERT",
            "visual" | "chat-visual" | "files-visual" => "VISUAL",
            "vbullets" | "files-vline" => "V-LINE",
            _ => "NORMAL",
        };
        (mode, pane)
    }

    fn context(&self) -> &'static str {
        if self.focus == Focus::Chat && self.cfg.chat_open {
            match self.chat.vim.as_ref().map(|e| e.mode) {
                None => "chat",
                Some(editor::LineMode::Visual(_)) => "chat-visual",
                Some(_) => "chat-normal",
            }
        } else if let Some(e) = &self.editing {
            let title = self.week.as_deref() == Some(e.id.as_str());
            match e.mode {
                editor::LineMode::Insert if title => "title-insert",
                editor::LineMode::Insert => "insert",
                editor::LineMode::Normal if title => "title",
                editor::LineMode::Normal => "notes",
                editor::LineMode::Visual(_) => "visual",
            }
        } else if self.visual.is_some() && self.focus == Focus::Notes {
            "vbullets"
        } else if self.focus == Focus::Tree {
            "tree"
        } else if self.focus == Focus::Pdf {
            match self.pdfs.tsel {
                Some(s) if s.linewise => "files-vline",
                Some(_) => "files-visual",
                None => "pdf",
            }
        } else if self.focus == Focus::Chat {
            "chat"
        } else if self.review.is_some() {
            "review"
        } else if self.cards.is_some() {
            "cards"
        } else if self.view_graph {
            "graph"
        } else {
            "notes"
        }
    }

    fn which_key(&self, ctx: &egui::Context) {
        if self.pending.is_empty() || !matches!(self.overlay, Overlay::None) {
            return;
        }
        let items = keys::which(&self.pending, self.context());
        if items.is_empty() {
            return;
        }
        let screen = ctx.screen_rect();
        // hug the content: key column as wide as the longest key
        let measure = |t: &str| ctx.fonts(|g| g.layout_no_wrap(t.to_owned(), FontId::proportional(13.0), FG).size().x);
        let kw = items.iter().map(|(k, _)| measure(k)).fold(0.0, f32::max) + 14.0;
        let dw = items.iter().map(|(_, w)| measure(w)).fold(0.0, f32::max);
        let width = (kw + dw + 12.0).max(120.0);
        let at = Pos2::new(screen.right() - width - 32.0, screen.bottom() - STATUS_H - 12.0);
        egui::Area::new(egui::Id::new("which")).order(egui::Order::Foreground).pivot(Align2::LEFT_BOTTOM).fixed_pos(at).show(ctx, |ui| {
            egui::Frame::new().fill(BG_ALT).stroke((1.0, GREY1)).inner_margin(10.0).show(ui, |ui| {
                ui.set_width(width);
                ui.label(RichText::new(format!("{}…", self.pending)).color(RED_BRIGHT).family(bold()).size(13.0));
                for (k, what) in items {
                    ui.horizontal(|ui| {
                        ui.allocate_ui_with_layout(Vec2::new(kw, 18.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                            ui.set_width(kw);
                            ui.label(RichText::new(k).color(FG_BRIGHT).size(13.0));
                        });
                        ui.label(RichText::new(what).color(FG_DIM).size(13.0));
                    });
                }
            });
        });
    }

    fn overlays(&mut self, ctx: &egui::Context) {
        self.which_key(ctx);
        if let (Overlay::Find { q, items, cur, for_q }, Some(Ok(d))) = (&mut self.overlay, &self.data) {
            if for_q.as_deref() != Some(q.as_str()) {
                let here = self.week.as_ref().and_then(|w| d.kb.module_of(w));
                *items = find_items(d, q, here.as_deref());
                *for_q = Some(q.clone());
                *cur = (*cur).min(items.len().saturating_sub(1));
            }
        }
        let screen = ctx.screen_rect();
        match &self.overlay {
            Overlay::Help { scroll, tab } => {
                let (scroll, tab) = (*scroll, *tab);
                let g = &keys::HELP[tab];
                // one height for every section, so switching tabs doesn't move the box
                let most = keys::HELP.iter().map(|g| g.keys.len()).max().unwrap_or(0);
                let size = Vec2::new((screen.width() - 80.0).min(900.0), (screen.height() - 80.0).min(160.0 + most as f32 * 30.0 + 90.0).max(360.0));
                modal(ctx, "keys", screen, size, |ui| {
                    // section tabs
                    // section tabs, packed into rows by measured width
                    let f = FontId::monospace(12.5);
                    let tabs: Vec<(usize, String, f32)> = keys::HELP
                        .iter()
                        .enumerate()
                        .map(|(i, s)| {
                            let short = s.title.split(" (").next().unwrap_or(s.title).to_owned(); // "graph (ctrl-g)" -> "graph"
                            let w = ui.fonts(|g| g.layout_no_wrap(short.clone(), f.clone(), FG).size().x) + 14.0;
                            (i, short, w)
                        })
                        .collect();
                    let avail = ui.available_width();
                    let mut rows: Vec<Vec<&(usize, String, f32)>> = vec![vec![]];
                    let mut x = 0.0;
                    for t in &tabs {
                        if x + t.2 > avail && !rows.last().unwrap().is_empty() {
                            rows.push(vec![]);
                            x = 0.0;
                        }
                        x += t.2 + 4.0;
                        rows.last_mut().unwrap().push(t);
                    }
                    // same row count, but even: 8+7 instead of 11+4 (if every row still fits)
                    let per = tabs.len().div_ceil(rows.len());
                    let even: Vec<Vec<_>> = tabs.chunks(per).map(|c| c.iter().collect()).collect();
                    if even.iter().all(|r: &Vec<&(usize, String, f32)>| r.iter().map(|t| t.2 + 4.0).sum::<f32>() <= avail + 4.0) {
                        rows = even;
                    }
                    ui.spacing_mut().item_spacing.y = 4.0;
                    for r in rows {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 4.0;
                            for (i, short, w) in r {
                                let sel = *i == tab;
                                let (rect, _) = ui.allocate_exact_size(Vec2::new(*w, 22.0), Sense::hover());
                                ui.painter().rect_filled(rect, 0.0, if sel { RED } else { GREY0 });
                                ui.painter().text(rect.center(), Align2::CENTER_CENTER, short, f.clone(), if sel { BG } else { FG_DIM });
                            }
                        });
                    }
                    ui.add_space(14.0);
                    ui.label(RichText::new(g.title).color(RED_BRIGHT).family(bold()).size(17.0));
                    ui.add_space(8.0);
                    // key column as wide as this section's longest key
                    let longest = g.keys.iter().map(|(k, _)| ui.fonts(|f| f.layout_no_wrap(k.to_string(), FontId::proportional(15.0), FG).size().x)).fold(0.0, f32::max);
                    let keyw = (longest + 28.0).clamp(110.0, 300.0);
                    egui::ScrollArea::vertical().max_height(size.y - 170.0).vertical_scroll_offset(scroll as f32 * 30.0).show(ui, |ui| {
                        for (k, what) in g.keys {
                            ui.horizontal_top(|ui| {
                                ui.allocate_ui_with_layout(Vec2::new(keyw, 24.0), egui::Layout::left_to_right(egui::Align::Min), |ui| {
                                    ui.set_width(keyw);
                                    ui.add(egui::Label::new(RichText::new(*k).color(FG_BRIGHT).size(15.0)).truncate());
                                });
                                ui.add(egui::Label::new(RichText::new(*what).color(FG).size(15.0)).wrap());
                            });
                            ui.add_space(6.0);
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new(format!("h/l section ({}/{}) · 1-9 jump · j/k scroll · esc close · typing a prefix (g z d > <) shows what can follow", tab + 1, keys::HELP.len())).color(COMMENT).size(12.0));
                });
            }
            Overlay::Back { items, cur, what } => {
                let cur = *cur;
                let sections = 1 + items.iter().any(|x| x.3) as usize * (items.iter().any(|x| !x.3) as usize);
                let h = (screen.height() - 80.0).min(96.0 + items.len() as f32 * 26.0 + sections as f32 * 30.0);
                let title = format!("linking here · {}", rich::readable_str(what));
                modal(ctx, &title, screen, Vec2::new(860.0, h), |ui| {
                    egui::ScrollArea::vertical().max_height(h - 100.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, (_, text, page, is_page)) in items.iter().enumerate() {
                            if i == 0 || items[i - 1].3 != *is_page {
                                ui.add_space(if i == 0 { 0.0 } else { 10.0 });
                                ui.label(RichText::new(if *is_page { "this page" } else { "this bullet" }).color(RED).family(bold()).size(13.0));
                                ui.add_space(3.0);
                            }
                            let r = row(ui, ("back", i), i == cur, true, 0.0, |ui| {
                                ui.allocate_ui_with_layout(Vec2::new(560.0, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                    ui.set_width(560.0);
                                    ui.add(egui::Label::new(RichText::new(text).color(if i == cur { FG_BRIGHT } else { FG }).size(13.5)).truncate());
                                });
                                ui.add(egui::Label::new(RichText::new(page).color(COMMENT).size(11.5)).truncate());
                            });
                            if i == cur {
                                r.scroll_to_me(None);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new("j/k move · enter go there (ctrl-o back) · esc close").color(COMMENT).size(12.0));
                });
            }
            Overlay::Pdfs { cur, q, typing } => {
                let cur = *cur;
                let (q, typing) = (q.clone(), *typing);
                let all = self.pdfs.files.clone();
                let shown = file_matches(&all, &q);
                let n_week = self.pdfs.n_week;
                let open = self.pdfs.cur;
                let root = pdf::uni_dir();
                let h = (screen.height() - 80.0).min(150.0 + shown.len().max(4) as f32 * 26.0 + 60.0);
                modal(ctx, "files for this week", screen, Vec2::new(820.0, h), |ui| {
                    if all.is_empty() {
                        ui.label(RichText::new("no files found: open a week (anything under a week-NN folder or named week-NN in uni-git/<module>)").color(COMMENT));
                    }
                    if typing || !q.is_empty() {
                        ui.horizontal(|ui| {
                            let t = ui.label(RichText::new(format!("/ {q}")).color(FG_BRIGHT).size(14.0));
                            if typing {
                                ui.painter().rect_filled(Rect::from_min_size(t.rect.right_top() + Vec2::new(2.0, 2.0), Vec2::new(8.0, t.rect.height() - 4.0)), 0.0, RED_CURSOR);
                            }
                            ui.add_space(14.0);
                            ui.label(RichText::new(format!("{} of {}", shown.len(), all.len())).color(COMMENT).size(12.0));
                        });
                        ui.add_space(6.0);
                    }
                    egui::ScrollArea::vertical().max_height(h - 110.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (row_i, &i) in shown.iter().enumerate() {
                            let f = &all[i];
                            if q.is_empty() && (i == 0 || i == n_week) {
                                ui.add_space(if i == 0 { 0.0 } else { 10.0 });
                                ui.label(RichText::new(if i < n_week { "this week" } else { "module-wide pdfs" }).color(RED).family(bold()).size(13.0));
                                ui.add_space(3.0);
                            }
                            let name = f.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                            let rel = f.parent().and_then(|p| p.strip_prefix(&root).ok()).map(|p| p.display().to_string()).unwrap_or_default();
                            // fixed columns: kind tag · name · folder
                            let r = row(ui, ("pdfpick", i), row_i == cur, true, 0.0, |ui| {
                                let col = |ui: &mut egui::Ui, w: f32, add: &mut dyn FnMut(&mut egui::Ui)| {
                                    ui.allocate_ui_with_layout(Vec2::new(w, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                        ui.set_width(w);
                                        add(ui);
                                    });
                                };
                                col(ui, 48.0, &mut |ui| {
                                    ui.label(RichText::new(files::icon(files::kind(f))).color(if i == open { RED_BRIGHT } else { COMMENT }).size(12.0));
                                });
                                col(ui, 330.0, &mut |ui| {
                                    ui.add(egui::Label::new(RichText::new(&name).color(if row_i == cur { FG_BRIGHT } else { FG }).size(13.5)).truncate());
                                });
                                let w = ui.available_width();
                                col(ui, w, &mut |ui| {
                                    ui.add(egui::Label::new(RichText::new(&rel).color(COMMENT).size(11.5)).truncate());
                                });
                            });
                            if row_i == cur {
                                r.scroll_to_me(None);
                            }
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new(if typing { "type to filter · ctrl-n/p move · enter open · esc stop typing" } else { "j/k move · / or i filter · enter open · esc close · ] / [ in the panel step through these in order" }).color(COMMENT).size(12.0));
                });
            }
            Overlay::Find { q, items, cur, .. } => {
                let cur = *cur;
                let q = q.clone();
                let items = items.clone();
                modal(ctx, "go to", screen, Vec2::new(760.0, 120.0 + 14.0 * 26.0), |ui| {
                    ui.horizontal(|ui| {
                        let t = ui.label(RichText::new(format!("> {q}")).color(FG_BRIGHT).size(15.0));
                        ui.painter().rect_filled(Rect::from_min_size(t.rect.right_top() + Vec2::new(2.0, 2.0), Vec2::new(8.0, t.rect.height() - 4.0)), 0.0, RED_CURSOR);
                    });
                    ui.add_space(6.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, (_, label)) in items.iter().enumerate() {
                        // name on the left, where it lives in a right-aligned column
                        let (name, tag) = label.split_once("   · ").unwrap_or((label.as_str(), ""));
                        let r = row(ui, ("find", i), i == cur, true, 0.0, |ui| {
                            let w = (ui.available_width() - if tag.is_empty() { 0.0 } else { 90.0 }).max(60.0);
                            ui.allocate_ui_with_layout(Vec2::new(w, 20.0), egui::Layout::left_to_right(egui::Align::Center), |ui| {
                                ui.set_width(w);
                                ui.add(egui::Label::new(RichText::new(name).size(14.0).color(if i == cur { FG_BRIGHT } else { FG_DIM })).truncate());
                            });
                        });
                        if !tag.is_empty() {
                            ui.painter().text(r.rect.right_center() - Vec2::new(10.0, 0.0), Align2::RIGHT_CENTER, tag, FontId::monospace(12.0), if i == cur { RED } else { COMMENT });
                        }
                    }
                    if items.is_empty() {
                        ui.label(RichText::new(if q.is_empty() { "type a week, module or rem name" } else { "no matches" }).color(COMMENT));
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("type to filter · ctrl-n/p or tab move · enter go · esc close").color(COMMENT).size(12.0));
                });
            }
            Overlay::Link(lp) => {
                // closest matches first; show a window of rows around the cursor
                const ROWS: usize = 14;
                let start = lp.cur.saturating_sub(ROWS / 2).min(lp.items.len().saturating_sub(ROWS));
                modal(ctx, "link to claude's card", screen, Vec2::new(820.0, 130.0 + lp.items.len().min(ROWS) as f32 * 28.0), |ui| {
                    ui.add(egui::Label::new(RichText::new(&lp.title).color(FG_BRIGHT).size(14.0)).truncate());
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, ((_, score), label)) in lp.items.iter().zip(&lp.labels).enumerate().skip(start).take(ROWS) {
                        row(ui, ("link", i), i == lp.cur, true, 0.0, |ui| {
                            ui.label(RichText::new(format!("{:>3}%", (score * 100.0).round() as i32)).color(COMMENT).size(12.5));
                            ui.add(egui::Label::new(RichText::new(label).size(14.0).color(if i == lp.cur { FG_BRIGHT } else { FG_DIM })).truncate());
                        });
                    }
                    if lp.items.is_empty() {
                        ui.label(RichText::new("claude's deck for this week is empty").color(COMMENT));
                    }
                    ui.add_space(8.0);
                    ui.label(RichText::new("closest first · j/k or ctrl-n/p move · enter link · esc close").color(COMMENT).size(12.0));
                });
            }
            Overlay::Db { list, cur } => {
                let cur = *cur;
                let current = self.data.as_ref().and_then(|d| d.as_ref().ok()).map(|d| d.db.clone());
                modal(ctx, "databases", screen, Vec2::new(640.0, 120.0 + list.len() as f32 * 46.0), |ui| {
                    ui.label(RichText::new("RemNote databases under ~/remnote, largest first").color(FG_DIM).size(13.0));
                    ui.add_space(8.0);
                    ui.spacing_mut().item_spacing.y = 0.0;
                    for (i, c) in list.iter().enumerate() {
                        let name = c.path.parent().and_then(|p| p.file_name()).map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let age = c
                            .modified
                            .and_then(|m| m.elapsed().ok())
                            .map(|e| match e.as_secs() {
                                s if s < 3600 => format!("{}m ago", s / 60),
                                s if s < 86400 => format!("{}h ago", s / 3600),
                                s => format!("{}d ago", s / 86400),
                            })
                            .unwrap_or_default();
                        let using = current.as_ref() == Some(&c.path);
                        row(ui, ("db", i), i == cur, true, 0.0, |ui| {
                            ui.vertical(|ui| {
                                ui.label(RichText::new(format!("{name}{}", if using { "   (open)" } else { "" })).color(if using { RED_BRIGHT } else { FG }).size(14.0));
                                ui.label(RichText::new(format!("{:.1} MB · modified {age}", c.bytes as f64 / 1e6)).color(COMMENT).size(12.0));
                            });
                        });
                    }
                    ui.add_space(10.0);
                    ui.label(RichText::new("j/k move · enter open (saved) · esc cancel").color(COMMENT).size(12.0));
                });
            }
            Overlay::Diff { scroll, quit } => {
                let Some(Ok(d)) = &self.data else { return };
                let name = |id: &str| if id.starts_with("tmp-") { "(new)".to_owned() } else { d.kb.name(id) };
                let lines: Vec<(char, String)> = self.changes.ops.iter().map(|o| commit::describe(o, &name)).collect();
                let scroll = (*scroll).min(lines.len().saturating_sub(1));
                let h = (screen.height() - 120.0).min(140.0 + lines.len() as f32 * 26.0);
                modal(ctx, &format!("staged · {} {}", lines.len(), plural(lines.len(), "change")), screen, Vec2::new(900.0, h), |ui| {
                    egui::ScrollArea::vertical().max_height(h - 110.0).show(ui, |ui| {
                        for (i, (c, t)) in lines.iter().enumerate().skip(scroll) {
                            let col = match c {
                                '+' => FG_BRIGHT,
                                '-' => RED_BRIGHT,
                                '~' => FG,
                                _ => FG_DIM,
                            };
                            ui.horizontal_top(|ui| {
                                ui.label(RichText::new(format!("{c} ")).color(if *c == '-' { RED } else { COMMENT }).size(13.5));
                                ui.add(egui::Label::new(RichText::new(t).color(col).size(13.5)).wrap());
                            });
                            let _ = i;
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new(if *quit { "enter commit to RemNote and quit · j/k scroll · esc stay · u in the outline undoes" } else { "enter commit to RemNote · j/k scroll · esc back · u in the outline undoes" }).color(COMMENT).size(12.0));
                });
            }
            Overlay::Log { entries, cur } => {
                let cur = *cur;
                let Some(Ok(d)) = &self.data else { return };
                let name = |id: &str| d.kb.name(id);
                let h = if entries.is_empty() { 150.0 } else { (screen.height() - 120.0).min(140.0 + entries.len() as f32 * 48.0).min(600.0) };
                modal(ctx, "commit log", screen, Vec2::new(900.0, h), |ui| {
                    if entries.is_empty() {
                        ui.label(RichText::new("no commits yet").color(COMMENT));
                    }
                    egui::ScrollArea::vertical().max_height(480.0).show(ui, |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        for (i, e) in entries.iter().enumerate() {
                            let when = std::time::UNIX_EPOCH + std::time::Duration::from_secs(e.time);
                            let ago = when.elapsed().map(|x| x.as_secs()).unwrap_or(0);
                            let ago = match ago {
                                s if s < 3600 => format!("{}m ago", s / 60),
                                s if s < 86400 => format!("{}h ago", s / 3600),
                                s => format!("{}d ago", s / 86400),
                            };
                            let first = e.ops.first().map(|o| commit::describe(o, &name).1).unwrap_or_default();
                            row(ui, ("log", i), i == cur, true, 0.0, |ui| {
                                ui.vertical(|ui| {
                                    ui.label(RichText::new(format!("{ago} · {} changes", e.ops.len())).color(FG).size(13.5));
                                    ui.add(egui::Label::new(RichText::new(first).color(COMMENT).size(12.0)).truncate());
                                });
                            });
                        }
                    });
                    ui.add_space(8.0);
                    ui.label(RichText::new("enter stage a revert of this commit · j/k move · esc close").color(COMMENT).size(12.0));
                });
            }
            _ => {}
        }
    }
}

/// Thin lines from each open parent down to its last child, one per level;
/// the cursor bullet's own level in red.
fn indent_guides(ui: &egui::Ui, rows: &[(String, usize)], rects: &[Rect], cur: usize) {
    let dot = ui.fonts(|f| f.glyph_width(&FontId::proportional(NOTE_TEXT - 2.0), '•'));
    let line_h = ui.fonts(|f| f.row_height(&FontId::proportional(NOTE_TEXT)));
    let sx = ui.spacing().item_spacing.x;
    let cur_parent = rows.get(cur).filter(|r| r.1 > 0).and_then(|(_, cd)| rows[..cur].iter().rposition(|r| r.1 < *cd));
    let p = ui.painter();
    for (i, (_, depth)) in rows.iter().enumerate() {
        if rows.get(i + 1).is_none_or(|r| r.1 <= *depth) {
            continue;
        }
        // last direct child: the last row one level down before the subtree ends
        let mut last = i + 1;
        for (j, r) in rows.iter().enumerate().skip(i + 1) {
            if r.1 <= *depth {
                break;
            }
            if r.1 == depth + 1 {
                last = j;
            }
        }
        let (Some(a), Some(b)) = (rects.get(i), rects.get(last)) else { continue };
        let x = (a.left() + 8.0 + *depth as f32 * 22.0 + sx + dot / 2.0).round() + 0.5;
        let top = a.top() + 3.0 + line_h + 2.0;
        let bottom = b.top() + 3.0 + line_h / 2.0;
        if bottom > top {
            let col = if cur_parent == Some(i) { RED } else { GREY0 };
            p.line_segment([Pos2::new(x, top), Pos2::new(x, bottom)], (1.0, col));
        }
    }
}

/// vim-style relative numbers left of each bullet: distance from the cursor
/// (what a count like 5j needs), the cursor row's own number in red.
/// `cur` None = the cursor is on the title: numbers count down from it.
fn gutter_numbers(ui: &egui::Ui, rects: &[Rect], bases: &[Option<f32>], cur: Option<usize>, focused: bool) {
    let f = FontId::monospace(11.5);
    let line_h = ui.fonts(|g| g.row_height(&FontId::proportional(NOTE_TEXT)));
    let p = ui.painter();
    let clip = ui.clip_rect();
    for (i, r) in rects.iter().enumerate() {
        if !clip.intersects(*r) {
            continue;
        }
        let (t, col) = match cur {
            Some(c) if i == c => ((i + 1).to_string(), if focused { RED_BRIGHT } else { FG_DIM }),
            Some(c) => (i.abs_diff(c).to_string(), GREY1),
            None => ((i + 1).to_string(), GREY1),
        };
        let g = ui.fonts(|fo| fo.layout_no_wrap(t, f.clone(), col));
        let asc = g.rows.first().and_then(|r| r.glyphs.first()).map_or(g.size().y * 0.8, |gl| gl.pos.y);
        // on the bullet's baseline, so tall maths rows don't leave the number floating above the text
        let base = bases.get(i).copied().flatten().unwrap_or(r.top() + 3.0 + line_h * 0.75);
        p.galley(Pos2::new(r.left() - 8.0 - g.size().x, base - asc), g, col);
    }
}

/// A full-width selectable row. The cursor row gets a highlight and a red left edge
/// (dim when its pane isn't focused).
fn row(ui: &mut egui::Ui, id: impl std::hash::Hash, sel: bool, focused: bool, indent: f32, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    row_ext(ui, id, sel, focused, indent, false, add)
}

/// `row`, plus `marked` for bullets inside a V selection.
fn row_ext(ui: &mut egui::Ui, id: impl std::hash::Hash, sel: bool, focused: bool, indent: f32, marked: bool, add: impl FnOnce(&mut egui::Ui)) -> egui::Response {
    let fill = match (sel || marked, focused) {
        (true, true) => SELECTION,
        (true, false) => BG_ALT,
        _ => Color32::TRANSPARENT,
    };
    let inner = egui::Frame::new().fill(fill).inner_margin(egui::Margin { left: 8, right: 6, top: 3, bottom: 3 }).show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.horizontal_top(|ui| {
            ui.add_space(indent);
            add(ui);
        });
    });
    let r = inner.response.rect;
    if sel {
        let edge = Rect::from_min_size(r.min, Vec2::new(2.0, r.height()));
        ui.painter().rect_filled(edge, 0.0, if focused { RED_CURSOR } else { GREY1 });
    }
    ui.interact(r, egui::Id::new(id), Sense::CLICK)
}

fn modal(ctx: &egui::Context, title: &str, screen: Rect, size: Vec2, add: impl FnOnce(&mut egui::Ui)) {
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("dim"))).rect_filled(screen, 0.0, Color32::from_black_alpha(170));
    let size = size.min(screen.size() - Vec2::splat(40.0));
    // just opened (not drawn last frame): a red scan line reveals it top to bottom
    let mem = egui::Id::new(("modal-seen", title));
    let pass = ctx.cumulative_pass_nr();
    let now = ctx.input(|i| i.time);
    let (last, opened): (u64, f64) = ctx.data(|d| d.get_temp(mem)).unwrap_or((0, now));
    let opened = if last + 1 < pass { now } else { opened };
    ctx.data_mut(|d| d.insert_temp(mem, (pass, opened)));
    let shown = egui::Area::new(egui::Id::new(("modal", title)))
        .order(egui::Order::Foreground)
        .fixed_pos(screen.center() - size / 2.0)
        .show(ctx, |ui| {
            egui::Frame::new().fill(BG_ALT).stroke((1.0, GREY1)).inner_margin(18.0).show(ui, |ui| {
                ui.set_min_size(size - Vec2::splat(36.0));
                ui.set_max_width(size.x - 36.0);
                ui.label(RichText::new(title).color(FG_BRIGHT).family(bold()).size(16.0));
                ui.add_space(10.0);
                add(ui);
            });
        });
    let k = ((now - opened) / 0.18) as f32;
    if k < 1.0 {
        let r = shown.response.rect;
        let y = r.top() + r.height() * (1.0 - (1.0 - k).powi(3));
        let p = ctx.layer_painter(egui::LayerId::new(egui::Order::Tooltip, egui::Id::new(("modal-scan", title))));
        p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), y), r.max), 0.0, BG);
        p.rect_filled(Rect::from_min_max(Pos2::new(r.left(), y - 1.0), Pos2::new(r.right(), y + 1.0)), 0.0, RED_BRIGHT);
        ctx.request_repaint();
    }
}

/// Undecorated windows need their own edge resizing (when not maximised).
fn edge_resize(ctx: &egui::Context) {
    if ctx.input(|i| i.viewport().maximized.unwrap_or(false) || i.viewport().fullscreen.unwrap_or(false)) {
        return;
    }
    let Some(p) = ctx.input(|i| i.pointer.hover_pos()) else { return };
    let r = ctx.screen_rect();
    let m = 5.0;
    let (l, rt, t, b) = (p.x < r.left() + m, p.x > r.right() - m, p.y < r.top() + m, p.y > r.bottom() - m);
    use CursorIcon as C;
    use ResizeDirection as D;
    let (dir, icon) = match (l, rt, t, b) {
        (true, _, true, _) => (D::NorthWest, C::ResizeNorthWest),
        (_, true, true, _) => (D::NorthEast, C::ResizeNorthEast),
        (true, _, _, true) => (D::SouthWest, C::ResizeSouthWest),
        (_, true, _, true) => (D::SouthEast, C::ResizeSouthEast),
        (true, ..) => (D::West, C::ResizeWest),
        (_, true, ..) => (D::East, C::ResizeEast),
        (_, _, true, _) => (D::North, C::ResizeNorth),
        (.., true) => (D::South, C::ResizeSouth),
        _ => return,
    };
    ctx.set_cursor_icon(icon);
    if ctx.input(|i| i.pointer.primary_pressed()) {
        ctx.send_viewport_cmd(egui::ViewportCommand::BeginResize(dir));
    }
}

/// M3M0_SHOTS=DIR saves frames at fixed times, then quits (for previews).
/// M3M0_KEYS="jjl..." replays keys after boot (so previews can show navigation).
fn shots(ctx: &egui::Context) {
    let Ok(dir) = std::env::var("M3M0_SHOTS") else { return };
    let last: f64 = std::env::var("M3M0_LAST").ok().and_then(|v| v.parse().ok()).unwrap_or(5.5);
    // M3M0_AT="2.0,2.05,..." overrides the frame times (bursts for animations)
    #[allow(non_snake_case)]
    let AT: Vec<f64> = std::env::var("M3M0_AT")
        .ok()
        .map(|v| v.split(',').filter_map(|x| x.trim().parse().ok()).collect::<Vec<f64>>())
        .filter(|v| !v.is_empty())
        .unwrap_or_else(|| vec![0.25, 0.7, 1.1, 1.45, 1.6, 1.85, 2.3, 2.9, 3.25, last]);
    let t = ctx.input(|i| i.time);
    let id = egui::Id::new("shot-n");
    let n: usize = ctx.data(|d| d.get_temp(id)).unwrap_or(0);
    for e in ctx.input(|i| i.raw.events.clone()) {
        if let egui::Event::Screenshot { image, .. } = e {
            let k: usize = ctx.data(|d| d.get_temp(egui::Id::new("shot-saved"))).unwrap_or(0);
            let px: Vec<u8> = image.pixels.iter().flat_map(|c| c.to_array()).collect();
            let _ = image::save_buffer(format!("{dir}/{k:02}.png"), &px, image.width() as u32, image.height() as u32, image::ColorType::Rgba8);
            ctx.data_mut(|d| d.insert_temp(egui::Id::new("shot-saved"), k + 1));
            if k + 1 == AT.len() {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
    }
    if n < AT.len() && t >= AT[n] {
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(Default::default()));
        ctx.data_mut(|d| d.insert_temp(id, n + 1));
    }
    ctx.request_repaint();
}

impl App {
    /// `:stage FILE`: stage text edits prepared outside m3m0 (a JSON list of
    /// `{"id", "front"?, "back"?}` with new rich text; kind unchanged), so they get
    /// reviewed in `:diff` and sent with `:w` like any edit. Rems that no longer
    /// match (missing, or `"was"` given and different) are skipped.
    /// `:wl`: send the pages holding staged rems to Claude (lint.rs).
    fn start_lint(&mut self, ctx: &egui::Context, d: &mut Loaded) {
        if self.linting.is_some() || self.committing.is_some() {
            self.msg = Some("busy: wait for the lint / commit running now".into());
            return;
        }
        if self.editing.as_ref().is_some_and(|e| e.unsaved()) {
            let id = self.finish_edit(d);
            if let Some(id) = id {
                self.cursor_to(d, &id);
            }
        }
        // staged rems still there (creates and edits)
        let mut staged: Vec<String> = vec![];
        for op in &self.changes.ops {
            if let edit::Op::Create { id, .. } | edit::Op::Update { id, .. } = op {
                if d.kb.q.contains_key(id) && !staged.contains(id) {
                    staged.push(id.clone());
                }
            }
        }
        if staged.is_empty() {
            self.msg = Some("nothing staged to lint".into());
            return;
        }
        let mut pages: Vec<String> = vec![];
        for id in &staged {
            if let Some(p) = page_of(d, id).filter(|p| !pages.contains(p)) {
                pages.push(p);
            }
        }
        let mut text = String::new();
        let mut sides: std::collections::HashMap<String, rich::Side> = Default::default();
        for p in &pages {
            text.push_str(&format!("# page: {}\n", d.kb.name(p)));
            for (id, depth) in note_rows(&d.kb, p, &HashSet::new()) {
                let mut side = rich::Side::default();
                let t = rich::line_to_text(&d.kb.line_of(&id), &|r| d.kb.name(r), &mut side);
                let mark = if staged.contains(&id) { "*" } else { " " };
                text.push_str(&format!("{mark}{id} | {depth} | {}\n", t.replace('\n', "\\n")));
                sides.insert(id, side);
            }
        }
        // terms to link: concept / descriptor fronts and headings in these modules
        let mods: Vec<Option<String>> = pages.iter().map(|p| d.kb.module_of(p)).collect();
        let mut terms: Vec<String> = d
            .kb
            .q
            .keys()
            .filter(|k| !d.kb.is_hidden(k) && mods.contains(&d.kb.module_of(k)))
            .filter(|k| matches!(d.kb.line_of(k).kind, rich::Kind::Concept | rich::Kind::Descriptor))
            .map(|k| d.kb.name(k))
            .filter(|n| (3..=50).contains(&n.chars().count()) && !n.contains(['[', ']', '$', '\n']))
            .collect();
        terms.sort();
        terms.dedup();
        terms.truncate(400);
        let rc = ctx.clone();
        let rx = lint::start(text, terms, move || rc.request_repaint());
        self.linting = Some((rx, sides));
        self.msg = Some(format!("claude is proofreading {} staged {}…", staged.len(), plural(staged.len(), "rem")));
    }

    /// Stage Claude's fixes as one undo group and open :diff on them.
    fn finish_lint(&mut self, r: Result<Vec<lint::Fix>, String>, sides: std::collections::HashMap<String, rich::Side>) {
        let fixes = match r {
            Ok(f) => f,
            Err(e) => {
                self.msg = Some(format!("lint failed: {e}"));
                return;
            }
        };
        let Some(Ok(d)) = &mut self.data else { return };
        let mut n = 0;
        let mut whys = vec![];
        self.changes.begin();
        for f in fixes {
            // only rems that were sent (a made-up id is dropped)
            let Some(side) = sides.get(&f.id) else { continue };
            let near = f.id.clone();
            let mut k = 0u64;
            let line = rich::text_to_line(&f.text.replace("\\n", "\n"), &|nm| d.kb.resolve(nm, Some(&near)), side, &mut || {
                k += 1;
                format!("{}{k}", std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_millis()).unwrap_or(0))
            });
            let before = edit::LineJson::of(&d.kb.line_of(&f.id));
            let after = edit::LineJson::of(&line);
            if before != after {
                self.changes.apply(&mut d.kb, edit::Op::Update { id: f.id.clone(), before, after });
                n += 1;
                if !f.why.is_empty() {
                    whys.push(f.why);
                }
            }
        }
        self.changes.end();
        if n == 0 {
            self.msg = Some("lint: claude found nothing to fix".into());
            return;
        }
        whys.dedup();
        self.msg = Some(format!("lint: {n} {} staged ({}) · enter commits, u undoes them", if n == 1 { "fix" } else { "fixes" }, whys.join("; ")));
        self.overlay = Overlay::Diff { scroll: 0, quit: false };
    }

    fn stage_file(&mut self, path: &str) {
        if self.committing.is_some() {
            self.msg = Some("committing… try again when it's done".into());
            return;
        }
        let Some(Ok(d)) = &mut self.data else { return };
        let path = path.strip_prefix("~/").map(|p| kb::home().join(p)).unwrap_or_else(|| path.into());
        let list: Vec<serde_json::Value> = match std::fs::read_to_string(&path).map_err(|e| e.to_string()).and_then(|s| serde_json::from_str(&s).map_err(|e| e.to_string())) {
            Ok(l) => l,
            Err(e) => {
                self.msg = Some(format!("stage: {}: {e}", path.display()));
                return;
            }
        };
        let (mut n, mut skipped) = (0, 0);
        for e in list {
            let Some(id) = e["id"].as_str() else { continue };
            if !d.kb.q.contains_key(id) {
                skipped += 1;
                continue;
            }
            let line = d.kb.line_of(id);
            let before = edit::LineJson::of(&line);
            if e.get("was").is_some_and(|w| *w != before.front) {
                skipped += 1;
                continue;
            }
            let after = edit::LineJson { kind: before.kind.clone(), front: e.get("front").cloned().unwrap_or_else(|| before.front.clone()), back: e.get("back").cloned().unwrap_or_else(|| before.back.clone()), doc: before.doc, list: None };
            if after != before {
                self.changes.apply(&mut d.kb, edit::Op::Update { id: id.to_owned(), before, after });
                n += 1;
            }
        }
        self.msg = Some(format!("staged {n} {} from {} ({skipped} skipped): :diff to review, :w to send", plural(n, "edit"), path.display()));
    }
}

/// `m3m0 apply FILE`: `:stage FILE` + `:w` without the UI (needs m3m0 closed,
/// so the plugin connects here). Rems already matching are skipped; logged to
/// the commit log like any commit, so `:log` can revert it.
fn apply_file(path: &str) -> i32 {
    let Some(db) = kb::resolve_db(Config::load().db.as_deref()) else { return 2 };
    let Ok(kb) = Kb::load(&db) else { return 2 };
    let list: Vec<serde_json::Value> = match std::fs::read_to_string(path).ok().and_then(|s| serde_json::from_str(&s).ok()) {
        Some(l) => l,
        None => {
            eprintln!("can't read {path}");
            return 2;
        }
    };
    let mut ops = vec![];
    for e in list {
        let Some(id) = e["id"].as_str().filter(|i| kb.q.contains_key(*i)) else { continue };
        let before = edit::LineJson::of(&kb.line_of(id));
        let after = edit::LineJson { kind: before.kind.clone(), front: e.get("front").cloned().unwrap_or_else(|| before.front.clone()), back: e.get("back").cloned().unwrap_or_else(|| before.back.clone()), doc: before.doc, list: None };
        if after != before {
            ops.push(edit::Op::Update { id: id.to_owned(), before, after });
        }
    }
    println!("{} edits to send", ops.len());
    if ops.is_empty() {
        return 0;
    }
    let b = bridge::Bridge::start(|| {});
    println!("waiting for the RemNote plugin (up to 90 s)…");
    if !b.wait_online(90) {
        eprintln!("plugin didn't connect");
        return 1;
    }
    let out = commit::run(&b, &ops, &std::collections::HashMap::new(), &HashSet::new());
    if out.done > 0 {
        commit::append_log(&ops[..out.done]);
    }
    println!("done {}/{}  err {:?}", out.done, ops.len(), out.err);
    out.err.is_some() as i32
}

/// `m3m0 pairs`: JSON of every module week's own cards, Claude deck cards
/// (with their link keys) and the current pairing, for bulk-linking scripts.
fn pairs_dump() -> i32 {
    let Some(db) = kb::resolve_db(Config::load().db.as_deref()) else { return 2 };
    let Ok(kb) = Kb::load(&db) else { return 2 };
    let links = deck::load_links();
    let name = |id: &str| kb.name(id);
    let mut out = vec![];
    for m in kb.children(None) {
        for w in kb.children(Some(m)) {
            let Some(n) = pdf::week_number(&kb.name(w)) else { continue };
            let files = deck::deck_files(&kb.name(m), n);
            if files.is_empty() {
                continue;
            }
            let theirs: Vec<deck::DeckCard> = files.iter().flat_map(|f| deck::parse(f)).collect();
            let mine = deck::my_cards(&kb, w);
            let pm = deck::pair(&kb, &mine, &theirs, &links);
            let text = |l: &rich::Line| rich::line_to_text(l, &name, &mut rich::Side::default());
            out.push(serde_json::json!({
                "module": kb.name(m), "week": n,
                "mine": pm.mine.iter().map(|(id, p)| serde_json::json!({"id": id, "text": text(&kb.line_of(id)), "pair": p.map(|(i, e)| serde_json::json!([i, e]))})).collect::<Vec<_>>(),
                "theirs": theirs.iter().map(|c| serde_json::json!({"key": c.key, "text": c.text, "section": c.section})).collect::<Vec<_>>(),
            }));
        }
    }
    println!("{}", serde_json::Value::Array(out));
    0
}

/// `m3m0 roundtrip`: every rem -> editable text -> back, compared with the DB.
/// Editing a line must never change what we didn't touch.
fn roundtrip() -> i32 {
    let Some(db) = kb::resolve_db(Config::load().db.as_deref()) else { return 2 };
    let kb = match Kb::load(&db) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    let name = |id: &str| kb.name(id);
    let (mut ok, mut bad) = (0, 0);
    for id in kb.q.keys() {
        let line = kb.line_of(id);
        let mut side = rich::Side::default();
        let text = rich::line_to_text(&line, &name, &mut side);
        let back = rich::text_to_line(&text, &|n| kb.resolve(n, Some(id)), &side, &mut || "NEW".into());
        let same = back.kind == line.kind && rich::to_rt(&back.front) == rich::to_rt(&line.front) && rich::to_rt(&back.back) == rich::to_rt(&line.back);
        if same {
            ok += 1;
        } else {
            bad += 1;
            if bad <= 15 {
                let cut = |v: serde_json::Value| { let s = v.to_string(); s.chars().take(240).collect::<String>() };
                println!("--- {id} {:?} -> {:?}\n text  {}\n front {} -> {}\n back  {} -> {}", line.kind, back.kind, text.chars().take(200).collect::<String>(), cut(rich::to_rt(&line.front)), cut(rich::to_rt(&back.front)), cut(rich::to_rt(&line.back)), cut(rich::to_rt(&back.back)));
            }
        }
    }
    println!("{ok} ok, {bad} differ");
    (bad > 0) as i32
}

/// After a commit: temporary ids -> the ids RemNote assigned, everywhere in the Kb.
fn rename_ids(kb: &mut Kb, m: &std::collections::HashMap<String, String>) {
    if m.is_empty() {
        return;
    }
    // tmp ids, and old ids of restored (reverted) subtrees
    let quoted: Vec<String> = m.keys().map(|k| format!("\"{k}\"")).collect();
    let touched: Vec<String> = kb
        .q
        .iter()
        .filter(|(k, v)| m.contains_key(*k) || {
            let s = v.to_string();
            quoted.iter().any(|q| s.contains(q.as_str()))
        })
        .map(|(k, _)| k.clone())
        .collect();
    for k in touched {
        if let Some(v) = kb.q.remove(&k) {
            let nk = m.get(&k).cloned().unwrap_or(k);
            let mut v = commit::map_ids(&v, m);
            v["_id"] = serde_json::json!(nk);
            kb.q.insert(nk, v);
        }
    }
    let kids = std::mem::take(&mut kb.kids);
    kb.kids = kids
        .into_iter()
        .map(|(p, v)| (p.map(|p| m.get(&p).cloned().unwrap_or(p)), v.into_iter().map(|c| m.get(&c).cloned().unwrap_or(c)).collect()))
        .collect();
}

/// `m3m0 commit-test`: run staged-style ops through commit::run against RemNote
/// on a dated scratch tree, read them back, then delete the tree (unless --keep).
fn commit_test(keep: bool) -> i32 {
    use edit::{LineJson, Op};
    use serde_json::json;
    let b = bridge::Bridge::start(|| {});
    println!("waiting for the RemNote plugin (up to 90 s)…");
    if !b.wait_online(90) {
        eprintln!("plugin didn't connect");
        return 1;
    }
    let stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_secs();
    let root = match b.call("create", json!({"parent": null, "text": [format!("m3m0 commit test {stamp}")]})) {
        Ok(r) => r["id"].as_str().unwrap_or_default().to_owned(),
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    let side = rich::Side::default();
    let lj = |t: &str| LineJson::of(&rich::text_to_line(t, &|_| None, &side, &mut || "1795".into()));
    let ops = vec![
        Op::Create { id: "tmp-1".into(), parent: root.clone(), pos: 0, line: lj("plain A") },
        Op::Create { id: "tmp-2".into(), parent: root.clone(), pos: 1, line: lj("B :: def with $x^2$ and `code`") },
        Op::Update { id: "tmp-1".into(), before: lj("plain A"), after: lj("A >> back of A") },
        Op::Create { id: "tmp-3".into(), parent: "tmp-1".into(), pos: 0, line: lj("C child of A") },
        Op::Move { id: "tmp-3".into(), from: ("tmp-1".into(), 0), to: (root.clone(), 0) },
        Op::Create { id: "tmp-4".into(), parent: root.clone(), pos: 3, line: lj("D list") },
        // ordered >>> card: numbered items (List Item power-up)
        Op::Create { id: "tmp-5".into(), parent: "tmp-4".into(), pos: 0, line: LineJson { list: Some(true), ..lj("item one") } },
        Op::Create { id: "tmp-6".into(), parent: "tmp-4".into(), pos: 1, line: LineJson { list: Some(true), ..lj("item two") } },
        Op::Update { id: "tmp-4".into(), before: lj("D list"), after: lj("D list >>>") },
        // a new item under the (now) >>> card: tagged at create
        Op::Create { id: "tmp-9".into(), parent: "tmp-4".into(), pos: 2, line: lj("item three") },
        Op::Create { id: "tmp-7".into(), parent: root.clone(), pos: 4, line: lj("## a heading") },
        Op::Delete { id: "tmp-2".into(), parent: root.clone(), pos: 2, docs: vec![] },
        // [[A|ay]]: creates an alias of A and refers through it (twice: reused)
        Op::Create { id: "tmp-8".into(), parent: root.clone(), pos: 5, line: LineJson { kind: "plain".into(), front: json!(["E sees ", {"i":"q","_id":"tmp-1","aliasText":"ay"}, " and ", {"i":"q","_id":"tmp-1","aliasText":"ay"}]), back: json!([]), doc: false, list: None } },
    ];
    let mut children = std::collections::HashMap::new();
    children.insert("tmp-4".to_string(), vec!["tmp-5".to_string(), "tmp-6".to_string()]);
    let out = commit::run(&b, &ops, &children, &HashSet::from(["tmp-9".to_string()]));
    println!("done {}/{}  err {:?}", out.done, ops.len(), out.err);
    for t in ["tmp-1", "tmp-3", "tmp-4", "tmp-5", "tmp-7", "tmp-8", "tmp-9"] {
        if let Some(id) = out.idmap.get(t) {
            match b.call("get", json!({"rem": id})) {
                Ok(g) => println!("  {t} {id}: type={} parent={} text={} back={} cards={}", g["type"], g["parent"], g["text"], g["back"], g["cards"].as_array().map_or(0, |c| c.len())),
                Err(e) => println!("  {t}: {e}"),
            }
        }
    }
    if let Some(id) = out.idmap.get("tmp-2") {
        println!("  tmp-2 (deleted) get -> {:?}", b.call("get", json!({"rem": id})).err());
    }
    // a new module: top-level create (parent ""), a week under it, renamed
    let doc = |t: &str| LineJson { doc: true, ..lj(t) };
    let mops = vec![
        Op::Create { id: "tmp-m".into(), parent: String::new(), pos: 0, line: doc(&format!("m3m0 module test {stamp}")) },
        Op::Create { id: "tmp-w".into(), parent: "tmp-m".into(), pos: 0, line: doc("Week 1") },
        Op::Update { id: "tmp-w".into(), before: doc("Week 1"), after: lj("Week 1 - renamed") },
    ];
    let mout = commit::run(&b, &mops, &Default::default(), &HashSet::new());
    println!("module: done {}/{}  err {:?}", mout.done, mops.len(), mout.err);
    for t in ["tmp-m", "tmp-w"] {
        if let Some(id) = mout.idmap.get(t) {
            match b.call("get", json!({"rem": id})) {
                Ok(g) => println!("  {t} {id}: parent={} text={}", g["parent"], g["text"]),
                Err(e) => println!("  {t}: {e}"),
            }
        }
    }
    let module = mout.idmap.get("tmp-m").cloned();
    if keep {
        println!("kept scratch tree {root}");
        if let Some(m) = &module {
            println!("kept scratch module {m} (bridge-test --cleanup {m})");
        }
    } else {
        let _ = b.call("delete", json!({"rem": root}));
        if let Some(m) = &module {
            let _ = b.call("delete", json!({"rem": m}));
        }
        println!("deleted scratch tree and module");
    }
    (out.err.is_some() || mout.err.is_some()) as i32
}

/// ctrl-t candidates: modules and weeks first, then any rem, by name.
/// ctrl-t results: modules, weeks, then any rem; best match first, ties go to the
/// module you're in (`here`), then shorter names.
fn find_items(d: &Loaded, q: &str, here: Option<&str>) -> Vec<(String, String)> {
    let ql = q.to_lowercase();
    let mut out: Vec<(u8, bool, usize, String, String)> = vec![];
    let rank = |name: &str| -> Option<u8> {
        let n = name.to_lowercase();
        if ql.is_empty() || n.starts_with(&ql) {
            Some(0)
        } else if n.contains(&ql) {
            Some(1)
        } else {
            // every word of the query somewhere in the name
            ql.split_whitespace().all(|w| n.contains(w)).then_some(2)
        }
    };
    let mut seen = HashSet::new();
    for m in &d.mods {
        let mn = d.kb.name(m);
        if let Some(r) = rank(&mn) {
            out.push((r, Some(m.as_str()) != here, mn.len(), m.clone(), format!("{mn}  (module)")));
        }
        for w in d.kb.children(Some(m)) {
            let wn = d.kb.name(w);
            if !kb::is_week_name(&wn) {
                continue;
            }
            let full = format!("{mn} / {wn}");
            if let Some(r) = rank(&full).or_else(|| rank(&wn)) {
                out.push((r, Some(m.as_str()) != here, full.len(), w.clone(), full));
                seen.insert(w.clone());
            }
        }
    }
    if !ql.is_empty() {
        for id in d.kb.q.keys() {
            if seen.contains(id) || d.mods.contains(id) {
                continue;
            }
            let n = rich::readable_str(&d.kb.name(id)).replace('\n', " ");
            if n.is_empty() || n.len() > 160 {
                continue;
            }
            if let Some(r) = rank(&n) {
                let m = d.kb.module_of(id);
                let where_ = m.as_ref().map(|m| d.kb.name(m)).unwrap_or_default();
                out.push((r + 1, m.as_deref() != here, n.len(), id.clone(), format!("{n}   · {where_}")));
            }
        }
    }
    out.sort();
    out.into_iter().take(14).map(|x| (x.3, x.4)).collect()
}

/// The open page as indented deck-syntax text (chat context).
fn page_text(kb: &Kb, page: &str) -> String {
    let mut out = format!("# {}\n", kb.name(page));
    for (id, depth) in note_rows(kb, page, &HashSet::new()) {
        let mut side = rich::Side::default();
        let t = rich::line_to_text(&kb.line_of(&id), &|r| kb.name(r), &mut side);
        out.push_str(&format!("{}- {}\n", "  ".repeat(depth), t));
    }
    out
}

/// Draw a chat answer: paragraphs with inline LaTeX, ``` code blocks.
fn answer(ui: &mut egui::Ui, kb: &Kb, math: &mut math::Math, text: &str) {
    let mut code: Option<String> = None;
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            match code.take() {
                Some(c) => {
                    egui::Frame::new().fill(BG_ALT).stroke((1.0, GREY0)).inner_margin(egui::Margin::symmetric(8, 4)).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        ui.add(egui::Label::new(RichText::new(c.trim_end()).monospace().size(NOTE_TEXT - 2.5).color(FG)).wrap());
                    });
                }
                None => code = Some(String::new()),
            }
            continue;
        }
        if let Some(c) = &mut code {
            c.push_str(line);
            c.push('\n');
            continue;
        }
        if line.trim().is_empty() {
            ui.add_space(6.0);
            continue;
        }
        let (bullet, body) = match line.trim_start().strip_prefix("- ").or_else(|| line.trim_start().strip_prefix("* ")) {
            Some(b) => (Some(("•", RED)), b),
            None => (None, line),
        };
        let (size, body, bold) = match body.strip_prefix("### ").or_else(|| body.strip_prefix("## ")).or_else(|| body.strip_prefix("# ")) {
            Some(h) => (NOTE_TEXT, h, true),
            None => (NOTE_TEXT - 1.0, body, false),
        };
        let spans = rich::inline(body, &|_| None, &rich::Side::default(), &mut || "c".into());
        let l = rich::Line { kind: rich::Kind::Plain, front: spans, back: vec![] };
        ui.horizontal_top(|ui| {
            render::line(ui, kb, math, &l, &render::Style { size, color: FG_BRIGHT, bold, bullet });
        });
    }
    if let Some(c) = code {
        ui.add(egui::Label::new(RichText::new(c).monospace().size(NOTE_TEXT - 2.5).color(FG)).wrap());
    }
}

/// "1 change", "3 changes"
/// "3." for the third numbered item among its siblings.
/// Indexes of `files` matching the fuzzy filter `q`, best first: the name
/// containing it, then the path, then its letters in order in the name. An
/// empty filter keeps the list as it is.
fn file_matches(files: &[std::path::PathBuf], q: &str) -> Vec<usize> {
    if q.is_empty() {
        return (0..files.len()).collect();
    }
    let ql = q.to_lowercase();
    let subseq = |s: &str| {
        let mut it = s.chars();
        ql.chars().filter(|c| !c.is_whitespace()).all(|c| it.any(|x| x == c))
    };
    let root = pdf::uni_dir();
    let mut hits: Vec<(u8, usize)> = vec![];
    for (i, f) in files.iter().enumerate() {
        let name = f.file_name().map(|n| n.to_string_lossy().to_lowercase()).unwrap_or_default();
        let path = f.strip_prefix(&root).unwrap_or(f).to_string_lossy().to_lowercase();
        let rank = if name.contains(&ql) {
            0
        } else if path.contains(&ql) {
            1
        } else if subseq(&name) {
            2
        } else {
            continue;
        };
        hits.push((rank, i));
    }
    hits.sort();
    hits.into_iter().map(|h| h.1).collect()
}

fn list_number(kb: &Kb, id: &str) -> Option<&'static str> {
    static NUMS: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    let p = kb.q.get(id)?.get("parent")?.as_str()?;
    // numbered items before it (it may be about to become one: typed `1. `)
    let kids = kb.children(Some(p));
    let n = kids.iter().take_while(|k| *k != id).filter(|k| kb.is_list_item(k)).count();
    NUMS.get_or_init(|| (1..=500).map(|n| format!("{n}.")).collect()).get(n).map(String::as_str)
}

/// The page (module week) a rem is on: the ancestor whose parent is a module.
fn page_of(d: &Loaded, id: &str) -> Option<String> {
    let mut cur = id.to_owned();
    while let Some(p) = d.kb.q.get(&cur).and_then(|x| x.get("parent")).and_then(|p| p.as_str()).map(str::to_owned) {
        if d.mods.contains(&p) {
            return Some(cur);
        }
        cur = p;
    }
    None
}

fn plural(n: usize, word: &str) -> String {
    if n == 1 { word.to_owned() } else { format!("{word}s") }
}

/// "remnote-68dc5b9f7e880c94ac6d230c" -> "remnote-68dc5b9f": the folder name, minus the long id tail
fn short_db(name: &str) -> String {
    match name.split_once('-') {
        Some((a, id)) if id.len() > 12 && id.chars().all(|c| c.is_ascii_hexdigit()) => format!("{a}-{}", &id[..8]),
        _ => name.to_owned(),
    }
}

/// What's wrong with `text` as the name of a week under `module` (None = fine).
/// Weeks are found by name everywhere (tree, files pane, graph, `o`), so a
/// week must start with "Week <number>" and the number must be free.
fn week_name_problem(kb: &Kb, module: &str, text: &str, except: Option<&str>) -> Option<String> {
    let Some(n) = pdf::week_number(text) else {
        return Some("a week's name starts with Week and its number: Week 3 - title".into());
    };
    let taken = kb.children(Some(module)).iter().any(|k| Some(k.as_str()) != except && pdf::week_number(&kb.name(k)) == Some(n));
    taken.then(|| format!("{} already has a Week {n}", kb.name(module)))
}

/// What's wrong with `text` as a module name (None = fine): empty, or another
/// module's name (the uni-git folder is found by name, case ignored).
fn module_name_problem(d: &Loaded, text: &str, except: Option<&str>) -> Option<String> {
    if text.is_empty() {
        return Some("type a name".into());
    }
    if kb::is_week_name(text) {
        return Some("a module can't start with Week".into());
    }
    let taken = d.mods.iter().any(|m| Some(m.as_str()) != except && d.kb.name(m).eq_ignore_ascii_case(text));
    taken.then(|| format!("there's already a module called {text}"))
}

/// What's wrong with renaming `id` (a week, a module, or any page) to `text`.
fn rename_problem(d: &Loaded, id: &str, text: &str) -> Option<String> {
    if text.is_empty() {
        return Some("a name can't be empty".into());
    }
    if d.mods.iter().any(|m| m == id) {
        return module_name_problem(d, text, Some(id));
    }
    let parent = d.kb.q.get(id).and_then(|x| x.get("parent")).and_then(|p| p.as_str());
    match parent {
        Some(m) if d.kb.is_week(id) && d.mods.iter().any(|x| x == m) => week_name_problem(&d.kb, m, text, Some(id)),
        _ => None,
    }
}
