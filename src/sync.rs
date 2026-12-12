//! `m3m0 sync`: the cards of the modules being studied (RemNote deck status
//! "Currently Studying", `ps.de_s.v.s = "Active"` on the module rem) go to
//! helm's `/remnote`, for h0urglass on the phone. One way: the phone keeps its
//! own progress and nothing comes back to RemNote. Maths is rendered here with
//! RaTeX (white on transparent, so the phone can tint it) and pictures are
//! shrunk to PNG; both are uploaded once, named by a hash of their bytes.
//!
//! Card JSON: `{id, rem, dir (f, b or a cloze id), module, path, kind: basic|cloze|list, ordered, due, q, a}`.
//! `q` and `a` are lines, a line is a list of parts:
//!   `{t, b?, i?, u?, code?, ref?, hl?}` text (`hl`: the revealed cloze),
//!   `{m, w, h, a, tex}` maths image, sizes in em of the text (a = top to baseline),
//!   `{img, w, h}` picture (pixels), `{gap: true}` a hidden cloze.
//!
//! Helm bases come from `helm` in ~/.config/m3m0/config.json (or `$M3M0_HELM`,
//! space separated), tried in order. `m3m0 sync --out DIR` writes the deck and
//! images to DIR instead of uploading.

use crate::kb::{Kb, CARD_ITEM};
use crate::rich::{ref_label, Kind, Span};
use ratex_layout::{layout, to_display_list, validate_layout, LayoutOptions};
use ratex_render::{render_to_png, RenderOptions};
use ratex_types::color::Color;
use serde_json::{json, Map, Value};
use std::collections::{HashMap, HashSet};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

/// maths font size in points and pixels per point: 60 px per em, sharp on a phone
const FS: f32 = 20.0;
const DPR: f32 = 3.0;
const PAD: f32 = 1.0;
/// pictures wider than this are scaled down
const MAX_IMG_W: u32 = 1200;

/// name -> png bytes of everything the deck refers to
type Files = HashMap<String, Vec<u8>>;

pub fn run(args: &[String]) -> i32 {
    let out = args.iter().position(|a| a == "--out").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    let cfg = crate::config::Config::load();
    let Some(db) = crate::kb::resolve_db(cfg.db.as_deref()) else {
        eprintln!("sync: no remnote.db found");
        return 1;
    };
    let kb = match Kb::load(&db) {
        Ok(k) => k,
        Err(e) => {
            eprintln!("sync: {e}");
            return 1;
        }
    };
    let mut files = Files::new();
    let deck = deck(&kb, &db, &mut files);
    let n = deck["cards"].as_array().map_or(0, Vec::len);
    let mods = deck["modules"].as_array().map(|m| m.iter().filter_map(Value::as_str).collect::<Vec<_>>().join(", ")).unwrap_or_default();
    if let Some(dir) = out {
        let _ = std::fs::create_dir_all(dir.join("img"));
        for (name, bytes) in &files {
            let _ = std::fs::write(dir.join("img").join(name), bytes);
        }
        let _ = std::fs::write(dir.join("deck.json"), serde_json::to_string_pretty(&deck).unwrap_or_default());
        println!("{n} cards from {mods}, {} images -> {}", files.len(), dir.display());
        return 0;
    }
    let bases: Vec<String> = match std::env::var("M3M0_HELM") {
        Ok(s) => s.split_whitespace().map(str::to_owned).collect(),
        Err(_) => cfg.helm.clone(),
    };
    if bases.is_empty() {
        eprintln!("sync: no helm address: add \"helm\": [\"http://host/helm/api\"] to ~/.config/m3m0/config.json");
        return 1;
    }
    let mut last = String::new();
    for base in &bases {
        match upload(base.trim_end_matches('/'), &deck, &files) {
            Ok(sent) => {
                println!("{n} cards from {mods} -> {base} ({sent} new images)");
                return 0;
            }
            Err(e) => last = format!("{base}: {e}"),
        }
    }
    eprintln!("sync: {last}");
    1
}

/// Module rems whose deck status is "Currently Studying".
pub fn studying(kb: &Kb) -> Vec<String> {
    let mut v: Vec<String> = kb
        .children(None)
        .iter()
        .filter(|i| {
            let d = &kb.q[*i];
            let s = d.pointer("/ps/de_s/v/s").or_else(|| d.pointer("/bpc/de/s/s")).and_then(Value::as_str);
            s == Some("Active")
        })
        .cloned()
        .collect();
    v.sort_by_key(|i| kb.name(i));
    v
}

fn deck(kb: &Kb, db: &Path, files: &mut Files) -> Value {
    let mods = studying(kb);
    let set: HashSet<&String> = mods.iter().collect();
    let mut maths: HashMap<String, Option<Value>> = HashMap::new();
    let mut pics: HashMap<String, Option<Value>> = HashMap::new();
    let mut cx = Cx { kb, db, files, maths: &mut maths, pics: &mut pics };
    // outline order: a depth-first walk of each module
    let mut rank: HashMap<String, usize> = HashMap::new();
    let mut stack: Vec<String> = mods.iter().rev().cloned().collect();
    while let Some(i) = stack.pop() {
        let n = rank.len();
        rank.insert(i.clone(), n);
        stack.extend(kb.children(Some(&i)).iter().rev().cloned());
    }
    let mut cards = vec![];
    for c in &kb.card_docs {
        let (Some(id), Some(rem)) = (c.get("_id").and_then(Value::as_str), c.get("rId").and_then(Value::as_str)) else { continue };
        if !kb.q.contains_key(rem) || kb.is_hidden(rem) {
            continue;
        }
        let Some(module) = kb.module_of(rem).filter(|m| set.contains(m)) else { continue };
        let dir = c.get("k").and_then(Value::as_str).unwrap_or("").rsplit('.').next().unwrap_or("f").to_owned();
        let due = c.get("n").and_then(Value::as_f64).unwrap_or(0.0) as i64;
        if let Some(mut card) = cx.card(rem, &dir) {
            card.insert("id".into(), json!(id));
            card.insert("rem".into(), json!(rem));
            card.insert("dir".into(), json!(dir));
            card.insert("module".into(), json!(kb.name(&module)));
            card.insert("path".into(), json!(path(kb, rem, &module)));
            card.insert("due".into(), json!(due));
            cards.push(Value::Object(card));
        }
    }
    let at = |c: &Value| c["rem"].as_str().and_then(|r| rank.get(r)).copied().unwrap_or(usize::MAX);
    cards.sort_by(|a, b| at(a).cmp(&at(b)).then(a["dir"].as_str().cmp(&b["dir"].as_str())).then(a["id"].as_str().cmp(&b["id"].as_str())));
    let generated = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|t| t.as_millis() as i64).unwrap_or(0);
    json!({ "generated": generated, "modules": mods.iter().map(|m| kb.name(m)).collect::<Vec<_>>(), "cards": cards })
}

/// Where a card lives, below its module: "Week 8 / Linear programs".
fn path(kb: &Kb, rem: &str, module: &str) -> String {
    let mut crumbs = vec![];
    let mut cur = rem.to_owned();
    while let Some(p) = kb.q.get(&cur).and_then(|x| x.get("parent")).and_then(Value::as_str).map(str::to_owned) {
        if p == module {
            break;
        }
        crumbs.push(kb.name(&p));
        cur = p;
    }
    crumbs.reverse();
    crumbs.join(" / ")
}

struct Cx<'a> {
    kb: &'a Kb,
    db: &'a Path,
    files: &'a mut Files,
    /// tex -> maths part (None: RaTeX can't render it, sent as text)
    maths: &'a mut HashMap<String, Option<Value>>,
    pics: &'a mut HashMap<String, Option<Value>>,
}

/// Which spans of a card side are hidden, shown highlighted, or plain.
#[derive(Clone, Copy)]
enum Cloze<'s> {
    None,
    Hide(&'s str),
    Show(&'s str),
}

impl Cx<'_> {
    fn card(&mut self, rem: &str, dir: &str) -> Option<Map<String, Value>> {
        let l = self.kb.line_of(rem);
        let mut m = Map::new();
        let (kind, q, a, ordered) = match (dir, l.kind) {
            ("f", Kind::MultiLine) => {
                let kids = self.items(rem);
                let ordered = !kids.is_empty() && kids.iter().all(|k| self.kb.is_list_item(k));
                let a: Vec<Value> = kids.iter().map(|k| self.item(k)).filter(|p| p.as_array().is_some_and(|a| !a.is_empty())).collect();
                ("list", vec![self.parts(&l.front, Cloze::None)], a, ordered)
            }
            ("f", _) => ("basic", vec![self.parts(&l.front, Cloze::None)], vec![self.parts(&l.back, Cloze::None)], false),
            ("b", _) => ("basic", vec![self.parts(&l.back, Cloze::None)], vec![self.parts(&l.front, Cloze::None)], false),
            (cid, _) => {
                let side = |cx: &mut Self, c| {
                    let mut p = cx.parts(&l.front, c);
                    if !l.back.is_empty() {
                        if let Value::Array(v) = &mut p {
                            v.push(json!({ "t": "  →  " }));
                            if let Value::Array(b) = cx.parts(&l.back, c) {
                                v.extend(b);
                            }
                        }
                    }
                    p
                };
                let q = side(self, Cloze::Hide(cid));
                let a = side(self, Cloze::Show(cid));
                ("cloze", vec![q], vec![a], false)
            }
        };
        // nothing to ask, or nothing to answer (a heading with an empty back)
        let empty = |v: &Vec<Value>| v.iter().all(|l| l.as_array().is_none_or(Vec::is_empty));
        if empty(&q) || empty(&a) {
            return None;
        }
        m.insert("kind".into(), json!(kind));
        m.insert("ordered".into(), json!(ordered));
        m.insert("q".into(), Value::Array(q));
        m.insert("a".into(), Value::Array(a));
        Some(m)
    }

    /// The answer lines of a multi-line card: its card-item children (all
    /// children if none is tagged).
    fn items(&self, rem: &str) -> Vec<String> {
        let kids = self.kb.children(Some(rem));
        let tagged: Vec<String> = kids
            .iter()
            .filter(|k| {
                self.kb.q.get(*k).is_some_and(|d| d.get("tp").and_then(|t| t.get(CARD_ITEM)).is_some() || d.pointer("/apu/w/v").and_then(Value::as_bool) == Some(true))
            })
            .cloned()
            .collect();
        if tagged.is_empty() { kids.to_vec() } else { tagged }
    }

    fn item(&mut self, rem: &str) -> Value {
        let l = self.kb.line_of(rem);
        let mut p = self.parts(&l.front, Cloze::None);
        if !l.back.is_empty() {
            if let Value::Array(v) = &mut p {
                let sep = match l.kind {
                    Kind::Concept => " :: ",
                    Kind::Descriptor => " ;; ",
                    _ => " → ",
                };
                v.push(json!({ "t": sep }));
                if let Value::Array(b) = self.parts(&l.back, Cloze::None) {
                    v.extend(b);
                }
            }
        }
        p
    }

    fn parts(&mut self, spans: &[Span], cloze: Cloze) -> Value {
        let mut out: Vec<Value> = vec![];
        for s in spans {
            let c = match s {
                Span::Text { cloze, .. } | Span::Latex { cloze, .. } | Span::Ref { cloze, .. } => cloze.as_deref(),
                Span::Opaque(_) => None,
            };
            let hl = match (cloze, c) {
                (Cloze::Hide(id), Some(c)) if c == id => {
                    // one gap per cloze, however many spans it covers
                    if out.last().and_then(|p| p.get("gap")).is_none() {
                        out.push(json!({ "gap": true }));
                    }
                    continue;
                }
                (Cloze::Show(id), Some(c)) => c == id,
                _ => false,
            };
            let mut p = match s {
                Span::Text { t, b, i, u, code, .. } => {
                    if t.is_empty() {
                        continue;
                    }
                    let mut o = json!({ "t": t });
                    for (k, on) in [("b", b), ("i", i), ("u", u), ("code", code)] {
                        if *on {
                            o[k] = json!(true);
                        }
                    }
                    o
                }
                Span::Latex { tex, .. } => self.math(tex),
                Span::Ref { id, extra, .. } => json!({ "t": ref_label(id, extra, &|i| self.kb.name(i)), "ref": true }),
                Span::Opaque(v) => match v.get("i").and_then(Value::as_str) {
                    Some("i") => match self.pic(v.get("url").and_then(Value::as_str).unwrap_or("")) {
                        Some(p) => p,
                        None => continue,
                    },
                    _ => continue,
                },
            };
            if hl {
                p["hl"] = json!(true);
            }
            out.push(p);
        }
        Value::Array(out)
    }

    fn math(&mut self, tex: &str) -> Value {
        if let Some(v) = self.maths.get(tex) {
            return v.clone().unwrap_or_else(|| json!({ "t": format!("${tex}$"), "code": true }));
        }
        let r = std::panic::catch_unwind(|| render_math(tex)).unwrap_or_else(|_| Err("panic".into()));
        let v = r.ok().map(|(png, w, h, a)| {
            let name = format!("{:016x}.png", fnv(&png));
            self.files.insert(name.clone(), png);
            let em = |x: f32| (x as f64 * 1000.0).round() / 1000.0;
            json!({ "m": name, "w": em(w), "h": em(h), "a": em(a), "tex": tex })
        });
        self.maths.insert(tex.to_owned(), v);
        self.math(tex)
    }

    /// A picture from RemNote's files folder (`%LOCAL_FILE%<name>`), shrunk to PNG.
    fn pic(&mut self, url: &str) -> Option<Value> {
        if let Some(v) = self.pics.get(url) {
            return v.clone();
        }
        let v = (|| {
            let name = url.strip_prefix("%LOCAL_FILE%")?;
            let dir = self.db.parent()?.join("files");
            let path = std::fs::read_dir(&dir).ok()?.flatten().map(|e| e.path()).find(|p| p.file_name().and_then(|f| f.to_str()).is_some_and(|f| f.starts_with(name)))?;
            let mut img = image::open(&path).ok()?;
            if img.width() > MAX_IMG_W {
                img = img.resize(MAX_IMG_W, u32::MAX, image::imageops::FilterType::Triangle);
            }
            let mut png = std::io::Cursor::new(vec![]);
            img.write_to(&mut png, image::ImageFormat::Png).ok()?;
            let png = png.into_inner();
            let name = format!("{:016x}.png", fnv(&png));
            let (w, h) = (img.width(), img.height());
            self.files.insert(name.clone(), png);
            Some(json!({ "img": name, "w": w, "h": h }))
        })();
        self.pics.insert(url.to_owned(), v.clone());
        v
    }
}

/// png bytes, then width, height and top-to-baseline, in em
fn render_math(tex: &str) -> Result<(Vec<u8>, f32, f32, f32), String> {
    let ast = ratex_parser::parser::parse(tex).map_err(|e| format!("{e}"))?;
    let lbox = layout(&ast, &LayoutOptions::default().with_color(Color::new(1.0, 1.0, 1.0, 1.0)));
    validate_layout(&lbox)?;
    let dl = to_display_list(&lbox);
    let ascent = PAD + dl.height as f32 * FS;
    let png = render_to_png(&dl, &RenderOptions { font_size: FS, padding: PAD, background_color: Color::new(0.0, 0.0, 0.0, 0.0), font_dir: String::new(), device_pixel_ratio: DPR })?;
    let img = image::load_from_memory_with_format(&png, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    let px_em = FS * DPR;
    Ok((png, img.width() as f32 / px_em, img.height() as f32 / px_em, ascent / FS))
}

/// FNV-1a: a stable name for a file's bytes
fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf29ce484222325u64, |h, x| (h ^ *x as u64).wrapping_mul(0x100000001b3))
}

fn curl(args: &[&str], body: Option<&[u8]>) -> Result<String, String> {
    let bin = ["/usr/bin/curl", "/bin/curl"].into_iter().find(|p| Path::new(p).exists()).unwrap_or("curl");
    let mut c = Command::new(bin);
    c.args(["-fsS", "--max-time", "30"]).args(args).stdout(Stdio::piped()).stderr(Stdio::piped());
    if body.is_some() {
        c.args(["--data-binary", "@-"]).stdin(Stdio::piped());
    }
    let mut ch = c.spawn().map_err(|e| format!("curl: {e}"))?;
    if let (Some(b), Some(mut i)) = (body, ch.stdin.take()) {
        i.write_all(b).map_err(|e| e.to_string())?;
    }
    let o = ch.wait_with_output().map_err(|e| e.to_string())?;
    if !o.status.success() {
        return Err(String::from_utf8_lossy(&o.stderr).trim().to_owned());
    }
    Ok(String::from_utf8_lossy(&o.stdout).into_owned())
}

/// Images the server lacks first, then the deck (which drops unused ones).
fn upload(base: &str, deck: &Value, files: &Files) -> Result<usize, String> {
    let have: HashSet<String> = serde_json::from_str::<Vec<String>>(&curl(&["--connect-timeout", "4", &format!("{base}/remnote/img")], None)?).map_err(|e| e.to_string())?.into_iter().collect();
    let mut sent = 0;
    for (name, bytes) in files {
        if !have.contains(name) {
            curl(&["-X", "PUT", "-H", "Content-Type: image/png", &format!("{base}/remnote/img/{name}")], Some(bytes))?;
            sent += 1;
        }
    }
    let body = serde_json::to_vec(deck).map_err(|e| e.to_string())?;
    curl(&["-X", "PUT", "-H", "Content-Type: application/json", "-o", "/dev/null", &format!("{base}/remnote")], Some(&body))?;
    Ok(sent)
}
