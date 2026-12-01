// Project MK Launcher: a cinematic local front end for the xcl scripts in <root>\work.
// PLAY runs work\launch-vibr.ps1 -Fast -Ports (VI-BR-PORT; original game files held read-only).
// PRELOAD runs its -Warm mode (shaders and pipelines ahead of time); REBUILD builds VI-BR-PORT.
// ENGINE switches PLAY / PRELOAD / REBUILD / RUN LOGS between VI-BR-PORT and trustno1-coder VIctory-NVIDIA
// (D:\VictoryNvidia-Source, launch-victorynvidia.ps1); the line under the title shows live fps while a game runs.
// Nothing here touches the original game files.
//   --write-icon <path.ico>   write the app icon and exit
//   --snapshot <path.png>     render ~4.5 s of the intro, save that frame and exit
#![windows_subsystem = "windows"]

use ab_glyph::{Font, FontVec, OutlineCurve, VariableFont};
use std::collections::HashMap;
use std::ffi::c_void;
use std::io::{Read, Seek, SeekFrom, Write};
use std::num::NonZeroU32;
use std::path::{Path as FsPath, PathBuf};
use std::rc::Rc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tiny_skia::{
    Color, FillRule, FilterQuality, GradientStop, LineCap, LinearGradient, Paint, Path, PathBuilder, Pattern, Pixmap,
    PixmapPaint, Point, PremultipliedColorU8, RadialGradient, Rect, Shader, SpreadMode, Stroke, Transform,
};
use winit::application::ApplicationHandler;
use winit::dpi::{LogicalSize, PhysicalPosition};
use winit::event::{ElementState, MouseButton, WindowEvent};
use winit::event_loop::{ActiveEventLoop, ControlFlow, EventLoop};
use winit::window::{CursorIcon, Icon, Window, WindowId};

const W: f32 = 1040.0;
const H: f32 = 600.0;
const HZ: f32 = 382.0; // horizon
const SUN_X: f32 = 800.0;
const TITLE: &str = "Project MK Launcher";
const GOLD: (u8, u8, u8) = (242, 200, 120);
const INK: (u8, u8, u8) = (12, 10, 22);

// ---------------------------------------------------------------- drawing helpers
fn c(a: f32, r: u8, g: u8, b: u8) -> Color {
    Color::from_rgba8(r, g, b, a.clamp(0.0, 255.0) as u8)
}
fn cg(a: f32, k: (u8, u8, u8)) -> Color {
    c(a, k.0, k.1, k.2)
}
fn ease(p: f32) -> f32 {
    let p = p.clamp(0.0, 1.0);
    1.0 - (1.0 - p).powi(3)
}
fn lerp(a: f32, b: f32, k: f32) -> f32 {
    a + (b - a) * k
}
fn solid(col: Color) -> Paint<'static> {
    let mut p = Paint::default();
    p.set_color(col);
    p.anti_alias = true;
    p
}
fn shader_paint(sh: Shader<'static>) -> Paint<'static> {
    let mut p = Paint::default();
    p.shader = sh;
    p.anti_alias = true;
    p
}
fn stops(v: &[(f32, Color)]) -> Vec<GradientStop> {
    v.iter().map(|(p, c)| GradientStop::new(*p, *c)).collect()
}
fn lin(x0: f32, y0: f32, x1: f32, y1: f32, v: &[(f32, Color)]) -> Paint<'static> {
    match LinearGradient::new(Point::from_xy(x0, y0), Point::from_xy(x1, y1), stops(v), SpreadMode::Pad, Transform::identity()) {
        Some(s) => shader_paint(s),
        None => solid(v[0].1),
    }
}
/// Elliptical radial gradient centred at (cx, cy).
fn glow(cx: f32, cy: f32, rx: f32, ry: f32, v: &[(f32, Color)]) -> Paint<'static> {
    let ts = Transform::from_row(rx, 0.0, 0.0, ry, cx, cy);
    match RadialGradient::new(Point::from_xy(0.0, 0.0), Point::from_xy(0.0, 0.0), 1.0, stops(v), SpreadMode::Pad, ts) {
        Some(s) => shader_paint(s),
        None => solid(v[0].1),
    }
}
fn rect_path(x: f32, y: f32, w: f32, h: f32) -> Option<Path> {
    Rect::from_xywh(x, y, w.max(0.01), h.max(0.01)).map(PathBuilder::from_rect)
}
fn rrect(x: f32, y: f32, w: f32, h: f32, r: f32) -> Option<Path> {
    let r = r.min(w / 2.0).min(h / 2.0).max(0.0);
    let k = 0.5523 * r;
    let mut pb = PathBuilder::new();
    pb.move_to(x + r, y);
    pb.line_to(x + w - r, y);
    pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
    pb.line_to(x + w, y + h - r);
    pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
    pb.line_to(x + r, y + h);
    pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
    pb.line_to(x, y + r);
    pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
    pb.close();
    pb.finish()
}
fn poly(pts: &[(f32, f32)]) -> Option<Path> {
    let mut pb = PathBuilder::new();
    for (i, (x, y)) in pts.iter().enumerate() {
        if i == 0 {
            pb.move_to(*x, *y)
        } else {
            pb.line_to(*x, *y)
        }
    }
    pb.close();
    pb.finish()
}
fn fill(pm: &mut Pixmap, p: Option<Path>, paint: &Paint, ts: Transform) {
    if let Some(p) = p {
        pm.fill_path(&p, paint, FillRule::Winding, ts, None);
    }
}
fn stroke(pm: &mut Pixmap, p: Option<Path>, w: f32, col: Color, ts: Transform) {
    if let Some(p) = p {
        let st = Stroke { width: w, line_cap: LineCap::Round, ..Default::default() };
        pm.stroke_path(&p, &solid(col), &st, ts, None);
    }
}
fn line(pm: &mut Pixmap, x0: f32, y0: f32, x1: f32, y1: f32, w: f32, col: Color, ts: Transform) {
    let mut pb = PathBuilder::new();
    pb.move_to(x0, y0);
    pb.line_to(x1, y1);
    stroke(pm, pb.finish(), w, col, ts);
}
struct Rng(u64);
impl Rng {
    fn f(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 24) as f32
    }
}

// ---------------------------------------------------------------- text (glyph outlines -> paths)
#[derive(Clone, Copy)]
enum F {
    Heavy,
    Ui,
    Bold,
}
struct Shape {
    glyphs: Vec<Path>,
    width: f32,
}
struct Text {
    heavy: FontVec,
    ui: FontVec,
    bold: FontVec,
    cache: HashMap<(u8, String, u32, u32), Rc<Shape>>,
}
fn load_font(files: &[&str], axes: &[(&[u8; 4], f32)]) -> FontVec {
    for f in files {
        let windir = std::env::var("WINDIR").unwrap_or_else(|_| r"C:\Windows".into());
        if let Ok(bytes) = std::fs::read(format!("{windir}\\Fonts\\{f}")) {
            if let Ok(mut font) = FontVec::try_from_vec(bytes) {
                for (tag, v) in axes {
                    font.set_variation(tag, *v);
                }
                return font;
            }
        }
    }
    panic!("no usable font in C:\\Windows\\Fonts");
}
impl Text {
    fn load() -> Text {
        Text {
            heavy: load_font(&["bahnschrift.ttf", "seguibl.ttf", "arialbd.ttf"], &[(b"wght", 700.0), (b"wdth", 75.0)]),
            ui: load_font(&["bahnschrift.ttf", "segoeui.ttf", "arial.ttf"], &[(b"wght", 350.0), (b"wdth", 100.0)]),
            bold: load_font(&["bahnschrift.ttf", "seguisb.ttf", "arialbd.ttf"], &[(b"wght", 600.0), (b"wdth", 100.0)]),
            cache: HashMap::new(),
        }
    }
    fn shape(&mut self, f: F, s: &str, px: f32, track: f32) -> Rc<Shape> {
        let key = (f as u8, s.to_string(), px.to_bits(), track.to_bits());
        if let Some(v) = self.cache.get(&key) {
            return v.clone();
        }
        if self.cache.len() > 400 {
            self.cache.clear();
        }
        let font = match f {
            F::Heavy => &self.heavy,
            F::Ui => &self.ui,
            F::Bold => &self.bold,
        };
        let upe = font.units_per_em().unwrap_or(1000.0);
        let k = px / upe;
        let mut x = 0.0f32;
        let mut prev = None;
        let mut glyphs = Vec::new();
        for ch in s.chars() {
            let id = font.glyph_id(ch);
            if let Some(p) = prev {
                x += font.kern_unscaled(p, id) * k;
            }
            if let Some(ol) = font.outline(id) {
                let ox = x;
                let m = |p: ab_glyph::Point| (ox + p.x * k, -p.y * k);
                let mut pb = PathBuilder::new();
                let mut last: Option<(f32, f32)> = None;
                for cv in &ol.curves {
                    let (a, end) = match cv {
                        OutlineCurve::Line(a, b) => (*a, *b),
                        OutlineCurve::Quad(a, _, b) => (*a, *b),
                        OutlineCurve::Cubic(a, _, _, b) => (*a, *b),
                    };
                    let sa = m(a);
                    let jump = match last {
                        Some(l) => (l.0 - sa.0).abs() > 0.001 || (l.1 - sa.1).abs() > 0.001,
                        None => true,
                    };
                    if jump {
                        if last.is_some() {
                            pb.close();
                        }
                        pb.move_to(sa.0, sa.1);
                    }
                    match cv {
                        OutlineCurve::Line(_, b) => {
                            let q = m(*b);
                            pb.line_to(q.0, q.1)
                        }
                        OutlineCurve::Quad(_, c1, b) => {
                            let (q1, q) = (m(*c1), m(*b));
                            pb.quad_to(q1.0, q1.1, q.0, q.1)
                        }
                        OutlineCurve::Cubic(_, c1, c2, b) => {
                            let (q1, q2, q) = (m(*c1), m(*c2), m(*b));
                            pb.cubic_to(q1.0, q1.1, q2.0, q2.1, q.0, q.1)
                        }
                    }
                    last = Some(m(end));
                }
                pb.close();
                if let Some(p) = pb.finish() {
                    glyphs.push(p);
                }
            }
            x += font.h_advance_unscaled(id) * k + track;
            prev = Some(id);
        }
        let sh = Rc::new(Shape { glyphs, width: (x - track).max(0.0) });
        self.cache.insert(key, sh.clone());
        sh
    }
}
fn draw_shape(pm: &mut Pixmap, sh: &Shape, x: f32, y: f32, paint: &Paint, ts: Transform) {
    let t = ts.pre_translate(x, y);
    for g in &sh.glyphs {
        pm.fill_path(g, paint, FillRule::Winding, t, None);
    }
}

// ---------------------------------------------------------------- engines
/// One runtime the launcher can start. Scripts are absolute or relative to <root>\work.
struct Engine {
    name: &'static str,
    /// The game's victory.exe lives under this folder (lower case, for matching).
    exe_dir: &'static str,
    play: (&'static str, &'static [&'static str]),
    preload: (&'static str, &'static [&'static str]),
    /// Folder holding the run folders and their name prefix (None: <root>\work).
    runs: (Option<&'static str>, &'static str),
    git_head: &'static str,
}
/// VI-BR-PORT, when its code is in <root>\work\VI-BR-PORT.
const VIBR: Engine = Engine {
    name: "VI-BR-PORT",
    exe_dir: r"\work\vi-br-port\",
    // Always 1920x1080: the warmed pipelines (PRELOAD) are for that output size, and
    // another size makes the title ask for ~4,000 pipelines that are not there
    // (10-12 fps while they build, run 2026-11-26 18:02 at 1600x900).
    play: ("launch-vibr.ps1", &["-Upstream", "-Cache", "vibr-cache-1129", "-Seconds", "0", "-Display", "1920x1080"]),
    preload: ("launch-vibr.ps1", &["-Upstream", "-Cache", "vibr-cache-1129", "-Warm", "-Display", "1920x1080"]),
    runs: (None, "vibr-run-"),
    git_head: r"VI-BR-PORT\.git\HEAD",
};
/// Shown when no build is installed yet (a fresh download): PLAY sends you to ADD A BUILD.
const NO_BUILD: Engine = Engine {
    name: "NO BUILD YET",
    exe_dir: "\u{0}",
    play: ("", &[]),
    preload: ("", &[]),
    runs: (None, "\u{0}"),
    git_head: "",
};
/// The installed builds: VI-BR-PORT, VICTORY-NVIDIA and the ones added in BUILDS
/// (work\launcher-repos.txt). Never empty: NO_BUILD when there is none.
static ENGINE_LIST: std::sync::RwLock<Vec<&'static Engine>> = std::sync::RwLock::new(Vec::new());
fn engines() -> Vec<&'static Engine> {
    let g = ENGINE_LIST.read().unwrap();
    if g.is_empty() {
        vec![&NO_BUILD]
    } else {
        g.clone()
    }
}
/// "VISUAL STUDIO BUILD TOOLS" -> "Visual Studio Build Tools" (GIT stays Git).
fn title_case(s: &str) -> String {
    s.split(' ').map(|w| { let mut c = w.chars(); c.next().map(|f| f.to_string() + &c.as_str().to_lowercase()).unwrap_or_default() }).collect::<Vec<_>>().join(" ")
}
/// This launcher's version (Cargo.toml); a GitHub release with a higher tag is an update.
const VERSION: &str = env!("CARGO_PKG_VERSION");
/// Whether `tag` ("v1.2.0") is a higher version than `than` ("1.1.0").
fn newer_version(tag: &str, than: &str) -> bool {
    let parts = |v: &str| -> Vec<u32> { v.trim().trim_start_matches(['v', 'V']).split('.').map(|x| x.trim().parse().unwrap_or(0)).collect() };
    let (mut a, mut b) = (parts(tag), parts(than));
    let n = a.len().max(b.len());
    a.resize(n, 0);
    b.resize(n, 0);
    a > b
}
fn leak(s: String) -> &'static str {
    Box::leak(s.into_boxed_str())
}
/// Brings the build list up to date with what is installed. VICTORY-NVIDIA runs its own launch
/// script; every added build runs the NVIDIA script with its own -Base (data, cache, runs) and
/// -Repo (code): the NVIDIA build's copy, or work\launch-victorynvidia.ps1 without one.
fn sync_engines(work: &FsPath) {
    let text = std::fs::read_to_string(work.join("launcher-repos.txt")).unwrap_or_default();
    let rows: Vec<Vec<String>> = text
        .lines()
        .map(|l| l.trim().trim_start_matches('\u{feff}'))
        .filter(|l| !l.starts_with('#') && l.contains('|'))
        .map(|l| l.split('|').map(str::to_string).collect())
        .filter(|f: &Vec<String>| f.len() >= 5)
        .collect();
    let nv_base = rows.iter().find(|f| f[3] == "nvidia" && !f[4].is_empty()).map(|f| f[4].clone());
    let nv_script = match &nv_base {
        Some(b) => format!("{b}\\launch-victorynvidia.ps1"),
        None => work.join("launch-victorynvidia.ps1").to_string_lossy().into_owned(),
    };
    let mut list = ENGINE_LIST.write().unwrap();
    let mut changed = false;
    // a build taken off the list (DELETE BUILD) goes from the launcher too
    let before = list.len();
    list.retain(|e| e.name == NO_BUILD.name || rows.iter().any(|f| f[0] == e.name));
    changed |= list.len() != before;
    let vibr_row = rows.iter().any(|f| f[3] == "vibr");
    if vibr_row && work.join("VI-BR-PORT").join(".git").exists() && !list.iter().any(|e| e.name == VIBR.name) {
        list.push(&VIBR);
        changed = true;
    }
    if let Some(base) = &nv_base {
        let slot = list.iter().position(|e| e.name == "VICTORY-NVIDIA");
        if slot.is_none_or(|i| list[i].play.0 != nv_script) {
            let nv: &'static str = leak(nv_script.clone());
            let e: &'static Engine = Box::leak(Box::new(Engine {
                name: "VICTORY-NVIDIA",
                exe_dir: leak(format!("{}\\", base.to_lowercase())),
                play: (nv, &["-Seconds", "0"]),
                preload: (nv, &["-Warm"]),
                runs: (Some(leak(format!("{base}\\runs"))), "run-"),
                git_head: leak(format!("{base}\\VIctory-NVIDIA\\.git\\HEAD")),
            }));
            match slot {
                Some(i) => list[i] = e,
                None => list.push(e),
            }
            changed = true;
        }
    }
    let mut fork_script: Option<&'static str> = None;
    for f in &rows {
        if (f[3] != "fork" && f[3] != "leonida") || list.iter().any(|e| e.name == f[0]) {
            continue;
        }
        // Leonida builds (ProjectLeonida/mandy and forks) run through work\launch-leonida.ps1, VIctory forks the NVIDIA script
        let nv = if f[3] == "leonida" { leak(work.join("launch-leonida.ps1").to_string_lossy().into_owned()) } else { *fork_script.get_or_insert_with(|| leak(nv_script.clone())) };
        let (name, dir, base) = (leak(f[0].to_string()), f[1].to_string(), f[4].to_string());
        let (b, d) = (leak(base.clone()), leak(dir.clone()));
        let play: &'static [&'static str] = Box::leak(vec!["-Seconds", "0", "-Base", b, "-Repo", d].into_boxed_slice());
        let pre: &'static [&'static str] = Box::leak(vec!["-Warm", "-Base", b, "-Repo", d].into_boxed_slice());
        list.push(Box::leak(Box::new(Engine {
            name,
            exe_dir: leak(format!("{}\\", dir.to_lowercase())),
            play: (nv, play),
            preload: (nv, pre),
            runs: (Some(leak(format!("{base}\\runs"))), "run-"),
            git_head: leak(format!("{dir}\\.git\\HEAD")),
        })));
        changed = true;
    }
    // the placeholder goes once a real build is there (it was first, so the pick moves to that build)
    if changed && list.len() > 1 {
        list.retain(|e| e.name != NO_BUILD.name);
    }
    if list.is_empty() {
        list.push(&NO_BUILD);
    }
}
/// Where the game is (chosen at first start); every build reads it, none writes to it.
fn game_folder_file() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("ProjectMK").join("game-folder.txt")
}
fn game_folder_ok() -> bool {
    std::fs::read_to_string(game_folder_file())
        .map(|s| PathBuf::from(s.trim().trim_start_matches('\u{feff}').trim()).join("game_scarlett_master.exe").exists())
        .unwrap_or(false)
}
fn mk_dir() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("ProjectMK")
}
/// Where new builds go: the folder picked in SETTINGS > LAUNCHER (per Windows user), else <root>\Repos.
fn repos_root(root: &FsPath) -> PathBuf {
    std::fs::read_to_string(mk_dir().join("builds-folder.txt"))
        .ok()
        .map(|s| PathBuf::from(s.trim().trim_start_matches('\u{feff}').trim()))
        .filter(|p| !p.as_os_str().is_empty() && p.is_dir())
        .unwrap_or_else(|| root.join("Repos"))
}
/// Whether a folder is inside OneDrive (it would try to upload builds of about 10 GB each).
fn in_onedrive(p: &FsPath) -> bool {
    let p = p.to_string_lossy().to_lowercase();
    ["OneDrive", "OneDriveConsumer", "OneDriveCommercial"].iter().filter_map(|k| std::env::var(k).ok()).filter(|v| !v.trim().is_empty()).any(|od| {
        let od = od.trim_end_matches('\\').to_lowercase();
        p == od || p.starts_with(&(od + "\\"))
    })
}
/// The launcher folder last used with builds in it (%LOCALAPPDATA%\ProjectMK\launcher-home.txt), so a
/// copy of the exe run from somewhere else still finds them.
fn home_file() -> PathBuf {
    mk_dir().join("launcher-home.txt")
}
fn has_builds(root: &FsPath) -> bool {
    std::fs::read_to_string(root.join("work").join("launcher-repos.txt"))
        .map(|t| t.lines().map(|l| l.trim().trim_start_matches('\u{feff}')).any(|l| !l.starts_with('#') && l.split('|').count() >= 4))
        .unwrap_or(false)
}
/// RAM and commit (RAM plus page file) in GB: total RAM, free RAM, commit limit, commit free.
#[derive(Clone, Copy, Default, PartialEq, Debug)]
struct Mem {
    ram: f32,
    ram_free: f32,
    limit: f32,
    commit_free: f32,
}
fn mem_now() -> Mem {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut m: MEMORYSTATUSEX = unsafe { std::mem::zeroed() };
    m.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
    if unsafe { GlobalMemoryStatusEx(&mut m) } == 0 {
        return Mem::default();
    }
    let gb = |v: u64| v as f32 / 1_073_741_824.0;
    Mem { ram: gb(m.ullTotalPhys), ram_free: gb(m.ullAvailPhys), limit: gb(m.ullTotalPageFile), commit_free: gb(m.ullAvailPageFile) }
}
impl Mem {
    /// A page file too small for this much RAM: the game can run out of commit (0x8007000E) and go black.
    fn page_small(&self) -> bool {
        self.ram > 0.0 && self.limit < self.ram * 1.9
    }
    /// Close to full while playing: Windows starts paging and the frame rate drops a lot.
    fn nearly_full(&self) -> bool {
        self.ram > 0.0 && (self.ram_free < 1.0 || (self.limit - self.commit_free) > 0.9 * self.limit)
    }
}
/// Deletes a build's oldest run folders past `keep` (0: keep all). The newest one that preloaded
/// shaders stays, since it shows the build was preloaded.
fn clean_runs(dir: &FsPath, prefix: &str, keep: usize) {
    if keep == 0 {
        return;
    }
    let mut runs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(dir)
        .map(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with(prefix) && e.path().is_dir())
                .filter_map(|e| Some((e.metadata().and_then(|m| m.modified()).ok()?, e.path())))
                .collect()
        })
        .unwrap_or_default();
    if runs.len() <= keep {
        return;
    }
    runs.sort_by_key(|r| std::cmp::Reverse(r.0));
    let warm = runs.iter().find(|r| r.1.join("warm-shaders.log").exists()).map(|r| r.1.clone());
    for (_, p) in runs.into_iter().skip(keep) {
        if Some(&p) != warm.as_ref() {
            let _ = std::fs::remove_dir_all(&p);
        }
    }
}
/// Why a run went wrong, in plain words, from its log and result (empty: nothing found).
fn diagnose_text(log: &str, result: &str) -> String {
    let oom = log.matches("0x8007000e").count() + log.matches("0x8007000E").count();
    let low = log.to_lowercase();
    if oom >= 10 {
        return "OUT OF MEMORY (0x8007000E): THE PAGE FILE IS TOO SMALL".into();
    }
    if low.contains("device removed") || low.contains("0x887a0005") || low.contains("0x887a0006") || low.contains("0x887a0007") {
        return "THE GRAPHICS CARD STOPPED (DEVICE REMOVED OR HUNG)".into();
    }
    // closed with CLOSE GAME: whatever the log says after that is not a problem of the build
    if result.contains("\"closedByPlayer\":  true") || result.contains("\"closedByPlayer\": true") {
        return String::new();
    }
    if log.contains("unhandled exception") {
        return "THE GAME CRASHED".into();
    }
    // result.json: {"exitCode": 3221225477, "expired": false, ...}
    let code = result.split("\"exitCode\"").nth(1).and_then(|r| r.trim_start_matches([':', ' ']).split([',', '}', '\r', '\n']).next()).map(str::trim).unwrap_or("");
    if let Ok(n) = code.parse::<i64>() {
        if n != 0 && !result.contains("\"expired\":  true") && !result.contains("\"expired\": true") {
            return format!("THE GAME CLOSED WITH CODE 0x{:08X}", n as u32);
        }
    }
    String::new()
}
/// A problem from diagnose_text as one plain sentence with what to do about it.
fn problem_sentence(p: &str) -> String {
    if p.starts_with("OUT OF MEMORY") {
        "Ran out of memory (0x8007000E). A bigger page file fixes it.".into()
    } else if p.starts_with("THE GRAPHICS CARD") {
        "The graphics card stopped (device removed). Update the driver or try Series S.".into()
    } else if p.starts_with("THE GAME CRASHED") {
        "The game crashed. OPEN LOG shows where.".into()
    } else if let Some(code) = p.strip_prefix("THE GAME CLOSED WITH CODE ") {
        format!("The game closed with error {code}. OPEN LOG shows why.")
    } else {
        p.to_string()
    }
}
fn diagnose(run: &FsPath) -> String {
    let log = read_tail(&run.join("stderr.log"), 4 << 20);
    let result = std::fs::read_to_string(run.join("result.json")).unwrap_or_default();
    diagnose_text(&log, &result)
}
const REPO_UP: [&str; 6] = ["repo_up_0", "repo_up_1", "repo_up_2", "repo_up_3", "repo_up_4", "repo_up_5"];
/// One line of the REPOS panel (work\repo-status\<name>.txt: "state|new|head|note").
#[derive(Clone, Default)]
struct RepoRow {
    name: String,
    state: String,
    count: u32,
    head: String,
    note: String,
    /// The script process working on it, and how old the status file is (seconds).
    pid: Option<u32>,
    age: u64,
}
fn read_repo_rows(work: &FsPath) -> (Vec<RepoRow>, Option<RepoRow>) {
    let sd = work.join("repo-status");
    let parse = |name: &str, p: PathBuf| {
        let s = std::fs::read_to_string(&p).unwrap_or_default();
        let s = s.trim_start_matches('\u{feff}').trim_end();
        let f: Vec<&str> = s.splitn(5, '|').collect();
        RepoRow {
            name: name.to_string(),
            state: f.first().copied().unwrap_or("").to_string(),
            count: f.get(1).and_then(|v| v.parse().ok()).unwrap_or(0),
            head: f.get(2).copied().unwrap_or("").to_string(),
            note: f.get(3).copied().unwrap_or("").to_string(),
            pid: f.get(4).and_then(|v| v.trim().parse().ok()),
            age: std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(0),
        }
    };
    let rows = std::fs::read_to_string(work.join("launcher-repos.txt"))
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}'))
        .filter(|l| !l.starts_with('#') && l.contains('|'))
        .map(|l| {
            let name = l.split('|').next().unwrap_or("");
            parse(name, sd.join(format!("{name}.txt")))
        })
        .collect();
    let add = sd.join("_add.txt");
    // a failed add is shown for 10 minutes, then forgotten
    let add = add.exists().then(|| parse("NEW BUILD", add)).filter(|a| a.state != "FAILED" || a.age < 600);
    (rows, add)
}
/// Text on the Windows clipboard (empty if there is none).
fn clipboard_text() -> String {
    use windows_sys::Win32::System::DataExchange::{CloseClipboard, GetClipboardData, OpenClipboard};
    use windows_sys::Win32::System::Memory::{GlobalLock, GlobalUnlock};
    const CF_UNICODETEXT: u32 = 13;
    let mut out = String::new();
    unsafe {
        if OpenClipboard(std::ptr::null_mut()) == 0 {
            return out;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        if !h.is_null() {
            let p = GlobalLock(h) as *const u16;
            if !p.is_null() {
                let mut n = 0;
                while *p.add(n) != 0 && n < 4096 {
                    n += 1;
                }
                out = String::from_utf16_lossy(std::slice::from_raw_parts(p, n));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
    }
    out
}
/// A GitHub repo link in any common form ("https://github.com/owner/repo", "github.com/owner/repo/tree/main",
/// "owner/repo.git") as its plain https link, or None if it is not one.
fn repo_link(s: &str) -> Option<(String, String, String)> {
    let s = s.trim().trim_end_matches('/');
    let rest = s.strip_prefix("https://").or_else(|| s.strip_prefix("http://")).unwrap_or(s);
    let rest = rest.strip_prefix("www.").unwrap_or(rest);
    let rest = rest.strip_prefix("github.com/").unwrap_or(if s.contains("://") || s.contains("github.com") { "" } else { rest });
    let mut parts = rest.split('/');
    let owner = parts.next()?.to_string();
    let repo = parts.next()?.trim_end_matches(".git").to_string();
    let ok = |v: &str| !v.is_empty() && v.chars().all(|c| c.is_ascii_alphanumeric() || "_.-".contains(c));
    (ok(&owner) && ok(&repo)).then(|| (format!("https://github.com/{owner}/{repo}"), owner, repo))
}
/// A build's waiting changes (hash, subject), written by mk-repos.ps1 -Check.
fn load_news(work: &FsPath, name: &str) -> Vec<(String, String)> {
    std::fs::read_to_string(work.join("repo-status").join(format!("{name}.news.txt")))
        .unwrap_or_default()
        .lines()
        .map(|l| l.trim_start_matches('\u{feff}'))
        .filter_map(|l| l.split_once('|').map(|(h, s)| (h.to_string(), s.to_string())))
        .collect()
}
/// The line under the build's name on HOME: what is going on, in plain words.
fn home_line(st: &Status) -> String {
    if engines().get(st.engine).is_some_and(|e| e.play.0.is_empty()) {
        return "Nothing installed yet. Go to BUILDS and add one with its GitHub link.".into();
    }
    if st.game {
        if st.problem.starts_with("OUT OF MEMORY") || st.mem.nearly_full() {
            return "Memory is almost full: save and restart the game to get your fps back.".into();
        }
        if !st.problem.is_empty() {
            return problem_sentence(&st.problem);
        }
        return "Playing now. The numbers below update every couple of seconds.".into();
    }
    if !st.problem.is_empty() && !st.any_game {
        return format!("Last run: {}", problem_sentence(&st.problem));
    }
    if st.any_game {
        return "Another build's game is open. Close it to play this one.".into();
    }
    match st.history.iter().rev().find(|h| h.0 > 0.0) {
        Some((fps, _)) => format!("Last time in the world it ran at {fps:.1} fps."),
        None if st.history.is_empty() => "Not played yet. Press PLAY to start.".into(),
        None => "Hasn't reached the open world yet.".into(),
    }
}
fn repo_busy(state: &str) -> bool {
    matches!(state, "CHECKING" | "UPDATING" | "BUILDING" | "ADDING" | "DELETING")
}
fn runs_dir(work: &FsPath, e: &Engine) -> PathBuf {
    e.runs.0.map(PathBuf::from).unwrap_or_else(|| work.to_path_buf())
}
fn engine_file(work: &FsPath) -> PathBuf {
    work.join("launcher-engine.txt")
}
fn load_engine(work: &FsPath) -> usize {
    std::fs::read_to_string(engine_file(work))
        .ok()
        .and_then(|s| engines().iter().position(|e| e.name == s.trim()))
        .unwrap_or(0)
}

// ---------------------------------------------------------------- live status (background thread)
#[derive(Clone, Default)]
struct Status {
    /// A newer launcher release on GitHub (its tag), from work\repo-status\_launcher.txt.
    launcher_new: Option<String>,
    ready: bool,
    game: bool,
    pre: bool,
    has_log: bool,
    done: u32,
    total: u32,
    pipes: u32,
    /// Fixed drives found on this PC: letter, GB free, GB total, and "GAME" / "BUILDS" when they hold those.
    drives: Vec<(char, f64, f64, &'static str)>,
    /// Which engine the figures below are for.
    engine: usize,
    /// Live figures from the running game's newest "N fps, M ms/frame ..., D draws/frame" line.
    fps: f32,
    ms: f32,
    draws: u32,
    ram_gb: f32,
    /// One-line summary of the newest finished run (empty: none).
    last: String,
    /// PRELOAD column text when the engine has no progress count.
    pre_note: String,
    /// The selected engine's git branch (top bar).
    build: String,
    /// REPOS panel rows, and the repo being added (if any).
    repos: Vec<RepoRow>,
    adding: Option<RepoRow>,
    /// Every engine's newest finished run, summarised (engine name, summary), for the BUILDS cards.
    lasts: Vec<(String, String)>,
    /// Any build's game is running (not only the selected one).
    any_game: bool,
    /// The selected build's recent runs, newest last: average fps in the world (0: never got there), crashed.
    history: Vec<(f32, bool)>,
    /// What went wrong in the selected build's run (live while playing, else the last one); empty: nothing.
    problem: String,
    /// Every build's last run problem (engine name, problem), for the BUILDS cards and MANAGE.
    diags: Vec<(String, String)>,
    /// RAM and page file now.
    mem: Mem,
    /// The last saves job (back up, restore, bring in): "state|message|time", and how old it is (s).
    saves_msg: String,
    saves_age: u64,
    /// The last DELETE BUILD: "state|name|message" and its age (s).
    delete_msg: String,
    delete_age: u64,
    /// Save backups per build (engine name, how many, newest as "29 Nov 19:55").
    backups: Vec<(String, usize, String)>,
    /// What each build can do and whether it is preloaded (engine name, caps).
    caps: Vec<(String, BuildCaps)>,
    /// The newest line of the selected build's preload log while it preloads.
    pre_line: String,
    /// The build whose game is running (empty: none), and how long ago its last save was made.
    game_build: String,
    last_save: String,
    /// GET DLSS FILES job: "BUSY|..." / "OK|..." / "FAILED|...", and how old it is (s).
    dlss_job: String,
    dlss_age: u64,
    /// The running game's live figures (overlay, perf.csv).
    perf: Perf,
}

/// What a build can do (work\repo-status\<name>.caps.txt, from its own victory.exe and source) and
/// where its preload stands (<build folder>\preload-state.txt, written by the launch script).
#[derive(Clone, Default, Debug, PartialEq)]
struct BuildCaps {
    /// preload, shaders+warm, shaders, warm, none or unknown (not built / not looked at yet)
    preload: String,
    /// its source uses DLSS, and NVIDIA's files for it are on this PC
    dlss: bool,
    dlss_files: bool,
    /// ok, stale (the build or the driver changed since), failed, no (never), none (can't)
    pre: &'static str,
    /// the preload's last line ("1431 of 1431 ..."), when it ran
    summary: String,
    /// its victory.exe's write time (changes with every update or rebuild), and NOT NOW was pressed for it
    exe: String,
    later: bool,
}
fn read_caps(work: &FsPath, e: &Engine, driver: &str) -> BuildCaps {
    let text = std::fs::read_to_string(work.join("repo-status").join(format!("{}.caps.txt", e.name))).unwrap_or_default();
    let get = |k: &str| text.lines().find_map(|l| l.trim_start_matches('\u{feff}').strip_prefix(&format!("{k}="))).unwrap_or("").trim().to_string();
    let exe = get("exe");
    let later = std::fs::read_to_string(mk_dir().join("preload-later.txt")).unwrap_or_default().lines().any(|l| l.trim() == format!("{}|{exe}", e.name));
    let mut c = BuildCaps { preload: get("preload"), dlss: get("dlss") == "1", dlss_files: !get("dlssdir").is_empty(), pre: "no", summary: String::new(), exe, later };
    if c.preload.is_empty() {
        c.preload = "unknown".into();
    }
    let rd = runs_dir(work, e);
    // a run folder with a preload log: preloaded before this launcher kept track (still counts)
    let warmed = if e.name == VIBR.name {
        std::fs::read_dir(work).map(|r| r.filter_map(|x| x.ok()).any(|x| x.file_name().to_string_lossy().starts_with("vibr-run-") && x.path().join("warm-shaders.log").exists())).unwrap_or(false)
    } else {
        std::fs::read_dir(&rd).map(|r| r.filter_map(|x| x.ok()).any(|x| x.path().join("warm-shaders.log").exists())).unwrap_or(false)
    };
    let state = rd.parent().filter(|_| e.runs.0.is_some()).map(|b| std::fs::read_to_string(b.join("preload-state.txt")).unwrap_or_default()).unwrap_or_default();
    let f: Vec<&str> = state.trim_start_matches('\u{feff}').trim().split('|').collect();
    if c.preload == "none" {
        c.pre = "none";
    } else if c.preload == "auto" {
        // Leonida builds translate their shaders and make their pipelines by themselves at every start
        c.pre = "auto";
    } else if f.len() >= 4 && !f[0].is_empty() {
        c.summary = f[3].trim().to_string();
        let exe_now = get("exe");
        let same_exe = exe_now.is_empty() || exe_now == "0" || exe_now == f[1].trim();
        let same_driver = driver.is_empty() || f[2].trim().is_empty() || driver == f[2].trim();
        c.pre = match f[0] {
            "none" => "none",
            "failed" => "failed",
            _ if same_exe && same_driver => "ok",
            _ => "stale",
        };
    } else if warmed {
        c.pre = "ok";
    }
    c
}
/// "12 MIN AGO" for how long ago a build's newest save file was written (empty: no saves).
fn last_save_ago(work: &FsPath, e: &Engine) -> String {
    let user: String = std::env::var("USERNAME").unwrap_or_default().chars().map(|c| if c.is_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect();
    let data = if e.name == VIBR.name { work.join("vibr-data") } else { runs_dir(work, e).parent().map(|b| b.join("data")).unwrap_or_default() };
    let saves = data.join("users").join(if user.is_empty() { "default".to_string() } else { user }).join("7952987A").join("saves");
    fn newest_in(d: &FsPath, depth: u32) -> Option<std::time::SystemTime> {
        let mut best: Option<std::time::SystemTime> = None;
        for x in std::fs::read_dir(d).ok()?.filter_map(|x| x.ok()) {
            let m = x.metadata().ok()?;
            let t = if m.is_dir() && depth > 0 { newest_in(&x.path(), depth - 1) } else { m.modified().ok() };
            if t > best {
                best = t;
            }
        }
        best
    }
    match newest_in(&saves, 3).and_then(|t| t.elapsed().ok()).map(|d| d.as_secs()) {
        Some(s) if s < 90 => "JUST NOW".into(),
        Some(s) if s < 5400 => format!("{} MIN AGO", s / 60),
        Some(s) if s < 172_800 => format!("{} H AGO", s / 3600),
        Some(s) => format!("{} DAYS AGO", s / 86400),
        None => String::new(),
    }
}
/// What changed in each version (shown in PATCH NOTES). Releases on GitHub add theirs at every update
/// check (work\repo-status\_launcher-notes.txt); this list covers this version even offline.
const PATCH_NOTES: &str = "## 1.7.0
- Leonida builds work: add github.com/ProjectLeonida/mandy (or a fork of it) in ADD A BUILD. The launcher builds it, starts it with your settings, shows it in the overlay and on its card, and closes, updates, backs up and deletes it like any build. It preloads by itself at every PLAY.
- AMD FSR 3 frame generation for cards without DLSS frame generation (RTX 20 and 30, AMD): SETTINGS > GAME > FRAME GENERATION > FSR 3, in builds that have it. AMD's signed files are kept once for every build.
- The overlay shows TOTAL fps with frame generation, the REAL frames the game draws, and how many frame generation adds. The average leaves out menus and loading screens.
- SETTINGS > DISPLAY: RAY TRACING (OFF, ON, or ON RT CORES in builds that have it) and MOTION BLUR (Leonida builds).
- F8 in game: a mouse menu for builds that turn keyboard and mouse into a pad (mouse speed, invert, mouse look on or off). Better default keys and a slower mouse for those builds.
- The mouse stays on the game's screen in full screen: no more drifting onto a second monitor or into a desktop menu bar at the top edge. It is let go as soon as the game shows a cursor, loses focus or ends.
- Fixed: the overlay flickering, and an average that counted menu fps.
## 1.6.0
- PERFORMANCE OVERLAY for every build (SETTINGS > OVERLAY: FPS or DETAILED). Shows fps, including frame generation, plus frame time, CPU vs GPU time, game RAM, paging, video memory, pipelines being made, and warnings. Ctrl+Shift+F10 hides or shows it in game.
- Every run writes perf.csv in its run folder, one row every 1.5 s, so builds and settings can be compared.
- CLOSE GAME takes one press. It closes the game the way its own X does, so it can finish a save, and forces it if it hangs.
- A game whose X (or Alt+F4) gets stuck while closing is ended for you after 10 seconds.
- SETTINGS > DISPLAY: WINDOW or FULL SCREEN, using each build's own full-screen switch.
- Preloading is suggested quietly: a tip next to PLAY and a line on the build's card, no pop-ups. NOT NOW hides the tip until the build changes.
- A build you just added is picked for you when it's ready.
- PATCH NOTES in the sidebar (this page).
- The launcher looks for a new version every 15 minutes, not only at start.
- Uses less CPU while it sits in the background.
## 1.5.0
- Works with any build: what each one can preload with, and whether it has DLSS, is read from the build itself.
- Preload status on every build card, with a click to preload.
- NVIDIA's DLSS files are fetched once and shared by every build, signed by NVIDIA only. GET DLSS shows when they're missing.
- CLOSE GAME on HOME, the build card and the tray menu, and Ctrl+Shift+F12.
## 1.4.2
- A real installer: Project-MK-Setup.exe (pick a folder, Install, Finish).
## 1.4.0
- Installs like a normal app: Start menu and desktop shortcuts, and an Apps-list entry with Uninstall.
## 1.3.0
- MANAGE for each build: what went wrong last run, save backups, restore, bring in saves, delete.
- Page file and memory warnings, BEST SETTINGS FOR THIS PC, and fewer shader workers on 32 GB PCs.
## 1.1.0
- The launcher updates itself from GitHub.
";
/// PATCH NOTES lines: (0 version, 1 point, 2 text). GitHub's release notes first, this version's own
/// added when GitHub does not have it yet; newest first.
fn patch_notes(work: &FsPath) -> Vec<(u8, String)> {
    fn sections(text: &str) -> Vec<(String, Vec<(u8, String)>)> {
        let mut out: Vec<(String, Vec<(u8, String)>)> = Vec::new();
        for l in text.lines() {
            let l = l.trim_start_matches('\u{feff}').trim();
            if let Some(v) = l.strip_prefix("## ") {
                out.push((v.trim().trim_start_matches(['v', 'V']).to_string(), Vec::new()));
            } else if let Some(sec) = out.last_mut() {
                let plain = l.replace("**", "").replace('`', "");
                if let Some(p) = plain.strip_prefix("- ").or_else(|| plain.strip_prefix("* ")) {
                    sec.1.push((1, p.to_string()));
                } else if !plain.is_empty() {
                    sec.1.push((2, plain));
                }
            }
        }
        out
    }
    let fetched = sections(&std::fs::read_to_string(work.join("repo-status").join("_launcher-notes.txt")).unwrap_or_default());
    let mut all = fetched.clone();
    for s in sections(PATCH_NOTES) {
        if !all.iter().any(|f| f.0 == s.0) {
            all.push(s);
        }
    }
    all.sort_by(|a, b| {
        let n = |v: &str| v.split('.').map(|p| p.parse::<u32>().unwrap_or(0)).collect::<Vec<_>>();
        n(&b.0).cmp(&n(&a.0))
    });
    let mut out = Vec::new();
    for (v, lines) in all {
        out.push((0, format!("{v}{}", if v == VERSION { "  (YOURS)" } else { "" })));
        out.extend(lines);
    }
    out
}
/// For the tray (it has no Status): whether a game runs, and its last save.
static GAME_ON: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
static LAST_SAVE: Mutex<String> = Mutex::new(String::new());
/// The running game's main window (0: none), for CLOSE GAME and the overlay.
static GAME_HWND: AtomicUsize = AtomicUsize::new(0);
/// The overlay hotkey (Ctrl+Shift+F10) flips this: shown or hidden without opening the launcher.
static OVERLAY_HIDDEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Live figures of the running game, for the overlay and perf.csv.
#[derive(Clone, Default, Debug)]
struct Perf {
    pid: u32,
    /// from the log's newest "N fps, M ms/frame (P preparing ...; G on the GPU; ...)" line
    fps: f32,
    ms: f32,
    prep: f32,
    gpu: f32,
    being_made: u32,
    /// frame generation: frames shown per frame drawn (0: off), DLSS mode and console, from the run's settings
    fg_x: u32,
    /// the frame generation is AMD's FSR 3 (not DLSS)
    fsr: bool,
    /// FSR 3 frame generation was asked for (it runs only in the world, not in menus or loading)
    fsr_set: bool,
    dlss: String,
    console: String,
    /// game RAM (in RAM, GB), hard page reads per second, video memory in use and shared (GB)
    ram: f32,
    page_reads: f32,
    vram: f32,
    vram_shared: f32,
    /// the PC's CPU use and the graphics card's 3D use (%)
    cpu: f32,
    gpu_use: f32,
}
/// The game's biggest visible top-level window (not one it owns, like a black backdrop) and its title.
fn game_window(pid: u32) -> Option<(usize, String)> {
    use windows_sys::Win32::Foundation::{BOOL, HWND, LPARAM, RECT};
    use windows_sys::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindow, GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, GW_OWNER};
    struct Find {
        pid: u32,
        best: Option<(usize, i64)>,
    }
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        let f = &mut *(l as *mut Find);
        let mut p = 0u32;
        GetWindowThreadProcessId(h, &mut p);
        if p == f.pid && IsWindowVisible(h) != 0 && GetWindow(h, GW_OWNER).is_null() {
            let mut r: RECT = std::mem::zeroed();
            GetWindowRect(h, &mut r);
            let area = (r.right - r.left) as i64 * (r.bottom - r.top) as i64;
            if f.best.is_none_or(|b| area > b.1) {
                f.best = Some((h as usize, area));
            }
        }
        1
    }
    let mut f = Find { pid, best: None };
    unsafe { EnumWindows(Some(each), &mut f as *mut Find as LPARAM) };
    let h = f.best?.0;
    Some((h, window_title(h)))
}
fn window_title(h: usize) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW(h as _, buf.as_mut_ptr(), 512) };
    String::from_utf16_lossy(&buf[..n.max(0) as usize])
}
/// From a game window's title ("... 16 fps (frame gen 33 fps) 60.7 ms/frame ..."): fps, frame-gen fps, ms.
fn title_fps(t: &str) -> (Option<f32>, Option<f32>, Option<f32>) {
    let w: Vec<&str> = t.split(|c: char| c.is_whitespace() || c == '(' || c == ')' || c == ',').filter(|s| !s.is_empty()).collect();
    let (mut fps, mut fg, mut ms) = (None, None, None);
    for i in 1..w.len() {
        let n = w[i - 1].parse::<f32>().ok();
        if w[i] == "fps" && n.is_some() {
            if i >= 3 && w[i - 3].eq_ignore_ascii_case("frame") && w[i - 2].eq_ignore_ascii_case("gen") {
                fg = fg.or(n);
            } else {
                fps = fps.or(n);
            }
        } else if w[i] == "ms/frame" && n.is_some() {
            ms = ms.or(n);
        }
    }
    (fps, fg, ms)
}
/// Where a frame's time went, from an fps log line: preparing (CPU), on the GPU, pipelines being made.
fn frame_split(l: &str) -> (f32, f32, u32) {
    let c = strip_ansi(l);
    let before = |key: &str| -> Option<f32> {
        let i = c.find(key)?;
        c[..i].trim_end().rsplit(|ch: char| !(ch.is_ascii_digit() || ch == '.')).next()?.parse().ok()
    };
    (before(" preparing").unwrap_or(0.0), before(" on the GPU").unwrap_or(0.0), before(" being made").unwrap_or(0.0) as u32)
}
/// Windows' own counters: hard page reads per second, and the game's video memory (dedicated, shared).
struct Counters {
    q: isize,
    reads: isize,
    ded: isize,
    shared: isize,
    pid: u32,
    /// the whole PC's CPU use and the graphics card's 3D use (%)
    cpu: isize,
    gpu: isize,
}
impl Counters {
    fn new() -> Option<Counters> {
        use windows_sys::Win32::System::Performance::{PdhAddEnglishCounterW, PdhOpenQueryW};
        let mut q = 0isize;
        let mut reads = 0isize;
        unsafe {
            if PdhOpenQueryW(std::ptr::null(), 0, &mut q) != 0 {
                return None;
            }
            PdhAddEnglishCounterW(q, wide(r"\Memory\Page Reads/sec").as_ptr(), 0, &mut reads);
        }
        let (mut cpu, mut gpu) = (0isize, 0isize);
        unsafe {
            // Task Manager's CPU figure (Processor Utility), else the older one
            if PdhAddEnglishCounterW(q, wide(r"\Processor Information(_Total)\% Processor Utility").as_ptr(), 0, &mut cpu) != 0 {
                PdhAddEnglishCounterW(q, wide(r"\Processor(_Total)\% Processor Time").as_ptr(), 0, &mut cpu);
            }
            PdhAddEnglishCounterW(q, wide(r"\GPU Engine(*engtype_3D)\Utilization Percentage").as_ptr(), 0, &mut gpu);
        }
        Some(Counters { q, reads, ded: 0, shared: 0, pid: 0, cpu, gpu })
    }
    /// The PC's CPU use and the graphics card's 3D use, in % (read after `sample`).
    fn usage(&self) -> (f32, f32) {
        use windows_sys::Win32::System::Performance::*;
        unsafe {
            let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
            let cpu = if self.cpu != 0 && PdhGetFormattedCounterValue(self.cpu, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v) == 0 { v.Anonymous.doubleValue } else { 0.0 };
            let mut gpu = 0.0;
            if self.gpu != 0 {
                let (mut size, mut n) = (0u32, 0u32);
                if PdhGetFormattedCounterArrayW(self.gpu, PDH_FMT_DOUBLE, &mut size, &mut n, std::ptr::null_mut()) == PDH_MORE_DATA {
                    let mut buf = vec![0u8; size as usize];
                    let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                    if PdhGetFormattedCounterArrayW(self.gpu, PDH_FMT_DOUBLE, &mut size, &mut n, items) == 0 {
                        gpu = (0..n as usize).map(|i| (*items.add(i)).FmtValue.Anonymous.doubleValue).sum::<f64>();
                    }
                }
            }
            (cpu.clamp(0.0, 100.0) as f32, gpu.clamp(0.0, 100.0) as f32)
        }
    }
    /// (page reads/s, dedicated GB, shared GB) for this game process.
    fn sample(&mut self, pid: u32) -> (f32, f32, f32) {
        use windows_sys::Win32::System::Performance::*;
        unsafe {
            if pid != self.pid {
                for c in [self.ded, self.shared] {
                    if c != 0 {
                        PdhRemoveCounter(c);
                    }
                }
                PdhAddEnglishCounterW(self.q, wide(&format!(r"\GPU Process Memory(pid_{pid}_*)\Dedicated Usage")).as_ptr(), 0, &mut self.ded);
                PdhAddEnglishCounterW(self.q, wide(&format!(r"\GPU Process Memory(pid_{pid}_*)\Shared Usage")).as_ptr(), 0, &mut self.shared);
                self.pid = pid;
            }
            PdhCollectQueryData(self.q);
            let one = |c: isize| -> f64 {
                let mut v: PDH_FMT_COUNTERVALUE = std::mem::zeroed();
                if c != 0 && PdhGetFormattedCounterValue(c, PDH_FMT_DOUBLE, std::ptr::null_mut(), &mut v) == 0 {
                    v.Anonymous.doubleValue
                } else {
                    0.0
                }
            };
            let sum = |c: isize| -> f64 {
                if c == 0 {
                    return 0.0;
                }
                let (mut size, mut n) = (0u32, 0u32);
                if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, std::ptr::null_mut()) != PDH_MORE_DATA {
                    return 0.0;
                }
                let mut buf = vec![0u8; size as usize];
                let items = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
                if PdhGetFormattedCounterArrayW(c, PDH_FMT_DOUBLE, &mut size, &mut n, items) != 0 {
                    return 0.0;
                }
                (0..n as usize).map(|i| (*items.add(i)).FmtValue.Anonymous.doubleValue).sum()
            };
            (one(self.reads) as f32, (sum(self.ded) / 1_073_741_824.0) as f32, (sum(self.shared) / 1_073_741_824.0) as f32)
        }
    }
}
/// CLOSE GAME (and the watchdog): closes the game the way its own X does (the window's close command,
/// so it can finish a save), forces it after a few seconds if it is still there, then ends what its launch
/// script left running so nothing keeps the build folder locked. A mark file first, so the run is written
/// down as closed by the player and not as a crash. `force`: no waiting (it is stuck already).
fn close_game(force: bool) {
    use std::os::windows::process::CommandExt;
    use windows_sys::Win32::UI::WindowsAndMessaging::{PostMessageW, SC_CLOSE, WM_SYSCOMMAND};
    let _ = std::fs::create_dir_all(mk_dir());
    let _ = std::fs::write(mk_dir().join("closing-game.txt"), format!("{:?}", std::time::SystemTime::now()));
    let h = GAME_HWND.load(Ordering::Relaxed);
    if h != 0 && !force {
        unsafe { PostMessageW(h as _, WM_SYSCOMMAND, SC_CLOSE as usize, 0) };
    }
    let wait = if force { 0 } else { 6 };
    let cmd = r#"
$games = @(Get-CimInstance Win32_Process -Filter "Name='victory.exe' OR Name='leonida.exe' OR Name='leonida_sm.exe'" | Where-Object { $_.CommandLine -match '\s(run|play)(\s|$)' })
$until = (Get-Date).AddSeconds(WAIT)
while ($games -and (Get-Process -Id $games.ProcessId -ErrorAction SilentlyContinue) -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 300 }
foreach ($g in $games) { Stop-Process -Id $g.ProcessId -Force -ErrorAction SilentlyContinue }
# the launch scripts write how the run ended, then stop by themselves: give them a moment, then end what is left
$scripts = @(Get-CimInstance Win32_Process -Filter "Name='powershell.exe'" | Where-Object { $_.CommandLine -match 'launch-(victorynvidia|vibr|leonida)\.ps1' -and $_.CommandLine -notmatch '\s-Warm(\s|$)' })
$until = (Get-Date).AddSeconds(10)
while ($scripts -and (Get-Process -Id $scripts.ProcessId -ErrorAction SilentlyContinue) -and (Get-Date) -lt $until) { Start-Sleep -Milliseconds 300 }
$all = @(Get-CimInstance Win32_Process)
function Stop-Tree($id) { foreach ($k in $all | Where-Object ParentProcessId -eq $id) { Stop-Tree $k.ProcessId }; Stop-Process -Id $id -Force -ErrorAction SilentlyContinue }
foreach ($s in $scripts) { if (Get-Process -Id $s.ProcessId -ErrorAction SilentlyContinue) { Stop-Tree $s.ProcessId } }
"#
    .replace("WAIT", &wait.to_string());
    let _ = std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &cmd]).creation_flags(0x0800_0000).spawn();
}

/// The game's process: victory.exe (VIctory builds), leonida.exe or its Smooth Motion copy leonida_sm.exe (Leonida builds).
fn is_game_exe(name: &str) -> bool {
    ["victory.exe", "leonida.exe", "leonida_sm.exe"].iter().any(|n| name.eq_ignore_ascii_case(n))
}
/// Parses a "victory_gpu::host: 8.6 fps, 116.0 ms/frame (...), 4023 draws/frame" line.
fn fps_line(l: &str) -> Option<(f32, f32, u32)> {
    if !l.contains(" fps, ") {
        return None;
    }
    // Logs written with colour carry ANSI escapes ("\x1b[2m:\x1b[0m") inside the line.
    let clean = strip_ansi(l);
    let l = clean.as_str();
    // victory_gpu::host (VIctory builds) or leonida_gpu::host (Leonida builds)
    let rest = &l[l.find("_gpu::host: ")? + 12..];
    let (fps, rest) = rest.split_once(" fps, ")?;
    let fps = fps.trim().parse::<f32>().ok()?;
    let ms = rest.split_once(" ms/frame")?.0.trim().parse::<f32>().ok()?;
    let di = rest.find(" draws/fr")?;
    let draws = rest[..di].rsplit(|c: char| !c.is_ascii_digit()).next()?.parse::<u32>().ok()?;
    Some((fps, ms, draws))
}
/// The line without ANSI colour escapes (ESC '[' ... letter).
fn strip_ansi(l: &str) -> String {
    let mut out = String::with_capacity(l.len());
    let mut it = l.chars();
    while let Some(ch) = it.next() {
        if ch == '\u{1b}' {
            for c2 in it.by_ref() {
                if c2.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(ch);
        }
    }
    out
}
/// Seconds of the day from a log line's first "HH:MM:SS" (stamps read
/// "2026-11-27T04:23:39.1Z" or, since VI-BR-PORT of 27 Nov, "27/11/2026 13:05:20").
fn stamp_secs(l: &str) -> Option<u32> {
    let b = l.as_bytes();
    let head = b.len().min(64);
    (0..head.saturating_sub(7)).find_map(|i| {
        let w = &b[i..i + 8];
        let d = |k: usize| w[k].is_ascii_digit();
        if d(0) && d(1) && w[2] == b':' && d(3) && d(4) && w[5] == b':' && d(6) && d(7) {
            let n = |k: usize| ((w[k] - b'0') * 10 + (w[k + 1] - b'0')) as u32;
            Some(n(0) * 3600 + n(3) * 60 + n(6))
        } else {
            None
        }
    })
}
/// "3M 31S  /  AVG 8.2 FPS IN WORLD  /  FILES UNCHANGED" for a finished run folder.
fn run_summary(dir: &FsPath) -> String {
    use std::io::BufRead;
    let Ok(f) = std::fs::File::open(dir.join("stderr.log")) else { return String::new() };
    let (mut first, mut lastt, mut sum, mut n) = (None, None, 0.0f64, 0u32);
    for l in std::io::BufReader::new(f).lines().map_while(Result::ok) {
        if let Some(s) = stamp_secs(&l) {
            first.get_or_insert(s);
            lastt = Some(s);
        }
        if let Some((fps, _, draws)) = fps_line(&l) {
            if draws > 2000 {
                sum += fps as f64;
                n += 1;
            }
        }
    }
    let mut parts = Vec::new();
    if let (Some(a), Some(b)) = (first, lastt) {
        let d = (b + 86400 - a) % 86400;
        parts.push(format!("{}M {:02}S", d / 60, d % 60));
    }
    parts.push(if n > 0 { format!("AVG {:.1} FPS IN WORLD", sum / n as f64) } else { "NOT IN WORLD YET".into() });
    if let Ok(c) = std::fs::read_to_string(dir.join("source-check.json")) {
        parts.push(if c.contains("true") { "FILES UNCHANGED".into() } else { "FILES CHANGED!".into() });
    }
    if read_tail(&dir.join("stderr.log"), 65536).contains("unhandled exception") {
        parts.push("CRASHED".into());
    }
    parts.join("   /   ")
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}
fn disk(root: &str) -> (f64, f64) {
    use windows_sys::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    let (mut avail, mut total, mut free) = (0u64, 0u64, 0u64);
    let ok = unsafe { GetDiskFreeSpaceExW(wide(root).as_ptr(), &mut avail, &mut total, &mut free) };
    if ok != 0 {
        (avail as f64 / 1073741824.0, total as f64 / 1073741824.0)
    } else {
        (0.0, 1.0)
    }
}
/// Every fixed (internal or USB hard) drive Windows reports, found fresh each time so a plugged-in
/// drive shows up. When there are more than three, the game's drive and the builds' drive come first.
fn fixed_drives(work: &FsPath) -> Vec<(char, f64, f64, &'static str)> {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    const DRIVE_FIXED: u32 = 3;
    let mask = unsafe { GetLogicalDrives() };
    let game = std::fs::read_to_string(game_folder_file()).ok().and_then(|s| s.trim().trim_start_matches('\u{feff}').chars().next()).map(|c| c.to_ascii_uppercase());
    let builds = work.to_string_lossy().chars().next().map(|c| c.to_ascii_uppercase());
    let mut out: Vec<(char, f64, f64, &'static str)> = (0..26u8)
        .filter(|i| mask & (1 << i) != 0)
        .map(|i| (b'A' + i) as char)
        .filter(|l| unsafe { GetDriveTypeW(wide(&format!("{l}:\\")).as_ptr()) } == DRIVE_FIXED)
        .filter_map(|l| {
            let (free, total) = disk(&format!("{l}:\\"));
            let tag = match (Some(l) == game, Some(l) == builds) {
                (true, true) => "GAME + BUILDS",
                (true, false) => "GAME",
                (false, true) => "BUILDS",
                _ => "",
            };
            (total > 0.0).then_some((l, free, total, tag))
        })
        .collect();
    if out.len() > 3 {
        out.sort_by_key(|d| (d.3.is_empty(), d.0));
        out.truncate(3);
        out.sort_by_key(|d| d.0);
    }
    out
}
fn newest(dir: &FsPath, prefix: &str, want_dir: bool) -> Option<PathBuf> {
    std::fs::read_dir(dir)
        .ok()?
        .filter_map(|e| e.ok())
        .filter(|e| e.file_name().to_string_lossy().starts_with(prefix) && e.path().is_dir() == want_dir)
        .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
        .map(|e| e.path())
}
fn read_tail(p: &FsPath, n: u64) -> String {
    let mut s = String::new();
    if let Ok(mut f) = std::fs::File::open(p) {
        let len = f.metadata().map(|m| m.len()).unwrap_or(0);
        let _ = f.seek(SeekFrom::Start(len.saturating_sub(n)));
        let mut b = Vec::new();
        let _ = f.read_to_end(&mut b);
        // Windows PowerShell's Tee-Object writes UTF-16 LE (warm-shaders.log): many NULs.
        let nuls = b.iter().filter(|&&x| x == 0).count();
        s = if b.len() >= 4 && nuls * 3 > b.len() {
            let start = if b[0] == 0xFF && b[1] == 0xFE { 2 } else { (len.saturating_sub(n) % 2) as usize };
            let units: Vec<u16> = b[start..].chunks_exact(2).map(|c| u16::from_le_bytes([c[0], c[1]])).collect();
            String::from_utf16_lossy(&units)
        } else {
            String::from_utf8_lossy(&b).into_owned()
        };
    }
    s
}
fn status_thread(work: PathBuf, engine: Arc<AtomicUsize>, out: Arc<Mutex<Status>>) {
    use sysinfo::{ProcessRefreshKind, ProcessesToUpdate, System, UpdateKind};
    let mut sys = System::new();
    // The newest finished run's summary, kept until a newer run folder or log size shows up.
    let mut summary: (PathBuf, u64, String) = (PathBuf::new(), 0, String::new());
    let mut lasts_cache: HashMap<PathBuf, (u64, String, String)> = HashMap::new();
    let mut homed = false;
    let mut counters: Option<Counters> = None;
    let mut had_window: std::collections::HashSet<u32> = std::collections::HashSet::new();
    let mut stuck_since: Option<(u32, Instant)> = None;
    let summarise =|cache: &mut HashMap<PathBuf, (u64, String, String)>, run: &PathBuf| -> (String, String) {
        let len = std::fs::metadata(run.join("stderr.log")).map(|m| m.len()).unwrap_or(0);
        let res = std::fs::metadata(run.join("result.json")).map(|m| m.len()).unwrap_or(0);
        let key = len.wrapping_add(res << 40);
        if let Some(c) = cache.get(run).filter(|c| c.0 == key) {
            return (c.1.clone(), c.2.clone());
        }
        let v = (run_summary(run), diagnose(run));
        cache.insert(run.clone(), (key, v.0.clone(), v.1.clone()));
        v
    };
    loop {
        let mut s = Status::default();
        // the selected build stays selected when another one is taken off the list
        let was = engines().get(engine.load(Ordering::Relaxed)).map(|e| e.name);
        sync_engines(&work);
        let list = engines();
        if let Some(i) = was.and_then(|n| list.iter().position(|e| e.name == n)) {
            engine.store(i, Ordering::Relaxed);
        } else {
            engine.store(0, Ordering::Relaxed);
        }
        let ei = engine.load(Ordering::Relaxed).min(list.len() - 1);
        let eng = list[ei];
        let is_vibr = eng.name == "VI-BR-PORT";
        s.engine = ei;
        s.build = build_tag(&work, eng);
        (s.repos, s.adding) = read_repo_rows(&work);
        s.launcher_new = std::fs::read_to_string(work.join("repo-status").join("_launcher.txt"))
            .ok()
            .and_then(|t| t.trim().trim_start_matches('\u{feff}').split('|').next().map(str::to_string))
            .filter(|tag| newer_version(tag, VERSION));
        // A job whose script is gone (closed, crashed, PC restarted) is not busy any more.
        let have_procs = !sys.processes().is_empty();
        for row in s.repos.iter_mut().chain(s.adding.iter_mut()) {
            if have_procs && repo_busy(&row.state) {
                let gone = match row.pid {
                    Some(p) => sys.process(sysinfo::Pid::from_u32(p)).is_none(),
                    None => row.age > 30, // the launcher's own "starting" mark, never picked up
                };
                if gone {
                    row.state = "FAILED".into();
                    row.note = "stopped before finishing".into();
                }
            }
        }
        sys.refresh_processes_specifics(
            ProcessesToUpdate::All,
            true,
            ProcessRefreshKind::nothing().with_cmd(UpdateKind::Always).with_exe(UpdateKind::OnlyIfNotSet).with_memory(),
        );
        for p in sys.processes().values() {
            if is_game_exe(&p.name().to_string_lossy()) {
                if p.cmd().iter().any(|a| a == "run" || a == "play") {
                    s.any_game = true; // some build's game is running (PLAY and updates wait)
                    s.perf.pid = p.pid().as_u32();
                    s.perf.ram = p.memory() as f32 / 1_073_741_824.0;
                    let path = p.exe().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                    // which build it is (by its folder; the selected one if the path is hidden)
                    s.game_build = list.iter().find(|e| !e.exe_dir.is_empty() && path.contains(e.exe_dir)).map(|e| e.name).unwrap_or(eng.name).to_string();
                }
                // Only the selected engine's victory.exe (by its folder; any if the path is hidden).
                let path = p.exe().map(|x| x.to_string_lossy().to_lowercase()).unwrap_or_default();
                if !path.is_empty() && !path.contains(eng.exe_dir) {
                    continue;
                }
                // `run` is the game; `shaders` / `warm` (VI-BR-PORT) or `preload` (VIctory-NVIDIA) the preload.
                let cmd: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().to_string()).collect();
                if cmd.iter().any(|a| a == "shaders" || a == "warm" || a == "translate" || a == "preload") {
                    s.pre = true;
                }
                if cmd.iter().any(|a| a == "run") {
                    s.game = true;
                    s.ram_gb = s.ram_gb.max(p.memory() as f32 / 1073741824.0);
                }
            }
            if p.name().to_string_lossy().eq_ignore_ascii_case("xcl.exe") {
                let cmd: Vec<String> = p.cmd().iter().map(|a| a.to_string_lossy().to_string()).collect();
                if cmd.iter().any(|a| a == "--precompile") {
                    s.pre = true;
                }
                if cmd.iter().any(|a| a == "run") {
                    s.game = true;
                }
            }
        }
        // VI-BR-PORT preload (launch-vibr.ps1 -Warm): the newest run folder with a
        // warm-shaders.log. Lines read "N shaders in the cache, ..." and, at the end,
        // "N shaders in the cache, M do not translate, ..."; warm-pipelines.log is scanned
        // for "N pipelines" style counts.
        // Live figures / last-run summary from the selected engine's newest run folder.
        let rdir = runs_dir(&work, eng);
        if let Some(run) = std::fs::read_dir(&rdir).ok().and_then(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with(eng.runs.1) && e.path().join("stderr.log").exists())
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
                .map(|e| e.path())
        }) {
            if s.game {
                let tail = read_tail(&run.join("stderr.log"), 262144);
                if let Some((fps, ms, draws)) = tail.lines().rev().find_map(fps_line) {
                    (s.fps, s.ms, s.draws) = (fps, ms, draws);
                }
                // while it runs only what shows it is in trouble now (a crash ends the run anyway)
                let d = diagnose_text(&tail, "");
                if d.starts_with("OUT OF MEMORY") || d.starts_with("THE GRAPHICS CARD") {
                    s.problem = d;
                }
            } else {
                let len = std::fs::metadata(run.join("stderr.log")).map(|m| m.len()).unwrap_or(0);
                if summary.0 != run || summary.1 != len {
                    summary = (run.clone(), len, run_summary(&run));
                }
                s.last = summary.2.clone();
                s.problem = summarise(&mut lasts_cache, &run).1;
            }
        }
        // What every build can do and where its preload stands (any build: from its own victory.exe).
        let driver = std::fs::read_to_string(work.join("repo-status").join("_driver.txt")).unwrap_or_default().trim_start_matches('\u{feff}').trim().to_string();
        for e in list.iter().filter(|e| !e.play.0.is_empty()) {
            s.caps.push((e.name.to_string(), read_caps(&work, e, &driver)));
        }
        // the other builds' preload (launch-victorynvidia.ps1 -Warm): running (with its newest line), done, ...
        if !is_vibr {
            let c = s.caps.iter().find(|c| c.0 == eng.name).map(|c| c.1.clone()).unwrap_or_default();
            s.pre_note = if s.pre {
                "RUNNING".into()
            } else {
                match c.pre { "ok" => "DONE", "stale" => "AGAIN", "failed" => "FAILED", "none" => "CAN'T", "auto" => "AUTO", _ => "NOT RUN" }.into()
            };
            if s.pre {
                if let Some(run) = newest(&rdir, eng.runs.1, true) {
                    s.pre_line = read_tail(&run.join("warm-shaders.log"), 4096).lines().rev().map(|l| strip_ansi(l).trim().to_string()).find(|l| !l.is_empty()).unwrap_or_default();
                }
            }
        }
        if !s.game_build.is_empty() {
            if let Some(e) = list.iter().find(|e| e.name == s.game_build) {
                s.last_save = last_save_ago(&work, e);
            }
        }
        // The running game (any build): its window, live figures, perf.csv, and the close watchdog.
        let win = if s.any_game { game_window(s.perf.pid) } else { None };
        GAME_HWND.store(win.as_ref().map(|w| w.0).unwrap_or(0), Ordering::Relaxed);
        if std::env::var_os("MK_OVERLAY_DEBUG").is_some() {
            let line = format!("status: any_game={} pid={} win={:?} build={}\n", s.any_game, s.perf.pid, win.as_ref().map(|w| w.0), s.game_build);
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("mk-overlay.txt")) {
                let _ = f.write_all(line.as_bytes());
            }
        }
        if s.any_game {
            if let Some(e) = list.iter().find(|e| e.name == s.game_build) {
                let rd = runs_dir(&work, e);
                if let Some(run) = newest(&rd, e.runs.1, true) {
                    let tail = read_tail(&run.join("stderr.log"), 262_144);
                    if let Some(l) = tail.lines().rev().find(|l| fps_line(l).is_some()) {
                        let (fps, ms, _) = fps_line(l).unwrap_or_default();
                        (s.perf.fps, s.perf.ms) = (fps, ms);
                        (s.perf.prep, s.perf.gpu, s.perf.being_made) = frame_split(l);
                    }
                    let set = std::fs::read_to_string(run.join("settings.json")).unwrap_or_default();
                    let val = |k: &str| set.split(&format!("\"{k}\"")).nth(1).and_then(|r| r.split('"').nth(1)).unwrap_or("").to_string();
                    s.perf.fg_x = if val("VICTORY_FRAMEGEN") == "1" { val("VICTORY_FRAMEGEN_X").parse().unwrap_or(2) } else { 0 };
                    // AMD FSR 3 frame generation (2x): counted as on while the build's newest count says most
                    // presents had it ("FSR 3 frame generation: N presents with it on (...), M off"; off in menus)
                    s.perf.fsr = false;
                    s.perf.fsr_set = s.perf.fg_x == 0 && val("VICTORY_FSR_FRAMEGEN") == "1";
                    if s.perf.fsr_set {
                        if let Some(l) = tail.lines().rev().find(|l| l.contains("FSR 3 frame generation:") && l.contains("presents with it on")) {
                            let l = strip_ansi(l);
                            let num = |after: &str| l.split(after).nth(1).and_then(|r| r.split(|c: char| !c.is_ascii_digit()).next()).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0);
                            // VIctory builds: "N presents with it on (...), M off"; Leonida builds: "on=N off=M ..."
                            let (on, off) = if l.contains(" on=") {
                                (num(" on="), num(" off="))
                            } else {
                                (num("FSR 3 frame generation: "), l.rsplit("), ").next().and_then(|r| r.split_whitespace().next()).and_then(|v| v.parse::<u32>().ok()).unwrap_or(0))
                            };
                            if on > off {
                                s.perf.fg_x = 2;
                                s.perf.fsr = true;
                            }
                        }
                    }
                    s.perf.dlss = if val("VICTORY_DLSS") == "1" { val("VICTORY_DLSS_MODE") } else { "off".into() };
                    s.perf.console = val("VICTORY_MENU_CONSOLE");
                    if counters.is_none() {
                        counters = Counters::new();
                    }
                    if let Some(c) = counters.as_mut() {
                        (s.perf.page_reads, s.perf.vram, s.perf.vram_shared) = c.sample(s.perf.pid);
                        (s.perf.cpu, s.perf.gpu_use) = c.usage();
                    }
                    // one row per look (every 1.5 to 2 s) in the run folder: compare builds and settings later
                    let csv = run.join("perf.csv");
                    let head = if csv.exists() { "" } else { "time,fps,shown_fps,ms_per_frame,cpu_preparing_ms,gpu_ms,pipelines_being_made,game_ram_gb,free_ram_gb,commit_used_gb,commit_limit_gb,page_reads_per_s,vram_gb,vram_shared_gb\n" };
                    let p = &s.perf;
                    let m = mem_now();
                    let shown = if p.fg_x >= 2 { p.fps * p.fg_x as f32 } else { p.fps };
                    let secs = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
                    let row = format!("{head}{secs},{:.1},{:.1},{:.1},{:.1},{:.1},{},{:.2},{:.2},{:.2},{:.2},{:.0},{:.2},{:.2}\n", p.fps, shown, p.ms, p.prep, p.gpu, p.being_made, p.ram, m.ram_free, m.limit - m.commit_free, m.limit, p.page_reads, p.vram, p.vram_shared);
                    if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&csv) {
                        let _ = f.write_all(row.as_bytes());
                    }
                    // The game was told to close (its X, CLOSE GAME, Alt+F4: builds log "window closed") or its
                    // window is gone, but it is still running 10 s later: it is stuck, so end it.
                    let closing = tail.lines().rev().take(400).any(|l| l.contains("window closed") || l.contains("suspending the title"));
                    let lost = had_window.contains(&s.perf.pid) && win.is_none();
                    if win.is_some() {
                        had_window.insert(s.perf.pid);
                    }
                    if closing || lost {
                        let since = *stuck_since.get_or_insert((s.perf.pid, Instant::now()));
                        if since.0 == s.perf.pid && since.1.elapsed() > Duration::from_secs(10) {
                            close_game(true);
                            stuck_since = None;
                        }
                    } else {
                        stuck_since = None;
                    }
                }
            }
        } else {
            had_window.clear();
            stuck_since = None;
        }
        GAME_ON.store(s.any_game, Ordering::Relaxed);
        if let Ok(mut l) = LAST_SAVE.lock() {
            *l = s.last_save.clone();
        }
        let vibr = is_vibr.then(|| std::fs::read_dir(&work).ok()).flatten().and_then(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| e.file_name().to_string_lossy().starts_with("vibr-run-") && e.path().join("warm-shaders.log").exists())
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
                .map(|e| e.path())
        });
        if let Some(dir) = vibr {
            s.has_log = true;
            for l in read_tail(&dir.join("warm-shaders.log"), 16384).lines() {
                let mut words = l.split_whitespace();
                let first = words.next().and_then(|v| v.parse::<u32>().ok());
                if let (Some(n), true) = (first, l.contains("shaders in the cache")) {
                    s.done = n;
                    s.total = s.total.max(n).max(25_889);
                    if let Some(bad) = l.split(", ").find(|p| p.ends_with("do not translate")) {
                        if let Some(b) = bad.split_whitespace().next().and_then(|v| v.parse::<u32>().ok()) {
                            s.total = n + b;
                            s.done = n + b;
                        }
                    }
                }
            }
            // "X of Y, T s" progress lines: X pipelines built so far.
            for l in read_tail(&dir.join("warm-pipelines.log"), 8192).lines() {
                let w: Vec<&str> = l.split_whitespace().collect();
                if w.len() >= 3 && w[1] == "of" {
                    if let Ok(n) = w[0].parse::<u32>() {
                        s.pipes = s.pipes.max(n);
                    }
                }
            }
        } else if let Some(log) = is_vibr.then(|| std::fs::read_dir(&work).ok()).flatten().and_then(|rd| {
            rd.filter_map(|e| e.ok())
                .filter(|e| {
                    let n = e.file_name().to_string_lossy().to_string();
                    n.starts_with("xcl-preload-") && n.ends_with(".log")
                })
                .max_by_key(|e| e.metadata().and_then(|m| m.modified()).ok())
                .map(|e| e.path())
        }) {
            s.has_log = true;
            for l in read_tail(&log, 16384).lines() {
                let l = l.trim();
                if let Some(rest) = l.strip_prefix("pipelines: ") {
                    if let Some(n) = rest.split_whitespace().next().and_then(|v| v.parse().ok()) {
                        s.pipes = n;
                    }
                } else if let Some((a, b)) = l.split_once('/') {
                    let b = b.split_whitespace().next().unwrap_or("");
                    if let (Ok(a), Ok(b)) = (a.parse::<u32>(), b.parse::<u32>()) {
                        s.done = a;
                        s.total = b;
                    }
                }
            }
        }
        s.drives = fixed_drives(&work);
        // Last run of every build (BUILDS cards); summaries are cached by log size.
        for (k, e) in list.iter().enumerate() {
            if k == ei && s.game {
                continue; // its log is still growing
            }
            let rd = runs_dir(&work, e);
            let newest_run = std::fs::read_dir(&rd).ok().and_then(|rdd| {
                rdd.filter_map(|x| x.ok())
                    .filter(|x| x.file_name().to_string_lossy().starts_with(e.runs.1) && x.path().join("stderr.log").exists())
                    .max_by_key(|x| x.metadata().and_then(|m| m.modified()).ok())
                    .map(|x| x.path())
            });
            if let Some(run) = newest_run {
                let (sum, diag) = summarise(&mut lasts_cache, &run);
                s.lasts.push((e.name.to_string(), sum));
                if !diag.is_empty() {
                    s.diags.push((e.name.to_string(), diag));
                }
            }
        }
        // Old run folders go (SETTINGS > LAUNCHER > OLD RUN LOGS), never while a game or preload runs.
        let prefs = load_prefs();
        if !s.any_game && !s.pre {
            for e in &list {
                clean_runs(&runs_dir(&work, e), e.runs.1, prefs.keep_runs as usize);
            }
        }
        s.mem = mem_now();
        // remember this folder once it has builds, so a copy of the exe run elsewhere finds them
        if !homed {
            if let Some(root) = work.parent().filter(|r| has_builds(r)) {
                let _ = std::fs::create_dir_all(mk_dir());
                let now = std::fs::read_to_string(home_file()).unwrap_or_default();
                if now.trim() != root.to_string_lossy() {
                    let _ = std::fs::write(home_file(), root.to_string_lossy().as_bytes());
                }
                homed = true;
            }
        }
        // the last saves job and the last DELETE BUILD (shown in MANAGE and as a note)
        let status_file = |name: &str| -> (String, u64) {
            let p = work.join("repo-status").join(name);
            let text = std::fs::read_to_string(&p).unwrap_or_default().trim_start_matches('\u{feff}').trim().to_string();
            let age = std::fs::metadata(&p).and_then(|m| m.modified()).ok().and_then(|m| m.elapsed().ok()).map(|d| d.as_secs()).unwrap_or(u64::MAX);
            (text, age)
        };
        (s.saves_msg, s.saves_age) = status_file("_saves.txt");
        (s.delete_msg, s.delete_age) = status_file("_delete.txt");
        (s.dlss_job, s.dlss_age) = status_file("_dlss.txt");
        let broot = work.parent().map(|p| p.join("backups")).unwrap_or_default();
        let me = std::env::var("USERNAME").unwrap_or_default().chars().map(|c| if c.is_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect::<String>();
        for e in &list {
            let safe: String = e.name.chars().map(|c| if c.is_alphanumeric() || "_.-".contains(c) { c } else { '_' }).collect();
            let mut zips: Vec<(std::time::SystemTime, String)> = std::fs::read_dir(broot.join(&safe))
                .map(|rd| {
                    rd.filter_map(|x| x.ok())
                        .filter(|x| x.file_name().to_string_lossy().starts_with(&format!("saves-{me}-")))
                        .filter_map(|x| Some((x.metadata().and_then(|m| m.modified()).ok()?, x.file_name().to_string_lossy().into_owned())))
                        .collect()
                })
                .unwrap_or_default();
            zips.sort();
            if let Some((_, newest)) = zips.last() {
                // saves-<user>-20261129-195522-why.zip -> 29 NOV 19:55
                let stamp = newest.trim_start_matches(&format!("saves-{me}-"));
                let nice = (stamp.len() >= 13)
                    .then(|| {
                        let mon = ["JAN", "FEB", "MAR", "APR", "MAY", "JUN", "JUL", "AUG", "SEP", "OCT", "NOV", "DEC"];
                        let m: usize = stamp[4..6].parse().unwrap_or(1);
                        format!("{} {} {}:{}", stamp[6..8].trim_start_matches('0'), mon[(m.max(1) - 1).min(11)], &stamp[9..11], &stamp[11..13])
                    })
                    .unwrap_or_default();
                s.backups.push((e.name.to_string(), zips.len(), nice));
            }
        }
        // The selected build's last 10 runs for the chart on HOME (the running one left out).
        let mut runs: Vec<(std::time::SystemTime, PathBuf)> = std::fs::read_dir(&rdir)
            .map(|rd| {
                rd.filter_map(|x| x.ok())
                    .filter(|x| x.file_name().to_string_lossy().starts_with(eng.runs.1) && x.path().join("stderr.log").exists())
                    .filter_map(|x| Some((x.metadata().and_then(|m| m.modified()).ok()?, x.path())))
                    .collect()
            })
            .unwrap_or_default();
        runs.sort_by_key(|r| r.0);
        if s.game {
            runs.pop();
        }
        for (_, run) in runs.iter().rev().take(10).rev() {
            let sum = summarise(&mut lasts_cache, run).0;
            let fps = sum.split("   /   ").find_map(|p| p.strip_prefix("AVG ").and_then(|v| v.split(' ').next()).and_then(|v| v.parse::<f32>().ok())).unwrap_or(0.0);
            s.history.push((fps, sum.contains("CRASHED")));
        }
        s.ready = true;
        *out.lock().unwrap() = s;
        // Hidden for a game: every 4 s (to notice it closing). Hidden in the tray: once a minute,
        // but at once when the window comes back.
        let slept = Instant::now();
        loop {
            std::thread::sleep(Duration::from_millis(250));
            // a game running: every 1.5 s even when hidden (overlay, perf.csv, the close watchdog)
            let wait = if GAME_ON.load(Ordering::Relaxed) { 1500 } else { match HIDDEN.load(Ordering::Relaxed) { 0 => 1500, 1 => 4000, _ => 60_000 } };
            if slept.elapsed() >= Duration::from_millis(wait) {
                break;
            }
        }
    }
}

// ---------------------------------------------------------------- game settings (F1 menu file)
/// DLSS choices (key in the F1 file, label). Series S uses only GDLSS_S (its picture sizes).
const GDLSS: [(&str, &str); 6] = [("off", "OFF"), ("ultraperformance", "ULTRA PERFORMANCE"), ("performance", "PERFORMANCE"), ("balanced", "BALANCED"), ("quality", "QUALITY"), ("dlaa", "DLAA")];
const GDLSS_S: [usize; 4] = [0, 2, 3, 4];
const GRES: [&str; 3] = ["1440", "1080to1440", "4k"];
const GFPS: [&str; 4] = ["30", "60", "120", "1000"];
#[derive(Clone, PartialEq)]
struct GameSettings {
    series_x: bool,
    dlss: usize,
    res: usize,
    fps: usize,
    /// Frame generation: 0 off, else frames shown per frame drawn (2 to 4).
    fg: u32,
    /// 0 a window, 1 full screen (each build's own switch: VICTORY_DISPLAY or VICTORY_FULLSCREEN).
    display: usize,
    /// The launcher's overlay over the game: 0 off, 1 fps only, 2 detailed.
    overlay: usize,
    /// The game's own ray tracing: 0 off, 1 on (VICTORY_BVH_BUILDER; Leonida builds: -RayTracing), 2 on the card's
    /// RT cores (VICTORY_HW_RT, builds that have it; a trial).
    rt: usize,
    /// The game's own motion blur (Leonida builds: -MotionBlur; VIctory builds leave it out).
    blur: usize,
}
/// The graphics card's name from the display adapters' registry keys, NVIDIA first
/// (for example "NVIDIA GeForce RTX 4080").
fn gpu_name() -> String {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_REG_SZ};
    let mut first = String::new();
    for i in 0..12 {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{i:04}");
        let mut buf = [0u16; 256];
        let mut len = (buf.len() * 2) as u32;
        let r = unsafe {
            RegGetValueW(HKEY_LOCAL_MACHINE, wide(&key).as_ptr(), wide("DriverDesc").as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len)
        };
        if r != 0 {
            continue;
        }
        let s = String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)]);
        if s.contains("NVIDIA") {
            return s;
        }
        if first.is_empty() {
            first = s;
        }
    }
    first
}
/// Most frames DLSS frame generation can show per drawn frame on this card:
/// RTX 50 up to 4, RTX 40 2, anything older 0 (no frame generation).
fn fg_max(gpu: &str) -> u32 {
    let Some(i) = gpu.find("RTX") else { return 0 };
    let digits: String = gpu[i + 3..].trim_start().chars().take_while(|c| c.is_ascii_digit()).collect();
    match digits.get(..2) {
        Some("50") | Some("60") | Some("70") if digits.len() == 4 => 4,
        Some("40") if digits.len() == 4 => 2,
        _ => 0,
    }
}
/// The NVIDIA (else first) graphics card's video memory in GB, from the same registry keys (0: unknown).
fn vram_gb() -> f32 {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_LOCAL_MACHINE, RRF_RT_ANY};
    let mut first = 0.0;
    for i in 0..12 {
        let key = format!(r"SYSTEM\CurrentControlSet\Control\Class\{{4d36e968-e325-11ce-bfc1-08002be10318}}\{i:04}");
        let mut name = [0u16; 256];
        let mut nlen = (name.len() * 2) as u32;
        let ok = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, wide(&key).as_ptr(), wide("DriverDesc").as_ptr(), RRF_RT_ANY, std::ptr::null_mut(), name.as_mut_ptr() as *mut c_void, &mut nlen) } == 0;
        if !ok {
            continue;
        }
        let mut v = [0u8; 8];
        let mut len = 8u32;
        let r = unsafe { RegGetValueW(HKEY_LOCAL_MACHINE, wide(&key).as_ptr(), wide("HardwareInformation.qwMemorySize").as_ptr(), RRF_RT_ANY, std::ptr::null_mut(), v.as_mut_ptr() as *mut c_void, &mut len) };
        let gb = if r == 0 { (if len == 4 { u32::from_le_bytes([v[0], v[1], v[2], v[3]]) as u64 } else { u64::from_le_bytes(v) }) as f32 / 1_073_741_824.0 } else { 0.0 };
        if String::from_utf16_lossy(&name[..(nlen as usize / 2).saturating_sub(1)]).contains("NVIDIA") && gb > 0.0 {
            return gb;
        }
        if first == 0.0 {
            first = gb;
        }
    }
    first
}
/// The main screen's size in pixels (this program is DPI aware, so these are real pixels).
fn screen_px() -> (i32, i32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSCREEN, SM_CYSCREEN};
    unsafe { (GetSystemMetrics(SM_CXSCREEN), GetSystemMetrics(SM_CYSCREEN)) }
}
/// Settings that suit this PC, and why each was picked. The frame-rate cap is left as it is.
fn best_settings(gpu: &str, vram: f32, screen: (i32, i32), ram: f32, cur: &GameSettings) -> (GameSettings, Vec<String>) {
    let mut why = Vec::new();
    let card = gpu.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ").to_string();
    let series_x = vram >= 11.5;
    why.push(if series_x { format!("SERIES X: {card} has {vram:.0} GB of video memory") } else if vram > 0.0 { format!("SERIES S: {vram:.0} GB of video memory is best with the lighter one") } else { "SERIES S: video memory unknown, so the lighter one".into() });
    let tall = screen.1.max(screen.0 * 9 / 16);
    let res = if tall >= 2000 { 2 } else if tall >= 1400 { 0 } else { 1 };
    let dlss = if series_x {
        match res { 2 => 2, 0 => 4, _ => 3 }
    } else if vram >= 9.5 {
        4
    } else {
        2
    };
    let fgm = fg_max(gpu);
    let fg = match fgm { 0 => 0, 2 => 2, _ => 3 };
    if series_x {
        let shown = ["2560 X 1440", "1080P SHOWN AT 1440P", "3840 X 2160"][res];
        why.push(format!("{shown} WITH DLSS {}: your screen is {} x {}", GDLSS[dlss].1, screen.0, screen.1));
    } else {
        why.push(format!("DLSS {}: the picture size that suits this card", GDLSS[dlss].1));
    }
    why.push(match fgm { 0 => "FRAME GENERATION OFF: needs an RTX 40 or newer".into(), 2 => "FRAME GENERATION 2X: RTX 40 card".into(), _ => "FRAME GENERATION 3X: RTX 50 card".into() });
    let workers = if ram >= 60.0 { 12 } else if ram >= 44.0 { 8 } else if ram >= 28.0 { 4 } else { 2 };
    why.push(format!("{workers} SHADER WORKERS: {ram:.0} GB of RAM (set when it starts)"));
    (GameSettings { series_x, dlss, res, fps: cur.fps, fg, display: cur.display, overlay: cur.overlay, rt: cur.rt, blur: cur.blur }, why)
}
/// %LOCALAPPDATA%\victory\victory-settings.txt, the file the in-game F1 menu writes.
fn menu_file() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("victory").join("victory-settings.txt")
}
fn load_game_settings() -> GameSettings {
    let text = std::fs::read_to_string(menu_file()).unwrap_or_default();
    let get = |k: &str| text.lines().find_map(|l| l.trim().strip_prefix(k).and_then(|r| r.strip_prefix('=')).map(|v| v.trim().to_string())).unwrap_or_default();
    let series_x = get("VICTORY_MENU_CONSOLE") == "series-x";
    let mut dlss = GDLSS.iter().position(|d| d.0 == get("VICTORY_MENU_DLSS")).unwrap_or(2);
    if !series_x && dlss != 0 {
        // on Series S the picture size decides the mode (as the launch script does)
        dlss = match get("VICTORY_MENU_S_RES").as_str() { "540" => 2, "626" => 3, "720" | "1080" => 4, _ => if GDLSS_S.contains(&dlss) { dlss } else { 4 } };
    }
    let res = GRES.iter().position(|r| *r == get("VICTORY_MENU_RES")).unwrap_or(0);
    let fps = match get("VICTORY_MENU_FPS").parse::<u32>().unwrap_or(1000) { 0..=30 => 0, 31..=60 => 1, 61..=120 => 2, _ => 3 };
    let fg = match get("VICTORY_MENU_FRAMEGEN").parse::<u32>().unwrap_or(0) { 0 => 0, n => n.clamp(2, 4) };
    // full screen: either build's switch counts (the F1 menu of some builds writes its own)
    let display = usize::from(get("VICTORY_DISPLAY") == "fullscreen" || get("VICTORY_FULLSCREEN") == "1");
    let overlay = get("VICTORY_MENU_OVERLAY").parse::<usize>().unwrap_or(0).min(2);
    let rt = if get("VICTORY_HW_RT") == "1" { 2 } else { usize::from(get("VICTORY_BVH_BUILDER") == "1") };
    let blur = usize::from(get("VICTORY_MENU_MOTION_BLUR") == "1");
    GameSettings { series_x, dlss, res, fps, fg, display, overlay, rt, blur }
}
/// Writes only the launcher's keys; every other line (controller choice, presets...) is kept.
fn save_game_settings(g: &GameSettings) -> std::io::Result<()> {
    let p = menu_file();
    let text = std::fs::read_to_string(&p).unwrap_or_else(|_| "# Saved by the F1 menu; applied over the play settings at every start (an empty value: unset).\n".into());
    let s_res = match GDLSS[g.dlss].0 { "performance" => "540", "balanced" => "626", "quality" => "720", _ => "720" };
    let mine: Vec<(&str, String)> = vec![
        ("VICTORY_MENU_CONSOLE", if g.series_x { "series-x".into() } else { "series-s".into() }),
        ("VICTORY_MENU_DLSS", GDLSS[g.dlss].0.into()),
        ("VICTORY_MENU_S_RES", s_res.into()),
        ("VICTORY_MENU_RES", GRES[g.res].into()),
        ("VICTORY_MENU_FPS", GFPS[g.fps].into()),
        ("VICTORY_MENU_FRAMEGEN", g.fg.to_string()),
        // full screen for any build: the switch each build reads (one it does not know is ignored; empty: unset)
        ("VICTORY_DISPLAY", if g.display == 1 { "fullscreen".into() } else { String::new() }),
        ("VICTORY_FULLSCREEN", if g.display == 1 { "1".into() } else { String::new() }),
        ("VICTORY_MENU_OVERLAY", g.overlay.to_string()),
        // ray tracing: the switches VIctory builds read themselves (empty: unset); launch-leonida.ps1 maps them too
        ("VICTORY_BVH_BUILDER", if g.rt == 1 { "1".into() } else { String::new() }),
        ("VICTORY_HW_RT", if g.rt == 2 { "1".into() } else { String::new() }),
        ("VICTORY_MENU_MOTION_BLUR", g.blur.to_string()),
    ];
    let mut out: Vec<String> = Vec::new();
    let mut done = vec![false; mine.len()];
    for l in text.lines() {
        let key = l.split('=').next().unwrap_or("").trim();
        if let Some(i) = mine.iter().position(|(k, _)| *k == key) {
            out.push(format!("{}={}", mine[i].0, mine[i].1));
            done[i] = true;
        } else {
            out.push(l.to_string());
        }
    }
    for (i, (k, v)) in mine.iter().enumerate() {
        if !done[i] {
            out.push(format!("{k}={v}"));
        }
    }
    if let Some(d) = p.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(&p, out.join("\n") + "\n")
}

// ---------------------------------------------------------------- launcher UI state
struct SettingsUi {
    open: bool,
    anim: f32,
    /// The F1-menu settings shown in the SETTINGS panel.
    g_draft: GameSettings,
    g_saved: GameSettings,
    /// This PC's graphics card and how far frame generation goes on it (0: not at all).
    gpu: String,
    fg_max: u32,
    /// The launcher's own choices (tray), shown under the game settings.
    l_draft: LauncherPrefs,
    l_saved: LauncherPrefs,
    /// WHAT'S NEW panel: which build (index into the repo rows), its waiting changes (hash, subject).
    news_open: bool,
    news_anim: f32,
    news_idx: usize,
    news_lines: Vec<(String, String)>,
    /// What building needs and this PC lacks, and whether INSTALL TOOLS is running.
    tools_missing: Vec<&'static str>,
    tools_busy: bool,
    /// ADD A BUILD panel: open, slide, the link being typed.
    add_open: bool,
    add_anim: f32,
    add_text: String,
    /// Sidebar page: 0 HOME, 1 BUILDS (page_anim slides between them).
    page: u8,
    page_anim: f32,
    /// No game folder chosen yet: the first-start screen asks for it.
    need_game: bool,
    /// SETTINGS tab: 0 GAME, 1 LAUNCHER. BEST FOR THIS PC: what it picked and why (shown until saved or closed).
    tab: u8,
    best_why: Vec<String>,
    /// MANAGE panel for one build (index into the repo rows); DELETE BUILD asks twice (armed until).
    manage_open: bool,
    manage_anim: f32,
    manage_idx: usize,
    del_armed: f32,
    /// The launcher's folder (work, backups) and where new builds go; either inside OneDrive.
    root: PathBuf,
    repos: PathBuf,
    onedrive: bool,
    /// A fresh download: the install screen (where to install), and what went wrong installing.
    install_mode: bool,
    install_dir: String,
    inst_err: String,
    /// The launcher folder that already has your builds (a download run while one is set up).
    home_builds: Option<String>,
    /// PATCH NOTES panel: open, its slide, and its lines (kind 0 version, 1 point, 2 text).
    patch_open: bool,
    patch_anim: f32,
    patch_lines: Vec<(u8, String)>,
    patch_scroll: usize,
    /// The selected build and DLSS: 0 fine (or not known), 2 its source has no DLSS, 3 NVIDIA's files missing.
    build_dlss: u8,
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn overlay_fsr_draws() {
        let mut t = Text::load();
        let mut st = Status::default();
        (st.perf.fps, st.perf.fg_x, st.perf.fsr, st.perf.fsr_set, st.perf.ms) = (21.0, 2, true, true, 47.0);
        let hist: std::collections::VecDeque<f32> = (0..60).map(|i| 38.0 + (i % 7) as f32).collect();
        for (mode, name) in [(1, "mk-ov-fps.png"), (2, "mk-ov-detailed.png")] {
            let pm = overlay_pixmap(&mut t, mode, "", &st, 8.0, &hist, 1.5).unwrap();
            pm.save_png(std::env::temp_dir().join(name)).unwrap();
        }
        st.perf.fsr = false;
        st.perf.fg_x = 0;
        let pm = overlay_pixmap(&mut t, 1, "", &st, 8.0, &hist, 1.5).unwrap();
        pm.save_png(std::env::temp_dir().join("mk-ov-menu.png")).unwrap();
    }
    #[test]
    fn panel_draws() {
        let mut t = Text::load();
        let pm = panel_pixmap(&mut t, 0, MouseCtl { sens: 0.35, invert: false, on: true }, 1.5).unwrap();
        pm.save_png(std::env::temp_dir().join("mk-panel.png")).unwrap();
    }
    #[test]
    fn unpack_writes_missing_updates_own_keeps_hand_edits() {
        let dir = std::env::temp_dir().join(format!("mk-unpack-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        unpack_scripts(&dir);
        for (n, b) in EMBEDDED {
            assert_eq!(std::fs::read(dir.join(n)).unwrap(), b);
        }
        // one it wrote, now older: updated; one edited by hand: kept
        let (n0, b0) = EMBEDDED[0];
        std::fs::write(dir.join(n0), b"old").unwrap();
        std::fs::write(dir.join("launcher-scripts.txt"), format!("{n0}|{:016x}\n", fnv(b"old"))).unwrap();
        let (n1, _) = EMBEDDED[1];
        std::fs::write(dir.join(n1), b"mine").unwrap();
        unpack_scripts(&dir);
        assert_eq!(std::fs::read(dir.join(n0)).unwrap(), b0);
        assert_eq!(std::fs::read(dir.join(n1)).unwrap(), b"mine");
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(title_case("VISUAL STUDIO BUILD TOOLS"), "Visual Studio Build Tools");
    }
    #[test]
    fn launcher_versions_compare() {
        // the overlay's readers: the window title (with and without frame generation) and the log line
        assert_eq!(title_fps("Americas | VIctory 16 fps (frame gen 33 fps) 60.7 ms/frame"), (Some(16.0), Some(33.0), Some(60.7)));
        assert_eq!(title_fps("Americas | VIctory 677 fps 1.5 ms/frame 11 draws/frame"), (Some(677.0), None, Some(1.5)));
        assert_eq!(frame_split("14.3 fps, 69.7 ms/frame (44.2 preparing: copies 22.7 ms; 8.9 on the GPU; 11.7 copying back), dropped 227 (1 being made)"), (44.2, 8.9, 1));
        assert!(newer_version("v1.2.0", "1.1.0"));
        assert!(newer_version("v1.10", "1.9.3"));
        assert!(!newer_version("v1.1.0", "1.1.0"));
        assert!(!newer_version("1.0.9", "1.1.0"));
        assert!(!newer_version("junk", "1.1.0"));
    }
    #[test]
    fn run_problems_in_plain_words() {
        let oom = "x hr=0x8007000e y\n".repeat(12);
        assert!(diagnose_text(&oom, "").starts_with("OUT OF MEMORY"));
        assert_eq!(diagnose_text("one hr=0x8007000e only\n", ""), "");
        assert!(diagnose_text("host: device removed: (0x887A0006)", "").starts_with("THE GRAPHICS CARD"));
        assert_eq!(diagnose_text("ok", "{\r\n    \"ended\":  \"x\",\r\n    \"exitCode\":  -1073741819,\r\n    \"expired\":  false\r\n}"), "THE GAME CLOSED WITH CODE 0xC0000005");
        assert_eq!(diagnose_text("ok", "{\"exitCode\":  null, \"expired\":  false}"), "");
        assert_eq!(diagnose_text("ok", "{\"exitCode\":  1, \"expired\":  true}"), "");
        assert_eq!(diagnose_text("ok", "{\"exitCode\":  0, \"expired\":  false}"), "");
    }
    #[test]
    fn best_settings_follow_the_hardware() {
        let cur = GameSettings { series_x: false, dlss: 2, res: 0, fps: 1, fg: 0, display: 0, overlay: 0, rt: 0, blur: 0 };
        // the 4080 SUPER PC: 16 GB card, 4K screen, 32 GB RAM
        let (g, why) = best_settings("NVIDIA GeForce RTX 4080 SUPER", 16.0, (3840, 2160), 31.8, &cur);
        assert!(g.series_x && g.res == 2 && GDLSS[g.dlss].0 == "performance" && g.fg == 2 && g.fps == 1);
        assert!(why.iter().any(|w| w.starts_with("4 SHADER WORKERS")));
        // this PC: 8 GB 3060 Ti, 1440p
        let (g, _) = best_settings("NVIDIA GeForce RTX 3060 Ti", 8.0, (2560, 1440), 31.2, &cur);
        assert!(!g.series_x && GDLSS[g.dlss].0 == "performance" && g.fg == 0);
        let m = Mem { ram: 32.0, ram_free: 8.0, limit: 40.0, commit_free: 10.0 };
        assert!(m.page_small() && !m.nearly_full());
        assert!(Mem { ram: 32.0, ram_free: 0.5, limit: 68.0, commit_free: 30.0 }.nearly_full());
        assert!(!Mem { ram: 31.2, ram_free: 10.0, limit: 68.0, commit_free: 40.0 }.page_small());
    }
    #[test]
    fn old_runs_go_but_the_preload_stays() {
        let dir = std::env::temp_dir().join(format!("mk-runs-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        for i in 0..6 {
            let d = dir.join(format!("run-2026110{i}"));
            std::fs::create_dir_all(&d).unwrap();
            if i == 0 {
                std::fs::write(d.join("warm-shaders.log"), "x").unwrap();
            }
            std::thread::sleep(Duration::from_millis(30));
        }
        std::fs::create_dir_all(dir.join("other")).unwrap();
        clean_runs(&dir, "run-", 3);
        let mut left: Vec<String> = std::fs::read_dir(&dir).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        left.sort();
        assert_eq!(left, ["other", "run-20261100", "run-20261103", "run-20261104", "run-20261105"]);
        let _ = std::fs::remove_dir_all(&dir);
    }
    #[test]
    fn launcher_prefs_default_and_parse() {
        assert_eq!(parse_prefs(""), LauncherPrefs { close_to_tray: true, hide_playing: true, told: false, keep_runs: 10 });
        assert_eq!(parse_prefs("\u{feff}close_to_tray=0\nhide_while_playing=0\ntray_told=1\nkeep_runs=0\n"), LauncherPrefs { close_to_tray: false, hide_playing: false, told: true, keep_runs: 0 });
    }
    #[test]
    fn repo_links_in_common_forms() {
        let url = |s: &str| repo_link(s).map(|l| l.0);
        assert_eq!(url("https://github.com/zm0kiemedia/Neptune_VI"), Some("https://github.com/zm0kiemedia/Neptune_VI".into()));
        assert_eq!(url("  github.com/a-b/c.d.git/ "), Some("https://github.com/a-b/c.d".into()));
        assert_eq!(url("https://github.com/owner/repo/tree/main/src"), Some("https://github.com/owner/repo".into()));
        assert_eq!(url("owner/repo"), Some("https://github.com/owner/repo".into()));
        assert_eq!(url("https://gitlab.com/owner/repo"), None);
        assert_eq!(url("hello"), None);
        assert_eq!(url("https://github.com/owner"), None);
        assert_eq!(url("https://github.com/own er/repo"), None);
    }

    #[test]
    fn game_settings_keep_other_lines_and_round_trip() {
        let dir = std::env::temp_dir().join("mk-launcher-test");
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("victory")).unwrap();
        std::fs::write(dir.join("victory").join("victory-settings.txt"), "# head\nVICTORY_MENU_FPS=1000\nVICTORY_MENU_RES=1080to1440\nVICTORY_MENU_DLSS=balanced\nVICTORY_MENU_S_RES=626\nVICTORY_CONTROLS=gamepad\nVICTORY_PROMPTS=pad\n").unwrap();
        std::env::set_var("LOCALAPPDATA", &dir);
        let g = load_game_settings();
        assert!(!g.series_x && g.dlss == 3 && g.res == 1 && g.fps == 3 && g.fg == 0);
        assert_eq!((fg_max("NVIDIA GeForce RTX 4080"), fg_max("NVIDIA GeForce RTX 3060 Ti"), fg_max("NVIDIA GeForce RTX 5090"), fg_max("AMD Radeon")), (2, 0, 4, 0));
        let g2 = GameSettings { dlss: 2, fps: 1, ..g };
        save_game_settings(&g2).unwrap();
        let text = std::fs::read_to_string(dir.join("victory").join("victory-settings.txt")).unwrap();
        assert!(text.contains("VICTORY_CONTROLS=gamepad") && text.contains("VICTORY_PROMPTS=pad") && text.starts_with("# head"));
        assert!(text.contains("VICTORY_MENU_DLSS=performance") && text.contains("VICTORY_MENU_S_RES=540") && text.contains("VICTORY_MENU_FPS=60") && text.contains("VICTORY_MENU_CONSOLE=series-s"));
        assert!(load_game_settings() == g2);
    }

}

// ---------------------------------------------------------------- renderer
struct Hit {
    id: &'static str,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    on: bool,
}
struct Renderer {
    pw: u32,
    ph: u32,
    ts: Transform,
    frame: Option<Pixmap>,
    bg: Pixmap,
    overlay: Pixmap,
    text: Text,
    lights: Vec<(f32, f32, f32)>,
    clouds: Vec<[f32; 6]>,
    birds: Vec<[f32; 5]>,
    hov: HashMap<&'static str, f32>,
    hits: Vec<Hit>,
    shown: f32,
    toast: String,
    toast_t: f32,
    close_at: f32,
    /// CLOSE GAME was pressed once: a second press before this time closes the game.
    close_armed: f32,
    /// Controller focus (ring drawn around it) and whether to show the button hints.
    focus: Option<&'static str>,
    pad_hint: bool,
    /// The last drawn sunset (with its overlay) and when it was drawn.
    scene_cache: Option<Pixmap>,
    scene_t: f32,
}

fn skyline(pm: &mut Pixmap, ts: Transform, x0: f32, x1: f32, min_h: f32, max_h: f32, col: Color, seed: u64, lights: Option<&mut Vec<(f32, f32, f32)>>) {
    let mut r = Rng(seed);
    let mut x = x0;
    let mut spots = Vec::new();
    let paint = solid(col);
    while x < x1 {
        let w = 10.0 + r.f() * 26.0;
        let mid = 1.0 - ((x - (x0 + x1) / 2.0) / ((x1 - x0) / 2.0)).abs();
        let h = min_h + (max_h - min_h) * (0.25 + 0.75 * r.f()) * (0.35 + 0.65 * mid);
        fill(pm, rect_path(x, HZ - h, w, h + 1.0), &paint, ts);
        if r.f() < 0.25 {
            fill(pm, rect_path(x + w / 2.0 - 1.0, HZ - h - 10.0, 2.0, 10.0), &paint, ts);
        }
        let mut wy = HZ - h + 6.0;
        while wy < HZ - 4.0 {
            let mut wx = x + 3.0;
            while wx < x + w - 3.0 {
                if r.f() < 0.18 {
                    spots.push((wx, wy));
                }
                wx += 5.0;
            }
            wy += 7.0;
        }
        x += w + r.f() * 3.0;
    }
    if let Some(out) = lights {
        let lp = solid(c(130.0, 255, 196, 120));
        for (x, y) in &spots {
            fill(pm, rect_path(*x, *y, 2.0, 2.0), &lp, ts);
        }
        for _ in 0..48 {
            if spots.is_empty() {
                break;
            }
            let (x, y) = spots[(r.f() * spots.len() as f32) as usize % spots.len()];
            out.push((x, y, r.f() * 20.0));
        }
    }
}

fn bez(p0: (f32, f32), p1: (f32, f32), p2: (f32, f32), p3: (f32, f32), u: f32) -> (f32, f32) {
    let v = 1.0 - u;
    (
        v * v * v * p0.0 + 3.0 * v * v * u * p1.0 + 3.0 * v * u * u * p2.0 + u * u * u * p3.0,
        v * v * v * p0.1 + 3.0 * v * v * u * p1.1 + 3.0 * v * u * u * p2.1 + u * u * u * p3.1,
    )
}

fn palm(pm: &mut Pixmap, ts: Transform, bx: f32, by: f32, h: f32, lean: f32, s: f32, t: f32, ph: f32, col: Color) {
    let paint = solid(col);
    let sway = (t * 0.9 + ph).sin() * 6.0 * s;
    let top = (bx + lean + sway, by - h);
    let p0 = (bx, by);
    let c1 = (bx + lean * 0.1, by - h * 0.45);
    let c2 = (bx + lean * 0.75 + sway * 0.5, by - h * 0.8);
    let n = 24;
    let mut left = Vec::new();
    let mut right = Vec::new();
    for i in 0..=n {
        let u = i as f32 / n as f32;
        let p = bez(p0, c1, c2, top, u);
        let q = bez(p0, c1, c2, top, (u + 0.01).min(1.0));
        let r = bez(p0, c1, c2, top, (u - 0.01).max(0.0));
        let (dx, dy) = (q.0 - r.0, q.1 - r.1);
        let l = (dx * dx + dy * dy).sqrt().max(0.0001);
        let (nx, ny) = (-dy / l, dx / l);
        let w = (14.0 - 8.0 * u) * s;
        left.push((p.0 + nx * w / 2.0, p.1 + ny * w / 2.0));
        right.push((p.0 - nx * w / 2.0, p.1 - ny * w / 2.0));
    }
    right.reverse();
    left.extend(right);
    fill(pm, poly(&left), &paint, ts);
    let angs = [-190.0f32, -170.0, -145.0, -118.0, -95.0, -70.0, -40.0, -12.0, 10.0];
    for (k, a0) in angs.iter().enumerate() {
        let a = (a0 + (t * 1.3 + ph + k as f32).sin() * 3.0).to_radians();
        let len = (110.0 + (k % 3) as f32 * 18.0) * s;
        let wid = 12.0 * s;
        let n = 16;
        let mut l = Vec::new();
        let mut r = Vec::new();
        for i in 0..=n {
            let u = i as f32 / n as f32;
            let x = top.0 + a.cos() * len * u;
            let y = top.1 + a.sin() * len * u * 0.6 + len * 0.55 * u * u;
            let dx = a.cos() * len;
            let dy = a.sin() * len * 0.6 + 2.0 * len * 0.55 * u;
            let ll = (dx * dx + dy * dy).sqrt().max(0.0001);
            let (nx, ny) = (-dy / ll, dx / ll);
            let w = wid * (std::f32::consts::PI * (u * 1.15).min(1.0)).sin() * (1.0 - u * 0.3);
            l.push((x + nx * w, y + ny * w));
            r.push((x - nx * w * 0.5, y - ny * w * 0.5));
        }
        r.reverse();
        l.extend(r);
        fill(pm, poly(&l), &paint, ts);
    }
    fill(pm, PathBuilder::from_oval(Rect::from_xywh(top.0 - 9.0 * s, top.1 - 7.0 * s, 18.0 * s, 14.0 * s).unwrap()), &paint, ts);
}

impl Renderer {
    fn new(pw: u32, ph: u32) -> Renderer {
        let ts = Transform::from_scale(pw as f32 / W, ph as f32 / H);
        let mut rng = Rng(0x9E3779B97F4A7C15);
        // static background: sky, stars, sea, haze, skyline
        let mut bg = Pixmap::new(pw, ph).unwrap();
        fill(&mut bg, rect_path(0.0, 0.0, W, HZ + 1.0), &lin(0.0, 0.0, 0.0, HZ, &[
            (0.0, c(255.0, 7, 9, 26)), (0.38, c(255.0, 34, 20, 66)), (0.68, c(255.0, 120, 38, 92)),
            (0.9, c(255.0, 236, 104, 84)), (1.0, c(255.0, 255, 176, 112)),
        ]), ts);
        for _ in 0..150 {
            let x = rng.f() * W;
            let y = rng.f() * HZ * 0.55;
            let a = 40.0 + 140.0 * rng.f() * (1.0 - y / (HZ * 0.55));
            let s = 0.5 + rng.f() * 1.1;
            fill(&mut bg, PathBuilder::from_circle(x, y, s / 2.0), &solid(c(a, 255, 255, 255)), ts);
        }
        fill(&mut bg, rect_path(0.0, HZ, W, H - HZ), &lin(0.0, HZ, 0.0, H, &[(0.0, c(255.0, 70, 26, 64)), (1.0, c(255.0, 5, 5, 14))]), ts);
        fill(&mut bg, rect_path(0.0, HZ - 40.0, W, 40.0), &lin(0.0, HZ - 40.0, 0.0, HZ, &[(0.0, c(0.0, 255, 160, 110)), (1.0, c(90.0, 255, 170, 120))]), ts);
        let mut lights = Vec::new();
        skyline(&mut bg, ts, 150.0, 640.0, 30.0, 80.0, c(255.0, 64, 30, 66), 3, None);
        skyline(&mut bg, ts, 120.0, 600.0, 18.0, 120.0, c(255.0, 22, 12, 34), 7, Some(&mut lights));

        // overlay: readability shades and a vignette
        let mut overlay = Pixmap::new(pw, ph).unwrap();
        fill(&mut overlay, rect_path(0.0, 0.0, 680.0, H), &lin(0.0, 0.0, 680.0, 0.0, &[(0.0, c(215.0, 6, 5, 14)), (1.0, c(0.0, 6, 5, 14))]), ts);
        fill(&mut overlay, rect_path(0.0, H - 210.0, W, 210.0), &lin(0.0, H - 210.0, 0.0, H, &[(0.0, c(0.0, 4, 4, 10)), (1.0, c(235.0, 4, 4, 10))]), ts);
        fill(&mut overlay, rect_path(0.0, 0.0, W, 90.0), &lin(0.0, 0.0, 0.0, 90.0, &[(0.0, c(170.0, 4, 4, 10)), (1.0, c(0.0, 4, 4, 10))]), ts);
        fill(&mut overlay, rect_path(0.0, 0.0, W, H), &glow(W / 2.0, H / 2.0, W * 0.72, H * 0.9, &[
            (0.0, c(0.0, 0, 0, 0)), (0.62, c(0.0, 0, 0, 0)), (1.0, c(200.0, 0, 0, 0)),
        ]), ts);

        // film grain tile
        let mut grain = Pixmap::new(256, 256).unwrap();
        for px in grain.pixels_mut() {
            let v = rng.f() * 255.0;
            let a = 8.0 + rng.f() * 18.0;
            let p = (v * a / 255.0) as u8;
            *px = PremultipliedColorU8::from_rgba(p, p, p, a as u8).unwrap();
        }
        // baked into the overlay once (it used to be laid over every frame)
        {
            let mut gp = Paint::default();
            gp.shader = Pattern::new(grain.as_ref(), SpreadMode::Repeat, FilterQuality::Nearest, 1.0, Transform::identity());
            fill(&mut overlay, rect_path(0.0, 0.0, pw as f32, ph as f32), &gp, Transform::identity());
        }

        let clouds = (0..7)
            .map(|i| {
                let y = 150.0 + rng.f() * 190.0;
                [rng.f() * W, y, 160.0 + rng.f() * 260.0, 8.0 + rng.f() * 14.0, 3.0 + rng.f() * 6.0, 30.0 + 40.0 * (y - 150.0) / 190.0 + i as f32]
            })
            .collect();
        let birds = (0..5)
            .map(|_| [rng.f() * W, 120.0 + rng.f() * 120.0, 10.0 + rng.f() * 12.0, rng.f() * 6.0, 4.0 + rng.f() * 3.0])
            .collect();

        Renderer {
            pw, ph, ts, frame: Some(Pixmap::new(pw, ph).unwrap()), bg, overlay, text: Text::load(), lights, clouds, birds,
            hov: HashMap::new(), hits: Vec::new(), shown: 0.0, toast: String::new(), toast_t: -10.0, close_at: 0.0, close_armed: 0.0,
            focus: None, pad_hint: false, scene_cache: None, scene_t: -1.0,
        }
    }

    fn hover_amount(&mut self, id: &'static str, on: bool) -> f32 {
        let v = self.hov.entry(id).or_insert(0.0);
        *v += ((if on { 1.0 } else { 0.0 }) - *v) * 0.2;
        *v
    }

    fn toast(&mut self, s: &str, t: f32) {
        self.toast = s.to_string();
        self.toast_t = t;
    }

    fn hit_at(&self, x: f32, y: f32) -> Option<&Hit> {
        self.hits.iter().rev().find(|h| x >= h.x && x <= h.x + h.w && y >= h.y && y <= h.y + h.h)
    }

    fn render(&mut self, t: f32, st: &Status, hover: Option<&'static str>, build: &str, set: &mut SettingsUi) -> &Pixmap {
        let ts = self.ts;
        let mut pm = self.frame.take().unwrap();
        // The sunset moves slowly: redraw it at most 20 times a second and reuse it in between
        // (the buttons and text on top still draw every frame).
        if self.scene_cache.is_none() || t - self.scene_t >= 0.05 || t < 4.0 {
            let mut sc = self.scene_cache.take().unwrap_or_else(|| Pixmap::new(self.pw, self.ph).unwrap());
            sc.data_mut().copy_from_slice(self.bg.data());
            self.scene(&mut sc, t, ts);
            sc.draw_pixmap(0, 0, self.overlay.as_ref(), &PixmapPaint::default(), Transform::identity(), None);
            self.scene_cache = Some(sc);
            self.scene_t = t;
        }
        pm.data_mut().copy_from_slice(self.scene_cache.as_ref().unwrap().data());
        self.hits.clear();
        self.ui(&mut pm, t, st, hover, build, ts, set);
        // controller: a gold ring around the focused control
        if let Some(h) = self.focus.and_then(|f| self.hits.iter().rev().find(|h| h.id == f)) {
            let (x, y, w, hh) = (h.x, h.y, h.w, h.h);
            let pulse = 0.65 + 0.35 * (t * 4.0).sin();
            fill(&mut pm, rrect(x - 7.0, y - 7.0, w + 14.0, hh + 14.0, 9.0), &solid(cg(26.0 * pulse, GOLD)), ts);
            stroke(&mut pm, rrect(x - 4.0, y - 4.0, w + 8.0, hh + 8.0, 7.0), 2.0, cg(255.0 * pulse, GOLD), ts);
        }
        if self.pad_hint {
            self.pad_hints(&mut pm, ts);
        }
        // fade in from black, and out to black when closing
        let mut black = 1.0 - ease((t - 0.1) / 1.4);
        if self.close_at > 0.0 {
            black = black.max(((t - self.close_at) / 0.6).clamp(0.0, 1.0));
        }
        if black > 0.0 {
            fill(&mut pm, rect_path(0.0, 0.0, W, H), &solid(c(255.0 * black, 0, 0, 0)), ts);
        }
        self.frame = Some(pm);
        self.frame.as_ref().unwrap()
    }

    fn scene(&mut self, pm: &mut Pixmap, t: f32, ts: Transform) {
        // drifting cloud streaks
        for cl in &self.clouds {
            let span = W + cl[2] * 2.0;
            let x = (cl[0] + t * cl[4]).rem_euclid(span) - cl[2];
            fill(pm, rect_path(x, cl[1] - cl[3], cl[2], cl[3] * 2.0), &glow(x + cl[2] / 2.0, cl[1], cl[2] / 2.0, cl[3], &[
                (0.0, c(cl[5], 255, 150, 140)), (1.0, c(0.0, 255, 150, 140)),
            ]), ts);
        }
        // the sun rises a little during the intro
        let rise = 18.0 * (1.0 - ease(t / 3.5));
        let (sx, sy, sr) = (SUN_X, HZ - 30.0 + rise, 58.0);
        for i in 0..9 {
            let a = -std::f32::consts::PI + i as f32 * std::f32::consts::PI / 8.0 + (t * 0.15 + i as f32).sin() * 0.05;
            let a2 = a + 0.07;
            let len = 560.0;
            let al = 10.0 + 8.0 * (t * 0.7 + i as f32 * 1.7).sin();
            fill(pm, poly(&[(sx, sy), (sx + a.cos() * len, sy + a.sin() * len), (sx + a2.cos() * len, sy + a2.sin() * len)]), &solid(c(al, 255, 200, 150)), ts);
        }
        let br = 240.0 + 12.0 * (t * 1.2).sin();
        fill(pm, rect_path(sx - br, sy - br, br * 2.0, br * 2.0), &glow(sx, sy, br, br, &[
            (0.0, c(160.0, 255, 196, 136)), (0.35, c(60.0, 255, 140, 110)), (1.0, c(0.0, 255, 120, 110)),
        ]), ts);
        let disc: Vec<(f32, f32)> = (0..72)
            .map(|i| {
                let a = i as f32 / 72.0 * std::f32::consts::TAU;
                (sx + a.cos() * sr, (sy + a.sin() * sr).min(HZ))
            })
            .collect();
        fill(pm, poly(&disc), &lin(0.0, sy - sr, 0.0, HZ, &[(0.0, c(255.0, 255, 250, 228)), (1.0, c(255.0, 255, 150, 92))]), ts);

        // city windows that switch on and off
        for (x, y, ph) in &self.lights {
            let v = (t * 0.9 + ph).sin();
            if v > 0.2 {
                fill(pm, rect_path(*x, *y, 2.0, 2.0), &solid(c(220.0 * (v - 0.2) / 0.8, 255, 214, 150)), ts);
            }
        }
        // a few birds gliding past
        for b in &self.birds {
            let x = (b[0] + t * b[2]).rem_euclid(W + 80.0) - 40.0;
            let y = b[1] + (t * 0.6 + b[3]).sin() * 6.0;
            let flap = (t * 7.0 + b[3]).sin() * 0.5 + 0.5;
            let s = b[4];
            let mut pb = PathBuilder::new();
            pb.move_to(x - s, y - s * 0.3 - flap * s * 0.5);
            pb.line_to(x, y);
            pb.line_to(x + s, y - s * 0.3 - flap * s * 0.5);
            stroke(pm, pb.finish(), 1.5, c(170.0, 20, 12, 30), ts);
        }
        // the sun's glitter on the water
        for i in 0..34 {
            let d = i as f32 / 33.0;
            let y = HZ + 3.0 + d * d * (H - HZ - 10.0) + d * 8.0;
            let w = 26.0 + d * 120.0 + (t * 2.2 + i as f32 * 1.3).sin() * (8.0 + d * 26.0);
            let off = (t * 1.4 + i as f32 * 0.7).sin() * (4.0 + d * 18.0);
            let a = (1.0 - d) * 190.0 + 20.0;
            fill(pm, rect_path(SUN_X - w / 2.0 + off, y, w, 1.2 + d * 2.2), &solid(c(a, 255, (190.0 - d * 60.0) as u8, (130.0 - d * 40.0) as u8)), ts);
        }
        for i in 0..16 {
            let d = (i as f32 + (t * 0.08).rem_euclid(1.0)) / 16.0;
            let y = HZ + 6.0 + d * d * (H - HZ);
            let x0 = (i as f32 * 97.0 + t * 10.0).rem_euclid(W);
            line(pm, x0, y, x0 + 60.0 + d * 160.0, y, 1.0, c(10.0 + 40.0 * d, 255, 150, 170), ts);
        }
        line(pm, 0.0, HZ, W, HZ, 1.2, c(150.0, 255, 190, 140), ts);
        // palms: a tiny island on the horizon, two big ones in the foreground
        palm(pm, ts, 690.0, HZ + 1.0, 64.0, 5.0, 0.26, t, 1.0, c(255.0, 30, 14, 40));
        palm(pm, ts, 708.0, HZ + 1.0, 52.0, -6.0, 0.22, t, 3.0, c(255.0, 30, 14, 40));
        fill(pm, PathBuilder::from_oval(Rect::from_xywh(668.0, HZ - 3.0, 62.0, 8.0).unwrap()), &solid(c(255.0, 30, 14, 40)), ts);
        palm(pm, ts, 975.0, H + 20.0, 460.0, -70.0, 1.15, t, 0.0, c(255.0, 6, 4, 12));
        palm(pm, ts, 1050.0, H + 20.0, 360.0, -25.0, 0.95, t, 2.0, c(255.0, 6, 4, 12));
        // lens flare ghosts along the line from the sun through the frame
        let (vx, vy) = (520.0 - sx, 300.0 - sy);
        let ghosts = [(0.35f32, 10.0f32, (255u8, 210u8, 150u8), 34.0f32), (0.62, 26.0, (120, 220, 255), 18.0), (0.9, 16.0, (255, 160, 200), 26.0), (1.25, 42.0, (255, 200, 140), 14.0), (1.6, 22.0, (140, 255, 220), 20.0)];
        for (k, (f, r, col, a)) in ghosts.iter().enumerate() {
            let (gx, gy) = (sx + vx * f, sy + vy * f);
            let a = a * (0.75 + 0.25 * (t * 0.8 + k as f32).sin());
            let hex: Vec<(f32, f32)> = (0..6).map(|i| {
                let an = i as f32 / 6.0 * std::f32::consts::TAU + 0.3;
                (gx + an.cos() * r, gy + an.sin() * r)
            }).collect();
            fill(pm, poly(&hex), &glow(gx, gy, *r, *r, &[(0.0, c(a * 0.4, col.0, col.1, col.2)), (1.0, c(a, col.0, col.1, col.2))]), ts);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn seg(&mut self, pm: &mut Pixmap, ts: Transform, x: f32, y: f32, w: f32, opts: &[(&'static str, &str)], sel: usize, on: bool, hover: Option<&'static str>, a: f32) {
        let h = 34.0;
        let cw = w / opts.len() as f32;
        let k = if on { 1.0 } else { 0.35 };
        fill(pm, rrect(x, y, w, h, 3.0), &solid(c(16.0 * a, 255, 255, 255)), ts);
        stroke(pm, rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 3.0), 1.0, c(46.0 * a * k, 255, 255, 255), ts);
        for (i, (id, label)) in opts.iter().enumerate() {
            let cx = x + i as f32 * cw;
            let hv = self.hover_amount(id, hover == Some(*id) && on);
            if i == sel {
                fill(pm, rrect(cx + 3.0, y + 3.0, cw - 6.0, h - 6.0, 2.0), &lin(0.0, y, 0.0, y + h, &[(0.0, cg(240.0 * a * k, (255, 222, 150))), (1.0, cg(240.0 * a * k, (236, 172, 88)))]), ts);
            } else if hv > 0.02 {
                fill(pm, rrect(cx + 3.0, y + 3.0, cw - 6.0, h - 6.0, 2.0), &solid(c(28.0 * hv * a, 255, 255, 255)), ts);
            }
            let sh = self.text.shape(F::Bold, label, 11.0, 2.0);
            let col = if i == sel { cg(255.0 * a * k.max(0.6), INK) } else { c(215.0 * a * k, 255, 255, 255) };
            draw_shape(pm, &sh, cx + (cw - sh.width) / 2.0, y + 21.5, &solid(col), ts);
            self.hits.push(Hit { id, x: cx, y, w: cw, h, on });
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn stepper(&mut self, pm: &mut Pixmap, ts: Transform, x: f32, y: f32, w: f32, prev: &'static str, next: &'static str, value: &str, on: bool, hover: Option<&'static str>, a: f32) {
        let h = 34.0;
        let k = if on { 1.0 } else { 0.35 };
        fill(pm, rrect(x, y, w, h, 3.0), &solid(c(16.0 * a, 255, 255, 255)), ts);
        stroke(pm, rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 3.0), 1.0, c(46.0 * a * k, 255, 255, 255), ts);
        for (id, bx, left) in [(prev, x, true), (next, x + w - 42.0, false)] {
            let hv = self.hover_amount(id, hover == Some(id) && on);
            if hv > 0.02 {
                fill(pm, rrect(bx + 3.0, y + 3.0, 36.0, h - 6.0, 2.0), &solid(c(30.0 * hv * a, 255, 255, 255)), ts);
            }
            let cx = bx + 21.0;
            let mut pb = PathBuilder::new();
            if left {
                pb.move_to(cx + 3.0, y + 11.0);
                pb.line_to(cx - 3.0, y + 17.0);
                pb.line_to(cx + 3.0, y + 23.0);
            } else {
                pb.move_to(cx - 3.0, y + 11.0);
                pb.line_to(cx + 3.0, y + 17.0);
                pb.line_to(cx - 3.0, y + 23.0);
            }
            stroke(pm, pb.finish(), 1.8, c((180.0 + 75.0 * hv) * a * k, 255, 255, 255), ts);
            self.hits.push(Hit { id, x: bx, y, w: 42.0, h, on });
        }
        let sh = self.text.shape(F::Bold, value, 13.0, 1.4);
        draw_shape(pm, &sh, x + (w - sh.width) / 2.0, y + 22.0, &solid(c(240.0 * a * k, 255, 255, 255)), ts);
    }

    fn drawer(&mut self, pm: &mut Pixmap, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform) {
        let target = if set.open { 1.0 } else { 0.0 };
        set.anim += (target - set.anim) * 0.2;
        if !set.open && set.anim < 0.004 {
            set.anim = 0.0;
            return;
        }
        let e = set.anim;
        fill(pm, rect_path(0.0, 0.0, W, H), &solid(c(150.0 * e, 0, 0, 0)), ts);
        if set.open {
            // below the top bar, so minimize, close and dragging still work
            self.hits.push(Hit { id: "set_dim", x: 0.0, y: 56.0, w: W, h: H - 56.0, on: true });
        }
        let pw = 460.0;
        let x0 = W - pw * e;
        fill(pm, rect_path(x0, 0.0, pw, H), &lin(x0, 0.0, x0 + pw, 0.0, &[(0.0, c(246.0, 14, 12, 28)), (1.0, c(250.0, 8, 7, 18))]), ts);
        line(pm, x0, 0.0, x0, H, 1.2, cg(140.0 * e, GOLD), ts);
        self.hits.push(Hit { id: "set_panel", x: x0, y: 0.0, w: pw, h: H, on: false });
        let a = e;
        let ix = x0 + 36.0;
        let iw = pw - 72.0;
        let head = self.text.shape(F::Heavy, "SETTINGS", 34.0, 2.0);
        draw_shape(pm, &head, ix, 84.0, &solid(c(255.0 * a, 255, 255, 255)), ts);
        let sub = self.text.shape(F::Ui, if set.tab == 1 { "How the launcher behaves on this PC, and where builds go." } else if set.tab == 2 { "How the game shows on screen, and the overlay over it." } else { "Same as the F1 menu in game. Used the next time you play." }, 13.0, 0.2);
        draw_shape(pm, &sub, ix, 108.0, &solid(c(200.0 * a, 196, 192, 214)), ts);
        let hx = self.hover_amount("set_close", hover == Some("set_close"));
        let (cx, cy) = (x0 + pw - 50.0, 62.0);
        if hx > 0.02 {
            fill(pm, rrect(cx - 16.0, cy - 15.0, 32.0, 30.0, 4.0), &solid(c(40.0 * hx, 255, 255, 255)), ts);
        }
        line(pm, cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        line(pm, cx + 6.0, cy - 6.0, cx - 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        self.hits.push(Hit { id: "set_close", x: cx - 16.0, y: cy - 15.0, w: 32.0, h: 30.0, on: true });

        let d = set.g_draft.clone();
        let label = |s: &mut Self, pm: &mut Pixmap, txt: &str, y: f32, right: &str| {
            let l = s.text.shape(F::Bold, txt, 10.0, 2.4);
            draw_shape(pm, &l, ix, y + 13.0, &solid(cg(220.0 * a, GOLD)), ts);
            if !right.is_empty() {
                let r = s.text.shape(F::Ui, right, 11.5, 0.6);
                draw_shape(pm, &r, ix + iw - r.width, y + 13.0, &solid(c(170.0 * a, 196, 192, 214)), ts);
            }
        };
        let mut y = 124.0;
        let step = 56.0;
        // tabs: GAME, DISPLAY, LAUNCHER (set.tab 0, 2, 1)
        self.seg(pm, ts, ix, y, iw, &[("set_tab_0", "GAME"), ("set_tab_2", "DISPLAY"), ("set_tab_1", "LAUNCHER")], [0, 2, 1][set.tab.min(2) as usize], true, hover, a);
        y += 50.0;
        if set.tab == 1 {
            self.launcher_tab(pm, hover, set, ts, ix, iw, y, a);
        } else if set.tab == 2 {
            self.display_tab(pm, hover, set, ts, ix, iw, y, a);
        } else {
        label(self, pm, "CONSOLE", y, if d.series_x { "More detail, needs more video memory" } else { "Lighter, best for 8 GB cards" });
        self.seg(pm, ts, ix, y + 22.0, iw, &[("g_s", "SERIES S"), ("g_x", "SERIES X")], if d.series_x { 1 } else { 0 }, true, hover, a);
        y += step;
        let (_, dl) = GDLSS[d.dlss];
        let inside = if d.series_x { String::new() } else { match GDLSS[d.dlss].0 { "performance" => "960 x 540 inside".into(), "balanced" => "1113 x 626 inside".into(), "quality" => "1280 x 720 inside".into(), _ => "game's own upscaler".into() } };
        // the selected build: no DLSS in its source (greyed out), or NVIDIA's files missing (said so)
        let no_dlss = set.build_dlss == 2;
        let inside = match set.build_dlss { 2 => "This build has no DLSS".to_string(), 3 => "DLSS files missing: GET DLSS on BUILDS".to_string(), _ => inside };
        label(self, pm, "DLSS", y, &inside);
        self.stepper(pm, ts, ix, y + 22.0, iw, "g_dlss_prev", "g_dlss_next", if no_dlss { "NOT IN THIS BUILD" } else { dl }, !no_dlss, hover, a);
        y += step;
        // Frame generation: only cards that can run it get the choice
        let fgm = set.fg_max;
        // Cards without DLSS frame generation get AMD FSR 3 frame generation (any card; on Series X it
        // needs DLSS upscaling, not DLAA), in builds that have it.
        let fsr = fgm == 0;
        let up = GDLSS[d.dlss].0 != "off" && GDLSS[d.dlss].0 != "dlaa";
        let fg_ok = if fsr { !d.series_x || (up && set.build_dlss == 0) } else { up && set.build_dlss == 0 };
        let fg_note = if fsr {
            if fg_ok { "AMD FSR 3, any card (builds that have it)".to_string() } else { "FSR 3 on Series X needs DLSS on (not DLAA)".to_string() }
        } else if no_dlss {
            "This build has no DLSS".to_string()
        } else if set.build_dlss == 3 {
            "Needs NVIDIA's DLSS files".to_string()
        } else if !fg_ok {
            "Needs DLSS on (not DLAA)".to_string()
        } else {
            set.gpu.trim_start_matches("NVIDIA ").trim_start_matches("GeForce ").to_string()
        };
        label(self, pm, "FRAME GENERATION", y, &fg_note);
        let fg_sel = |v: u32| if v == 0 { 0 } else { (v - 1) as usize };
        if fgm >= 4 {
            self.seg(pm, ts, ix, y + 22.0, iw, &[("g_fg_0", "OFF"), ("g_fg_2", "2X"), ("g_fg_3", "3X"), ("g_fg_4", "4X")], fg_sel(d.fg), fg_ok, hover, a);
        } else {
            let on_label = if fsr { "FSR 3" } else { "ON" };
            self.seg(pm, ts, ix, y + 22.0, iw, &[("g_fg_0", "OFF"), ("g_fg_2", on_label)], if d.fg > 0 && fg_ok { 1 } else { 0 }, fg_ok, hover, a);
        }
        y += step;
        label(self, pm, "OUTPUT SIZE", y, "");
        self.seg(pm, ts, ix, y + 22.0, iw, &[("g_res_0", "1440P"), ("g_res_1", "1080P TO 1440P"), ("g_res_2", "4K")], d.res, true, hover, a);
        y += step;
        label(self, pm, "FPS CAP", y, "");
        self.seg(pm, ts, ix, y + 22.0, iw, &[("g_fps_0", "30"), ("g_fps_1", "60"), ("g_fps_2", "120"), ("g_fps_3", "NO CAP")], d.fps, true, hover, a);
        y += step;
        // BEST FOR THIS PC: picks from the card, the screen and the RAM; what it picked shows here
        if set.best_why.is_empty() {
            self.button_ghost(pm, ts, "set_best", ix, y + 8.0, iw, 34.0, "BEST SETTINGS FOR THIS PC", true, hover, a);
            let n = self.text.shape(F::Ui, "Reads your card, screen and RAM. Nothing changes until you SAVE.", 11.5, 0.2);
            draw_shape(pm, &n, ix, y + 60.0, &solid(c(150.0 * a, 196, 192, 214)), ts);
        } else {
            let hd = self.text.shape(F::Bold, "PICKED FOR THIS PC  /  SAVE KEEPS IT, CANCEL UNDOES IT", 9.5, 1.6);
            draw_shape(pm, &hd, ix, y + 10.0, &solid(cg(220.0 * a, GOLD)), ts);
            for (k, w) in set.best_why.clone().iter().take(4).enumerate() {
                let s = self.fit(F::Ui, w, 11.5, iw - 14.0);
                fill(pm, PathBuilder::from_circle(ix + 3.0, y + 25.5 + k as f32 * 16.0, 2.0), &solid(cg(200.0 * a, GOLD)), ts);
                draw_shape(pm, &s, ix + 12.0, y + 30.0 + k as f32 * 16.0, &solid(c(220.0 * a, 226, 222, 240)), ts);
            }
        }
        }

        let by = 548.0;
        let bw = (iw - 12.0) / 2.0;
        let changed = set.g_draft != set.g_saved || set.l_draft != set.l_saved;
        self.button_gold(pm, ts, "set_save", ix, by, bw, 38.0, if changed { "SAVE CHANGES" } else { "SAVE" }, true, hover, a);
        self.button_ghost(pm, ts, "set_cancel", ix + bw + 12.0, by, bw, 38.0, "CANCEL", true, hover, a);
    }

    /// Text shaped to fit `room`: long text loses its middle ("D:\Project...\Repos").
    fn fit(&mut self, f: F, s: &str, px: f32, room: f32) -> Rc<Shape> {
        let mut sh = self.text.shape(f, s, px, 0.1);
        let chars: Vec<char> = s.chars().collect();
        let mut cut = 4;
        while sh.width > room && cut < chars.len() {
            let keep = chars.len() - cut;
            let (a, b) = (keep / 3, keep - keep / 3);
            let t: String = chars[..a].iter().chain("...".chars().collect::<Vec<_>>().iter()).chain(chars[chars.len() - b..].iter()).collect();
            sh = self.text.shape(f, &t, px, 0.1);
            cut += 2;
        }
        sh
    }

    /// SETTINGS > LAUNCHER: the tray, old run logs, and where builds go.
    #[allow(clippy::too_many_arguments)]
    /// SETTINGS > DISPLAY: window or full screen (each build's own switch), and the overlay over the game.
    #[allow(clippy::too_many_arguments)]
    fn display_tab(&mut self, pm: &mut Pixmap, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform, ix: f32, iw: f32, y0: f32, a: f32) {
        let d = set.g_draft.clone();
        let mut y = y0;
        let label = |s: &mut Self, pm: &mut Pixmap, txt: &str, y: f32| {
            let l = s.text.shape(F::Bold, txt, 10.0, 2.4);
            draw_shape(pm, &l, ix, y + 13.0, &solid(cg(220.0 * a, GOLD)), ts);
        };
        let say = |s: &mut Self, pm: &mut Pixmap, txt: &str, y: f32| {
            let l = s.text.shape(F::Ui, txt, 12.0, 0.1);
            draw_shape(pm, &l, ix, y, &solid(c(180.0 * a, 196, 192, 214)), ts);
        };
        // four rows, each a label, its choices and one line under them (they all fit above SAVE)
        label(self, pm, "SHOW THE GAME IN", y);
        self.seg(pm, ts, ix, y + 22.0, iw, &[("g_disp_0", "A WINDOW"), ("g_disp_1", "FULL SCREEN")], d.display, true, hover, a);
        say(self, pm, "Full screen: no border, on any build (some also switch with Alt+Enter).", y + 80.0);
        y += 100.0;
        label(self, pm, "PERFORMANCE OVERLAY", y);
        self.seg(pm, ts, ix, y + 22.0, iw, &[("g_ov_0", "OFF"), ("g_ov_1", "FPS"), ("g_ov_2", "DETAILED")], d.overlay, true, hover, a);
        let ov_note = match d.overlay {
            0 => "No overlay over the game.",
            1 => "FPS (with frame generation) in the corner. Ctrl+Shift+F10 hides it.",
            _ => "Adds CPU, GPU, RAM, VRAM and warnings. Ctrl+Shift+F10 hides it.",
        };
        say(self, pm, ov_note, y + 80.0);
        y += 100.0;
        // The game's own ray tracing: every build has a switch for it (VIctory builds VICTORY_BVH_BUILDER, Leonida
        // builds -RayTracing); hardware RT cores only where the build has VICTORY_HW_RT (others run it in shaders).
        label(self, pm, "RAY TRACING", y);
        self.seg(pm, ts, ix, y + 22.0, iw, &[("g_rt_0", "OFF"), ("g_rt_1", "ON"), ("g_rt_2", "ON RT CORES")], d.rt, true, hover, a);
        let rt_note = match d.rt {
            0 => "Off: builds light those places with their own estimate (fast).",
            1 => "The game's light, shadows and reflections. Much slower.",
            _ => "A trial on the card's RT cores, in builds that have it.",
        };
        say(self, pm, rt_note, y + 80.0);
        y += 100.0;
        label(self, pm, "MOTION BLUR (LEONIDA BUILDS, LIKE MANDY)", y);
        self.seg(pm, ts, ix, y + 22.0, iw, &[("g_blur_0", "OFF"), ("g_blur_1", "ON")], d.blur, true, hover, a);

    }

    fn launcher_tab(&mut self,pm: &mut Pixmap, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform, ix: f32, iw: f32, y0: f32, a: f32) {
        let label = |s: &mut Self, pm: &mut Pixmap, txt: &str, y: f32, right: &str| {
            let l = s.text.shape(F::Bold, txt, 10.0, 2.4);
            draw_shape(pm, &l, ix, y + 13.0, &solid(cg(220.0 * a, GOLD)), ts);
            if !right.is_empty() {
                let r = s.text.shape(F::Ui, right, 11.5, 0.6);
                draw_shape(pm, &r, ix + iw - r.width, y + 13.0, &solid(c(170.0 * a, 196, 192, 214)), ts);
            }
        };
        let step = 56.0;
        let mut y = y0;
        let l = set.l_draft;
        label(self, pm, "WHEN CLOSED", y, if l.close_to_tray { "Sits by the clock, uses almost nothing" } else { "" });
        self.seg(pm, ts, ix, y + 22.0, iw, &[("l_close_0", "QUIT"), ("l_close_1", "HIDE IN TRAY")], l.close_to_tray as usize, true, hover, a);
        y += step;
        label(self, pm, "WHILE PLAYING", y, if l.hide_playing { "Comes back when the game closes" } else { "" });
        self.seg(pm, ts, ix, y + 22.0, iw, &[("l_play_0", "STAY OPEN"), ("l_play_1", "HIDE IN TRAY")], l.hide_playing as usize, true, hover, a);
        y += step;
        label(self, pm, "OLD RUN LOGS", y, "Each play makes a log folder of about 3 MB");
        let keep = match l.keep_runs { 0 => 2, 1..=15 => 0, _ => 1 };
        self.seg(pm, ts, ix, y + 22.0, iw, &[("l_keep_10", "KEEP 10"), ("l_keep_30", "KEEP 30"), ("l_keep_0", "KEEP ALL")], keep, true, hover, a);
        y += step;
        // where builds go, and where the launcher keeps its own things
        let paths: [(&str, &'static str, &str, String); 2] = [
            ("NEW BUILDS GO IN", "set_builds_folder", "CHANGE", set.repos.to_string_lossy().into_owned()),
            ("LAUNCHER FOLDER", "set_open_root", "OPEN", set.root.to_string_lossy().into_owned()),
        ];
        for (lab, id, btn, path) in paths {
            label(self, pm, lab, y, "");
            fill(pm, rrect(ix, y + 22.0, iw - 102.0, 32.0, 3.0), &solid(c(200.0 * a, 6, 5, 14)), ts);
            stroke(pm, rrect(ix + 0.5, y + 22.5, iw - 103.0, 31.0, 3.0), 1.0, c(40.0 * a, 255, 255, 255), ts);
            let sh = self.fit(F::Ui, &path, 12.5, iw - 126.0);
            draw_shape(pm, &sh, ix + 12.0, y + 43.0, &solid(c(230.0 * a, 236, 232, 246)), ts);
            self.button_ghost(pm, ts, id, ix + iw - 92.0, y + 22.0, 92.0, 32.0, btn, true, hover, a);
            y += step;
        }
        if set.onedrive {
            for (k, w) in ["That folder is in OneDrive: builds of about 10 GB each would be uploaded.", "Pick a folder outside OneDrive with CHANGE (for example D:\\Project MK)."].iter().enumerate() {
                let s = self.text.shape(F::Ui, w, 11.5, 0.1);
                draw_shape(pm, &s, ix, y + 6.0 + k as f32 * 16.0, &solid(c(230.0 * a, 255, 140, 146)), ts);
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn button_gold(&mut self, pm: &mut Pixmap, ts: Transform, id: &'static str, x: f32, y: f32, w: f32, h: f32, label: &str, on: bool, hover: Option<&'static str>, a: f32) {
        let hs = self.hover_amount(id, hover == Some(id) && on);
        let a = a * if on { 1.0 } else { 0.45 };
        fill(pm, rrect(x, y, w, h, 3.0), &lin(0.0, y, 0.0, y + h, &[(0.0, cg(255.0 * a, (255, (222.0 + 14.0 * hs) as u8, (150.0 + 40.0 * hs) as u8))), (1.0, cg(255.0 * a, (236, (172.0 + 30.0 * hs) as u8, 88)))]), ts);
        let st = self.text.shape(F::Bold, label, 12.0, 2.2);
        draw_shape(pm, &st, x + (w - st.width) / 2.0, y + h / 2.0 + 5.0, &solid(cg(255.0 * a, INK)), ts);
        self.hits.push(Hit { id, x, y, w, h, on });
    }

    /// A fresh download: where to install it (shortcuts and an Apps-list entry come with it).
    fn install_gate(&mut self, pm: &mut Pixmap, t: f32, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform) {
        fill(pm, rect_path(0.0, 64.0, W, H - 64.0), &solid(c(225.0, 4, 3, 12)), ts);
        fill(pm, rect_path(0.0, 0.0, W, 64.0), &solid(c(120.0, 4, 3, 12)), ts);
        self.hits.push(Hit { id: "inst_dim", x: 0.0, y: 64.0, w: W, h: H - 64.0, on: false });
        let (bw, bh) = (620.0, 360.0);
        let (bx, by) = ((W - bw) / 2.0, (H - bh) / 2.0 + 10.0);
        fill(pm, rrect(bx, by, bw, bh, 6.0), &lin(0.0, by, 0.0, by + bh, &[(0.0, c(255.0, 20, 16, 38)), (1.0, c(255.0, 10, 8, 22))]), ts);
        stroke(pm, rrect(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, 6.0), 1.0, cg(160.0, GOLD), ts);
        let head = self.text.shape(F::Heavy, "INSTALL PROJECT MK", 30.0, 1.6);
        draw_shape(pm, &head, bx + (bw - head.width) / 2.0, by + 60.0, &solid(c(255.0, 255, 255, 255)), ts);
        let lines = ["Pick where it goes. Builds you add are kept there too,", "about 10 GB each, so a big drive is best.", "You get a Start menu and desktop shortcut, and it shows in Windows' Apps list."];
        for (k, l) in lines.iter().enumerate() {
            let s = self.text.shape(F::Ui, l, 13.5, 0.2);
            draw_shape(pm, &s, bx + (bw - s.width) / 2.0, by + 94.0 + k as f32 * 21.0, &solid(c(215.0, 196, 192, 214)), ts);
        }
        let (fx, fy, fw) = (bx + 40.0, by + 172.0, bw - 80.0);
        let lb = self.text.shape(F::Bold, "INSTALL FOLDER", 10.0, 2.4);
        draw_shape(pm, &lb, fx, fy, &solid(cg(220.0, GOLD)), ts);
        fill(pm, rrect(fx, fy + 12.0, fw - 110.0, 40.0, 3.0), &solid(c(220.0, 6, 5, 14)), ts);
        stroke(pm, rrect(fx + 0.5, fy + 12.5, fw - 111.0, 39.0, 3.0), 1.0, cg(140.0, GOLD), ts);
        let dir = set.install_dir.clone();
        let sh = self.fit(F::Ui, &dir, 14.5, fw - 140.0);
        draw_shape(pm, &sh, fx + 14.0, fy + 38.0, &solid(c(240.0, 255, 255, 255)), ts);
        self.button_ghost(pm, ts, "inst_change", fx + fw - 100.0, fy + 12.0, 100.0, 40.0, "CHANGE", true, hover, 1.0);
        let (msg, red) = if !set.inst_err.is_empty() {
            (set.inst_err.clone(), true)
        } else if in_onedrive(FsPath::new(&dir)) {
            ("That folder is in OneDrive, which would upload every build. Pick another.".to_string(), true)
        } else if set.home_builds.as_deref().is_some_and(|h| same_dir(FsPath::new(h), FsPath::new(&dir))) {
            ("Your builds and saves are here: installing here keeps them all.".to_string(), false)
        } else {
            let drive = dir.get(..3).unwrap_or("C:\\").to_string();
            (format!("{:.0} GB free on {}", disk(&drive).0, &drive[..2]), false)
        };
        let ms = self.fit(F::Ui, &msg, 12.5, fw);
        draw_shape(pm, &ms, fx, fy + 74.0, &solid(if red { c(235.0, 255, 140, 146) } else { c(170.0, 196, 192, 214) }), ts);
        let pulse = 0.5 + 0.5 * (t * 2.6).sin();
        let (pw, ph) = (260.0, 46.0);
        let (px, py) = (bx + (bw - pw) / 2.0, by + bh - 76.0);
        for j in [2.0f32, 1.0] {
            let g = j * (2.0 + 2.0 * pulse);
            fill(pm, rrect(px - g, py - g, pw + 2.0 * g, ph + 2.0 * g, 3.0 + g), &solid(cg(18.0, GOLD)), ts);
        }
        self.button_gold(pm, ts, "inst_go", px, py, pw, ph, "INSTALL", !dir.is_empty(), hover, 1.0);
    }

    /// First start: nothing works until the game folder is chosen.
    fn game_gate(&mut self, pm: &mut Pixmap, t: f32, hover: Option<&'static str>, ts: Transform) {
        fill(pm, rect_path(0.0, 64.0, W, H - 64.0), &solid(c(215.0, 4, 3, 12)), ts);
        fill(pm, rect_path(0.0, 0.0, W, 64.0), &solid(c(120.0, 4, 3, 12)), ts);
        // The top bar stays usable (drag, minimize, close); the rest waits for the folder.
        self.hits.push(Hit { id: "gate_dim", x: 0.0, y: 64.0, w: W, h: H - 64.0, on: false });
        let (bw, bh) = (560.0, 250.0);
        let (bx, by) = ((W - bw) / 2.0, (H - bh) / 2.0);
        fill(pm, rrect(bx, by, bw, bh, 6.0), &lin(0.0, by, 0.0, by + bh, &[(0.0, c(255.0, 20, 16, 38)), (1.0, c(255.0, 10, 8, 22))]), ts);
        stroke(pm, rrect(bx + 0.5, by + 0.5, bw - 1.0, bh - 1.0, 6.0), 1.0, cg(160.0, GOLD), ts);
        let head = self.text.shape(F::Heavy, "WELCOME TO PROJECT MK", 28.0, 1.6);
        draw_shape(pm, &head, bx + (bw - head.width) / 2.0, by + 62.0, &solid(c(255.0, 255, 255, 255)), ts);
        for (k, l) in ["First, show the launcher where your game is:", "the folder with game_scarlett_master.exe in it.", "It is only read, never changed."].iter().enumerate() {
            let s = self.text.shape(F::Ui, l, 14.0, 0.2);
            draw_shape(pm, &s, bx + (bw - s.width) / 2.0, by + 100.0 + k as f32 * 22.0, &solid(c(220.0, 196, 192, 214)), ts);
        }
        let pulse = 0.5 + 0.5 * (t * 2.6).sin();
        let (pw, ph) = (260.0, 46.0);
        let (px, py) = (bx + (bw - pw) / 2.0, by + bh - 78.0);
        for j in [2.0f32, 1.0] {
            let g = j * (2.0 + 2.0 * pulse);
            fill(pm, rrect(px - g, py - g, pw + 2.0 * g, ph + 2.0 * g, 3.0 + g), &solid(cg(18.0, GOLD)), ts);
        }
        self.button_gold(pm, ts, "game_pick", px, py, pw, ph, "CHOOSE GAME FOLDER", true, hover, 1.0);
        // X: close this box for now (it comes back next start until a folder is chosen)
        let hx = self.hover_amount("gate_later", hover == Some("gate_later"));
        let (cx, cy) = (bx + bw - 30.0, by + 28.0);
        if hx > 0.02 {
            fill(pm, rrect(cx - 16.0, cy - 15.0, 32.0, 30.0, 4.0), &solid(c(40.0 * hx, 255, 255, 255)), ts);
        }
        line(pm, cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0, 1.6, c(230.0, 255, 255, 255), ts);
        line(pm, cx + 6.0, cy - 6.0, cx - 6.0, cy + 6.0, 1.6, c(230.0, 255, 255, 255), ts);
        self.hits.push(Hit { id: "gate_later", x: cx - 16.0, y: cy - 15.0, w: 32.0, h: 30.0, on: true });
    }

    #[allow(clippy::too_many_arguments)]
    fn button_ghost(&mut self, pm: &mut Pixmap, ts: Transform, id: &'static str, x: f32, y: f32, w: f32, h: f32, label: &str, on: bool, hover: Option<&'static str>, a: f32) {
        let hv = self.hover_amount(id, hover == Some(id) && on);
        let k = if on { 1.0 } else { 0.4 };
        fill(pm, rrect(x, y, w, h, 3.0), &solid(c((14.0 + 34.0 * hv) * a, 255, 255, 255)), ts);
        let bc = (lerp(255.0, GOLD.0 as f32, hv) as u8, lerp(255.0, GOLD.1 as f32, hv) as u8, lerp(255.0, GOLD.2 as f32, hv) as u8);
        stroke(pm, rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 3.0), 1.0, c((60.0 + 170.0 * hv) * a * k, bc.0, bc.1, bc.2), ts);
        let sh = self.text.shape(F::Bold, label, 11.5, 2.2);
        draw_shape(pm, &sh, x + (w - sh.width) / 2.0, y + h / 2.0 + 4.2, &solid(c(235.0 * a * k, 255, 255, 255)), ts);
        self.hits.push(Hit { id, x, y, w, h, on });
    }

    /// A red-edged button for something that cannot be undone (CLOSE GAME); pulses while armed.
    fn button_danger(&mut self, pm: &mut Pixmap, ts: Transform, id: &'static str, x: f32, y: f32, w: f32, h: f32, label: &str, hover: Option<&'static str>, a: f32) {
        let hv = self.hover_amount(id, hover == Some(id));
        let armed = label != "CLOSE GAME";
        fill(pm, rrect(x, y, w, h, 3.0), &solid(c((40.0 + 40.0 * hv + if armed { 110.0 } else { 0.0 }) * a, 255, 86, 96)), ts);
        stroke(pm, rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 3.0), 1.0, c((150.0 + 100.0 * hv) * a, 255, 110, 120), ts);
        let sh = self.text.shape(F::Bold, label, 11.5, 2.0);
        draw_shape(pm, &sh, x + (w - sh.width) / 2.0, y + h / 2.0 + 4.2, &solid(c(245.0 * a, 255, 225, 228)), ts);
        self.hits.push(Hit { id, x, y, w, h, on: true });
    }

    /// Controller button hints along the top, left of the window buttons.
    fn pad_hints(&mut self, pm: &mut Pixmap, ts: Transform) {
        // (button, its colour, what it does), right to left
        let items: [(&str, (u8, u8, u8), &str); 5] = [
            ("Y", (236, 196, 60), "SETTINGS"),
            ("RB", (150, 146, 170), ""),
            ("LB", (150, 146, 170), "PAGES"),
            ("B", (220, 70, 70), "BACK"),
            ("A", (90, 190, 70), "SELECT"),
        ];
        let mut x = W - 124.0;
        let y = 31.0;
        for (btn, col, label) in items {
            if !label.is_empty() {
                let l = self.text.shape(F::Bold, label, 10.0, 1.8);
                x -= l.width;
                draw_shape(pm, &l, x, y + 4.0, &solid(c(210.0, 220, 216, 236)), ts);
                x -= 8.0;
            }
            let b = self.text.shape(F::Bold, btn, 10.0, 0.5);
            if btn.len() == 1 {
                x -= 18.0;
                fill(pm, PathBuilder::from_circle(x + 9.0, y, 9.0), &solid(c(255.0, col.0, col.1, col.2)), ts);
                draw_shape(pm, &b, x + 9.0 - b.width / 2.0, y + 3.8, &solid(c(255.0, 12, 10, 22)), ts);
            } else {
                let w = b.width + 12.0;
                x -= w;
                fill(pm, rrect(x, y - 8.0, w, 16.0, 4.0), &solid(c(255.0, col.0, col.1, col.2)), ts);
                draw_shape(pm, &b, x + 6.0, y + 3.8, &solid(c(255.0, 12, 10, 22)), ts);
            }
            x -= if label.is_empty() { 4.0 } else { 18.0 };
        }
    }

    /// ADD A BUILD panel: a box for the GitHub link, PASTE, and ADD BUILD.
    #[allow(clippy::too_many_arguments)]
    fn add_drawer(&mut self, pm: &mut Pixmap, t: f32, st: &Status, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform) {
        let target = if set.add_open { 1.0 } else { 0.0 };
        set.add_anim += (target - set.add_anim) * 0.2;
        if !set.add_open && set.add_anim < 0.004 {
            set.add_anim = 0.0;
            return;
        }
        let a = set.add_anim;
        fill(pm, rect_path(0.0, 0.0, W, H), &solid(c(150.0 * a, 0, 0, 0)), ts);
        if set.add_open {
            self.hits.push(Hit { id: "add_dim", x: 0.0, y: 56.0, w: W, h: H - 56.0, on: true });
        }
        let pw = 520.0;
        let x0 = W - pw * a;
        fill(pm, rect_path(x0, 0.0, pw, H), &lin(x0, 0.0, x0 + pw, 0.0, &[(0.0, c(246.0, 14, 12, 28)), (1.0, c(250.0, 8, 7, 18))]), ts);
        line(pm, x0, 0.0, x0, H, 1.2, cg(140.0 * a, GOLD), ts);
        self.hits.push(Hit { id: "add_panel", x: x0, y: 0.0, w: pw, h: H, on: false });
        let ix = x0 + 36.0;
        let iw = pw - 72.0;
        let head = self.text.shape(F::Heavy, "ADD A BUILD", 34.0, 2.0);
        draw_shape(pm, &head, ix, 84.0, &solid(c(255.0 * a, 255, 255, 255)), ts);
        let sub = self.text.shape(F::Ui, "Paste the GitHub link of a VIctory build.", 13.0, 0.2);
        draw_shape(pm, &sub, ix, 108.0, &solid(c(200.0 * a, 196, 192, 214)), ts);
        let hx = self.hover_amount("add_close", hover == Some("add_close"));
        let (cx, cy) = (x0 + pw - 50.0, 62.0);
        if hx > 0.02 {
            fill(pm, rrect(cx - 16.0, cy - 15.0, 32.0, 30.0, 4.0), &solid(c(40.0 * hx, 255, 255, 255)), ts);
        }
        line(pm, cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        line(pm, cx + 6.0, cy - 6.0, cx - 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        self.hits.push(Hit { id: "add_close", x: cx - 16.0, y: cy - 15.0, w: 32.0, h: 30.0, on: true });

        // the link box
        let y = 146.0;
        let lb = self.text.shape(F::Bold, "GITHUB LINK", 10.0, 2.4);
        draw_shape(pm, &lb, ix, y + 13.0, &solid(cg(220.0 * a, GOLD)), ts);
        let (fy, fh) = (y + 24.0, 46.0);
        let link = repo_link(&set.add_text);
        let bad = !set.add_text.trim().is_empty() && link.is_none();
        let edge = if bad { c(220.0 * a, 255, 86, 96) } else if link.is_some() { c(220.0 * a, 70, 235, 140) } else { cg(150.0 * a, GOLD) };
        fill(pm, rrect(ix, fy, iw - 92.0, fh, 4.0), &solid(c(220.0 * a, 6, 5, 14)), ts);
        stroke(pm, rrect(ix + 0.5, fy + 0.5, iw - 93.0, fh - 1.0, 4.0), 1.2, edge, ts);
        self.hits.push(Hit { id: "add_field", x: ix, y: fy, w: iw - 92.0, h: fh, on: false });
        let room = iw - 92.0 - 32.0;
        let (txt, col) = if set.add_text.is_empty() { ("https://github.com/owner/repo".to_string(), c(110.0 * a, 196, 192, 214)) } else { (set.add_text.clone(), c(245.0 * a, 255, 255, 255)) };
        // long links show their end, where the typing happens
        let mut shown = txt.clone();
        let mut sh = self.text.shape(F::Ui, &shown, 15.0, 0.1);
        while sh.width > room && shown.chars().count() > 4 {
            shown = format!("...{}", shown.chars().skip(4).collect::<String>().trim_start_matches("..."));
            sh = self.text.shape(F::Ui, &shown, 15.0, 0.1);
        }
        draw_shape(pm, &sh, ix + 16.0, fy + 29.0, &solid(col), ts);
        if set.add_open && (t * 2.0).fract() < 0.55 {
            let kx = ix + 16.0 + if set.add_text.is_empty() { 0.0 } else { sh.width + 2.0 };
            line(pm, kx, fy + 13.0, kx, fy + fh - 13.0, 1.6, cg(255.0 * a, GOLD), ts);
        }
        self.button_ghost(pm, ts, "add_paste", ix + iw - 82.0, fy, 82.0, fh, "PASTE", true, hover, a);
        let msg = match (&link, bad) {
            (Some((_, o, r)), _) => format!("{o}/{r} will be downloaded as source and built here."),
            (None, true) => "That is not a GitHub repo link.".to_string(),
            _ => "Type it, paste it, or press PASTE.".to_string(),
        };
        let ms = self.text.shape(F::Ui, &msg, 12.5, 0.1);
        let mcol = if bad { c(220.0 * a, 255, 140, 146) } else { c(190.0 * a, 196, 192, 214) };
        draw_shape(pm, &ms, ix, fy + fh + 24.0, &solid(mcol), ts);

        // what happens next, in short (or what this PC still needs first)
        let need = !set.tools_missing.is_empty();
        let mut yy = fy + fh + 70.0;
        let hd = self.text.shape(F::Bold, if need { "THIS PC NEEDS FIRST" } else { "WHAT HAPPENS" }, 10.0, 2.4);
        draw_shape(pm, &hd, ix, yy, &solid(cg(200.0 * a, GOLD)), ts);
        yy += 10.0;
        let missing = format!("Missing: {}.", set.tools_missing.iter().map(|m| title_case(m)).collect::<Vec<_>>().join(", "));
        let lines: Vec<&str> = if need {
            vec![missing.as_str(), "INSTALL TOOLS gets them with winget, Windows' own installer.", "It takes 10 to 30 minutes. Windows may ask for admin."]
        } else {
            vec![
                "It gets its own folder in Repos, with a copy of your saves.",
                "It is built from its source code. That takes 10 to 20 minutes.",
                "Its card shows the progress. Your game files are never changed.",
            ]
        };
        for l in lines {
            yy += 26.0;
            fill(pm, PathBuilder::from_circle(ix + 4.0, yy - 4.5, 2.5), &solid(cg(200.0 * a, GOLD)), ts);
            let s = self.text.shape(F::Ui, l, 13.0, 0.1);
            draw_shape(pm, &s, ix + 16.0, yy, &solid(c(220.0 * a, 220, 216, 236)), ts);
        }

        let by = 548.0;
        let bw = (iw - 12.0) / 2.0;
        let busy = st.adding.as_ref().is_some_and(|r| repo_busy(&r.state)) || st.repos.iter().any(|r| repo_busy(&r.state));
        if need {
            self.button_gold(pm, ts, "add_setup", ix, by, bw, 38.0, if set.tools_busy { "INSTALLING..." } else { "INSTALL TOOLS" }, !set.tools_busy, hover, a);
        } else {
            self.button_gold(pm, ts, "add_go", ix, by, bw, 38.0, "ADD BUILD", link.is_some() && !busy, hover, a);
        }
        self.button_ghost(pm, ts, "add_cancel", ix + bw + 12.0, by, bw, 38.0, "CANCEL", true, hover, a);
    }

    /// WHAT'S NEW panel: the changes waiting for one build, with UPDATE.
    #[allow(clippy::too_many_arguments)]
    fn news_drawer(&mut self, pm: &mut Pixmap, st: &Status, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform) {
        let target = if set.news_open { 1.0 } else { 0.0 };
        set.news_anim += (target - set.news_anim) * 0.2;
        if !set.news_open && set.news_anim < 0.004 {
            set.news_anim = 0.0;
            return;
        }
        let a = set.news_anim;
        fill(pm, rect_path(0.0, 0.0, W, H), &solid(c(150.0 * a, 0, 0, 0)), ts);
        if set.news_open {
            self.hits.push(Hit { id: "news_dim", x: 0.0, y: 56.0, w: W, h: H - 56.0, on: true });
        }
        let pw = 520.0;
        let x0 = W - pw * a;
        fill(pm, rect_path(x0, 0.0, pw, H), &lin(x0, 0.0, x0 + pw, 0.0, &[(0.0, c(246.0, 14, 12, 28)), (1.0, c(250.0, 8, 7, 18))]), ts);
        line(pm, x0, 0.0, x0, H, 1.2, cg(140.0 * a, GOLD), ts);
        self.hits.push(Hit { id: "news_panel", x: x0, y: 0.0, w: pw, h: H, on: false });
        let ix = x0 + 36.0;
        let iw = pw - 72.0;
        let row = st.repos.get(set.news_idx).cloned().unwrap_or_default();
        let head = self.text.shape(F::Heavy, "WHAT'S NEW", 34.0, 2.0);
        draw_shape(pm, &head, ix, 84.0, &solid(c(255.0 * a, 255, 255, 255)), ts);
        let sub = format!("{}: {} change{} waiting. Newest first.", row.name, row.count, if row.count == 1 { "" } else { "s" });
        let sub = self.text.shape(F::Ui, &sub, 13.0, 0.2);
        draw_shape(pm, &sub, ix, 108.0, &solid(c(200.0 * a, 196, 192, 214)), ts);
        let hx = self.hover_amount("news_close", hover == Some("news_close"));
        let (cx, cy) = (x0 + pw - 50.0, 62.0);
        if hx > 0.02 {
            fill(pm, rrect(cx - 16.0, cy - 15.0, 32.0, 30.0, 4.0), &solid(c(40.0 * hx, 255, 255, 255)), ts);
        }
        line(pm, cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        line(pm, cx + 6.0, cy - 6.0, cx - 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        self.hits.push(Hit { id: "news_close", x: cx - 16.0, y: cy - 15.0, w: 32.0, h: 30.0, on: true });
        let mut y = 136.0;
        if set.news_lines.is_empty() {
            let s = self.text.shape(F::Ui, "No list yet. Press CHECK FOR UPDATES on the Builds page.", 13.0, 0.1);
            draw_shape(pm, &s, ix, y + 20.0, &solid(c(200.0 * a, 220, 216, 236)), ts);
        }
        let lines = set.news_lines.clone();
        for (k, (hash, subj)) in lines.iter().take(14).enumerate() {
            let la = a * ease(((a - 0.3) / 0.7 - k as f32 * 0.03).clamp(0.0, 1.0));
            fill(pm, PathBuilder::from_circle(ix + 3.0, y + 15.5, 2.5), &solid(cg(220.0 * la, GOLD)), ts);
            let hs = self.text.shape(F::Bold, hash, 9.5, 1.2);
            draw_shape(pm, &hs, ix + 14.0, y + 19.5, &solid(cg(200.0 * la, GOLD)), ts);
            let mut s = subj.clone();
            let room = iw - 84.0;
            let mut sh = self.text.shape(F::Ui, &s, 13.0, 0.1);
            while sh.width > room && s.chars().count() > 4 {
                s = s.chars().take(s.chars().count() - 4).collect::<String>().trim_end_matches("...").trim_end().to_string() + "...";
                sh = self.text.shape(F::Ui, &s, 13.0, 0.1);
            }
            draw_shape(pm, &sh, ix + 84.0, y + 20.0, &solid(c(235.0 * la, 236, 232, 246)), ts);
            y += 28.0;
        }
        if lines.len() > 14 {
            let more = self.text.shape(F::Ui, &format!("and {} more", lines.len() - 14), 12.0, 0.1);
            draw_shape(pm, &more, ix + 84.0, y + 16.0, &solid(c(150.0 * a, 196, 192, 214)), ts);
        }
        let by = 548.0;
        let bw = (iw - 12.0) / 2.0;
        let can = row.state == "NEW" && !st.any_game && !st.repos.iter().any(|r| repo_busy(&r.state));
        self.button_gold(pm, ts, "news_update", ix, by, bw, 38.0, "UPDATE NOW", can, hover, a);
        self.button_ghost(pm, ts, "news_cancel", ix + bw + 12.0, by, bw, 38.0, "CLOSE", true, hover, a);
    }

    /// PATCH NOTES: what changed in each launcher version, newest first.
    fn patch_drawer(&mut self, pm: &mut Pixmap, st: &Status, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform) {
        let target = if set.patch_open { 1.0 } else { 0.0 };
        set.patch_anim += (target - set.patch_anim) * 0.2;
        if !set.patch_open && set.patch_anim < 0.004 {
            set.patch_anim = 0.0;
            return;
        }
        let a = set.patch_anim;
        fill(pm, rect_path(0.0, 0.0, W, H), &solid(c(150.0 * a, 0, 0, 0)), ts);
        if set.patch_open {
            self.hits.push(Hit { id: "patch_dim", x: 0.0, y: 56.0, w: W, h: H - 56.0, on: true });
        }
        let pw = 560.0;
        let x0 = W - pw * a;
        fill(pm, rect_path(x0, 0.0, pw, H), &lin(x0, 0.0, x0 + pw, 0.0, &[(0.0, c(246.0, 14, 12, 28)), (1.0, c(250.0, 8, 7, 18))]), ts);
        line(pm, x0, 0.0, x0, H, 1.2, cg(140.0 * a, GOLD), ts);
        self.hits.push(Hit { id: "patch_panel", x: x0, y: 0.0, w: pw, h: H, on: false });
        let ix = x0 + 36.0;
        let iw = pw - 72.0;
        let head = self.text.shape(F::Heavy, "PATCH NOTES", 34.0, 2.0);
        draw_shape(pm, &head, ix, 84.0, &solid(c(255.0 * a, 255, 255, 255)), ts);
        let sub = match &st.launcher_new {
            Some(tag) => format!("You have {VERSION}. {} is out: UPDATE in the sidebar.", tag.trim_start_matches(['v', 'V'])),
            None => format!("You have {VERSION}, the newest."),
        };
        let sub = self.text.shape(F::Ui, &sub, 13.0, 0.2);
        draw_shape(pm, &sub, ix, 108.0, &solid(c(200.0 * a, 196, 192, 214)), ts);
        let hx = self.hover_amount("patch_close", hover == Some("patch_close"));
        let (cx, cy) = (x0 + pw - 50.0, 62.0);
        if hx > 0.02 {
            fill(pm, rrect(cx - 16.0, cy - 15.0, 32.0, 30.0, 4.0), &solid(c(40.0 * hx, 255, 255, 255)), ts);
        }
        line(pm, cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        line(pm, cx + 6.0, cy - 6.0, cx - 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        self.hits.push(Hit { id: "patch_close", x: cx - 16.0, y: cy - 15.0, w: 32.0, h: 30.0, on: true });
        // the lines, wrapped to the panel, as many as fit above the buttons
        let mut y = 132.0;
        let bottom = 530.0;
        for (kind, text) in set.patch_lines.clone().into_iter().skip(set.patch_scroll) {
            if y > bottom || (kind == 0 && y > bottom - 50.0) {
                break;
            }
            match kind {
                0 => {
                    y += if y > 140.0 { 14.0 } else { 0.0 };
                    let s = self.text.shape(F::Heavy, &text, 17.0, 1.2);
                    draw_shape(pm, &s, ix, y + 18.0, &solid(cg(255.0 * a, GOLD)), ts);
                    y += 26.0;
                }
                _ => {
                    let indent = if kind == 1 { 16.0 } else { 0.0 };
                    if kind == 1 {
                        fill(pm, PathBuilder::from_circle(ix + 4.0, y + 11.0, 2.3), &solid(cg(210.0 * a, GOLD)), ts);
                    }
                    // word wrap
                    let mut lineb = String::new();
                    for word in text.split_whitespace() {
                        let tryl = if lineb.is_empty() { word.to_string() } else { format!("{lineb} {word}") };
                        if self.text.shape(F::Ui, &tryl, 12.5, 0.1).width > iw - indent && !lineb.is_empty() {
                            let s = self.text.shape(F::Ui, &lineb, 12.5, 0.1);
                            draw_shape(pm, &s, ix + indent, y + 15.0, &solid(c(225.0 * a, 230, 226, 244)), ts);
                            y += 18.0;
                            lineb = word.to_string();
                        } else {
                            lineb = tryl;
                        }
                    }
                    if !lineb.is_empty() {
                        let s = self.text.shape(F::Ui, &lineb, 12.5, 0.1);
                        draw_shape(pm, &s, ix + indent, y + 15.0, &solid(c(225.0 * a, 230, 226, 244)), ts);
                        y += 18.0;
                    }
                    y += 4.0;
                }
            }
        }
        let by = 548.0;
        let bw = (iw - 12.0) / 2.0;
        self.button_ghost(pm, ts, "patch_github", ix, by, bw, 38.0, "ALL NOTES ON GITHUB", true, hover, a);
        self.button_ghost(pm, ts, "patch_close2", ix + bw + 12.0, by, bw, 38.0, "CLOSE", true, hover, a);
    }

    /// MANAGE panel for one build: why its last run went wrong, its saves, and DELETE BUILD.
    #[allow(clippy::too_many_arguments)]
    fn manage_drawer(&mut self, pm: &mut Pixmap, t: f32, st: &Status, hover: Option<&'static str>, set: &mut SettingsUi, ts: Transform) {
        let target = if set.manage_open { 1.0 } else { 0.0 };
        set.manage_anim += (target - set.manage_anim) * 0.2;
        if !set.manage_open && set.manage_anim < 0.004 {
            set.manage_anim = 0.0;
            return;
        }
        let a = set.manage_anim;
        fill(pm, rect_path(0.0, 0.0, W, H), &solid(c(150.0 * a, 0, 0, 0)), ts);
        if set.manage_open {
            self.hits.push(Hit { id: "m_dim", x: 0.0, y: 56.0, w: W, h: H - 56.0, on: true });
        }
        let pw = 520.0;
        let x0 = W - pw * a;
        fill(pm, rect_path(x0, 0.0, pw, H), &lin(x0, 0.0, x0 + pw, 0.0, &[(0.0, c(246.0, 14, 12, 28)), (1.0, c(250.0, 8, 7, 18))]), ts);
        line(pm, x0, 0.0, x0, H, 1.2, cg(140.0 * a, GOLD), ts);
        self.hits.push(Hit { id: "m_panel", x: x0, y: 0.0, w: pw, h: H, on: false });
        let ix = x0 + 36.0;
        let iw = pw - 72.0;
        let row = st.repos.get(set.manage_idx).cloned().unwrap_or_default();
        let head = self.text.shape(F::Heavy, "MANAGE", 34.0, 2.0);
        draw_shape(pm, &head, ix, 84.0, &solid(c(255.0 * a, 255, 255, 255)), ts);
        let sub = self.fit(F::Bold, &row.name, 13.0, iw - 40.0);
        draw_shape(pm, &sub, ix, 108.0, &solid(cg(220.0 * a, GOLD)), ts);
        let hx = self.hover_amount("m_close", hover == Some("m_close"));
        let (cx, cy) = (x0 + pw - 50.0, 62.0);
        if hx > 0.02 {
            fill(pm, rrect(cx - 16.0, cy - 15.0, 32.0, 30.0, 4.0), &solid(c(40.0 * hx, 255, 255, 255)), ts);
        }
        line(pm, cx - 6.0, cy - 6.0, cx + 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        line(pm, cx + 6.0, cy - 6.0, cx - 6.0, cy + 6.0, 1.6, c(230.0 * a, 255, 255, 255), ts);
        self.hits.push(Hit { id: "m_close", x: cx - 16.0, y: cy - 15.0, w: 32.0, h: 30.0, on: true });
        let busy = repo_busy(&row.state) || st.any_game;
        let section = |s: &mut Self, pm: &mut Pixmap, txt: &str, y: f32| {
            let l = s.text.shape(F::Bold, txt, 10.0, 2.4);
            draw_shape(pm, &l, ix, y, &solid(cg(220.0 * a, GOLD)), ts);
            line(pm, ix + l.width + 12.0, y - 4.0, ix + iw, y - 4.0, 1.0, c(30.0 * a, 255, 255, 255), ts);
        };
        let say = |s: &mut Self, pm: &mut Pixmap, txt: &str, y: f32, red: bool| {
            let sh = s.fit(F::Ui, txt, 13.0, iw);
            let col = if red { c(235.0 * a, 255, 140, 146) } else { c(215.0 * a, 220, 216, 236) };
            draw_shape(pm, &sh, ix, y, &solid(col), ts);
        };
        // ---- last run
        let mut y = 150.0;
        section(self, pm, "LAST RUN", y);
        let diag = st.diags.iter().find(|d| d.0 == row.name).map(|d| d.1.clone()).unwrap_or_default();
        let last = st.lasts.iter().find(|(n, _)| *n == row.name).map(|(_, s)| s.clone()).unwrap_or_default();
        if !diag.is_empty() {
            say(self, pm, &problem_sentence(&diag), y + 26.0, true);
        } else if last.is_empty() {
            say(self, pm, "Not played yet.", y + 26.0, false);
        } else {
            say(self, pm, "Nothing wrong found in its log.", y + 26.0, false);
        }
        if !last.is_empty() {
            let ls = self.fit(F::Bold, &last, 10.0, iw);
            draw_shape(pm, &ls, ix, y + 46.0, &solid(c(150.0 * a, 196, 192, 214)), ts);
        }
        let bw3 = (iw - 24.0) / 3.0;
        self.button_ghost(pm, ts, "m_log", ix, y + 60.0, bw3, 32.0, "OPEN LOG", !last.is_empty(), hover, a);
        self.button_ghost(pm, ts, "m_runs", ix + bw3 + 12.0, y + 60.0, bw3, 32.0, "RUN FOLDER", !last.is_empty(), hover, a);
        self.button_ghost(pm, ts, "m_folder", ix + 2.0 * (bw3 + 12.0), y + 60.0, bw3, 32.0, "BUILD FOLDER", true, hover, a);
        // ---- saves
        y += 126.0;
        section(self, pm, "SAVES", y);
        let bk = st.backups.iter().find(|b| b.0 == row.name).cloned();
        let line1 = match &bk {
            Some((_, n, newest)) => format!("{n} backup{}, newest {newest}. One is made before every update.", if *n == 1 { "" } else { "s" }),
            None => "No backups yet. One is made before every update and rebuild.".to_string(),
        };
        say(self, pm, &line1, y + 26.0, false);
        let f: Vec<&str> = st.saves_msg.splitn(3, '|').collect();
        let saves_busy = f.first() == Some(&"BUSY") && st.saves_age < 300;
        if st.saves_age < 900 && f.len() >= 2 {
            let msg = format!("{}{}", if saves_busy { "WORKING: " } else { "LAST: " }, f[1]);
            say(self, pm, &msg, y + 46.0, f[0] == "FAILED");
        } else {
            say(self, pm, "Each Windows user has their own saves.", y + 46.0, false);
        }
        let on = !busy && !saves_busy;
        self.button_ghost(pm, ts, "m_backup", ix, y + 60.0, bw3, 32.0, "BACK UP NOW", !saves_busy && !repo_busy(&row.state), hover, a);
        self.button_ghost(pm, ts, "m_restore", ix + bw3 + 12.0, y + 60.0, bw3, 32.0, "RESTORE", on && bk.is_some(), hover, a);
        self.button_ghost(pm, ts, "m_import", ix + 2.0 * (bw3 + 12.0), y + 60.0, bw3, 32.0, "BRING IN SAVES", on, hover, a);
        // ---- delete
        y += 126.0;
        section(self, pm, "DELETE", y);
        let own = engines().iter().find(|e| e.name == row.name).is_some_and(|e| e.play.1.contains(&"-Base"));
        say(self, pm, if own { "Deletes its folder (about 10 GB). Its saves are backed up first." } else { "Its folder is not the launcher's: it is only taken off the list." }, y + 26.0, false);
        say(self, pm, "Backups stay in the launcher's backups folder.", y + 46.0, false);
        let armed = set.del_armed > t;
        let by = 548.0;
        let bw = (iw - 12.0) / 2.0;
        let label = if armed { "PRESS AGAIN TO DELETE" } else if own { "DELETE BUILD" } else { "REMOVE FROM LIST" };
        if armed {
            let pulse = 0.5 + 0.5 * (t * 6.0).sin();
            fill(pm, rrect(ix - 3.0, by - 3.0, bw + 6.0, 44.0, 5.0), &solid(c(60.0 + 60.0 * pulse, 255, 86, 96)), ts);
        }
        self.button_ghost(pm, ts, "m_delete", ix, by, bw, 38.0, label, !busy, hover, a);
        self.button_ghost(pm, ts, "m_cancel", ix + bw + 12.0, by, bw, 38.0, "CLOSE", true, hover, a);
    }

    /// Sidebar icons: 0 home, 1 builds, 2 settings.
    fn nav_icon(&mut self, pm: &mut Pixmap, kind: u8, x: f32, y: f32, col: Color, spin: f32, ts: Transform) {
        match kind {
            0 => {
                fill(pm, poly(&[(x, y + 7.0), (x + 9.0, y - 1.0), (x + 18.0, y + 7.0), (x + 16.0, y + 7.0), (x + 16.0, y + 16.0), (x + 2.0, y + 16.0), (x + 2.0, y + 7.0)]), &solid(col), ts);
                fill(pm, rect_path(x + 7.0, y + 10.0, 4.0, 6.0), &solid(c(255.0, 10, 8, 22)), ts);
            }
            1 => {
                for (dx, dy) in [(0.0, 0.0), (10.0, 0.0), (0.0, 10.0), (10.0, 10.0)] {
                    fill(pm, rrect(x + dx, y + dy - 1.0, 8.0, 8.0, 1.5), &solid(col), ts);
                }
            }
            3 => {
                // a page with lines (notes)
                stroke(pm, rrect(x + 2.5, y - 1.5, 13.0, 18.0, 2.0), 1.6, col, ts);
                for k in 0..3 {
                    line(pm, x + 6.0, y + 4.0 + k as f32 * 4.5, x + 12.0, y + 4.0 + k as f32 * 4.5, 1.4, col, ts);
                }
            }
            _ => {
                let teeth: Vec<(f32, f32)> = (0..16)
                    .map(|i| {
                        let an = i as f32 / 16.0 * std::f32::consts::TAU + spin;
                        let rr = if i % 2 == 0 { 8.5 } else { 6.3 };
                        (x + 9.0 + an.cos() * rr, y + 7.5 + an.sin() * rr)
                    })
                    .collect();
                fill(pm, poly(&teeth), &solid(col), ts);
                fill(pm, PathBuilder::from_circle(x + 9.0, y + 7.5, 2.8), &solid(c(255.0, 10, 8, 22)), ts);
            }
        }
    }

    /// BUILDS page: one card per build (pick it, update it), plus an ADD card.
    #[allow(clippy::too_many_arguments)]
    fn builds_page(&mut self, pm: &mut Pixmap, t: f32, st: &Status, hover: Option<&'static str>, ts: Transform, a: f32, dx: f32, od: bool) {
        const CARD: [&str; 6] = ["card_0", "card_1", "card_2", "card_3", "card_4", "card_5"];
        const UP: [&str; 6] = ["repo_up_0", "repo_up_1", "repo_up_2", "repo_up_3", "repo_up_4", "repo_up_5"];
        let x0 = 250.0 + dx;
        let head = self.text.shape(F::Heavy, "BUILDS", 40.0, 2.0);
        draw_shape(pm, &head, x0, 112.0, &solid(c(255.0 * a, 255, 255, 255)), ts);
        let sub = self.text.shape(F::Ui, "Pick the one you want to play. Each build keeps its own saves.", 13.5, 0.2);
        draw_shape(pm, &sub, x0, 136.0, &solid(c(200.0 * a, 196, 192, 214)), ts);
        let any_busy = st.repos.iter().any(|r| repo_busy(&r.state)) || st.adding.as_ref().is_some_and(|r| repo_busy(&r.state));
        self.button_ghost(pm, ts, "game_pick", 990.0 + dx - 330.0, 84.0, 130.0, 34.0, "GAME FOLDER", true, hover, a);
        self.button_gold(pm, ts, "repo_check", 990.0 + dx - 190.0, 84.0, 190.0, 34.0, "CHECK FOR UPDATES", !any_busy, hover, a);

        let elist = engines();
        let cur = elist.get(st.engine).map(|e| e.name).unwrap_or("");
        let (cw, ch, gap) = (362.0, 128.0, 16.0);
        let n = st.repos.len().min(5);
        for slot in 0..=n {
            let (col, row) = (slot % 2, slot / 2);
            let (x, y) = (x0 + col as f32 * (cw + gap), 160.0 + row as f32 * (ch + gap));
            // cards rise in one after another
            let ka = a * ease(((t - 1.2) / 0.5 - slot as f32 * 0.15).clamp(0.0, 1.0));
            let y = y + 14.0 * (1.0 - ka);
            if slot == n {
                // ADD card (dashed outline, big plus)
                let hv = self.hover_amount("repo_add", hover == Some("repo_add") && !any_busy);
                fill(pm, rrect(x, y, cw, ch, 6.0), &solid(c((8.0 + 14.0 * hv) * ka, 255, 255, 255)), ts);
                let mut sk = Stroke { width: 1.2, ..Stroke::default() };
                sk.dash = tiny_skia::StrokeDash::new(vec![6.0, 5.0], t * 6.0 * hv);
                if let Some(p) = rrect(x + 0.5, y + 0.5, cw - 1.0, ch - 1.0, 6.0) {
                    let colr = c((70.0 + 150.0 * hv) * ka, lerp(255.0, GOLD.0 as f32, hv) as u8, lerp(255.0, GOLD.1 as f32, hv) as u8, lerp(255.0, GOLD.2 as f32, hv) as u8);
                    pm.stroke_path(&p, &solid(colr), &sk, ts, None);
                }
                let (px, py) = (x + 48.0, y + ch / 2.0);
                let pc = cg((150.0 + 105.0 * hv) * ka, GOLD);
                line(pm, px - 10.0, py, px + 10.0, py, 2.4, pc, ts);
                line(pm, px, py - 10.0, px, py + 10.0, 2.4, pc, ts);
                let (title, note) = match &st.adding {
                    Some(ad) if repo_busy(&ad.state) => ("ADDING A BUILD...".to_string(), ad.note.clone()),
                    Some(ad) => ("ADD A BUILD".to_string(), ad.note.clone()),
                    None if st.repos.len() >= 5 => ("NO ROOM FOR MORE".to_string(), "The launcher shows five builds at most.".to_string()),
                    None => ("ADD A BUILD".to_string(), "Copy its GitHub link, then click here.".to_string()),
                };
                let ts1 = self.text.shape(F::Bold, &title, 15.0, 2.0);
                draw_shape(pm, &ts1, x + 84.0, y + ch / 2.0 - 2.0, &solid(c(240.0 * ka, 255, 255, 255)), ts);
                let ns = self.text.shape(F::Ui, &note, 12.5, 0.1);
                draw_shape(pm, &ns, x + 84.0, y + ch / 2.0 + 18.0, &solid(c(180.0 * ka, 196, 192, 214)), ts);
                self.hits.push(Hit { id: "repo_add", x, y, w: cw, h: ch, on: !any_busy && st.repos.len() < 5 });
                break;
            }
            let r = &st.repos[slot];
            let selected = r.name == cur;
            let busy = repo_busy(&r.state);
            let hv = self.hover_amount(CARD[slot], hover == Some(CARD[slot]) && !selected);
            let lift = 3.0 * hv;
            let y = y - lift;
            if selected {
                fill(pm, rrect(x - 4.0, y - 4.0, cw + 8.0, ch + 8.0, 9.0), &solid(cg(22.0 * ka, GOLD)), ts);
            }
            fill(pm, rrect(x, y, cw, ch, 6.0), &lin(0.0, y, 0.0, y + ch, &[(0.0, c((205.0 + 20.0 * hv) * ka, 26, 21, 46)), (1.0, c(215.0 * ka, 13, 11, 28))]), ts);
            let bcol = if selected { cg(210.0 * ka, GOLD) } else { c((40.0 + 60.0 * hv) * ka, 255, 255, 255) };
            stroke(pm, rrect(x + 0.5, y + 0.5, cw - 1.0, ch - 1.0, 6.0), 1.0, bcol, ts);
            // a thin gold edge on the left of the selected card
            if selected {
                fill(pm, rrect(x, y + 18.0, 3.0, ch - 36.0, 1.5), &solid(cg(255.0 * ka, GOLD)), ts);
            }
            self.hits.push(Hit { id: CARD[slot], x, y, w: cw, h: ch, on: !selected });
            // MANAGE (saves, logs, delete) at the top right; SELECTED next to it
            const MNG: [&str; 6] = ["mng_0", "mng_1", "mng_2", "mng_3", "mng_4", "mng_5"];
            self.button_ghost(pm, ts, MNG[slot], x + cw - 96.0, y + 14.0, 80.0, 24.0, "MANAGE", true, hover, ka);
            let mut name_room = cw - 40.0 - 96.0;
            if selected {
                let pill = self.text.shape(F::Bold, "SELECTED", 9.5, 2.0);
                let pw = pill.width + 20.0;
                let px = x + cw - 96.0 - pw - 10.0;
                fill(pm, rrect(px, y + 16.0, pw, 20.0, 10.0), &solid(cg(255.0 * ka, GOLD)), ts);
                draw_shape(pm, &pill, px + 10.0, y + 29.5, &solid(cg(255.0 * ka, INK)), ts);
                name_room -= pw + 10.0;
            }
            let mut npx = 20.0;
            let mut name = self.text.shape(F::Heavy, &r.name, npx, 1.4);
            if name.width > name_room {
                npx = (npx * name_room / name.width).max(12.0);
                name = self.text.shape(F::Heavy, &r.name, npx, 1.4);
            }
            draw_shape(pm, &name, x + 20.0, y + 34.0, &solid(c(250.0 * ka, 255, 255, 255)), ts);
            let (dot, label) = match r.state.as_str() {
                "NEW" => (cg(255.0, GOLD), format!("{} NEW UPDATE{}", r.count, if r.count == 1 { "" } else { "S" })),
                "OK" => (c(255.0, 70, 235, 140), "UP TO DATE".to_string()),
                "FAILED" => (c(255.0, 255, 86, 96), "PROBLEM".to_string()),
                "CHECKING" => (cg(255.0, GOLD), "CHECKING".to_string()),
                "UPDATING" => (cg(255.0, GOLD), "UPDATING".to_string()),
                "BUILDING" => (cg(255.0, GOLD), "BUILDING".to_string()),
                _ => (c(255.0, 120, 116, 140), "NOT CHECKED".to_string()),
            };
            let mut d = dot;
            d.apply_opacity(ka * if busy { 0.45 + 0.55 * (t * 5.0).sin().abs() } else { 1.0 });
            fill(pm, PathBuilder::from_circle(x + 24.0, y + 53.5, 3.5), &solid(d), ts);
            let info = if r.head.is_empty() { label } else { format!("{label}   {}", r.head) };
            let s1 = self.text.shape(F::Bold, &info, 10.5, 1.4);
            draw_shape(pm, &s1, x + 34.0, y + 57.5, &solid(c(225.0 * ka, 220, 216, 236)), ts);
            if r.state == "NEW" {
                // link to the list of waiting changes
                const NEWS: [&str; 6] = ["news_0", "news_1", "news_2", "news_3", "news_4", "news_5"];
                let hn = self.hover_amount(NEWS[slot], hover == Some(NEWS[slot]));
                let lk = self.text.shape(F::Bold, "WHAT'S NEW", 10.5, 1.4);
                let lx = x + 34.0 + s1.width + 18.0;
                draw_shape(pm, &lk, lx, y + 57.5, &solid(cg((200.0 + 55.0 * hn) * ka, GOLD)), ts);
                line(pm, lx, y + 61.5, lx + lk.width * (0.35 + 0.65 * hn), y + 61.5, 1.0, cg(200.0 * ka, GOLD), ts);
                let ax = lx + lk.width + 6.0 + 3.0 * hn;
                line(pm, ax, y + 50.0, ax + 4.0, y + 54.0, 1.4, cg(230.0 * ka, GOLD), ts);
                line(pm, ax + 4.0, y + 54.0, ax, y + 58.0, 1.4, cg(230.0 * ka, GOLD), ts);
                self.hits.push(Hit { id: NEWS[slot], x: lx - 6.0, y: y + 42.0, w: lk.width + 22.0, h: 24.0, on: true });
            }
            // preload line: what this build can preload with, and whether it is done (click: preload it)
            const PRE: [&str; 6] = ["pre_0", "pre_1", "pre_2", "pre_3", "pre_4", "pre_5"];
            let caps = st.caps.iter().find(|c| c.0 == r.name).map(|c| c.1.clone());
            let running_here = st.any_game && st.game_build == r.name;
            if let Some(cp) = caps.as_ref().filter(|_| !busy) {
                let preloading = st.pre && selected;
                let (pdot, ptxt, click) = if preloading {
                    (cg(255.0, GOLD), if st.pre_line.is_empty() { "PRELOADING...".to_string() } else { format!("PRELOADING:  {}", st.pre_line) }, false)
                } else {
                    match cp.pre {
                        "ok" => (c(255.0, 70, 235, 140), if cp.summary.is_empty() { "PRELOADED".to_string() } else { format!("PRELOADED:  {}", cp.summary) }, false),
                        "stale" => (cg(255.0, GOLD), "CHANGED SINCE ITS PRELOAD: PRELOAD AGAIN".to_string(), true),
                        "failed" => (c(255.0, 255, 86, 96), "PRELOAD FAILED: CLICK TO TRY AGAIN".to_string(), true),
                        "none" => (c(255.0, 120, 116, 140), "CAN'T PRELOAD: THE FIRST MINUTES STUTTER".to_string(), false),
                        "auto" => (c(255.0, 70, 235, 140), "PRELOADS BY ITSELF AT EVERY PLAY (1 TO 4 MIN THE FIRST TIME)".to_string(), false),
                        _ if cp.preload == "unknown" => (c(255.0, 120, 116, 140), String::new(), false),
                        _ => (cg(255.0, GOLD), "NOT PRELOADED: CLICK TO PRELOAD (5 TO 10 MIN)".to_string(), true),
                    }
                };
                if !ptxt.is_empty() {
                    let click = click && !st.any_game && !st.pre;
                    let hp = self.hover_amount(PRE[slot], click && hover == Some(PRE[slot]));
                    let mut pd = pdot;
                    pd.apply_opacity(ka * if preloading { 0.45 + 0.55 * (t * 5.0).sin().abs() } else { 1.0 });
                    fill(pm, PathBuilder::from_circle(x + 24.0, y + 78.0, 3.0), &solid(pd), ts);
                    let mut txt = ptxt;
                    let mut ps = self.text.shape(F::Bold, &txt, 9.5, 1.2);
                    while ps.width > cw - 60.0 && txt.chars().count() > 4 {
                        txt = txt.chars().take(txt.chars().count() - 4).collect::<String>().trim_end_matches("...").to_string() + "...";
                        ps = self.text.shape(F::Bold, &txt, 9.5, 1.2);
                    }
                    let pc = if click { cg((190.0 + 65.0 * hp) * ka, GOLD) } else { c(185.0 * ka, 210, 206, 226) };
                    draw_shape(pm, &ps, x + 34.0, y + 81.5, &solid(pc), ts);
                    if click {
                        line(pm, x + 34.0, y + 84.5, x + 34.0 + ps.width * (0.25 + 0.75 * hp), y + 84.5, 1.0, cg(150.0 * ka, GOLD), ts);
                        self.hits.push(Hit { id: PRE[slot], x: x + 18.0, y: y + 68.0, w: ps.width + 26.0, h: 18.0, on: true });
                    }
                }
            }
            let dlss_missing = caps.as_ref().is_some_and(|cp| cp.dlss && !cp.dlss_files && cp.preload != "unknown");
            // second line: what is going on, a problem, or the build's last run
            let last = st.lasts.iter().find(|(n, _)| *n == r.name).map(|(_, s)| s.clone()).unwrap_or_default();
            // compact last run: "14.2 FPS IN WORLD  /  3M 35S"
            let parts: Vec<&str> = last.split("   /   ").collect();
            let fps = parts.iter().find_map(|p| p.strip_prefix("AVG ").and_then(|v| v.split(' ').next()));
            let dur = parts.first().copied().unwrap_or("");
            let short = match fps {
                Some(f) => format!("LAST RUN  {f} FPS  /  {dur}"),
                None if !last.is_empty() => format!("LAST RUN  {dur}  /  NOT IN WORLD"),
                None => "NOT PLAYED YET".to_string(),
            } + if last.contains("CRASHED") { "  /  CRASHED" } else { "" };
            let diag = st.diags.iter().find(|d| d.0 == r.name).map(|d| d.1.clone());
            let dlss_busy = st.dlss_job.starts_with("BUSY") && st.dlss_age < 600;
            let mut note = if busy || r.state == "FAILED" {
                r.note.clone()
            } else if running_here {
                if st.last_save.is_empty() { "PLAYING NOW".to_string() } else { format!("PLAYING  /  SAVED {}", st.last_save) }
            } else if dlss_missing {
                if dlss_busy { "GETTING NVIDIA'S DLSS FILES...".to_string() } else { "DLSS FILES MISSING: DLSS IS OFF".to_string() }
            } else if let Some(d) = &diag {
                format!("LAST RUN: {}", d.split(" (").next().unwrap_or(d).split(": ").next().unwrap_or(d))
            } else {
                short
            };
            let red = r.state == "FAILED" || (!busy && !running_here && (diag.is_some() || (dlss_missing && !dlss_busy)));
            let room = if busy { cw - 40.0 } else { cw - 40.0 - 116.0 };
            let mut ns = self.text.shape(F::Ui, &note, 12.0, 0.1);
            while ns.width > room && note.chars().count() > 4 {
                note = note.chars().take(note.chars().count() - 4).collect::<String>().trim_end_matches("...").to_string() + "...";
                ns = self.text.shape(F::Ui, &note, 12.0, 0.1);
            }
            let ncol = if red { c(220.0 * ka, 255, 140, 146) } else { c(170.0 * ka, 196, 192, 214) };
            draw_shape(pm, &ns, x + 20.0, y + ch - 22.0, &solid(ncol), ts);
            if busy {
                let k = (t * 0.7).rem_euclid(1.0);
                let bx = x + cw * k;
                line(pm, (bx - 70.0).max(x + 6.0), y + ch - 1.5, bx.min(x + cw - 6.0), y + ch - 1.5, 2.0, cg(220.0 * ka, GOLD), ts);
            } else {
                let can = !any_busy && !st.any_game;
                let (bx, by, bw, bh) = (x + cw - 116.0, y + ch - 42.0, 100.0, 28.0);
                const DL: [&str; 6] = ["dlss_0", "dlss_1", "dlss_2", "dlss_3", "dlss_4", "dlss_5"];
                if running_here {
                    let armed = self.close_armed > t;
                    self.button_danger(pm, ts, "close_game", bx, by, bw, bh, if armed { "CLOSING..." } else { "CLOSE GAME" }, hover, ka);
                } else if r.state == "NEW" {
                    self.button_gold(pm, ts, UP[slot], bx, by, bw, bh, "UPDATE", can, hover, ka);
                } else if dlss_missing {
                    self.button_gold(pm, ts, DL[slot], bx, by, bw, bh, "GET DLSS", !dlss_busy, hover, ka);
                } else {
                    self.button_ghost(pm, ts, UP[slot], bx, by, bw, bh, "REBUILD", can && !r.state.is_empty(), hover, ka);
                }
            }
        }
        if od {
            let hs = self.text.shape(F::Ui, "Builds go in a OneDrive folder, which would upload about 10 GB each. Pick another in SETTINGS > LAUNCHER.", 12.0, 0.1);
            draw_shape(pm, &hs, x0, 586.0, &solid(c(230.0 * a, 255, 140, 146)), ts);
        } else if n < 4 {
            let hint = if st.any_game { "Close the game to update a build." } else { "Click a card to pick that build. Updates back up your saves and keep the old version." };
            let hs = self.text.shape(F::Ui, hint, 12.0, 0.2);
            draw_shape(pm, &hs, x0, 586.0, &solid(c(150.0 * a, 196, 192, 214)), ts);
        }
    }

    /// HOME page: the selected build as a big card with PLAY.
    #[allow(clippy::too_many_arguments)]
    fn home_page(&mut self, pm: &mut Pixmap, t: f32, st: &Status, hover: Option<&'static str>, build: &str, ts: Transform, a: f32, dx: f32) {
        let x0 = 250.0 + dx;
        let elist = engines();
        let ename = elist.get(st.engine).map(|e| e.name).unwrap_or("");
        let row = st.repos.iter().find(|r| r.name == ename);
        // tagline
        let ta = a * ease((t - 0.6) / 1.0);
        line(pm, x0 + 2.0, 104.0, x0 + 2.0 + 30.0 * ta, 104.0, 1.6, cg(255.0 * ta, GOLD), ts);
        // the version you are on (short commit), not the branch name
        let ver = row.map(|r| r.head.clone()).filter(|h| !h.is_empty()).unwrap_or_else(|| build.to_string());
        let tl = self.text.shape(F::Bold, &format!("SELECTED BUILD  {}", ver.to_uppercase()), 11.5, 2.4 + 3.0 * (1.0 - ta));
        draw_shape(pm, &tl, x0 + 44.0, 108.5, &solid(cg(235.0 * ta, GOLD)), ts);
        // the build's name, gold, revealed letter by letter (sized to fit)
        let mut px = 86.0;
        let mut big = self.text.shape(F::Heavy, ename, px, 2.0);
        if big.width > 700.0 {
            px *= 700.0 / big.width;
            big = self.text.shape(F::Heavy, ename, px, 2.0);
        }
        let base = 120.0 + px;
        for (i, g) in big.glyphs.iter().enumerate() {
            let p = a * ease((t - 0.9 - i as f32 * 0.04) / 0.6);
            if p <= 0.0 {
                continue;
            }
            let at = ts.pre_translate(x0, base + 20.0 * (1.0 - p));
            pm.fill_path(g, &solid(c(110.0 * p, 0, 0, 0)), FillRule::Winding, at.pre_translate(3.0, 4.0), None);
            let paint = lin(0.0, -px * 0.75, 0.0, 0.0, &[(0.0, c(255.0 * p, 255, 232, 172)), (0.55, c(255.0 * p, 242, 196, 112)), (1.0, c(255.0 * p, 206, 136, 62))]);
            pm.fill_path(g, &paint, FillRule::Winding, at, None);
            let cyc = (t - 3.0).rem_euclid(6.0) / 1.3;
            if t > 3.0 && cyc < 1.0 {
                let sx = -60.0 + cyc * (big.width + 120.0);
                let sheen = lin(sx - 40.0, -px, sx + 40.0, 0.0, &[(0.0, c(0.0, 255, 255, 255)), (0.5, c(140.0 * p, 255, 252, 236)), (1.0, c(0.0, 255, 255, 255))]);
                pm.fill_path(g, &sheen, FillRule::Winding, at, None);
            }
        }
        let warn = !st.problem.is_empty() || (st.game && st.mem.nearly_full());
        let sub = self.fit(F::Ui, &home_line(st), 14.0, 740.0);
        let scol = if warn { c(235.0 * ta, 255, 140, 146) } else { c(200.0 * ta, 196, 192, 214) };
        draw_shape(pm, &sub, x0 + 2.0, base + 30.0, &solid(scol), ts);

        // ---- stats card (live while playing, else the last run)
        let ca = a * ease((t - 1.5) / 0.6);
        let (cx, cy, cw, chh) = (x0, 262.0 + 10.0 * (1.0 - ca), 740.0, 112.0);
        fill(pm, rrect(cx, cy, cw, chh, 8.0), &lin(0.0, cy, 0.0, cy + chh, &[(0.0, c(190.0 * ca, 24, 19, 42)), (1.0, c(200.0 * ca, 12, 10, 26))]), ts);
        stroke(pm, rrect(cx + 0.5, cy + 0.5, cw - 1.0, chh - 1.0, 8.0), 1.0, c(40.0 * ca, 255, 255, 255), ts);
        let mut blocks: Vec<(String, String, Option<Color>)> = Vec::new();
        if st.game && st.fps > 0.0 {
            blocks.push(("LIVE FPS".into(), format!("{:.1}", st.fps), Some(c(255.0, 70, 235, 140))));
            blocks.push(("MS A FRAME".into(), format!("{:.0}", st.ms), None));
            blocks.push(("DRAWS".into(), format!("{}", st.draws), None));
            blocks.push(("RAM".into(), format!("{:.1} GB", st.ram_gb), None));
        } else {
            let parts: Vec<&str> = st.last.split("   /   ").collect();
            let fps = parts.iter().find_map(|p| p.strip_prefix("AVG ").and_then(|v| v.split(' ').next())).unwrap_or("--");
            let dur = parts.first().filter(|p| p.ends_with('S')).copied().unwrap_or("--");
            let changed = st.last.contains("FILES CHANGED");
            let crashed = st.last.contains("CRASHED");
            let (res, col) = if st.last.is_empty() {
                ("--", None)
            } else if changed {
                ("FILES CHANGED", Some(c(255.0, 255, 86, 96)))
            } else if crashed {
                ("CRASHED", Some(c(255.0, 255, 86, 96)))
            } else {
                ("FINE", Some(c(255.0, 70, 235, 140)))
            };
            // the last run that reached the world (a short test run may not have)
            let world = st.history.iter().rev().find(|h| h.0 > 0.0).map(|h| format!("{:.1}", h.0));
            let _ = fps;
            blocks.push(("FPS IN THE WORLD".into(), world.unwrap_or_else(|| "--".into()), None));
            blocks.push(("LAST SESSION".into(), dur.to_string(), None));
            blocks.push(("HOW IT ENDED".into(), res.to_string(), col));
        }
        // recent runs chart on the right (not while playing)
        let chart_w = if st.game && st.fps > 0.0 { 0.0 } else { 236.0 };
        if chart_w > 0.0 {
            let gx = cx + cw - chart_w;
            line(pm, gx, cy + 24.0, gx, cy + chh - 24.0, 1.0, c(30.0 * ca, 255, 255, 255), ts);
            let lb = self.text.shape(F::Bold, "LAST 10 RUNS", 9.5, 2.2);
            draw_shape(pm, &lb, gx + 26.0, cy + 38.0, &solid(c(150.0 * ca, 196, 192, 214)), ts);
            let best = st.history.iter().map(|h| h.0).fold(0.0f32, f32::max);
            if best > 0.0 {
                let bs = self.text.shape(F::Bold, &format!("BEST {best:.1}"), 9.5, 1.6);
                draw_shape(pm, &bs, gx + chart_w - 26.0 - bs.width, cy + 38.0, &solid(cg(200.0 * ca, GOLD)), ts);
            }
            let (ax, aw, top, bot) = (gx + 26.0, chart_w - 52.0, cy + 50.0, cy + chh - 22.0);
            let slot = aw / 10.0;
            let scale = best.max(20.0);
            let n = st.history.len();
            for (k, (fps, crashed)) in st.history.iter().enumerate() {
                let i = 10 - n + k; // newest on the right
                let grow = ease(((t - 1.6) / 0.6 - k as f32 * 0.05).clamp(0.0, 1.0));
                let hgt = if *fps > 0.0 { ((fps / scale) * (bot - top)).max(4.0) } else { 3.0 } * grow;
                let col = if *crashed {
                    c(230.0 * ca, 255, 86, 96)
                } else if *fps <= 0.0 {
                    c(90.0 * ca, 196, 192, 214)
                } else if k + 1 == n {
                    cg(255.0 * ca, GOLD)
                } else {
                    cg(150.0 * ca, GOLD)
                };
                fill(pm, rrect(ax + slot * i as f32 + 2.0, bot - hgt, slot - 6.0, hgt, 2.0), &solid(col), ts);
            }
            if n == 0 {
                let ns = self.text.shape(F::Ui, "No runs yet", 12.0, 0.1);
                draw_shape(pm, &ns, ax, bot - 4.0, &solid(c(150.0 * ca, 196, 192, 214)), ts);
            }
            line(pm, ax, bot + 0.5, ax + aw, bot + 0.5, 1.0, c(40.0 * ca, 255, 255, 255), ts);
        }
        let bw = (cw - chart_w) / blocks.len() as f32;
        for (k, (label, value, dot)) in blocks.iter().enumerate() {
            let bx = cx + 28.0 + bw * k as f32;
            if k > 0 {
                line(pm, cx + bw * k as f32, cy + 24.0, cx + bw * k as f32, cy + chh - 24.0, 1.0, c(30.0 * ca, 255, 255, 255), ts);
            }
            let lb = self.text.shape(F::Bold, label, 9.5, 2.2);
            draw_shape(pm, &lb, bx, cy + 38.0, &solid(c(150.0 * ca, 196, 192, 214)), ts);
            let mut vx = bx;
            if let Some(d) = dot {
                let mut d = *d;
                d.apply_opacity(ca * if st.game { 0.55 + 0.45 * (t * 4.0).sin() } else { 1.0 });
                fill(pm, PathBuilder::from_circle(bx + 5.0, cy + 70.0, 4.5), &solid(d), ts);
                vx += 18.0;
            }
            // long values ("FILES CHANGED") get a smaller size so they stay inside their block
            let mut px = 30.0;
            let mut vs = self.text.shape(F::Heavy, value, px, 1.0);
            if vs.width > bw - 40.0 - (vx - bx) {
                px *= (bw - 40.0 - (vx - bx)) / vs.width;
                vs = self.text.shape(F::Heavy, value, px, 1.0);
            }
            draw_shape(pm, &vs, vx, cy + 82.0, &solid(c(245.0 * ca, 255, 255, 255)), ts);
        }

        // ---- PLAY
        // nothing starts while any build's game runs, or while this build is being updated or built
        let row_busy = row.is_some_and(|r| repo_busy(&r.state));
        let busy = st.pre || st.game || st.any_game || row_busy;
        let ready = st.ready && !busy;
        let pa = a * ease((t - 1.8) / 0.6);
        let (x, y, w, h) = (x0 - 24.0 * (1.0 - pa), 398.0, 330.0, 62.0);
        let hv = self.hover_amount("play", hover == Some("play") && ready);
        let target = if st.total > 0 { st.done as f32 / st.total as f32 } else { 0.0 };
        self.shown += (target - self.shown) * 0.05;
        if ready {
            let pulse = (t * 2.6).sin() * 0.5 + 0.5;
            for j in [3.0f32, 2.0, 1.0] {
                let g = j * (3.0 + 2.0 * pulse) + hv * 3.0;
                fill(pm, rrect(x - g, y - g, w + 2.0 * g, h + 2.0 * g, 3.0 + g), &solid(cg((14.0 + 10.0 * hv) * pa, GOLD)), ts);
            }
            fill(pm, rrect(x, y, w, h, 3.0), &lin(0.0, y, 0.0, y + h, &[(0.0, c(255.0 * pa, 255, (222.0 + 14.0 * hv) as u8, (150.0 + 40.0 * hv) as u8)), (1.0, c(255.0 * pa, 236, (168.0 + 30.0 * hv) as u8, 84))]), ts);
            let sx = x + ((t * 0.45).rem_euclid(1.6) - 0.3) * w;
            fill(pm, poly(&[(sx, y), (sx + 46.0, y), (sx + 26.0, y + h), (sx - 20.0, y + h)]).filter(|_| sx > x && sx + 46.0 < x + w), &solid(c(70.0 * pa, 255, 255, 255)), ts);
            fill(pm, poly(&[(x + 34.0, y + 20.0), (x + 34.0, y + 42.0), (x + 53.0, y + 31.0)]), &solid(cg(255.0 * pa, INK)), ts);
            let play = self.text.shape(F::Heavy, "PLAY", 36.0, 3.0);
            draw_shape(pm, &play, x + 70.0, y + 44.0, &solid(cg(255.0 * pa, INK)), ts);
            let ax = x + w - 42.0 + 8.0 * hv;
            let mut pb = PathBuilder::new();
            pb.move_to(ax, y + 22.0);
            pb.line_to(ax + 9.0, y + 31.0);
            pb.line_to(ax, y + 40.0);
            stroke(pm, pb.finish(), 2.4, cg(255.0 * pa, INK), ts);
        } else {
            fill(pm, rrect(x, y, w, h, 3.0), &solid(c(26.0 * pa, 255, 255, 255)), ts);
            if st.pre && st.total > 0 {
                fill(pm, rrect(x, y, (w * self.shown).max(6.0), h, 3.0), &lin(x, 0.0, x + w, 0.0, &[(0.0, cg(40.0 * pa, GOLD)), (1.0, cg(110.0 * pa, GOLD))]), ts);
            }
            stroke(pm, rrect(x + 0.5, y + 0.5, w - 1.0, h - 1.0, 3.0), 1.0, c(90.0 * pa, 255, 255, 255), ts);
            let label = if st.game || st.any_game {
                "GAME RUNNING"
            } else if st.pre {
                "PRELOADING"
            } else if let Some(r) = row.filter(|r| repo_busy(&r.state)) {
                if r.state == "UPDATING" { "UPDATING" } else if r.state == "CHECKING" { "CHECKING" } else { "BUILDING" }
            } else {
                "LOADING"
            };
            let lb = self.text.shape(F::Heavy, label, 26.0, 2.0);
            draw_shape(pm, &lb, x + 26.0, y + 40.0, &solid(c(240.0 * pa, 255, 255, 255)), ts);
            if st.pre && st.total > 0 {
                let pct = self.text.shape(F::Heavy, &format!("{}%", (self.shown * 100.0).floor() as u32), 26.0, 1.0);
                draw_shape(pm, &pct, x + w - 26.0 - pct.width, y + 40.0, &solid(cg(255.0 * pa, GOLD)), ts);
            } else if busy {
                let blink = (t * 4.0).sin() * 0.5 + 0.5;
                fill(pm, PathBuilder::from_circle(x + w - 36.0, y + 31.0, 5.0), &solid(c(255.0 * pa * (0.4 + 0.6 * blink), 70, 235, 140)), ts);
            }
        }
        self.hits.push(Hit { id: "play", x, y, w, h, on: ready });
        // page file too small for this RAM: the game can run out of memory and go black
        let mut ux = x0 + 350.0;
        // a game is open: close it from here (even a frozen one)
        if st.any_game {
            let armed = self.close_armed > t;
            self.button_danger(pm, ts, "close_game", ux, y + 8.0, 170.0, 46.0, if armed { "CLOSING..." } else { "CLOSE GAME" }, hover, pa);
            let note = if armed {
                "Closing it the way its X does".to_string()
            } else if st.last_save.is_empty() {
                "Progress since your last save is lost".to_string()
            } else {
                format!("Last save {}: later progress is lost", st.last_save.to_lowercase())
            };
            if !note.is_empty() {
                let ns = self.text.shape(F::Ui, &note, 12.0, 0.1);
                draw_shape(pm, &ns, ux + 184.0, y + 36.0, &solid(if armed { c(235.0 * pa, 255, 160, 166) } else { c(190.0 * pa, 196, 192, 214) }), ts);
            }
            ux += 450.0;
        }
        if st.mem.page_small() {
            let hp = self.hover_amount("pagefile", hover == Some("pagefile"));
            fill(pm, rrect(ux, y + 8.0, 250.0, 46.0, 6.0), &solid(c((34.0 + 30.0 * hp) * pa, 255, 86, 96)), ts);
            stroke(pm, rrect(ux + 0.5, y + 8.5, 249.0, 45.0, 6.0), 1.0, c(170.0 * pa, 255, 110, 120), ts);
            let l1 = self.text.shape(F::Bold, "PAGE FILE TOO SMALL", 11.5, 2.0);
            draw_shape(pm, &l1, ux + 18.0, y + 29.0, &solid(c(255.0 * pa, 255, 160, 166)), ts);
            let l2 = self.text.shape(F::Ui, &format!("{:.0} GB for {:.0} GB of RAM. Click to fix", st.mem.limit, st.mem.ram), 12.0, 0.1);
            draw_shape(pm, &l2, ux + 18.0, y + 46.0, &solid(c(210.0 * pa, 230, 220, 230)), ts);
            self.hits.push(Hit { id: "pagefile", x: ux, y: y + 8.0, w: 250.0, h: 46.0, on: true });
            ux += 262.0;
        }
        // a quiet tip next to PLAY: this build can preload and has not (click: preload; x: not now)
        let cp = st.caps.iter().find(|c| c.0 == ename).map(|c| c.1.clone());
        if let Some(cp) = cp.filter(|c| matches!(c.pre, "no" | "stale" | "failed") && !matches!(c.preload.as_str(), "none" | "auto" | "unknown") && !c.later && !busy) {
            let tw = 250.0;
            let hp = self.hover_amount("pre_tip", hover == Some("pre_tip"));
            fill(pm, rrect(ux, y + 8.0, tw, 46.0, 6.0), &solid(c((18.0 + 22.0 * hp) * pa, 255, 255, 255)), ts);
            stroke(pm, rrect(ux + 0.5, y + 8.5, tw - 1.0, 45.0, 6.0), 1.0, cg((90.0 + 110.0 * hp) * pa, GOLD), ts);
            let (t1, t2) = match cp.pre {
                "stale" => ("PRELOAD AGAIN", "It changed: preload for a smooth start"),
                "failed" => ("PRELOAD DIDN'T FINISH", "Click to try again"),
                _ => ("PRELOAD RECOMMENDED", "Loads quicker, much less stutter"),
            };
            let l1 = self.text.shape(F::Bold, t1, 11.0, 2.0);
            draw_shape(pm, &l1, ux + 16.0, y + 29.0, &solid(cg(255.0 * pa, GOLD)), ts);
            let l2 = self.text.shape(F::Ui, t2, 11.5, 0.1);
            draw_shape(pm, &l2, ux + 16.0, y + 46.0, &solid(c(200.0 * pa, 220, 216, 236)), ts);
            self.hits.push(Hit { id: "pre_tip", x: ux, y: y + 8.0, w: tw - 30.0, h: 46.0, on: true });
            // small x: not now
            let hx = self.hover_amount("pre_later", hover == Some("pre_later"));
            let (cx, cy) = (ux + tw - 16.0, y + 22.0);
            line(pm, cx - 4.0, cy - 4.0, cx + 4.0, cy + 4.0, 1.3, c((120.0 + 120.0 * hx) * pa, 255, 255, 255), ts);
            line(pm, cx + 4.0, cy - 4.0, cx - 4.0, cy + 4.0, 1.3, c((120.0 + 120.0 * hx) * pa, 255, 255, 255), ts);
            self.hits.push(Hit { id: "pre_later", x: cx - 12.0, y: cy - 12.0, w: 24.0, h: 24.0, on: true });
            ux += 262.0;
        }
        // update nudge next to PLAY when this build has updates waiting
        if let Some(r) = row.filter(|r| r.state == "NEW") {
            let uw = if ux > x0 + 400.0 { 128.0 } else { 250.0 };
            let hu = self.hover_amount("nav_builds_up", hover == Some("nav_builds_up"));
            fill(pm, rrect(ux, y + 8.0, uw, 46.0, 6.0), &solid(cg((30.0 + 30.0 * hu) * pa, GOLD)), ts);
            stroke(pm, rrect(ux + 0.5, y + 8.5, uw - 1.0, 45.0, 6.0), 1.0, cg(160.0 * pa, GOLD), ts);
            let (t1, t2) = if uw < 200.0 { (format!("{} UPDATE{}", r.count, if r.count == 1 { "" } else { "S" }), "Open BUILDS") } else { (format!("{} UPDATE{} READY", r.count, if r.count == 1 { "" } else { "S" }), "Open BUILDS to install it") };
            let l1 = self.text.shape(F::Bold, &t1, 11.5, 2.0);
            draw_shape(pm, &l1, ux + 18.0, y + 29.0, &solid(cg(255.0 * pa, GOLD)), ts);
            let l2 = self.text.shape(F::Ui, t2, 12.0, 0.1);
            draw_shape(pm, &l2, ux + 18.0, y + 46.0, &solid(c(200.0 * pa, 220, 216, 236)), ts);
            self.hits.push(Hit { id: "nav_builds_up", x: ux, y: y + 8.0, w: uw, h: 46.0, on: true });
        }

        let ba = a * ease((t - 2.0) / 0.6);
        // a build that preloads by itself at every PLAY (Leonida builds) or cannot preload: the button is off
        let can_pre = st.caps.iter().find(|c| c.0 == ename).is_none_or(|c| !matches!(c.1.pre, "auto" | "none"));
        self.button_ghost(pm, ts, "preload", x0, 476.0, 120.0, 34.0, "PRELOAD", !busy && can_pre, hover, ba);
        self.button_ghost(pm, ts, "runs", x0 + 130.0, 476.0, 120.0, 34.0, "OPEN LOG", true, hover, ba);
        self.button_ghost(pm, ts, "build", x0 + 260.0, 476.0, 120.0, 34.0, "REBUILD", !busy, hover, ba);
        self.button_ghost(pm, ts, "change_build", x0 + 390.0, 476.0, 170.0, 34.0, "CHANGE BUILD", true, hover, ba);

        // ---- status line
        let bb = a * ease((t - 2.1) / 0.7);
        let by = 536.0;
        line(pm, x0, by, x0 + 740.0, by, 1.0, c(40.0 * bb, 255, 255, 255), ts);
        if st.total > 0 {
            let pw = 740.0 * self.shown;
            line(pm, x0, by, x0 + pw, by, 2.0, cg(230.0 * bb, GOLD), ts);
        }
        let cols: Vec<(f32, &str, String, Option<Color>)> = vec![
            (0.0, "GAME", if st.game { "RUNNING".into() } else { "OFFLINE".into() }, Some(if st.game { c(255.0, 70, 235, 140) } else { c(255.0, 120, 116, 140) })),
            (150.0, "PRELOAD", if st.total > 0 { format!("{}%  {} / {}", (self.shown * 100.0).floor() as u32, st.done, st.total) } else if !st.pre_note.is_empty() { st.pre_note.clone() } else { "NOT RUN".into() }, if st.pre { Some(cg(255.0, GOLD)) } else { None }),
            (390.0, "PIPELINES", format!("{}", st.pipes), None),
            (540.0, "GAME FILES", "READ ONLY".into(), None),
        ];
        for (ox, label, value, dot) in cols {
            let cx = x0 + ox;
            let lb = self.text.shape(F::Bold, label, 9.5, 2.2);
            draw_shape(pm, &lb, cx, by + 22.0, &solid(c(150.0 * bb, 196, 192, 214)), ts);
            let mut vx = cx;
            if let Some(d) = dot {
                let mut d = d;
                d.apply_opacity(bb * if label == "GAME" && st.game || label == "PRELOAD" { 0.55 + 0.45 * (t * 4.0).sin() } else { 1.0 });
                fill(pm, PathBuilder::from_circle(cx + 4.0, by + 39.5, 3.5), &solid(d), ts);
                vx += 13.0;
            }
            let vs = self.text.shape(F::Bold, &value, 13.5, 0.8);
            draw_shape(pm, &vs, vx, by + 44.5, &solid(c(235.0 * bb, 255, 255, 255)), ts);
        }
    }

    #[allow(clippy::too_many_arguments)]
    fn ui(&mut self, pm: &mut Pixmap, t: f32, st: &Status, hover: Option<&'static str>, build: &str, ts: Transform, set: &mut SettingsUi) {
        // the scene is dimmed under the content so text reads well, more on BUILDS
        set.page_anim += (set.page as f32 - set.page_anim) * 0.16;
        let pg = set.page_anim.clamp(0.0, 1.0);
        let da = ease((t - 0.6) / 1.0);
        fill(pm, rect_path(0.0, 0.0, W, H), &lin(0.0, 0.0, W, 0.0, &[(0.0, c((150.0 + 40.0 * pg) * da, 8, 6, 18)), (0.55, c((70.0 + 90.0 * pg) * da, 8, 6, 18)), (1.0, c((10.0 + 120.0 * pg) * da, 8, 6, 18))]), ts);

        // ---- sidebar
        let a = ease((t - 0.5) / 0.8);
        let sw = 210.0;
        let ox = -sw * (1.0 - a);
        fill(pm, rect_path(ox, 0.0, sw, H), &lin(ox, 0.0, ox + sw, 0.0, &[(0.0, c(240.0, 9, 7, 20)), (1.0, c(225.0, 14, 11, 30))]), ts);
        line(pm, ox + sw, 0.0, ox + sw, H, 1.0, cg(70.0 * a, GOLD), ts);
        stroke(pm, rrect(ox + 26.5, 26.5, 34.0, 34.0, 4.0), 1.6, cg(230.0 * a, GOLD), ts);
        let mk = self.text.shape(F::Heavy, "MK", 18.0, 0.5);
        draw_shape(pm, &mk, ox + 43.5 - mk.width / 2.0, 50.5, &solid(cg(255.0 * a, GOLD)), ts);
        let name = self.text.shape(F::Bold, "PROJECT MK", 13.0, 2.6);
        draw_shape(pm, &name, ox + 72.0, 42.0, &solid(c(240.0 * a, 255, 255, 255)), ts);
        let tag = self.text.shape(F::Bold, &format!("LAUNCHER  {VERSION}"), 9.0, 3.0);
        draw_shape(pm, &tag, ox + 72.0, 57.0, &solid(c(150.0 * a, 196, 192, 214)), ts);

        let new_count = st.repos.iter().filter(|r| r.state == "NEW").count();
        let items: [(&'static str, &'static str, &str, u8); 4] = [("nav_home", "sel_home", "HOME", 0), ("nav_builds", "sel_builds", "BUILDS", 1), ("settings", "sel_settings", "SETTINGS", 2), ("patch", "sel_patch", "PATCH NOTES", 3)];
        for (k, (id, sel_id, label, kind)) in items.iter().enumerate() {
            let y = 112.0 + k as f32 * 48.0;
            let ka = a * ease(((t - 0.9) / 0.5 - k as f32 * 0.2).clamp(0.0, 1.0));
            let on = match kind { 2 => set.open, 3 => set.patch_open, _ => set.page == *kind && !set.open && !set.patch_open };
            let sel = self.hover_amount(*sel_id, on);
            let hv = self.hover_amount(*id, hover == Some(*id));
            fill(pm, rrect(ox + 14.0, y, sw - 28.0, 40.0, 5.0), &solid(c((16.0 * hv + 26.0 * sel) * ka, 255, 255, 255)), ts);
            fill(pm, rrect(ox + 14.0, y + 20.0 - 12.0 * sel, 3.0, 24.0 * sel, 1.5), &solid(cg(255.0 * ka * sel, GOLD)), ts);
            let k2 = sel.max(hv);
            let col = c((170.0 + 85.0 * k2) * ka, lerp(196.0, if sel > 0.5 { GOLD.0 as f32 } else { 255.0 }, k2) as u8, lerp(192.0, if sel > 0.5 { GOLD.1 as f32 } else { 255.0 }, k2) as u8, lerp(214.0, if sel > 0.5 { GOLD.2 as f32 } else { 255.0 }, k2) as u8);
            self.nav_icon(pm, *kind, ox + 32.0, y + 13.0, col, t * 0.6 * hv, ts);
            let lb = self.text.shape(F::Bold, label, 12.0, 2.4);
            draw_shape(pm, &lb, ox + 62.0, y + 25.0, &solid(col), ts);
            if *kind == 3 && st.launcher_new.is_some() {
                let nb = self.text.shape(F::Bold, "NEW", 9.0, 1.5);
                let bw = nb.width + 14.0;
                fill(pm, rrect(ox + sw - 32.0 - bw, y + 10.0, bw, 20.0, 10.0), &solid(cg(255.0 * ka, GOLD)), ts);
                draw_shape(pm, &nb, ox + sw - 32.0 - bw + 7.0, y + 24.0, &solid(cg(255.0 * ka, INK)), ts);
            }
            if *kind == 1 && new_count > 0 {
                let blink = 0.75 + 0.25 * (t * 3.0).sin();
                let nb = self.text.shape(F::Bold, &format!("{new_count}"), 10.5, 0.5);
                let bw = (nb.width + 14.0).max(22.0);
                fill(pm, rrect(ox + sw - 32.0 - bw, y + 10.0, bw, 20.0, 10.0), &solid(cg(255.0 * ka * blink, GOLD)), ts);
                draw_shape(pm, &nb, ox + sw - 32.0 - bw + (bw - nb.width) / 2.0, y + 24.0, &solid(cg(255.0 * ka, INK)), ts);
            }
            self.hits.push(Hit { id: *id, x: ox + 14.0, y, w: sw - 28.0, h: 40.0, on: true });
        }
        // a newer launcher on GitHub: one click updates it
        if let Some(tag) = &st.launcher_new {
            let (cx, cy, cw) = (ox + 14.0, 320.0, sw - 28.0);
            let blink = 0.8 + 0.2 * (t * 2.5).sin();
            fill(pm, rrect(cx, cy, cw, 92.0, 5.0), &solid(c(20.0 * a, 255, 255, 255)), ts);
            stroke(pm, rrect(cx + 0.5, cy + 0.5, cw - 1.0, 91.0, 5.0), 1.0, cg(150.0 * a * blink, GOLD), ts);
            let l1 = self.text.shape(F::Bold, "NEW LAUNCHER", 9.5, 2.4);
            draw_shape(pm, &l1, cx + 14.0, cy + 22.0, &solid(cg(230.0 * a, GOLD)), ts);
            let l2 = self.text.shape(F::Ui, &format!("{} is out", tag.trim_start_matches(['v', 'V'])), 12.5, 0.2);
            draw_shape(pm, &l2, cx + 14.0, cy + 40.0, &solid(c(220.0 * a, 230, 226, 244)), ts);
            self.button_gold(pm, ts, "self_update", cx + 12.0, cy + 50.0, cw - 24.0, 30.0, "UPDATE", !st.any_game, hover, a);
        }
        // drives found on this PC, at the bottom of the sidebar
        let nd = st.drives.len().min(4);
        let mut dy = H - 26.0 - 50.0 * nd as f32;
        let dl = self.text.shape(F::Bold, "DRIVES", 9.0, 2.6);
        draw_shape(pm, &dl, ox + 28.0, dy - 14.0, &solid(c(110.0 * a, 196, 192, 214)), ts);
        for (letter, free, total, tg) in st.drives.iter().take(nd) {
            let label = if tg.is_empty() { format!("{letter}:") } else { format!("{letter}:   {tg}") };
            let lb = self.text.shape(F::Bold, &label, 9.5, 2.0);
            draw_shape(pm, &lb, ox + 28.0, dy + 12.0, &solid(c(170.0 * a, 196, 192, 214)), ts);
            let vs = self.text.shape(F::Bold, &format!("{free:.0} GB FREE"), 12.5, 0.8);
            draw_shape(pm, &vs, ox + 28.0, dy + 30.0, &solid(c(235.0 * a, 255, 255, 255)), ts);
            let used = (1.0 - free / total.max(1.0)).clamp(0.0, 1.0) as f32;
            let bw = sw - 56.0;
            fill(pm, rrect(ox + 28.0, dy + 37.0, bw, 3.0, 1.5), &solid(c(45.0 * a, 255, 255, 255)), ts);
            let col = if used > 0.92 { c(255.0 * a, 255, 86, 96) } else { cg(230.0 * a, GOLD) };
            fill(pm, rrect(ox + 28.0, dy + 37.0, bw * used * ease((t - 1.5) / 1.2), 3.0, 1.5), &solid(col), ts);
            dy += 50.0;
        }

        // ---- window buttons
        for (id, x) in [("min", W - 100.0), ("close", W - 56.0)] {
            let hv = self.hover_amount(id, hover == Some(id));
            if hv > 0.02 {
                let col = if id == "close" { c(220.0 * hv, 232, 17, 35) } else { c(50.0 * hv, 255, 255, 255) };
                fill(pm, rrect(x, 16.0, 40.0, 30.0, 4.0), &solid(col), ts);
            }
            let (mx, my) = (x + 20.0, 31.0);
            if id == "close" {
                line(pm, mx - 5.0, my - 5.0, mx + 5.0, my + 5.0, 1.5, c(230.0 * a, 255, 255, 255), ts);
                line(pm, mx + 5.0, my - 5.0, mx - 5.0, my + 5.0, 1.5, c(230.0 * a, 255, 255, 255), ts);
            } else {
                line(pm, mx - 6.0, my, mx + 6.0, my, 1.5, c(230.0 * a, 255, 255, 255), ts);
            }
            self.hits.push(Hit { id, x, y: 16.0, w: 40.0, h: 30.0, on: true });
        }

        // ---- pages: HOME and BUILDS cross-fade and slide; only the one in front takes clicks
        let n0 = self.hits.len();
        if pg < 0.99 {
            self.home_page(pm, t, st, hover, build, ts, 1.0 - pg, -50.0 * pg);
            if set.page != 0 {
                self.hits.truncate(n0);
            }
        }
        let n1 = self.hits.len();
        if pg > 0.01 {
            self.builds_page(pm, t, st, hover, ts, pg, 50.0 * (1.0 - pg), set.onedrive);
            if set.page != 1 {
                self.hits.truncate(n1);
            }
        }

        self.drawer(pm, hover, set, ts);
        self.news_drawer(pm, st, hover, set, ts);
        self.patch_drawer(pm, st, hover, set, ts);
        self.manage_drawer(pm, t, st, hover, set, ts);
        self.add_drawer(pm, t, st, hover, set, ts);
        if set.install_mode {
            self.install_gate(pm, t, hover, set, ts);
        } else if set.need_game {
            self.game_gate(pm, t, hover, ts);
        }

        // ---- toast
        let age = t - self.toast_t;
        if age < 3.0 && !self.toast.is_empty() {
            let k = if age < 0.25 { age / 0.25 } else if age > 2.4 { (3.0 - age) / 0.6 } else { 1.0 };
            let msg = self.toast.clone();
            let sh = self.text.shape(F::Bold, &msg, 13.0, 1.6);
            let tw = (sh.width + 48.0).clamp(320.0, W - 120.0);
            let (tx, ty) = ((W - tw) / 2.0, 66.0 - 10.0 * (1.0 - k));
            fill(pm, rrect(tx, ty, tw, 36.0, 3.0), &solid(cg(240.0 * k, GOLD)), ts);
            draw_shape(pm, &sh, tx + (tw - sh.width) / 2.0, ty + 23.0, &solid(cg(255.0 * k, INK)), ts);
        }
    }
}

// ---------------------------------------------------------------- icon
fn make_icon(n: u32, text: &mut Text) -> Pixmap {
    let mut pm = Pixmap::new(n, n).unwrap();
    let k = n as f32 / 256.0;
    let ts = Transform::from_scale(k, k);
    fill(&mut pm, rrect(0.0, 0.0, 256.0, 256.0, 46.0), &lin(0.0, 0.0, 0.0, 256.0, &[(0.0, c(255.0, 12, 12, 30)), (0.62, c(255.0, 120, 38, 92)), (1.0, c(255.0, 240, 120, 90))]), ts);
    let disc: Vec<(f32, f32)> = (0..64).map(|i| {
        let a = i as f32 / 64.0 * std::f32::consts::TAU;
        (128.0 + a.cos() * 70.0, (196.0 + a.sin() * 70.0).min(200.0))
    }).collect();
    fill(&mut pm, poly(&disc), &lin(0.0, 126.0, 0.0, 200.0, &[(0.0, c(255.0, 255, 246, 220)), (1.0, c(255.0, 255, 150, 92))]), ts);
    fill(&mut pm, rrect(0.0, 200.0, 256.0, 56.0, 0.0).and_then(|_| {
        let mut pb = PathBuilder::new();
        pb.move_to(0.0, 200.0);
        pb.line_to(256.0, 200.0);
        pb.line_to(256.0, 210.0);
        pb.cubic_to(256.0, 235.0, 235.0, 256.0, 210.0, 256.0);
        pb.line_to(46.0, 256.0);
        pb.cubic_to(21.0, 256.0, 0.0, 235.0, 0.0, 210.0);
        pb.close();
        pb.finish()
    }), &solid(c(255.0, 14, 8, 26)), ts);
    let mk = text.shape(F::Heavy, "MK", 150.0, 2.0);
    draw_shape(&mut pm, &mk, 128.0 - mk.width / 2.0, 160.0, &solid(c(120.0, 0, 0, 0)), ts.pre_translate(4.0, 5.0));
    draw_shape(&mut pm, &mk, 128.0 - mk.width / 2.0, 160.0, &lin(0.0, -110.0, 0.0, 0.0, &[(0.0, c(255.0, 255, 236, 184)), (1.0, c(255.0, 220, 150, 70))]), ts);
    pm
}
fn write_ico(pm: &Pixmap, path: &FsPath) -> std::io::Result<()> {
    let png = pm.encode_png().map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e.to_string()))?;
    let mut b = Vec::new();
    b.extend_from_slice(&[0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0]);
    b.extend_from_slice(&(png.len() as u32).to_le_bytes());
    b.extend_from_slice(&22u32.to_le_bytes());
    b.extend_from_slice(&png);
    std::fs::write(path, b)
}
fn window_icon(text: &mut Text) -> Option<Icon> {
    let pm = make_icon(64, text);
    let mut rgba = Vec::with_capacity(64 * 64 * 4);
    for p in pm.pixels() {
        let c = p.demultiply();
        rgba.extend_from_slice(&[c.red(), c.green(), c.blue(), c.alpha()]);
    }
    Icon::from_rgba(rgba, 64, 64).ok()
}

// ---------------------------------------------------------------- Windows bits
// ---------------------------------------------------------------- install (like any Windows app)
/// Its entry in Windows' Apps list (per user, so no admin is needed).
const UNINSTALL_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\ProjectMKLauncher";
const EXE_NAME: &str = "Project MK Launcher.exe";
fn reg_get(name: &str) -> Option<String> {
    use windows_sys::Win32::System::Registry::{RegGetValueW, HKEY_CURRENT_USER, RRF_RT_REG_SZ};
    let mut buf = [0u16; 1024];
    let mut len = (buf.len() * 2) as u32;
    let r = unsafe { RegGetValueW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr(), wide(name).as_ptr(), RRF_RT_REG_SZ, std::ptr::null_mut(), buf.as_mut_ptr() as *mut c_void, &mut len) };
    (r == 0).then(|| String::from_utf16_lossy(&buf[..(len as usize / 2).saturating_sub(1)])).filter(|s| !s.is_empty())
}
/// The installed launcher's folder, if one is installed and its exe is still there.
fn installed_dir() -> Option<PathBuf> {
    reg_get("InstallLocation").map(PathBuf::from).filter(|d| d.join(EXE_NAME).is_file())
}
fn same_dir(a: &FsPath, b: &FsPath) -> bool {
    let n = |p: &FsPath| std::fs::canonicalize(p).unwrap_or_else(|_| p.to_path_buf()).to_string_lossy().trim_end_matches('\\').to_lowercase();
    n(a) == n(b)
}
/// Writes the Apps-list entry (name, version, icon, uninstall command, size).
fn register_install(dir: &FsPath) {
    use windows_sys::Win32::System::Registry::{RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_WRITE, REG_DWORD, REG_OPTION_NON_VOLATILE, REG_SZ};
    let exe = dir.join(EXE_NAME);
    let ico = dir.join("project-mk.ico");
    let mut hk: HKEY = std::ptr::null_mut();
    unsafe {
        if RegCreateKeyExW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr(), 0, std::ptr::null(), REG_OPTION_NON_VOLATILE, KEY_WRITE, std::ptr::null(), &mut hk, std::ptr::null_mut()) != 0 {
            return;
        }
        let sz = |name: &str, v: &str| {
            let w = wide(v);
            RegSetValueExW(hk, wide(name).as_ptr(), 0, REG_SZ, w.as_ptr() as *const u8, (w.len() * 2) as u32);
        };
        let dw = |name: &str, v: u32| {
            RegSetValueExW(hk, wide(name).as_ptr(), 0, REG_DWORD, &v as *const u32 as *const u8, 4);
        };
        sz("DisplayName", "Project MK Launcher");
        sz("DisplayVersion", VERSION);
        sz("Publisher", "Project MK");
        sz("InstallLocation", &dir.to_string_lossy());
        sz("DisplayIcon", &if ico.exists() { ico.to_string_lossy().into_owned() } else { exe.to_string_lossy().into_owned() });
        sz("UninstallString", &format!("\"{}\" --uninstall", exe.to_string_lossy()));
        sz("URLInfoAbout", "https://github.com/MKonline08/project-mk-launcher");
        dw("NoModify", 1);
        dw("NoRepair", 1);
        dw("EstimatedSize", (std::fs::metadata(&exe).map(|m| m.len()).unwrap_or(0) / 1024) as u32);
        RegCloseKey(hk);
    }
}
/// A PowerShell command run hidden, waited for (shortcuts, uninstall clean-up).
fn ps_hidden(cmd: &str) -> bool {
    use std::os::windows::process::CommandExt;
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", cmd])
        .creation_flags(0x0800_0000)
        .status()
        .is_ok_and(|s| s.success())
}
fn ps_quote(s: &str) -> String {
    format!("'{}'", s.replace('\'', "''"))
}
/// Start menu and desktop shortcuts to the installed launcher, with its icon.
fn make_shortcuts(dir: &FsPath) -> bool {
    let exe = ps_quote(&dir.join(EXE_NAME).to_string_lossy());
    let ico = ps_quote(&dir.join("project-mk.ico").to_string_lossy());
    let wd = ps_quote(&dir.to_string_lossy());
    ps_hidden(&format!(
        "$w = New-Object -ComObject WScript.Shell; foreach ($p in [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop')) {{ $s = $w.CreateShortcut((Join-Path $p 'Project MK Launcher.lnk')); $s.TargetPath = {exe}; $s.WorkingDirectory = {wd}; $s.IconLocation = {ico}; $s.Description = 'Project MK Launcher'; $s.Save() }}"
    ))
}
/// Installs into `dir`: the exe, its icon, shortcuts and the Apps-list entry. Builds, saves and
/// the work folder are made there when the installed launcher runs.
fn install_to(dir: &FsPath, text: &mut Text) -> Result<PathBuf, String> {
    std::fs::create_dir_all(dir).map_err(|e| format!("COULD NOT MAKE THAT FOLDER ({})", e.kind()))?;
    let dest = dir.join(EXE_NAME);
    let me = std::env::current_exe().map_err(|_| "COULD NOT FIND THIS EXE".to_string())?;
    if !same_dir(&me, &dest) {
        // an older launcher still open (in the tray) would keep its exe locked and stay in front: close it
        ps_hidden(&format!(
            "Get-Process -Name 'Project MK Launcher', 'Project-MK-Launcher', 'project-mk-launcher' -ErrorAction SilentlyContinue | Where-Object Id -ne {} | Stop-Process -Force; Start-Sleep -Milliseconds 600",
            std::process::id()
        ));
        let mut tries = 0;
        while let Err(e) = std::fs::copy(&me, &dest) {
            tries += 1;
            if tries >= 10 {
                return Err(format!("COULD NOT COPY THE LAUNCHER ({})", e.kind()));
            }
            std::thread::sleep(Duration::from_millis(300));
        }
    }
    let _ = write_ico(&make_icon(256, text), &dir.join("project-mk.ico"));
    register_install(dir);
    make_shortcuts(dir);
    Ok(dest)
}
/// Where to suggest installing: the fixed drive with the most free space (C: only when it is
/// the only one with room), in a "Project MK" folder.
fn default_install_dir() -> PathBuf {
    use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, GetLogicalDrives};
    let mask = unsafe { GetLogicalDrives() };
    let mut best: Option<(char, f64)> = None;
    for l in (0..26u8).filter(|i| mask & (1 << i) != 0).map(|i| (b'A' + i) as char) {
        if unsafe { GetDriveTypeW(wide(&format!("{l}:\\")).as_ptr()) } != 3 {
            continue;
        }
        let free = disk(&format!("{l}:\\")).0;
        let score = if l == 'C' { free - 40.0 } else { free };
        if best.is_none_or(|b| score > b.1) {
            best = Some((l, score));
        }
    }
    PathBuf::from(format!("{}:\\Project MK", best.map(|b| b.0).unwrap_or('C')))
}
/// `--uninstall` (Windows' Apps list): removes the launcher, its shortcuts and its entry. Builds,
/// saves and backups stay in the folder (they can be 10 GB a build and are yours to delete).
fn uninstall(quiet: bool) {
    use windows_sys::Win32::System::Registry::{RegDeleteTreeW, HKEY_CURRENT_USER};
    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, IDYES, MB_ICONINFORMATION, MB_ICONQUESTION, MB_OK, MB_TOPMOST, MB_YESNO};
    let dir = reg_get("InstallLocation").map(PathBuf::from).or_else(|| std::env::current_exe().ok().and_then(|e| e.parent().map(|p| p.to_path_buf()))).unwrap_or_default();
    let ask = format!("Remove Project MK Launcher?\n\nYour builds, saves and backups stay in:\n{}\n\nDelete that folder yourself if you want them gone too.", dir.display());
    if !quiet && unsafe { MessageBoxW(std::ptr::null_mut(), wide(&ask).as_ptr(), wide("Uninstall Project MK Launcher").as_ptr(), MB_YESNO | MB_ICONQUESTION | MB_TOPMOST) } != IDYES {
        return;
    }
    unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, wide(UNINSTALL_KEY).as_ptr()) };
    let _ = std::fs::remove_file(home_file());
    let exe = dir.join(EXE_NAME);
    // close any other running launcher, then (after this one ends) delete the exe and the shortcuts
    let cmd = format!(
        "Get-Process -Name 'Project MK Launcher' -ErrorAction SilentlyContinue | Where-Object {{ $_.Id -ne {pid} -and $_.Path -eq {exe} }} | Stop-Process -Force; foreach ($p in [Environment]::GetFolderPath('Programs'), [Environment]::GetFolderPath('Desktop')) {{ Remove-Item -LiteralPath (Join-Path $p 'Project MK Launcher.lnk') -Force -ErrorAction SilentlyContinue }}; Wait-Process -Id {pid} -Timeout 20 -ErrorAction SilentlyContinue; foreach ($f in {exe}, ({exe} + '.old'), {ico}) {{ Remove-Item -LiteralPath $f -Force -ErrorAction SilentlyContinue }}",
        pid = std::process::id(),
        exe = ps_quote(&exe.to_string_lossy()),
        ico = ps_quote(&dir.join("project-mk.ico").to_string_lossy()),
    );
    {
        use std::os::windows::process::CommandExt;
        let _ = std::process::Command::new("powershell").args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-Command", &cmd]).creation_flags(0x0800_0000).spawn();
    }
    if quiet {
        return;
    }
    let done = format!("Project MK Launcher was removed.\n\nYour builds and saves are still in:\n{}", dir.display());
    unsafe { MessageBoxW(std::ptr::null_mut(), wide(&done).as_ptr(), wide("Project MK Launcher").as_ptr(), MB_OK | MB_ICONINFORMATION | MB_TOPMOST) };
}
/// Waits (up to 10 s) for the process that started this one to end, so the two never overlap.
fn wait_for_pid(pid: u32) {
    use windows_sys::Win32::Foundation::CloseHandle;
    use windows_sys::Win32::System::Threading::{OpenProcess, WaitForSingleObject, PROCESS_SYNCHRONIZE};
    unsafe {
        let h = OpenProcess(PROCESS_SYNCHRONIZE, 0, pid);
        if !h.is_null() {
            WaitForSingleObject(h, 10_000);
            CloseHandle(h);
        }
    }
}

fn single_instance() -> bool {
    use windows_sys::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS};
    use windows_sys::Win32::System::Threading::CreateMutexW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, SetForegroundWindow, ShowWindow, SW_RESTORE};
    unsafe {
        let _h = CreateMutexW(std::ptr::null(), 1, wide("Local\\ProjectMKLauncher").as_ptr());
        if GetLastError() == ERROR_ALREADY_EXISTS {
            // the running one may be hidden in the tray: ask it to come back
            let tw = FindWindowW(wide(TRAY_CLASS).as_ptr(), std::ptr::null());
            if !tw.is_null() {
                PostMessageW(tw, WM_SHOW_ME, 0, 0);
                return false;
            }
            let hw = FindWindowW(std::ptr::null(), wide(TITLE).as_ptr());
            if !hw.is_null() {
                ShowWindow(hw, SW_RESTORE);
                SetForegroundWindow(hw);
            }
            return false;
        }
    }
    true
}
fn round_corners(window: &Window) {
    use winit::raw_window_handle::{HasWindowHandle, RawWindowHandle};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    if let Ok(h) = window.window_handle() {
        if let RawWindowHandle::Win32(w) = h.as_raw() {
            let pref: u32 = 2; // DWMWCP_ROUND
            unsafe {
                DwmSetWindowAttribute(w.hwnd.get() as *mut c_void, 33, &pref as *const u32 as *const c_void, 4);
            }
        }
    }
}
/// The launcher's folder (work, Repos, backups): the one the exe is in (or above it, with a work
/// folder), unless that has no builds and the folder last used with builds still has them: a copy of
/// the exe run from Downloads or the Desktop then still finds them. Second: whether it moved like that.
fn find_root() -> (PathBuf, bool) {
    let mut here = PathBuf::from(".");
    if let Ok(exe) = std::env::current_exe() {
        here = exe.ancestors().find(|d| d.join("work").join("mk-repos.ps1").exists()).or_else(|| exe.parent()).map(|d| d.to_path_buf()).unwrap_or(here);
    }
    // screenshots (--snapshot) show only the folder the exe is in: a clean test copy stays clean even
    // while another launcher on this PC writes down where its builds are
    let snapshot = std::env::args().any(|a| a == "--snapshot");
    if !has_builds(&here) && !snapshot {
        let home = std::fs::read_to_string(home_file()).ok().map(|s| PathBuf::from(s.trim().trim_start_matches('\u{feff}').trim()));
        if let Some(home) = home.filter(|h| !h.as_os_str().is_empty() && *h != here && has_builds(h)) {
            return (home, true);
        }
    }
    (here, false)
}
/// Runs a work\ script. `hidden`: no console window at all (PLAY: the game's own
/// window is what the player sees). Otherwise a console that closes when the script
/// ends (no -NoExit, so no window is left behind).
fn run_script(work: &FsPath, file: &str, args: &[&str], hidden: bool) -> Option<std::process::Child> {
    use std::os::windows::process::CommandExt;
    const CREATE_NEW_CONSOLE: u32 = 0x0000_0010;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let script = work.join(file);
    if !script.exists() {
        return None;
    }
    std::process::Command::new("powershell")
        .args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"])
        .arg(script)
        .args(args)
        .current_dir(work)
        .creation_flags(if hidden { CREATE_NO_WINDOW } else { CREATE_NEW_CONSOLE })
        .spawn()
        .ok()
}
fn build_tag(work: &FsPath, e: &Engine) -> String {
    std::fs::read_to_string(work.join(e.git_head))
        .ok()
        .map(|s| s.trim().rsplit('/').next().unwrap_or("").to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "local".into())
}

// ---------------------------------------------------------------- scripts carried in the exe
/// The scripts the launcher runs, built into the exe so the exe alone is a full install.
const EMBEDDED: [(&str, &[u8]); 4] = [
    ("mk-repos.ps1", include_bytes!("../embed/mk-repos.ps1")),
    ("launch-vibr.ps1", include_bytes!("../embed/launch-vibr.ps1")),
    ("launch-victorynvidia.ps1", include_bytes!("../embed/launch-victorynvidia.ps1")),
    ("launch-leonida.ps1", include_bytes!("../embed/launch-leonida.ps1")),
];
fn fnv(b: &[u8]) -> u64 {
    b.iter().fold(0xcbf2_9ce4_8422_2325u64, |h, x| (h ^ *x as u64).wrapping_mul(0x0100_0000_01b3))
}
/// Writes the scripts into <root>\work when they are missing (a fresh download), and updates the
/// ones this exe wrote before. One changed by hand, or never written by the exe, is left alone.
/// What was written is kept in work\launcher-scripts.txt (name|hash).
fn unpack_scripts(work: &FsPath) {
    let _ = std::fs::create_dir_all(work);
    let rec_path = work.join("launcher-scripts.txt");
    let mut rec: HashMap<String, u64> = std::fs::read_to_string(&rec_path)
        .unwrap_or_default()
        .lines()
        .filter_map(|l| l.split_once('|').and_then(|(n, h)| u64::from_str_radix(h.trim(), 16).ok().map(|h| (n.trim().to_string(), h))))
        .collect();
    let mut wrote = false;
    for (name, bytes) in EMBEDDED {
        let path = work.join(name);
        let want = fnv(bytes);
        let write = match std::fs::read(&path) {
            Err(_) => true,
            Ok(now) => {
                let h = fnv(&now);
                h != want && rec.get(name) == Some(&h)
            }
        };
        if write && std::fs::write(&path, bytes).is_ok() {
            rec.insert(name.to_string(), want);
            wrote = true;
        }
    }
    if wrote {
        let mut lines: Vec<String> = rec.iter().map(|(n, h)| format!("{n}|{h:016x}")).collect();
        lines.sort();
        let _ = std::fs::write(&rec_path, lines.join("\n") + "\n");
    }
}

/// What building a build needs that this PC lacks: "GIT", "RUST", "VISUAL STUDIO BUILD TOOLS".
/// Looks where the installers put them, since the PATH this launcher started with is older.
fn missing_tools(work: &FsPath) -> Vec<&'static str> {
    let env = |k: &str| std::env::var_os(k).map(PathBuf::from);
    let dirs: Vec<PathBuf> = std::env::var_os("PATH").map(|p| std::env::split_paths(&p).collect()).unwrap_or_default();
    let on_path = |exe: &str| dirs.iter().any(|d| d.join(exe).is_file());
    let pf: Vec<PathBuf> = ["ProgramFiles", "ProgramFiles(x86)"].iter().filter_map(|k| env(k)).collect();
    let mut miss = Vec::new();
    if !on_path("git.exe") && !pf.iter().any(|p| p.join("Git").join("cmd").join("git.exe").is_file()) {
        miss.push("GIT");
    }
    let cargo_home = env("USERPROFILE").map(|h| h.join(".cargo").join("bin").join("cargo.exe"));
    if !work.join("victory-env").join("cargo").join("bin").join("cargo.exe").is_file() && !on_path("cargo.exe") && !cargo_home.is_some_and(|c| c.is_file()) {
        miss.push("RUST");
    }
    // ...\Microsoft Visual Studio\<year>\<edition>\VC\Tools\MSVC
    let has_vc = pf.iter().any(|p| {
        std::fs::read_dir(p.join("Microsoft Visual Studio")).into_iter().flatten().flatten().any(|year| {
            std::fs::read_dir(year.path()).into_iter().flatten().flatten().any(|ed| ed.path().join("VC").join("Tools").join("MSVC").is_dir())
        })
    });
    if !work.join("toolchain").join("msvc").is_dir() && !has_vc {
        miss.push("VISUAL STUDIO BUILD TOOLS");
    }
    miss
}

// ---------------------------------------------------------------- launcher prefs (this PC)
/// What the launcher itself does, kept per PC in %LOCALAPPDATA%\ProjectMK\launcher-settings.txt.
#[derive(Clone, Copy, PartialEq, Debug)]
struct LauncherPrefs {
    /// The X button hides the launcher in the tray (hidden icons) instead of quitting.
    close_to_tray: bool,
    /// PLAY hides the launcher until the game closes.
    hide_playing: bool,
    /// The "still running in the tray" note has been shown once.
    told: bool,
    /// Run folders kept per build (older ones are deleted); 0 keeps them all.
    keep_runs: u32,
}
impl Default for LauncherPrefs {
    fn default() -> Self {
        LauncherPrefs { close_to_tray: true, hide_playing: true, told: false, keep_runs: 10 }
    }
}
fn prefs_file() -> PathBuf {
    PathBuf::from(std::env::var("LOCALAPPDATA").unwrap_or_default()).join("ProjectMK").join("launcher-settings.txt")
}
fn parse_prefs(text: &str) -> LauncherPrefs {
    let mut p = LauncherPrefs::default();
    for l in text.lines() {
        let Some((k, v)) = l.trim().trim_start_matches('\u{feff}').split_once('=') else { continue };
        let on = v.trim() == "1";
        match k.trim() {
            "close_to_tray" => p.close_to_tray = on,
            "hide_while_playing" => p.hide_playing = on,
            "tray_told" => p.told = on,
            "keep_runs" => p.keep_runs = v.trim().parse().unwrap_or(10),
            _ => {}
        }
    }
    p
}
fn load_prefs() -> LauncherPrefs {
    parse_prefs(&std::fs::read_to_string(prefs_file()).unwrap_or_default())
}
fn save_prefs(p: &LauncherPrefs) -> std::io::Result<()> {
    let path = prefs_file();
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    let b = |v: bool| if v { 1 } else { 0 };
    std::fs::write(&path, format!("close_to_tray={}\nhide_while_playing={}\ntray_told={}\nkeep_runs={}\n", b(p.close_to_tray), b(p.hide_playing), b(p.told), p.keep_runs))
}

// ---------------------------------------------------------------- tray (hidden icons)
const TRAY_CLASS: &str = "ProjectMKTray";
const WM_TRAY: u32 = 0x8000 + 1; // WM_APP + 1: the icon was clicked
const WM_SHOW_ME: u32 = 0x8000 + 2; // WM_APP + 2: a second start asks this one to show itself
/// What the tray asked for, read by the app: 1 show, 2 quit, 4 add the icon again (Explorer restarted).
static TRAY_ASK: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
static TASKBAR_CREATED: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);
/// Wakes the event loop when the tray asks for something (it may be sleeping while hidden).
static WAKE: std::sync::OnceLock<Mutex<winit::event_loop::EventLoopProxy<()>>> = std::sync::OnceLock::new();
/// 0 shown, 1 hidden until a game closes, 2 hidden in the tray: the status thread looks less often.
static HIDDEN: std::sync::atomic::AtomicU8 = std::sync::atomic::AtomicU8::new(0);

fn tray_ask(bits: u32) {
    TRAY_ASK.fetch_or(bits, Ordering::Relaxed);
    if let Some(p) = WAKE.get() {
        if let Ok(p) = p.lock() {
            let _ = p.send_event(());
        }
    }
}

unsafe extern "system" fn tray_proc(h: *mut c_void, m: u32, w: usize, l: isize) -> isize {
    use windows_sys::Win32::Foundation::POINT;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    if m == WM_TRAY {
        match (l & 0xFFFF) as u32 {
            WM_LBUTTONUP | WM_LBUTTONDBLCLK => tray_ask(1),
            WM_RBUTTONUP | WM_CONTEXTMENU => {
                let menu = CreatePopupMenu();
                AppendMenuW(menu, MF_STRING, 1, wide("Open Project MK").as_ptr());
                if GAME_ON.load(Ordering::Relaxed) {
                    AppendMenuW(menu, MF_STRING, 3, wide("Close the game\tCtrl+Shift+F12").as_ptr());
                }
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(menu, MF_STRING, 2, wide("Quit").as_ptr());
                let mut pt = POINT { x: 0, y: 0 };
                GetCursorPos(&mut pt);
                // the menu closes when you click elsewhere only if this window is in front
                SetForegroundWindow(h);
                let cmd = TrackPopupMenu(menu, TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, 0, h, std::ptr::null());
                PostMessageW(h, WM_NULL, 0, 0);
                DestroyMenu(menu);
                match cmd {
                    1 => tray_ask(1),
                    2 => tray_ask(2),
                    3 => {
                        let ago = LAST_SAVE.lock().map(|s| s.to_lowercase()).unwrap_or_default();
                        let msg = if ago.is_empty() { "Close the game?\n\nProgress since your last save will be lost.".to_string() } else { format!("Close the game?\n\nProgress since your last save ({ago}) will be lost.") };
                        if MessageBoxW(h, wide(&msg).as_ptr(), wide("Project MK").as_ptr(), MB_YESNO | MB_ICONWARNING | MB_TOPMOST | MB_SETFOREGROUND) == IDYES {
                            close_game(false);
                            tray_ask(1);
                        }
                    }
                    _ => {}
                }
            }
            _ => {}
        }
        return 0;
    }
    if m == WM_SHOW_ME {
        tray_ask(1);
        return 0;
    }
    // Ctrl+Shift+F12: close the game even when its window is frozen over everything (no question:
    // a frozen game cannot show one, and the keys are hard to press by accident)
    if m == WM_HOTKEY {
        if w == 3 {
            // F8 (registered only while a game runs): the mouse panel
            tray_ask(16);
        } else if w == 2 {
            // Ctrl+Shift+F10: overlay on / off
            OVERLAY_HIDDEN.fetch_xor(true, Ordering::Relaxed);
            tray_ask(8);
        } else if GAME_ON.load(Ordering::Relaxed) {
            close_game(false);
            tray_ask(1);
        }
        return 0;
    }
    let tc = TASKBAR_CREATED.load(Ordering::Relaxed);
    if tc != 0 && m == tc {
        tray_ask(4);
        return 0;
    }
    DefWindowProcW(h, m, w, l)
}

// ---------------------------------------------------------------- overlay over the game
/// A small see-through window over the game's top-left corner: clicks go through it, it never takes the
/// focus, and it shows only while the game is in front. Drawn here, so it is the same on every build.
struct Overlay {
    hwnd: *mut c_void,
    shown: bool,
}
impl Overlay {
    fn new() -> Option<Overlay> {
        Overlay::make(false)
    }
    /// `panel`: the F8 menu's window instead, which takes clicks and keys (panel_proc).
    fn make(panel: bool) -> Option<Overlay> {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide(if panel { "ProjectMKPanel" } else { "ProjectMKOverlay" });
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(if panel { panel_proc } else { DefWindowProcW });
            wc.hInstance = inst;
            wc.lpszClassName = class.as_ptr();
            wc.hCursor = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            RegisterClassW(&wc);
            let ex = if panel { WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW } else { WS_EX_LAYERED | WS_EX_TRANSPARENT | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE };
            let hwnd = CreateWindowExW(ex, class.as_ptr(), wide("Project MK overlay").as_ptr(), WS_POPUP, 0, 0, 1, 1, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
            (!hwnd.is_null()).then_some(Overlay { hwnd, shown: false })
        }
    }
    fn hide(&mut self) {
        if self.shown {
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow(self.hwnd, windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE) };
            self.shown = false;
        }
    }
    /// Shows `pm` (premultiplied RGBA) at screen pixel (x, y).
    fn present(&mut self, pm: &Pixmap, x: i32, y: i32) {
        use windows_sys::Win32::Foundation::{POINT, SIZE};
        use windows_sys::Win32::Graphics::Gdi::*;
        use windows_sys::Win32::UI::WindowsAndMessaging::{ShowWindow, UpdateLayeredWindow, SW_SHOWNOACTIVATE, ULW_ALPHA};
        let (w, h) = (pm.width() as i32, pm.height() as i32);
        unsafe {
            let sdc = GetDC(std::ptr::null_mut());
            let mdc = CreateCompatibleDC(sdc);
            let mut bi: BITMAPINFO = std::mem::zeroed();
            bi.bmiHeader.biSize = std::mem::size_of::<BITMAPINFOHEADER>() as u32;
            bi.bmiHeader.biWidth = w;
            bi.bmiHeader.biHeight = -h;
            bi.bmiHeader.biPlanes = 1;
            bi.bmiHeader.biBitCount = 32;
            let mut bits: *mut c_void = std::ptr::null_mut();
            let bmp = CreateDIBSection(mdc, &bi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
            if !bmp.is_null() && !bits.is_null() {
                let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (w * h * 4) as usize);
                for (d, s) in dst.chunks_exact_mut(4).zip(pm.data().chunks_exact(4)) {
                    d[0] = s[2];
                    d[1] = s[1];
                    d[2] = s[0];
                    d[3] = s[3];
                }
                let old = SelectObject(mdc, bmp);
                let size = SIZE { cx: w, cy: h };
                let (src, at) = (POINT { x: 0, y: 0 }, POINT { x, y });
                let blend = BLENDFUNCTION { BlendOp: 0, BlendFlags: 0, SourceConstantAlpha: 255, AlphaFormat: 1 };
                UpdateLayeredWindow(self.hwnd, sdc, &at, &size, mdc, &src, 0, &blend, ULW_ALPHA);
                SelectObject(mdc, old);
                DeleteObject(bmp);
                if !self.shown {
                    ShowWindow(self.hwnd, SW_SHOWNOACTIVATE);
                    self.shown = true;
                }
            }
            DeleteDC(mdc);
            ReleaseDC(std::ptr::null_mut(), sdc);
        }
    }
}
impl Drop for Overlay {
    fn drop(&mut self) {
        unsafe { windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.hwnd) };
    }
}
// ---------------------------------------------------------------- F8: mouse settings over the game
/// Builds that turn keyboard and mouse into a stand-in pad read %LOCALAPPDATA%\ProjectMK\controls.txt
/// (VICTORY_CONTROLS_FILE, set by launch-victorynvidia.ps1) again within half a second of a change, so
/// the F8 panel only edits that file. The same defaults as the launch script writes.
const CONTROLS_DEFAULT: &str = "# Project MK keyboard and mouse controls. Each line: <pad button> <key> [<key>] (Windows key codes in hex).\r\n\
# 01 left mouse, 02 right mouse, 04 middle mouse, 10 Shift, 11 Ctrl. The game re-reads this file while it runs.\r\n\
mouse 1\r\nsensitivity 0.35\r\ninvert_y 0\r\ndeadzone 0.15\r\n\
menu 1B\r\nview 09 4D\r\na 0D 20\r\nb 08 52\r\nx 10 58\r\ny 46 59\r\n\
up 26\r\ndown 28\r\nleft 25\r\nright 27\r\nlb 51\r\nrb 45\r\nls 11\r\nrs 56 04\r\n\
lt 02 5A\r\nrt 01 43\r\nmove_up 57\r\nmove_down 53\r\nmove_left 41\r\nmove_right 44\r\n\
look_up 49\r\nlook_down 4B\r\nlook_left 4A\r\nlook_right 4C\r\n";
const SENS_DEFAULT: f32 = 0.35;

fn controls_path() -> PathBuf {
    mk_dir().join("controls.txt")
}
/// The mouse lines of controls.txt: speed, invert up/down, mouse look on.
#[derive(Clone, Copy, PartialEq)]
struct MouseCtl {
    sens: f32,
    invert: bool,
    on: bool,
}
fn load_mouse_ctl() -> MouseCtl {
    let text = std::fs::read_to_string(controls_path()).unwrap_or_else(|_| CONTROLS_DEFAULT.into());
    let mut m = MouseCtl { sens: SENS_DEFAULT, invert: false, on: true };
    for l in text.lines() {
        let mut w = l.split_whitespace();
        match (w.next(), w.next()) {
            (Some("sensitivity"), Some(v)) => m.sens = v.parse::<f32>().ok().filter(|v| v.is_finite()).unwrap_or(m.sens).clamp(0.05, 5.0),
            (Some("invert_y"), Some(v)) => m.invert = v == "1",
            (Some("mouse"), Some(v)) => m.on = v != "0",
            _ => {}
        }
    }
    m
}
/// Writes the mouse lines into controls.txt, keeping every other line (the keys someone changed).
fn save_mouse_ctl(m: MouseCtl) {
    let p = controls_path();
    let text = std::fs::read_to_string(&p).unwrap_or_else(|_| CONTROLS_DEFAULT.into());
    let want = [("sensitivity", format!("sensitivity {:.2}", m.sens)), ("invert_y", format!("invert_y {}", m.invert as u8)), ("mouse", format!("mouse {}", m.on as u8))];
    let mut done = [false; 3];
    let mut out: Vec<String> = text
        .lines()
        .map(|l| {
            let first = l.split_whitespace().next().unwrap_or("");
            match want.iter().position(|(k, _)| *k == first) {
                Some(i) => {
                    done[i] = true;
                    want[i].1.clone()
                }
                None => l.to_string(),
            }
        })
        .collect();
    for (i, (_, line)) in want.iter().enumerate() {
        if !done[i] {
            out.push(line.clone());
        }
    }
    let _ = std::fs::create_dir_all(mk_dir());
    let _ = std::fs::write(&p, out.join("\r\n") + "\r\n");
}

/// What the F8 panel's window got: a key, a click (window pixels), or it lost the focus.
enum PanelEv {
    Key(u32),
    Click(i32, i32),
    Lost,
}
static PANEL_EVENTS: Mutex<Vec<PanelEv>> = Mutex::new(Vec::new());
fn panel_push(e: PanelEv) {
    if let Ok(mut v) = PANEL_EVENTS.lock() {
        v.push(e);
    }
    tray_ask(32);
}
unsafe extern "system" fn panel_proc(h: *mut c_void, m: u32, w: usize, l: isize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::*;
    match m {
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            panel_push(PanelEv::Key(w as u32));
            0
        }
        WM_LBUTTONDOWN => {
            panel_push(PanelEv::Click((l & 0xFFFF) as i16 as i32, ((l >> 16) & 0xFFFF) as i16 as i32));
            0
        }
        WM_ACTIVATE => {
            if w & 0xFFFF == 0 {
                panel_push(PanelEv::Lost);
            }
            DefWindowProcW(h, m, w, l)
        }
        _ => DefWindowProcW(h, m, w, l),
    }
}

/// The F8 panel: its window, the row picked, the values, and its scale.
struct Panel {
    win: Overlay,
    sel: usize,
    m: MouseCtl,
    k: f32,
}
const PANEL_W: f32 = 460.0;
const PANEL_ROWS: [&str; 5] = ["MOUSE SPEED", "INVERT UP / DOWN", "MOUSE LOOK", "RESET MOUSE", "BACK TO GAME"];
fn panel_row_y(i: usize) -> f32 {
    84.0 + i as f32 * 44.0
}
fn panel_h() -> f32 {
    panel_row_y(PANEL_ROWS.len()) + 36.0
}
fn panel_pixmap(text: &mut Text, sel: usize, m: MouseCtl, k: f32) -> Option<Pixmap> {
    let (w, h) = (PANEL_W, panel_h());
    let mut pm = Pixmap::new((w * k).ceil() as u32, (h * k).ceil() as u32)?;
    let ts = Transform::from_scale(k, k);
    let gold = (242u8, 200u8, 120u8);
    fill(&mut pm, rrect(0.0, 0.0, w, h, 12.0), &solid(c(238.0, 14, 11, 28)), ts);
    stroke(&mut pm, rrect(0.5, 0.5, w - 1.0, h - 1.0, 12.0), 1.0, c(90.0, gold.0, gold.1, gold.2), ts);
    let t = text.shape(F::Heavy, "MOUSE", 22.0, 1.4);
    draw_shape(&mut pm, &t, 24.0, 42.0, &solid(c(255.0, gold.0, gold.1, gold.2)), ts);
    let s = text.shape(F::Bold, "CHANGES WORK AS SOON AS YOU ARE BACK IN THE GAME", 10.0, 1.0);
    draw_shape(&mut pm, &s, 24.0, 62.0, &solid(c(170.0, 205, 200, 225)), ts);
    for (i, label) in PANEL_ROWS.iter().enumerate() {
        let y = panel_row_y(i);
        let on = i == sel;
        if on {
            fill(&mut pm, rrect(14.0, y, w - 28.0, 38.0, 8.0), &solid(c(40.0, gold.0, gold.1, gold.2)), ts);
            stroke(&mut pm, rrect(14.5, y + 0.5, w - 29.0, 37.0, 8.0), 1.0, c(200.0, gold.0, gold.1, gold.2), ts);
        }
        let col = if on { c(255.0, 255, 255, 255) } else { c(215.0, 225, 222, 236) };
        let ls = text.shape(F::Bold, label, 13.0, 1.2);
        draw_shape(&mut pm, &ls, 30.0, y + 24.0, &solid(col), ts);
        let val = match i {
            0 => Some(format!("{:.2}", m.sens)),
            1 => Some(if m.invert { "ON".into() } else { "OFF".into() }),
            2 => Some(if m.on { "ON".into() } else { "OFF".into() }),
            _ => None,
        };
        if i == 0 {
            // [-] 0.35 [+]
            for (bx, sign) in [(w - 168.0, "-"), (w - 62.0, "+")] {
                fill(&mut pm, rrect(bx, y + 5.0, 32.0, 28.0, 6.0), &solid(c(60.0, 255, 255, 255)), ts);
                let ss = text.shape(F::Heavy, sign, 16.0, 0.0);
                draw_shape(&mut pm, &ss, bx + 16.0 - ss.width / 2.0, y + 25.0, &solid(c(255.0, 255, 255, 255)), ts);
            }
        }
        if let Some(v) = val {
            let vs = text.shape(F::Heavy, &v, 14.0, 0.6);
            let x = if i == 0 { w - 99.0 - vs.width / 2.0 } else { w - 30.0 - vs.width };
            draw_shape(&mut pm, &vs, x, y + 24.0, &solid(c(255.0, gold.0, gold.1, gold.2)), ts);
        }
    }
    let f = text.shape(F::Bold, "UP / DOWN PICK    LEFT / RIGHT CHANGE    F8 OR ESC: BACK TO GAME", 9.5, 1.0);
    draw_shape(&mut pm, &f, w / 2.0 - f.width / 2.0, h - 14.0, &solid(c(150.0, 205, 200, 225)), ts);
    Some(pm)
}

/// The overlay's lines under the gauges: what is worth knowing right now (kind 1 plain, 2 dim, 3 red).
fn overlay_extra(mode: usize, ms: f32, st: &Status) -> Vec<(String, u8)> {
    let p = &st.perf;
    let mut out = Vec::new();
    if mode >= 2 {
        let bound = if p.prep > 10.0 && p.prep > p.gpu * 2.0 { "   CPU IS THE LIMIT" } else if p.gpu > 10.0 && p.gpu > p.prep * 2.0 { "   GPU IS THE LIMIT" } else { "" };
        out.push((format!("{ms:.1} MS A FRAME{bound}"), 1));
        if p.being_made > 0 {
            out.push((format!("{} PIPELINES BEING MADE: EXPECT STUTTER", p.being_made), 3));
        }
        let fg = if p.fsr { "FSR 3 FRAME GEN 2X".into() } else if p.fg_x >= 2 { format!("FRAME GEN {}X", p.fg_x) } else { "FRAME GEN OFF".into() };
        let console = if p.console.is_empty() { String::new() } else { format!("   {}", p.console.to_uppercase().replace('-', " ")) };
        out.push((format!("DLSS {}   {fg}{console}", p.dlss.to_uppercase()), 2));
    }
    if st.mem.nearly_full() || p.page_reads > 5000.0 {
        out.push(("RAM FULL: PAGING TO DISK. SAVE AND RESTART".into(), 3));
    }
    if st.caps.iter().any(|c| c.0 == st.game_build && c.1.dlss && !c.1.dlss_files) {
        out.push(("DLSS FILES MISSING: DLSS AND FRAME GEN ARE OFF".into(), 3));
    }
    out
}
/// The overlay: gauges on the left (DETAILED), the big FPS (with frame generation when it is on), the
/// average and the last 60 seconds as a graph on the right, then only the lines that matter.
fn overlay_pixmap(text: &mut Text, mode: usize, title: &str, st: &Status, vram_total: f32, hist: &std::collections::VecDeque<f32>, k: f32) -> Option<Pixmap> {
    let p = &st.perf;
    let (tf, tfg, tms) = title_fps(title);
    let drawn = tf.unwrap_or(p.fps);
    let shown = tfg.or((p.fg_x >= 2 && drawn > 0.0).then(|| drawn * p.fg_x as f32));
    let big = shown.unwrap_or(drawn);
    // Menus and loading screens run uncapped at hundreds of fps: once the game is in the world (under
    // 200), those are left out of the average and the graph's scale (an AVG of 367 at 37 fps was wrong).
    let menu_cut = if big < 200.0 { 240.0 } else { f32::MAX };
    let vals: Vec<f32> = hist.iter().copied().filter(|v| *v > 0.0 && *v <= menu_cut).collect();
    let avg = if vals.is_empty() { big } else { vals.iter().sum::<f32>() / vals.len() as f32 };
    let extra = overlay_extra(mode, tms.unwrap_or(p.ms), st);
    let green = (96u8, 236u8, 124u8);
    let detailed = mode >= 2;
    let left_w: f32 = if detailed { 128.0 } else { 0.0 };
    let gw = 210.0;
    let top_h = 132.0;
    let ex: Vec<(Rc<Shape>, u8)> = extra.iter().map(|(s, kind)| (text.shape(F::Bold, s, 11.0, 0.8), *kind)).collect();
    let w = (left_w + gw + 24.0).max(ex.iter().map(|e| e.0.width + 28.0).fold(0.0, f32::max));
    let h = top_h + if ex.is_empty() { 0.0 } else { ex.len() as f32 * 18.0 + 8.0 };
    let mut pm = Pixmap::new((w * k).ceil() as u32, (h * k).ceil() as u32)?;
    let ts = Transform::from_scale(k, k);
    fill(&mut pm, rrect(0.0, 0.0, w, h, 8.0), &solid(c(165.0, 12, 10, 24)), ts);
    stroke(&mut pm, rrect(0.5, 0.5, w - 1.0, h - 1.0, 8.0), 1.0, c(60.0, 255, 255, 255), ts);
    // left: the gauges
    if detailed {
        let m = st.mem;
        let ram = if m.ram > 0.0 { (m.ram - m.ram_free) / m.ram * 100.0 } else { 0.0 };
        let vram = if vram_total > 0.0 { p.vram / vram_total * 100.0 } else { 0.0 };
        let rows = [("CPU", p.cpu, 95.0), ("GPU", p.gpu_use, 101.0), ("RAM", ram, 90.0), ("VRAM", vram, 95.0)];
        for (i, (label, v, warn)) in rows.iter().enumerate() {
            let y = 34.0 + i as f32 * 26.0;
            let l = text.shape(F::Bold, label, 13.0, 1.2);
            draw_shape(&mut pm, &l, 16.0, y, &solid(c(215.0, 225, 222, 236)), ts);
            let vs = text.shape(F::Heavy, &format!("{v:.0}%"), 14.0, 0.6);
            let col = if *v >= *warn { c(255.0, 255, 120, 128) } else { c(255.0, green.0, green.1, green.2) };
            draw_shape(&mut pm, &vs, left_w - 18.0 - vs.width, y, &solid(col), ts);
        }
        line(&mut pm, left_w, 16.0, left_w, top_h - 16.0, 1.0, c(50.0, 255, 255, 255), ts);
    }
    // right: the big FPS, the average, frame generation, and the graph
    let x0 = left_w + 16.0;
    let bs = text.shape(F::Heavy, &format!("{big:.0}"), 38.0, 0.6);
    draw_shape(&mut pm, &bs, x0, 50.0, &solid(c(255.0, green.0, green.1, green.2)), ts);
    // With frame generation: the big number is the TOTAL shown, and beside it the REAL frames the game
    // draws; the line under them says how many frame generation adds.
    let fg_on = shown.is_some();
    let fl = text.shape(F::Bold, if fg_on { "FPS TOTAL" } else { "FPS" }, 11.0, 1.6);
    draw_shape(&mut pm, &fl, x0 + bs.width + 6.0, 50.0, &solid(c(220.0, green.0, green.1, green.2)), ts);
    if fg_on || p.fsr_set {
        let rn = text.shape(F::Heavy, &format!("{drawn:.0}"), 22.0, 0.6);
        let rl = text.shape(F::Bold, "REAL", 9.0, 1.6);
        let right = x0 + gw - 16.0;
        draw_shape(&mut pm, &rl, right - rl.width, 26.0, &solid(c(200.0, 225, 222, 236)), ts);
        draw_shape(&mut pm, &rn, right - rn.width, 50.0, &solid(c(255.0, 245, 245, 250)), ts);
    }
    let kind = if p.fsr || (p.fsr_set && !fg_on) { "FSR 3" } else { "FRAME GEN" };
    let sub = match shown {
        Some(total) => format!("+{:.0} {kind} FRAMES   AVG {avg:.0} TOTAL", (total - drawn).max(0.0)),
        None if p.fsr_set => "FSR 3 ON: STARTS IN THE WORLD".to_string(),
        None => format!("AVG FPS {avg:.0}"),
    };
    let ss = text.shape(F::Bold, &sub, 10.5, 1.0);
    draw_shape(&mut pm, &ss, x0, 68.0, &solid(c(210.0, 205, 228, 210)), ts);
    let (gx, gy, gwi, gh) = (x0, 78.0, gw - 16.0, 34.0);
    let top = hist.iter().copied().filter(|v| *v <= menu_cut).fold(1.0f32, f32::max) * 1.1;
    if hist.len() >= 2 {
        let n = 120.0;
        let step = gwi / (n - 1.0);
        let start = gx + gwi - step * (hist.len() as f32 - 1.0);
        let pt = |i: usize, v: f32| (start + step * i as f32, gy + gh - (v / top).clamp(0.0, 1.0) * gh);
        let mut area = PathBuilder::new();
        let mut lp = PathBuilder::new();
        for (i, v) in hist.iter().enumerate() {
            let (x, y) = pt(i, *v);
            if i == 0 {
                area.move_to(x, gy + gh);
                area.line_to(x, y);
                lp.move_to(x, y);
            } else {
                area.line_to(x, y);
                lp.line_to(x, y);
            }
        }
        area.line_to(gx + gwi, gy + gh);
        area.close();
        fill(&mut pm, area.finish(), &solid(c(45.0, green.0, green.1, green.2)), ts);
        stroke(&mut pm, lp.finish(), 1.6, c(240.0, green.0, green.1, green.2), ts);
    }
    line(&mut pm, gx, gy + gh + 0.5, gx + gwi, gy + gh + 0.5, 1.0, c(60.0, 255, 255, 255), ts);
    let ls = text.shape(F::Bold, "LAST 60 SECONDS", 8.5, 1.6);
    draw_shape(&mut pm, &ls, gx, gy + gh + 14.0, &solid(c(150.0, 205, 228, 210)), ts);
    // only what matters right now
    let mut y = top_h + 8.0;
    for (sh, kind) in &ex {
        let col = match kind { 3 => c(255.0, 255, 130, 136), 2 => c(170.0, 196, 192, 214), _ => c(235.0, 236, 234, 246) };
        draw_shape(&mut pm, sh, 16.0, y + 4.0, &solid(col), ts);
        y += 18.0;
    }
    Some(pm)
}
/// The notification-area icon and the small hidden window that gets its clicks.
struct Tray {
    hwnd: *mut c_void,
    icon: *mut c_void,
}
impl Tray {
    fn new(text: &mut Text) -> Option<Tray> {
        use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        unsafe {
            let inst = GetModuleHandleW(std::ptr::null());
            let class = wide(TRAY_CLASS);
            let mut wc: WNDCLASSW = std::mem::zeroed();
            wc.lpfnWndProc = Some(tray_proc);
            wc.hInstance = inst;
            wc.lpszClassName = class.as_ptr();
            RegisterClassW(&wc);
            // a plain window that is never shown (a message-only one cannot own the tray menu)
            let hwnd = CreateWindowExW(0, class.as_ptr(), wide(TITLE).as_ptr(), WS_POPUP, 0, 0, 0, 0, std::ptr::null_mut(), std::ptr::null_mut(), inst, std::ptr::null());
            if hwnd.is_null() {
                return None;
            }
            TASKBAR_CREATED.store(RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()), Ordering::Relaxed);
            {
                use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, MOD_CONTROL, MOD_NOREPEAT, MOD_SHIFT, VK_F10, VK_F12};
                RegisterHotKey(hwnd, 1, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_F12 as u32);
                RegisterHotKey(hwnd, 2, MOD_CONTROL | MOD_SHIFT | MOD_NOREPEAT, VK_F10 as u32);
            }
            let n = GetSystemMetrics(SM_CXSMICON).clamp(16, 64) as u32;
            let png = make_icon(n, text).encode_png().ok()?;
            let icon = CreateIconFromResourceEx(png.as_ptr(), png.len() as u32, 1, 0x0003_0000, n as i32, n as i32, LR_DEFAULTCOLOR);
            let t = Tray { hwnd, icon };
            t.add();
            Some(t)
        }
    }
    fn data(&self) -> windows_sys::Win32::UI::Shell::NOTIFYICONDATAW {
        use windows_sys::Win32::UI::Shell::*;
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = self.hwnd;
        d.uID = 1;
        d
    }
    fn add(&self) {
        use windows_sys::Win32::UI::Shell::*;
        let mut d = self.data();
        d.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        d.uCallbackMessage = WM_TRAY;
        d.hIcon = self.icon;
        let tip = wide("Project MK Launcher");
        d.szTip[..tip.len().min(127)].copy_from_slice(&tip[..tip.len().min(127)]);
        unsafe { Shell_NotifyIconW(NIM_ADD, &d) };
    }
    /// A one-time note by the clock: where the launcher went.
    fn note(&self, title: &str, msg: &str) {
        use windows_sys::Win32::UI::Shell::*;
        let mut d = self.data();
        d.uFlags = NIF_INFO;
        let (t, m) = (wide(title), wide(msg));
        d.szInfoTitle[..t.len().min(63)].copy_from_slice(&t[..t.len().min(63)]);
        d.szInfo[..m.len().min(255)].copy_from_slice(&m[..m.len().min(255)]);
        d.dwInfoFlags = NIIF_USER;
        d.hBalloonIcon = self.icon;
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) };
    }
}
impl Drop for Tray {
    fn drop(&mut self) {
        use windows_sys::Win32::UI::Shell::*;
        let d = self.data();
        unsafe {
            Shell_NotifyIconW(NIM_DELETE, &d);
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(self.hwnd);
            if !self.icon.is_null() {
                windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon(self.icon);
            }
        }
    }
}
/// Gives back the memory Windows lets a hidden program keep (it comes back when shown).
fn trim_memory() {
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, SetProcessWorkingSetSize};
    unsafe { SetProcessWorkingSetSize(GetCurrentProcess(), usize::MAX, usize::MAX) };
}

// ---------------------------------------------------------------- app
struct App {
    work: PathBuf,
    status: Arc<Mutex<Status>>,
    engine: Arc<AtomicUsize>,
    /// Launcher time of the last REPOS check, the game-folder picker being open, its last look.
    last_check: f32,
    picker: Option<std::process::Child>,
    /// INSTALL TOOLS (mk-repos.ps1 -Setup) while it runs.
    setup: Option<std::process::Child>,
    /// Controller: in use (focus ring shown), focused control, which pad, last buttons, next scan / repeat.
    pad_mode: bool,
    focus: Option<&'static str>,
    pad_idx: Option<u32>,
    pad_prev: u16,
    pad_scan: Instant,
    pad_rep: Instant,
    /// Last mouse or pad input; window focus and visibility (for the frame rate).
    last_input: Instant,
    focused: bool,
    /// Ctrl held (Ctrl+V in the link box).
    ctrl: bool,
    occluded: bool,
    snapshot: Option<PathBuf>,
    window: Option<Rc<Window>>,
    surface: Option<softbuffer::Surface<Rc<Window>, Rc<Window>>>,
    r: Option<Renderer>,
    start: Instant,
    mouse: (f32, f32),
    hover: Option<&'static str>,
    down: Option<&'static str>,
    next: Instant,
    shown_window: bool,
    override_until: f32,
    override_game: bool,
    override_pre: bool,
    settings: SettingsUi,
    /// Tray icon; hidden in the tray; a hide asked for (true: until the game closes);
    /// hidden for a game: since when, and whether the game has been seen running.
    tray: Option<Tray>,
    hidden: bool,
    pending_hide: Option<bool>,
    game_wait: Option<(Instant, bool)>,
    /// BUILDS FOLDER picker while open; the memory warning was given for this game; the last
    /// DELETE BUILD result shown; a note for the first frame (builds found in another folder).
    builds_pick: Option<std::process::Child>,
    mem_told: bool,
    last_delete: String,
    start_note: Option<String>,
    /// Install screen: its folder picker while open; the installed exe to start once this one has closed.
    inst_pick: Option<std::process::Child>,
    launch_after: Option<PathBuf>,
    /// Each build's last seen state (to notice one that just finished building), the last GET DLSS
    /// result shown.
    row_states: HashMap<String, String>,
    last_dlss: String,
    /// The overlay over the game, when it was last drawn, and the card's video memory (GB).
    overlay: Option<Overlay>,
    overlay_t: Instant,
    /// The F8 mouse panel while it is open, and whether F8 is taken (only while a game runs).
    panel: Option<Panel>,
    f8_on: bool,
    /// The game window whose cursor was seen hidden (mouse look): its mouse lock is kept (cursor_guard).
    mouse_look: usize,
    /// The box the launcher holds the hidden cursor in (screen pixels), while it does.
    guard_box: Option<(i32, i32, i32, i32)>,
    vram_total: f32,
    /// When the launcher last looked for a newer launcher release.
    launcher_check: Instant,
    /// the overlay's FPS over the last 60 s (two a second), and for which game process
    fps_hist: std::collections::VecDeque<f32>,
    hist_pid: u32,
}

impl App {
    /// Hides the window in the tray. Nothing is drawn and the controller is not read meanwhile.
    fn hide(&mut self, for_game: bool) {
        let Some(w) = &self.window else { return };
        w.set_visible(false);
        self.hidden = true;
        HIDDEN.store(if for_game { 1 } else { 2 }, Ordering::Relaxed);
        self.hover = None;
        self.down = None;
        self.pad_mode = false;
        self.game_wait = if for_game { Some((Instant::now(), false)) } else { None };
        if !for_game && !self.settings.l_saved.told {
            if let Some(tr) = &self.tray {
                tr.note("Project MK is still running", "It is in the hidden icons by the clock. Click it to open, right-click it to quit.");
            }
            let mut p = load_prefs();
            p.told = true;
            let _ = save_prefs(&p);
            self.settings.l_saved.told = true;
        }
        trim_memory();
    }
    fn show(&mut self) {
        let Some(w) = &self.window else { return };
        w.set_visible(true);
        w.set_minimized(false);
        w.focus_window();
        w.request_redraw();
        self.hidden = false;
        HIDDEN.store(0, Ordering::Relaxed);
        self.game_wait = None;
        self.next = Instant::now();
        self.last_input = Instant::now();
    }
    /// The overlay over the game: redrawn twice a second while the game is in front, hidden otherwise.
    /// Returns whether a game runs with the overlay on (so the loop keeps waking for it).
    fn overlay_tick(&mut self) -> bool {
        use windows_sys::Win32::Foundation::POINT;
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, IsIconic};
        let mode = self.settings.g_saved.overlay;
        let hwnd = GAME_HWND.load(Ordering::Relaxed);
        let on = mode > 0 && hwnd != 0 && self.snapshot.is_none() && !OVERLAY_HIDDEN.load(Ordering::Relaxed);
        if !on {
            if let Some(o) = self.overlay.as_mut() {
                o.hide();
            }
            return false;
        }
        if self.overlay_t.elapsed() < Duration::from_millis(480) {
            return true;
        }
        self.overlay_t = Instant::now();
        let st = self.status.lock().map(|s| s.clone()).unwrap_or_default();
        // the last 60 s of FPS (shown with frame generation when it is on), new for every game; kept
        // while you are in another window too
        if self.hist_pid != st.perf.pid {
            self.hist_pid = st.perf.pid;
            self.fps_hist.clear();
        }
        let title = window_title(hwnd);
        let (tf, tfg, _) = title_fps(&title);
        let drawn = tf.unwrap_or(st.perf.fps);
        let shown = tfg.unwrap_or(if st.perf.fg_x >= 2 { drawn * st.perf.fg_x as f32 } else { drawn });
        self.fps_hist.push_back(shown);
        while self.fps_hist.len() > 120 {
            self.fps_hist.pop_front();
        }
        // shown only while the game is in front (not over other windows, not when it is minimized)
        let front = unsafe { GetForegroundWindow() as usize == hwnd && IsIconic(hwnd as _) == 0 };
        if !front {
            if let Some(o) = self.overlay.as_mut() {
                o.hide();
            }
            return true;
        }
        let Some(r) = self.r.as_mut() else { return true };
        if self.overlay.is_none() {
            self.overlay = Overlay::new();
        }
        // the game's screen scale (a 4K screen at 150 % gets a bigger overlay)
        let k = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd as _) } as f32 / 96.0;
        let k = if k > 0.5 { k } else { 1.0 };
        let Some(pm) = overlay_pixmap(&mut r.text, mode, &title, &st, self.vram_total, &self.fps_hist, k) else { return true };
        let mut pt = POINT { x: 0, y: 0 };
        unsafe { ClientToScreen(hwnd as _, &mut pt) };
        let pad = (12.0 * k) as i32;
        if std::env::var_os("MK_OVERLAY_DEBUG").is_some() {
            let line = format!("draw: overlay={} at {},{} size {}x{}\n", self.overlay.is_some(), pt.x + pad, pt.y + pad, pm.width(), pm.height());
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(std::env::temp_dir().join("mk-overlay.txt")) {
                let _ = f.write_all(line.as_bytes());
            }
        }
        // Leonida builds draw their own "FPS: 31.8" in the top-left corner: the overlay goes under it
        let below = if title.contains("| Leonida") { (30.0 * k) as i32 } else { 0 };
        if let Some(o) = self.overlay.as_mut() {
            o.present(&pm, pt.x + pad, pt.y + pad + below);
        }
        true
    }

    /// What the tray icon asked for (open, quit, put the icon back after Explorer restarted).
    /// Builds that turn the mouse into the camera hide the cursor over the game and keep it inside the
    /// game's picture, but that lock is lost again and again (other programs may let it go), and the
    /// mouse then wanders onto a second screen and clicks there. Once the cursor has been seen hidden
    /// over the game, the launcher puts the lock back while the game is in front.
    fn cursor_guard(&mut self) {
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::*;
        let hwnd = GAME_HWND.load(Ordering::Relaxed);
        if hwnd == 0 || !GAME_ON.load(Ordering::Relaxed) || self.snapshot.is_some() {
            self.mouse_look = 0;
            self.release_box();
            return;
        }
        unsafe {
            // (Keeping the game always on top instead made the overlay flicker over it: no.)
            let front = GetForegroundWindow() as usize == hwnd && IsIconic(hwnd as _) == 0;
            if !front {
                self.release_box();
                return;
            }
            let mut rc: RECT = std::mem::zeroed();
            GetClientRect(hwnd as _, &mut rc);
            let (mut a, mut b) = (POINT { x: rc.left, y: rc.top }, POINT { x: rc.right, y: rc.bottom });
            ClientToScreen(hwnd as _, &mut a);
            ClientToScreen(hwnd as _, &mut b);
            let r = RECT { left: a.x, top: a.y, right: b.x, bottom: b.y };
            if r.right <= r.left || r.bottom <= r.top {
                return;
            }
            // The hidden cursor is held in a small box in the middle of the picture: the camera reads the
            // mouse's raw movement, not the cursor, and away from the edges no menu bar, dock, hot corner
            // or taskbar that a desktop add-on puts on top (WacOS's menu bar did) can take the mouse.
            let (cx, cy) = ((r.left + r.right) / 2, (r.top + r.bottom) / 2);
            let half = ((r.right - r.left).min(r.bottom - r.top) / 8).max(32);
            let boxr = RECT { left: cx - half, top: cy - half, right: cx + half, bottom: cy + half };
            let mut now: RECT = std::mem::zeroed();
            let ours = GetClipCursor(&mut now) != 0 && (now.left, now.top, now.right, now.bottom) == (boxr.left, boxr.top, boxr.right, boxr.bottom);
            let mut ci: CURSORINFO = std::mem::zeroed();
            ci.cbSize = std::mem::size_of::<CURSORINFO>() as u32;
            if GetCursorInfo(&mut ci) == 0 {
                return;
            }
            let p = ci.ptScreenPos;
            let over = p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom;
            let hidden = ci.flags & CURSOR_SHOWING == 0;
            // Only while the game hides its cursor right now: a game that shows it again (a pause menu: Leonida
            // builds free the mouse with Esc) gets it back at once, never held in the box.
            if !hidden || !load_mouse_ctl().on {
                if ours {
                    ClipCursor(std::ptr::null());
                    self.guard_box = None;
                }
                return;
            }
            if over {
                self.mouse_look = hwnd;
            }
            if self.mouse_look == hwnd && !ours {
                ClipCursor(&boxr);
                self.guard_box = Some((boxr.left, boxr.top, boxr.right, boxr.bottom));
            }
        }
    }
    /// The mouse goes free again when the box is still the launcher's (a game that ended or crashed while it held
    /// the mouse, or another window in front): a lock left behind would keep the mouse in the middle of the screen.
    fn release_box(&mut self) {
        use windows_sys::Win32::Foundation::RECT;
        use windows_sys::Win32::UI::WindowsAndMessaging::{ClipCursor, GetClipCursor};
        let Some(b) = self.guard_box.take() else { return };
        unsafe {
            let mut now: RECT = std::mem::zeroed();
            if GetClipCursor(&mut now) != 0 && (now.left, now.top, now.right, now.bottom) == b {
                ClipCursor(std::ptr::null());
            }
        }
    }
    /// F8 belongs to the launcher only while a game runs (other programs keep it otherwise).
    fn f8_sync(&mut self) {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{RegisterHotKey, UnregisterHotKey, MOD_NOREPEAT, VK_F8};
        // Not over Leonida builds: their keyboard and mouse are their own (the panel's file is not read) and
        // their own keys stay theirs.
        let leonida = {
            let h = GAME_HWND.load(Ordering::Relaxed);
            h != 0 && window_title(h).contains("| Leonida")
        };
        let want = GAME_ON.load(Ordering::Relaxed) && self.snapshot.is_none() && !leonida;
        if want == self.f8_on {
            return;
        }
        let Some(t) = &self.tray else { return };
        unsafe {
            if want {
                RegisterHotKey(t.hwnd, 3, MOD_NOREPEAT, VK_F8 as u32);
            } else {
                UnregisterHotKey(t.hwnd, 3);
            }
        }
        self.f8_on = want;
        if !want {
            self.panel_close(false);
        }
    }
    /// Opens the F8 panel over the middle of the game and gives it the keys and the mouse (the game
    /// ignores both while it is not in front), or closes it.
    fn panel_toggle(&mut self) {
        if self.panel.is_some() {
            self.panel_close(true);
            return;
        }
        let hwnd = GAME_HWND.load(Ordering::Relaxed);
        if hwnd == 0 || !GAME_ON.load(Ordering::Relaxed) {
            return;
        }
        let k = unsafe { windows_sys::Win32::UI::HiDpi::GetDpiForWindow(hwnd as _) } as f32 / 96.0;
        let k = if k > 0.5 { k } else { 1.0 };
        let Some(win) = Overlay::make(true) else { return };
        if let Ok(mut v) = PANEL_EVENTS.lock() {
            v.clear();
        }
        self.panel = Some(Panel { win, sel: 0, m: load_mouse_ctl(), k });
        self.panel_draw();
        if let Some(p) = &self.panel {
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(p.win.hwnd) };
        }
    }
    fn panel_close(&mut self, back_to_game: bool) {
        if self.panel.take().is_none() {
            return;
        }
        let hwnd = GAME_HWND.load(Ordering::Relaxed);
        if back_to_game && hwnd != 0 {
            unsafe { windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow(hwnd as _) };
        }
    }
    fn panel_draw(&mut self) {
        use windows_sys::Win32::Foundation::{POINT, RECT};
        use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
        use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
        let hwnd = GAME_HWND.load(Ordering::Relaxed);
        let (Some(p), Some(r)) = (self.panel.as_mut(), self.r.as_mut()) else { return };
        let Some(pm) = panel_pixmap(&mut r.text, p.sel, p.m, p.k) else { return };
        let mut pt = POINT { x: 0, y: 0 };
        let mut rc: RECT = unsafe { std::mem::zeroed() };
        unsafe {
            ClientToScreen(hwnd as _, &mut pt);
            GetClientRect(hwnd as _, &mut rc);
        }
        let x = pt.x + (rc.right - pm.width() as i32) / 2;
        let y = pt.y + (rc.bottom - pm.height() as i32) / 2;
        p.win.present(&pm, x, y);
    }
    /// Keys and clicks the panel got: pick a row, change it (saved at once), or go back to the game.
    fn panel_events(&mut self) {
        let evs: Vec<PanelEv> = PANEL_EVENTS.lock().map(|mut v| std::mem::take(&mut *v)).unwrap_or_default();
        if self.panel.is_none() {
            return;
        }
        let n = PANEL_ROWS.len();
        let mut close = false;
        for e in evs {
            let Some(p) = self.panel.as_mut() else { return };
            // what to do: (row, -1 less / +1 more / 0 press)
            let act: Option<(usize, i32)> = match e {
                PanelEv::Lost => {
                    // clicked elsewhere or Alt+Tab: just go away
                    self.panel_close(false);
                    return;
                }
                PanelEv::Key(0x1B) => {
                    close = true;
                    None
                }
                PanelEv::Key(0x26) => {
                    p.sel = (p.sel + n - 1) % n;
                    None
                }
                PanelEv::Key(0x28) => {
                    p.sel = (p.sel + 1) % n;
                    None
                }
                PanelEv::Key(0x25) | PanelEv::Key(0xBD) | PanelEv::Key(0x6D) => Some((p.sel, -1)),
                PanelEv::Key(0x27) | PanelEv::Key(0xBB) | PanelEv::Key(0x6B) => Some((p.sel, 1)),
                PanelEv::Key(0x0D) | PanelEv::Key(0x20) => Some((p.sel, 0)),
                PanelEv::Key(_) => None,
                PanelEv::Click(x, y) => {
                    let (x, y) = (x as f32 / p.k, y as f32 / p.k);
                    (0..n).find(|&i| y >= panel_row_y(i) && y < panel_row_y(i) + 38.0).map(|i| {
                        p.sel = i;
                        let d = if i == 0 && x >= PANEL_W - 168.0 && x < PANEL_W - 136.0 {
                            -1
                        } else if i == 0 && x >= PANEL_W - 62.0 && x < PANEL_W - 30.0 {
                            1
                        } else {
                            0
                        };
                        (i, d)
                    })
                }
            };
            let Some((row, d)) = act else { continue };
            let before = p.m;
            match row {
                0 => {
                    // 0.05 steps up to 1, 0.1 above
                    let step = if (d > 0 && p.m.sens < 0.999) || (d < 0 && p.m.sens <= 1.001) { 0.05 } else { 0.1 };
                    p.m.sens = (((p.m.sens + d as f32 * step) * 100.0).round() / 100.0).clamp(0.05, 5.0);
                }
                1 => p.m.invert = !p.m.invert,
                2 => p.m.on = !p.m.on,
                3 if d == 0 => p.m = MouseCtl { sens: SENS_DEFAULT, invert: false, on: true },
                4 if d == 0 => close = true,
                _ => {}
            }
            if p.m != before {
                save_mouse_ctl(p.m);
            }
        }
        if close {
            self.panel_close(true);
        } else {
            self.panel_draw();
        }
    }

    fn tray_events(&mut self, el: &ActiveEventLoop) {
        let ask = TRAY_ASK.swap(0, Ordering::Relaxed);
        if ask & 16 != 0 {
            self.panel_toggle();
        }
        if ask & 32 != 0 {
            self.panel_events();
        }
        if ask & 4 != 0 {
            if let Some(t) = &self.tray {
                t.add();
            }
        }
        if ask & 2 != 0 {
            el.exit();
            return;
        }
        if ask & 1 != 0 {
            self.show();
        }
    }
    fn t(&self) -> f32 {
        self.start.elapsed().as_secs_f32()
    }
    fn action(&mut self, id: &'static str, el: &ActiveEventLoop) {
        let t = self.t();
        let work = self.work.clone();
        let elist = engines();
        let ei = self.engine.load(Ordering::Relaxed).min(elist.len() - 1);
        let eng = elist[ei];
        let r = self.r.as_mut().unwrap();
        // VI-BR-PORT: after an update the shader cache moves to the new folder named in vibr-cache.txt.
        let cache = std::fs::read_to_string(work.join("vibr-cache.txt")).ok().map(|s| s.trim().trim_start_matches('\u{feff}').to_string()).filter(|s| !s.is_empty());
        let cache: &'static str = cache.map(leak).unwrap_or("vibr-cache-1129");
        let with_cache = |args: &'static [&'static str]| -> Vec<&'static str> { args.iter().map(|a| if *a == "vibr-cache-1129" { cache } else { *a }).collect() };
        let st = self.status.lock().unwrap().clone();
        // a second action to run after this one (WHAT'S NEW > UPDATE NOW, HOME > REBUILD)
        let mut follow: Option<&'static str> = None;
        if matches!(id, "play" | "preload" | "build") && eng.play.0.is_empty() {
            // nothing installed yet (a fresh download): ADD A BUILD is on the BUILDS page
            r.toast("ADD A BUILD FIRST", t);
            self.settings.page = 1;
            return;
        }
        match id {
            "close" if self.settings.install_mode => r.close_at = t,
            "close" => {
                if self.settings.l_saved.close_to_tray && self.tray.is_some() && self.snapshot.is_none() {
                    self.pending_hide = Some(false);
                } else {
                    r.close_at = t;
                }
            }
            "min" => {
                if let Some(w) = &self.window {
                    w.set_minimized(true)
                }
            }
            "play" => {
                // The selected build, no time limit, in its own window. The launcher stays open
                // so the live figures can be watched.
                // First PLAY on this PC (no game settings saved yet): settings picked for this PC.
                let mut picked = false;
                if !st.any_game && !menu_file().exists() {
                    let (g, _) = best_settings(&self.settings.gpu, vram_gb(), screen_px(), mem_now().ram, &self.settings.g_saved);
                    if save_game_settings(&g).is_ok() {
                        self.settings.g_saved = g.clone();
                        self.settings.g_draft = g;
                        picked = true;
                    }
                }
                // A build never preloaded preloads its shaders first (the launch script does it, then plays).
                let script = if FsPath::new(eng.play.0).is_absolute() { PathBuf::from(eng.play.0) } else { work.join(eng.play.0) };
                let first = eng.name != VIBR.name && st.pre_note == "NOT RUN" && std::fs::read_to_string(&script).is_ok_and(|s| s.contains("PreloadFirst"));
                let mut args = with_cache(eng.play.1);
                if first {
                    args.push("-PreloadFirst");
                }
                if st.any_game {
                    r.toast("A GAME IS ALREADY RUNNING", t);
                } else if run_script(&work, eng.play.0, &args, true).is_some() {
                    let what = if first { "FIRST PLAY: PRELOADING SHADERS, THEN THE GAME STARTS".to_string() } else { format!("STARTING {}", eng.name) };
                    r.toast(&if picked { format!("SET UP FOR THIS PC.  {what}") } else { what }, t);
                    self.override_game = !first;
                    self.override_pre = first;
                    self.override_until = t + 5.0;
                    if self.settings.l_saved.hide_playing && self.tray.is_some() {
                        self.pending_hide = Some(true);
                    }
                } else {
                    r.toast("LAUNCH SCRIPT NOT FOUND", t);
                }
            }
            "preload" => {
                if run_script(&work, eng.preload.0, &with_cache(eng.preload.1), false).is_some() {
                    r.toast("PRELOAD STARTED", t);
                    self.override_pre = true;
                    self.override_until = t + 5.0;
                } else {
                    r.toast("LAUNCH SCRIPT NOT FOUND", t);
                }
            }
            "build" => {
                // the same job as REBUILD on the build's card (tracked there, one at a time)
                follow = st.repos.iter().position(|row| row.name == eng.name).and_then(|i| REPO_UP.get(i).copied());
            }
            "nav_home" => {
                self.settings.open = false;
                self.settings.page = 0;
            }
            "nav_builds" | "nav_builds_up" | "change_build" => {
                self.settings.open = false;
                self.settings.page = 1;
                let busy = st.repos.iter().any(|x| repo_busy(&x.state));
                if t - self.last_check > 120.0 && !busy {
                    self.last_check = t;
                    run_script(&work, "mk-repos.ps1", &["-Check"], true);
                }
            }
            "close_game" => {
                // one press: the game's own close (as its X), forced after 6 s if it hangs
                if !st.any_game {
                    r.toast("NO GAME IS OPEN", t);
                } else if r.close_armed > t {
                    r.toast("ALREADY CLOSING THE GAME", t);
                } else {
                    r.close_armed = t + 10.0;
                    close_game(false);
                    r.toast("CLOSING THE GAME", t);
                }
            }
            "pre_tip" => follow = Some("preload"),
            "pre_later" => {
                // NOT NOW: the tip stays away for this build until it changes (an update or rebuild)
                let stamp = st.caps.iter().find(|c| c.0 == eng.name).map(|c| c.1.exe.clone()).unwrap_or_default();
                let p = mk_dir().join("preload-later.txt");
                let mut text = std::fs::read_to_string(&p).unwrap_or_default();
                text.push_str(&format!("{}|{stamp}\n", eng.name));
                let _ = std::fs::write(&p, text);
                r.toast("OK. PRELOAD IS STILL ON THE BUILD'S CARD", t);
            }
            _ if id.starts_with("pre_") || id.starts_with("dlss_") => {
                let dl = id.starts_with("dlss_");
                let i: usize = id[if dl { 5 } else { 4 }..].parse().unwrap_or(99);
                let name = st.repos.get(i).map(|x| x.name.clone()).unwrap_or_default();
                if dl {
                    // NVIDIA's DLSS files, once, shared by every build
                    let _ = std::fs::write(work.join("repo-status").join("_dlss.txt"), "BUSY|starting|");
                    self.status.lock().unwrap().dlss_job = "BUSY|starting|".into();
                    run_script(&work, "mk-repos.ps1", &["-GetDlss"], true);
                    r.toast("GETTING NVIDIA'S DLSS FILES (ABOUT 70 MB)", t);
                } else if let Some(next) = elist.iter().position(|e| e.name == name) {
                    // preload that build: pick it, then PRELOAD
                    self.engine.store(next, Ordering::Relaxed);
                    let _ = std::fs::write(engine_file(&work), elist[next].name);
                    follow = Some("preload");
                }
            }
            _ if id.starts_with("card_") => {
                // pick that build; HOME then shows it with PLAY
                let i: usize = id[5..].parse().unwrap_or(99);
                let name = st.repos.get(i).map(|x| x.name.clone());
                if let Some(next) = name.and_then(|n| elist.iter().position(|e| e.name == n)) {
                    self.engine.store(next, Ordering::Relaxed);
                    let _ = std::fs::write(engine_file(&work), elist[next].name);
                    let old = self.status.lock().unwrap().clone();
                    *self.status.lock().unwrap() = Status { engine: next, repos: old.repos, adding: old.adding, drives: old.drives, lasts: old.lasts, ready: old.ready, any_game: old.any_game, ..Status::default() };
                    r.toast(&format!("{} SELECTED", elist[next].name), t);
                    self.settings.page = 0;
                } else {
                    r.toast("THAT BUILD HAS NO LAUNCH SETUP YET", t);
                }
            }
            "repo_check" => {
                self.last_check = t;
                for row in self.status.lock().unwrap().repos.iter_mut().filter(|x| !repo_busy(&x.state)) {
                    row.state = "CHECKING".into();
                    row.pid = None;
                    row.age = 0;
                }
                run_script(&work, "mk-repos.ps1", &["-Check"], true);
                r.toast("CHECKING FOR UPDATES", t);
            }
            "add_setup" => {
                if self.setup.is_none() {
                    self.setup = run_script(&work, "mk-repos.ps1", &["-Setup"], false);
                    self.settings.tools_busy = self.setup.is_some();
                    r.toast(if self.setup.is_some() { "INSTALLING BUILD TOOLS" } else { "SETUP SCRIPT NOT FOUND" }, t);
                }
            }
            "repo_add" => {
                self.settings.tools_missing = missing_tools(&work);
                // open the link box, already filled in if a GitHub link is copied
                let clip = clipboard_text();
                self.settings.add_text = if repo_link(&clip).is_some() { clip.trim().to_string() } else { String::new() };
                self.settings.add_open = true;
                // an old "could not add" message goes away once you try again
                if !st.adding.as_ref().is_some_and(|a| repo_busy(&a.state)) {
                    let _ = std::fs::remove_file(work.join("repo-status").join("_add.txt"));
                    self.status.lock().unwrap().adding = None;
                }
            }
            "add_paste" => {
                let clip = clipboard_text();
                if clip.trim().is_empty() {
                    r.toast("NOTHING COPIED YET", t);
                } else {
                    self.settings.add_text = clip.trim().chars().take(300).collect();
                }
            }
            "add_go" => {
                if let Some((url, owner, repo)) = repo_link(&self.settings.add_text) {
                    self.settings.add_open = false;
                    self.status.lock().unwrap().adding = Some(RepoRow { name: "NEW BUILD".into(), state: "ADDING".into(), note: format!("downloading {owner}/{repo}"), ..RepoRow::default() });
                    let _ = std::fs::write(work.join("repo-status").join("_add.txt"), format!("ADDING|0||downloading {owner}/{repo}|"));
                    run_script(&work, "mk-repos.ps1", &["-Add", &url], true);
                    r.toast(&format!("ADDING {}", repo.to_uppercase()), t);
                }
            }
            "add_close" | "add_cancel" | "add_dim" => self.settings.add_open = false,
            "gate_later" => self.settings.need_game = false,
            "game_pick" => {
                if self.picker.is_none() {
                    self.picker = run_script(&work, "mk-repos.ps1", &["-PickGame"], true);
                }
            }
            _ if id.starts_with("repo_up_") => {
                let i: usize = id[8..].parse().unwrap_or(99);
                let row = st.repos.get(i).cloned();
                if let Some(row) = row.filter(|x| !repo_busy(&x.state)) {
                    let new = row.state == "NEW";
                    // Shown as working at once, so a second click does nothing (the script takes over in a moment).
                    let _ = std::fs::write(work.join("repo-status").join(format!("{}.txt", row.name)), format!("UPDATING|0|{}|starting|", row.head));
                    if let Some(x) = self.status.lock().unwrap().repos.get_mut(i) {
                        x.state = "UPDATING".into();
                        x.note = "starting".into();
                        x.pid = None;
                        x.age = 0;
                    }
                    let name = leak(row.name.clone());
                    run_script(&work, "mk-repos.ps1", &[if new { "-Update" } else { "-Build" }, name], true);
                    r.toast(&format!("{} {}", if new { "UPDATING" } else { "REBUILDING" }, row.name), t);
                }
            }
            "self_update" => {
                // the script downloads it, waits for this launcher to close, swaps the exe and starts it
                let exe = std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default();
                let pid = std::process::id().to_string();
                if st.any_game {
                    r.toast("CLOSE THE GAME FIRST", t);
                } else if !exe.is_empty() && run_script(&work, "mk-repos.ps1", &["-SelfUpdate", leak(exe), "-WaitPid", leak(pid)], true).is_some() {
                    r.toast("UPDATING THE LAUNCHER", t);
                    r.close_at = t + 0.8;
                } else {
                    r.toast("COULD NOT START THE UPDATE", t);
                }
            }
            "inst_change" => {
                if self.inst_pick.is_none() {
                    use std::os::windows::process::CommandExt;
                    let cmd = "Add-Type -AssemblyName System.Windows.Forms; $d = New-Object System.Windows.Forms.FolderBrowserDialog; $d.Description = 'Pick where Project MK goes (a big drive: builds are about 10 GB each).'; $d.ShowNewFolderButton = $true; if ($d.ShowDialog((New-Object System.Windows.Forms.Form -Property @{ TopMost = $true })) -eq 'OK') { [Console]::Out.Write($d.SelectedPath) }";
                    self.inst_pick = std::process::Command::new("powershell")
                        .args(["-NoProfile", "-STA", "-ExecutionPolicy", "Bypass", "-Command", cmd])
                        .stdout(std::process::Stdio::piped())
                        .creation_flags(0x0800_0000)
                        .spawn()
                        .ok();
                }
            }
            "inst_go" => {
                let dir = PathBuf::from(self.settings.install_dir.trim());
                if in_onedrive(&dir) {
                    self.settings.inst_err = "PICK A FOLDER OUTSIDE ONEDRIVE".into();
                } else {
                    let mut text = Text::load();
                    match install_to(&dir, &mut text) {
                        Ok(exe) => {
                            r.toast("INSTALLED. STARTING PROJECT MK", t);
                            self.launch_after = Some(exe);
                            r.close_at = t + 0.6;
                        }
                        Err(e) => self.settings.inst_err = e,
                    }
                }
            }
            _ if id.starts_with("mng_") => {
                self.settings.manage_idx = id[4..].parse().unwrap_or(0);
                self.settings.manage_open = true;
                self.settings.del_armed = 0.0;
            }
            "m_close" | "m_cancel" | "m_dim" => self.settings.manage_open = false,
            "m_log" | "m_runs" | "m_folder" | "runs" => {
                // the build's newest run log (Notepad), its run folder, or its own folder
                let name = if id == "runs" { eng.name.to_string() } else { st.repos.get(self.settings.manage_idx).map(|x| x.name.clone()).unwrap_or_default() };
                let Some(e) = elist.iter().find(|e| e.name == name) else { return };
                let run = newest(&runs_dir(&work, e), e.runs.1, true);
                let log = run.as_ref().map(|d| d.join("stderr.log")).filter(|p| p.exists());
                match (id, run, log) {
                    ("m_folder", _, _) => {
                        let dir = e.runs.0.map(|p| PathBuf::from(p).parent().map(|x| x.to_path_buf()).unwrap_or_default()).unwrap_or_else(|| work.join("VI-BR-PORT"));
                        let _ = std::process::Command::new("explorer.exe").arg(dir).spawn();
                    }
                    ("m_runs", Some(d), _) => {
                        let _ = std::process::Command::new("explorer.exe").arg(d).spawn();
                    }
                    (_, _, Some(l)) => {
                        let _ = std::process::Command::new("notepad.exe").arg(l).spawn();
                    }
                    (_, Some(d), None) => {
                        let _ = std::process::Command::new("explorer.exe").arg(d).spawn();
                    }
                    _ => r.toast("NO RUNS YET", t),
                }
            }
            "m_backup" | "m_restore" | "m_import" => {
                let name = st.repos.get(self.settings.manage_idx).map(|x| x.name.clone()).unwrap_or_default();
                let job = match id { "m_backup" => "backup", "m_restore" => "restore", _ => "import" };
                let _ = std::fs::write(work.join("repo-status").join("_saves.txt"), "BUSY|starting|");
                self.status.lock().unwrap().saves_msg = "BUSY|starting|".into();
                self.status.lock().unwrap().saves_age = 0;
                if run_script(&work, "mk-repos.ps1", &["-Saves", leak(name), "-Do", job], true).is_some() {
                    r.toast(match job { "backup" => "BACKING UP SAVES", "restore" => "PICK THE BACKUP TO PUT BACK", _ => "PICK WHERE THE SAVES COME FROM" }, t);
                } else {
                    r.toast("SCRIPT NOT FOUND", t);
                }
            }
            "m_delete" => {
                let Some(row) = st.repos.get(self.settings.manage_idx).cloned() else { return };
                if self.settings.del_armed <= t {
                    self.settings.del_armed = t + 4.0;
                    r.toast("PRESS AGAIN TO CONFIRM", t);
                } else {
                    self.settings.del_armed = 0.0;
                    self.settings.manage_open = false;
                    let _ = std::fs::write(work.join("repo-status").join(format!("{}.txt", row.name)), format!("DELETING|0|{}|starting|", row.head));
                    if let Some(x) = self.status.lock().unwrap().repos.get_mut(self.settings.manage_idx) {
                        x.state = "DELETING".into();
                        x.note = "backing up its saves, then deleting".into();
                        x.pid = None;
                        x.age = 0;
                    }
                    run_script(&work, "mk-repos.ps1", &["-Delete", leak(row.name.clone())], true);
                    r.toast(&format!("DELETING {}", row.name), t);
                }
            }
            "pagefile" => {
                // the steps, next to Windows' own Virtual memory window
                let m = st.mem;
                let ram_mb = ((m.ram.round() as u32).max(8) * 1024).min(65536);
                let max_mb = (ram_mb * 3 / 2).min(98304);
                let text = format!(
                    "Your page file is small for this PC: {:.0} GB of room (RAM plus page file) for {:.0} GB of RAM.\nThe game can run out of memory and go black (0x8007000E).\n\nTo fix it, in the Performance Options window that opens:\n\n1. Open the Advanced tab, then press Change... under Virtual memory.\n2. Untick \"Automatically manage paging file size for all drives\".\n3. Pick a fast drive with at least {} GB free and choose Custom size.\n4. Initial size: {}   Maximum size: {}   (MB), then press Set and OK.\n5. Restart the PC.",
                    m.limit, m.ram, max_mb / 1024 + 4, ram_mb, max_mb
                );
                std::thread::spawn(move || {
                    use windows_sys::Win32::UI::WindowsAndMessaging::{MessageBoxW, MB_ICONINFORMATION, MB_OK, MB_SETFOREGROUND, MB_TOPMOST};
                    let _ = std::process::Command::new("SystemPropertiesPerformance.exe").spawn();
                    unsafe { MessageBoxW(std::ptr::null_mut(), wide(&text).as_ptr(), wide("Project MK: page file").as_ptr(), MB_OK | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND) };
                });
            }
            _ if id.starts_with("set_tab_") => self.settings.tab = id[8..].parse::<u8>().unwrap_or(0).min(2),
            "l_keep_10" | "l_keep_30" | "l_keep_0" => self.settings.l_draft.keep_runs = id[7..].parse().unwrap_or(10),
            "set_best" => {
                let (g, why) = best_settings(&self.settings.gpu, vram_gb(), screen_px(), mem_now().ram, &self.settings.g_draft);
                self.settings.g_draft = g;
                self.settings.best_why = why;
            }
            "set_builds_folder" => {
                if self.builds_pick.is_none() {
                    self.builds_pick = run_script(&work, "mk-repos.ps1", &["-PickBuildsFolder"], true);
                }
            }
            "set_open_root" => {
                let _ = std::process::Command::new("explorer.exe").arg(&self.settings.root).spawn();
            }
            "settings" => {
                self.settings.g_saved = load_game_settings();
                self.settings.g_draft = self.settings.g_saved.clone();
                self.settings.l_saved = load_prefs();
                self.settings.l_draft = self.settings.l_saved;
                self.settings.best_why.clear();
                self.settings.repos = repos_root(&self.settings.root);
                self.settings.open = true;
            }
            "set_close" | "set_cancel" | "set_dim" => {
                self.settings.open = false;
                self.settings.best_why.clear();
            }
            "l_close_0" | "l_close_1" => self.settings.l_draft.close_to_tray = id == "l_close_1",
            "l_play_0" | "l_play_1" => self.settings.l_draft.hide_playing = id == "l_play_1",
            "set_save" => match save_game_settings(&self.settings.g_draft).and_then(|_| save_prefs(&LauncherPrefs { told: load_prefs().told, ..self.settings.l_draft })) {
                Ok(()) => {
                    self.settings.g_saved = self.settings.g_draft.clone();
                    self.settings.l_saved = self.settings.l_draft;
                    self.settings.open = false;
                    self.settings.best_why.clear();
                    r.toast("SETTINGS SAVED", t);
                }
                Err(_) => r.toast("COULD NOT SAVE SETTINGS", t),
            },
            "g_s" | "g_x" => {
                let d = &mut self.settings.g_draft;
                d.series_x = id == "g_x";
                // Series S has no ultra performance / DLAA picture: move to the nearest it has
                if !d.series_x && !GDLSS_S.contains(&d.dlss) {
                    d.dlss = if d.dlss == 1 { 2 } else { 4 };
                }
            }
            "g_dlss_prev" | "g_dlss_next" => {
                let d = &mut self.settings.g_draft;
                let allowed: Vec<usize> = if d.series_x { (0..GDLSS.len()).collect() } else { GDLSS_S.to_vec() };
                let i = allowed.iter().position(|v| *v == d.dlss).unwrap_or(0);
                let n = allowed.len();
                d.dlss = allowed[if id == "g_dlss_next" { (i + 1) % n } else { (i + n - 1) % n }];
            }
            _ if id.starts_with("news_") && id[5..].parse::<usize>().is_ok() => {
                let i: usize = id[5..].parse().unwrap_or(0);
                let name = st.repos.get(i).map(|r| r.name.clone()).unwrap_or_default();
                self.settings.news_lines = load_news(&work, &name);
                self.settings.news_idx = i;
                self.settings.news_open = true;
            }
            "news_close" | "news_cancel" | "news_dim" => self.settings.news_open = false,
            "patch" => {
                self.settings.open = false;
                self.settings.patch_lines = patch_notes(&work);
                self.settings.patch_scroll = 0;
                self.settings.patch_open = !self.settings.patch_open;
            }
            "patch_close" | "patch_close2" | "patch_dim" => self.settings.patch_open = false,
            "patch_github" => {
                let _ = std::process::Command::new("explorer").arg("https://github.com/MKonline08/project-mk-launcher/releases").spawn();
            }
            "news_update" => {
                self.settings.news_open = false;
                follow = REPO_UP.get(self.settings.news_idx).copied();
            }
            _ if id.starts_with("g_fg_") => self.settings.g_draft.fg = id[5..].parse::<u32>().unwrap_or(0).min(self.settings.fg_max.max(2)),
            _ if id.starts_with("g_res_") => self.settings.g_draft.res = id[6..].parse().unwrap_or(0),
            _ if id.starts_with("g_fps_") => self.settings.g_draft.fps = id[6..].parse().unwrap_or(3),
            _ if id.starts_with("g_disp_") => self.settings.g_draft.display = id[7..].parse::<usize>().unwrap_or(0).min(1),
            _ if id.starts_with("g_ov_") => self.settings.g_draft.overlay = id[5..].parse::<usize>().unwrap_or(0).min(2),
            _ if id.starts_with("g_rt_") => self.settings.g_draft.rt = id[5..].parse::<usize>().unwrap_or(0).min(2),
            _ if id.starts_with("g_blur_") => self.settings.g_draft.blur = id[7..].parse::<usize>().unwrap_or(0).min(1),
            _ => {}
        }
        if let Some(next) = follow {
            self.action(next, el);
        }
    }
    fn logical_mouse(&self) -> (f32, f32) {
        let r = self.r.as_ref().unwrap();
        (self.mouse.0 * W / r.pw as f32, self.mouse.1 * H / r.ph as f32)
    }
    fn redraw(&mut self, el: &ActiveEventLoop) {
        let (Some(window), Some(surface), Some(r)) = (self.window.clone(), self.surface.as_mut(), self.r.as_mut()) else { return };
        let t = self.start.elapsed().as_secs_f32();
        let mut st = self.status.lock().unwrap().clone();
        if self.snapshot.is_some() && std::env::args().any(|a| a == "--demo-warn") {
            // screenshots only: how the warnings look
            st.mem = Mem { ram: 31.8, ram_free: 6.0, limit: 40.0, commit_free: 12.0 };
            st.problem = "OUT OF MEMORY (0x8007000E): THE PAGE FILE IS TOO SMALL".into();
            if let Some(n) = st.repos.first().map(|r| r.name.clone()) {
                st.diags.push((n, st.problem.clone()));
            }
        }
        let ei = self.engine.load(Ordering::Relaxed).min(engines().len() - 1);
        if st.engine != ei {
            // The status thread has not looked at the newly selected engine yet.
            st = Status { engine: ei, ready: st.ready, drives: st.drives, repos: st.repos, adding: st.adding, lasts: st.lasts, any_game: st.any_game, ..Status::default() };
        }
        // INSTALL TOOLS: when its window closes, look again at what is there.
        if let Some(child) = self.setup.as_mut() {
            if let Ok(Some(_)) = child.try_wait() {
                self.setup = None;
                self.settings.tools_busy = false;
                self.settings.tools_missing = missing_tools(&self.work);
                if self.settings.tools_missing.is_empty() {
                    r.toast("BUILD TOOLS READY", t);
                }
            }
        }
        // The game-folder picker: when it closes, look once at what was chosen.
        if let Some(child) = self.picker.as_mut() {
            if let Ok(Some(code)) = child.try_wait() {
                self.picker = None;
                let ok = game_folder_ok();
                self.settings.need_game = !ok;
                if ok && code.success() {
                    r.toast("GAME FOLDER SAVED", t);
                }
            }
        }
        // Install folder picker: a chosen folder that already has things in it gets a "Project MK" folder inside.
        if let Some(child) = self.inst_pick.as_mut() {
            if let Ok(Some(_)) = child.try_wait() {
                let mut out = String::new();
                if let Some(mut so) = child.stdout.take() {
                    let _ = so.read_to_string(&mut out);
                }
                self.inst_pick = None;
                let p = PathBuf::from(out.trim());
                if !out.trim().is_empty() {
                    let empty = std::fs::read_dir(&p).map(|mut d| d.next().is_none()).unwrap_or(true);
                    let named = p.file_name().is_some_and(|n| n.to_string_lossy().eq_ignore_ascii_case("Project MK"));
                    self.settings.install_dir = if empty || named { p } else { p.join("Project MK") }.to_string_lossy().into_owned();
                    self.settings.inst_err.clear();
                }
            }
        }
        // BUILDS FOLDER picker: when it closes, show what was chosen.
        if let Some(child) = self.builds_pick.as_mut() {
            if let Ok(Some(code)) = child.try_wait() {
                self.builds_pick = None;
                self.settings.repos = repos_root(&self.settings.root);
                self.settings.onedrive = in_onedrive(&self.settings.repos);
                if code.success() {
                    r.toast("NEW BUILDS WILL GO IN THE NEW FOLDER", t);
                }
            }
        }
        // the end of a DELETE BUILD, once
        if st.delete_age < 30 && !st.delete_msg.is_empty() && st.delete_msg != self.last_delete {
            if !self.last_delete.is_empty() || st.delete_age < 10 {
                let f: Vec<&str> = st.delete_msg.splitn(3, '|').collect();
                let name = f.get(1).copied().unwrap_or("");
                r.toast(&if f[0] == "OK" { if st.delete_msg.contains("taken off the list (") { format!("{name} TAKEN OFF THE LIST") } else { format!("{name} DELETED, SAVES BACKED UP") } } else { "SOME FILES COULD NOT BE DELETED".to_string() }, t);
            }
            self.last_delete = st.delete_msg.clone();
        }
        if let Some(note) = self.start_note.take() {
            r.toast(&note, t);
        }
        // A build that just finished installing or updating, can preload and is not preloaded: offer it.
        for row in &st.repos {
            let was = self.row_states.insert(row.name.clone(), row.state.clone());
            let just_built = was.as_deref().is_some_and(|w| matches!(w, "BUILDING" | "UPDATING" | "ADDING")) && row.state == "OK" && row.note.contains("built");
            if just_built {
                // a build just added is the one you want to play: pick it
                if row.note.contains("added") && !st.any_game {
                    if let Some(i) = engines().iter().position(|e| e.name == row.name) {
                        self.engine.store(i, Ordering::Relaxed);
                        let _ = std::fs::write(engine_file(&self.work), &row.name);
                    }
                }
                // a quiet note (the tip on HOME and the card say the rest), never a box in the way
                let cp = st.caps.iter().find(|c| c.0 == row.name).map(|c| c.1.clone()).unwrap_or_default();
                if !matches!(cp.preload.as_str(), "none" | "unknown" | "") && cp.pre != "ok" {
                    r.toast(&format!("{} IS READY. PRELOAD IT FOR A QUICKER, SMOOTHER START", row.name), t);
                } else {
                    r.toast(&format!("{} IS READY", row.name), t);
                }
            }
        }
        // the end of GET DLSS, once
        if st.dlss_age < 30 && st.dlss_job != self.last_dlss && !st.dlss_job.starts_with("BUSY") && !st.dlss_job.is_empty() {
            if !self.last_dlss.is_empty() {
                r.toast(if st.dlss_job.starts_with("OK") { "DLSS FILES READY FOR EVERY BUILD" } else { "COULD NOT GET THE DLSS FILES (SEE BUILDS)" }, t);
            }
            self.last_dlss = st.dlss_job.clone();
        } else if self.last_dlss.is_empty() {
            self.last_dlss = st.dlss_job.clone();
        }
        // SETTINGS greys out DLSS for a build that has none, and says when NVIDIA's files are missing
        let ename = engines().get(ei).map(|e| e.name).unwrap_or("");
        self.settings.build_dlss = match st.caps.iter().find(|c| c.0 == ename).map(|c| &c.1) {
            Some(c) if c.preload != "unknown" && !c.dlss => 2,
            Some(c) if c.dlss && !c.dlss_files => 3,
            _ => 0,
        };
        // Controller: the focused control looks hovered, and the ring follows it.
        r.focus = if self.pad_mode { self.focus } else { None };
        r.pad_hint = self.pad_mode && (self.pad_idx.is_some() || self.snapshot.is_some());
        if t < self.override_until {
            st.game |= self.override_game;
            st.pre |= self.override_pre;
        }
        if r.close_at > 0.0 && t > r.close_at + 0.65 {
            el.exit();
            return;
        }
        let build = st.build.clone();
        let hover = if self.pad_mode { self.focus } else { self.hover };
        let pm = r.render(t, &st, hover, &build, &mut self.settings);
        let (w, h) = (pm.width(), pm.height());
        if let (Some(nw), Some(nh)) = (NonZeroU32::new(w), NonZeroU32::new(h)) {
            let _ = surface.resize(nw, nh);
            if let Ok(mut buf) = surface.buffer_mut() {
                for (dst, px) in buf.iter_mut().zip(pm.pixels()) {
                    *dst = ((px.red() as u32) << 16) | ((px.green() as u32) << 8) | px.blue() as u32;
                }
                let _ = buf.present();
            }
        }
        if let Some(p) = &self.snapshot {
            if t > 4.5 {
                let _ = pm.save_png(p);
                el.exit();
            }
        }
        if !self.shown_window {
            window.set_visible(true);
            self.shown_window = true;
            // After an update: this new launcher is up and showing, so the old one it replaced can go.
            if self.snapshot.is_none() {
                if let Ok(exe) = std::env::current_exe() {
                    let mut old = exe.into_os_string();
                    old.push(".old");
                    let _ = std::fs::remove_file(old);
                }
            }
        }
        // keep the controller focus on something that is still there (pages and panels change)
        if self.pad_mode {
            let targets = self.nav_targets();
            if !self.focus.is_some_and(|f| targets.iter().any(|h| h.0 == f)) {
                self.focus = Self::default_focus(&targets);
            }
        }
    }

    /// What the controller can move between: the clickable controls of the top layer
    /// (an open panel or the first-start box hides what is under it).
    fn nav_targets(&self) -> Vec<(&'static str, f32, f32, f32, f32)> {
        let Some(r) = self.r.as_ref() else { return Vec::new() };
        let start = r.hits.iter().rposition(|h| matches!(h.id, "set_dim" | "news_dim" | "add_dim" | "gate_dim" | "m_dim" | "inst_dim" | "patch_dim")).map(|i| i + 1).unwrap_or(0);
        r.hits[start..]
            .iter()
            .filter(|h| h.on && !matches!(h.id, "min" | "close" | "set_panel" | "news_panel" | "add_panel" | "set_dim" | "news_dim" | "add_dim" | "m_panel" | "m_dim"))
            .map(|h| (h.id, h.x, h.y, h.w, h.h))
            .collect()
    }
    fn default_focus(targets: &[(&'static str, f32, f32, f32, f32)]) -> Option<&'static str> {
        ["inst_go", "game_pick", "add_paste", "play", "card_0", "repo_add", "set_tab_0", "m_backup", "news_update", "news_cancel"]
            .iter()
            .find_map(|p| targets.iter().find(|h| h.0 == *p).map(|h| h.0))
            .or_else(|| targets.first().map(|h| h.0))
    }
    /// Moves the focus to the nearest control in a direction (1 up, 2 down, 4 left, 8 right).
    fn pad_move(&mut self, dir: u16) {
        let targets = self.nav_targets();
        let Some(cur) = self.focus.and_then(|f| targets.iter().find(|h| h.0 == f).copied()) else {
            self.focus = Self::default_focus(&targets);
            return;
        };
        let (cx, cy) = (cur.1 + cur.3 / 2.0, cur.2 + cur.4 / 2.0);
        let best = targets
            .iter()
            .filter(|h| h.0 != cur.0)
            .filter_map(|h| {
                // distance to the nearest edge along the move, the centre offset across it
                let (hx, hy) = (h.1 + h.3 / 2.0, h.2 + h.4 / 2.0);
                let (main, side) = match dir {
                    1 => (cur.2 - (h.2 + h.4), (hx - cx).abs()),
                    2 => (h.2 - (cur.2 + cur.4), (hx - cx).abs()),
                    4 => (cur.1 - (h.1 + h.3), (hy - cy).abs()),
                    _ => (h.1 - (cur.1 + cur.3), (hy - cy).abs()),
                };
                (main > -6.0).then_some((main.max(0.0) + side * 1.6, h.0))
            })
            .min_by(|a, b| a.0.total_cmp(&b.0));
        if let Some((_, id)) = best {
            self.focus = Some(id);
        }
    }
    /// Reads the first connected Xbox-style controller (only while the launcher has focus,
    /// so playing the game never clicks anything here).
    fn poll_pad(&mut self, el: &ActiveEventLoop) {
        use windows_sys::Win32::UI::Input::XboxController::{XInputGetState, XINPUT_STATE};
        let now = Instant::now();
        let mut s: XINPUT_STATE = unsafe { std::mem::zeroed() };
        let idx = match self.pad_idx {
            Some(i) if unsafe { XInputGetState(i, &mut s) } == 0 => i,
            _ => {
                // asking empty slots is slow: look for a controller every 2 s only
                if now < self.pad_scan {
                    return;
                }
                self.pad_scan = now + Duration::from_secs(2);
                match (0..4u32).find(|&i| unsafe { XInputGetState(i, &mut s) } == 0) {
                    Some(i) => i,
                    None => {
                        self.pad_idx = None;
                        return;
                    }
                }
            }
        };
        if self.pad_idx.is_none() {
            // just connected: ignore what is already held
            self.pad_idx = Some(idx);
            self.pad_prev = s.Gamepad.wButtons;
            return;
        }
        let g = s.Gamepad;
        let mut b = g.wButtons;
        const DZ: i16 = 18000;
        if g.sThumbLY > DZ { b |= 1 }
        if g.sThumbLY < -DZ { b |= 2 }
        if g.sThumbLX < -DZ { b |= 4 }
        if g.sThumbLX > DZ { b |= 8 }
        let pressed = b & !self.pad_prev;
        let mut dirs = pressed & 0xF;
        let held = b & 0xF;
        if pressed & 0xF != 0 {
            self.pad_rep = now + Duration::from_millis(380);
        } else if held != 0 && now >= self.pad_rep {
            dirs = held;
            self.pad_rep = now + Duration::from_millis(110);
        }
        self.pad_prev = b;
        if dirs == 0 && pressed == 0 {
            return;
        }
        self.last_input = now;
        if !self.pad_mode {
            // first press only wakes the focus ring
            self.pad_mode = true;
            self.focus = Self::default_focus(&self.nav_targets());
            return;
        }
        for d in [1u16, 2, 4, 8] {
            if dirs & d != 0 {
                self.pad_move(d);
            }
        }
        let st = self.status.lock().unwrap().clone();
        if pressed & 0x1000 != 0 {
            // A: press the focused control
            if let Some(id) = self.focus.filter(|f| self.nav_targets().iter().any(|h| h.0 == *f)) {
                self.action(id, el);
            }
        }
        if pressed & 0x2000 != 0 {
            // B: back out of whatever is open
            if self.settings.patch_open {
                self.settings.patch_open = false;
            } else if self.settings.add_open {
                self.settings.add_open = false;
            } else if self.settings.manage_open {
                self.settings.manage_open = false;
            } else if self.settings.news_open {
                self.settings.news_open = false;
            } else if self.settings.open {
                self.settings.open = false;
            } else if self.settings.need_game {
                self.settings.need_game = false;
            } else if self.settings.page != 0 {
                self.settings.page = 0;
            }
        }
        if pressed & 0x0300 != 0 && !self.settings.need_game {
            // LB / RB: HOME and BUILDS
            self.settings.open = false;
            self.settings.news_open = false;
            self.action(if pressed & 0x0200 != 0 { "nav_builds" } else { "nav_home" }, el);
        }
        if pressed & 0x0010 != 0 && self.settings.page == 0 && !self.settings.open && st.ready && !st.game && !st.pre && !st.any_game {
            // START: play
            self.action("play", el);
        }
        if pressed & 0x8000 != 0 && !self.settings.need_game {
            // Y: settings
            self.settings.news_open = false;
            self.action("settings", el);
        }
    }
}

impl ApplicationHandler for App {
    fn resumed(&mut self, el: &ActiveEventLoop) {
        if self.window.is_some() {
            return;
        }
        let mut text = Text::load();
        let attrs = Window::default_attributes()
            .with_title(TITLE)
            .with_decorations(false)
            .with_resizable(false)
            .with_visible(false)
            .with_inner_size(LogicalSize::new(W as f64, H as f64))
            .with_window_icon(window_icon(&mut text));
        if self.snapshot.is_none() && !self.settings.install_mode {
            self.tray = Tray::new(&mut text);
        }
        let window = Rc::new(el.create_window(attrs).expect("window"));
        if let Some(m) = window.current_monitor().or_else(|| window.primary_monitor()) {
            let (ms, mp, ws) = (m.size(), m.position(), window.outer_size());
            window.set_outer_position(PhysicalPosition::new(mp.x + (ms.width as i32 - ws.width as i32) / 2, mp.y + (ms.height as i32 - ws.height as i32) / 2));
        }
        round_corners(&window);
        let ctx = softbuffer::Context::new(window.clone()).expect("softbuffer context");
        let surface = softbuffer::Surface::new(&ctx, window.clone()).expect("softbuffer surface");
        let size = window.inner_size();
        self.r = Some(Renderer::new(size.width.max(1), size.height.max(1)));
        self.surface = Some(surface);
        self.window = Some(window);
        self.start = Instant::now();
    }

    fn window_event(&mut self, el: &ActiveEventLoop, _id: WindowId, ev: WindowEvent) {
        match ev {
            WindowEvent::CloseRequested => {
                if self.settings.l_saved.close_to_tray && self.tray.is_some() && self.snapshot.is_none() {
                    self.pending_hide = Some(false);
                } else {
                    el.exit();
                }
            }
            WindowEvent::RedrawRequested => self.redraw(el),
            WindowEvent::Resized(size) => {
                if size.width > 0 && size.height > 0 {
                    if let Some(r) = &self.r {
                        if r.pw != size.width || r.ph != size.height {
                            let (toast, toast_t, close_at) = (r.toast.clone(), r.toast_t, r.close_at);
                            let mut nr = Renderer::new(size.width, size.height);
                            nr.toast = toast;
                            nr.toast_t = toast_t;
                            nr.close_at = close_at;
                            self.r = Some(nr);
                        }
                    }
                }
            }
            WindowEvent::Focused(f) => self.focused = f,
            WindowEvent::Occluded(o) => self.occluded = o,
            WindowEvent::MouseWheel { delta, .. } => {
                // PATCH NOTES scrolls (a few lines a notch)
                if self.settings.patch_open {
                    let dy = match delta {
                        winit::event::MouseScrollDelta::LineDelta(_, y) => y,
                        winit::event::MouseScrollDelta::PixelDelta(p) => p.y as f32 / 40.0,
                    };
                    let max = self.settings.patch_lines.len().saturating_sub(6) as i32;
                    self.settings.patch_scroll = (self.settings.patch_scroll as i32 - (dy * 3.0).round() as i32).clamp(0, max) as usize;
                    self.last_input = Instant::now();
                    if let Some(w) = &self.window {
                        w.request_redraw();
                    }
                }
            }
            WindowEvent::CursorMoved { position, .. } => {
                let moved = (position.x as f32 - self.mouse.0).abs() + (position.y as f32 - self.mouse.1).abs() > 2.0;
                if moved {
                    self.pad_mode = false;
                    self.last_input = Instant::now();
                }
                self.mouse = (position.x as f32, position.y as f32);
                let (x, y) = self.logical_mouse();
                let hit = self.r.as_ref().and_then(|r| r.hit_at(x, y)).map(|h| (h.id, h.on));
                self.hover = hit.map(|h| h.0);
                if let Some(w) = &self.window {
                    w.set_cursor(if matches!(hit, Some((_, true))) { CursorIcon::Pointer } else { CursorIcon::Default });
                }
            }
            WindowEvent::CursorLeft { .. } => self.hover = None,
            WindowEvent::ModifiersChanged(m) => self.ctrl = m.state().control_key(),
            WindowEvent::KeyboardInput { event, .. } => {
                use winit::keyboard::{Key, NamedKey};
                if event.state != ElementState::Pressed {
                    return;
                }
                self.last_input = Instant::now();
                if self.settings.add_open {
                    // typing into the link box
                    let s = &mut self.settings;
                    match &event.logical_key {
                        Key::Named(NamedKey::Escape) => s.add_open = false,
                        Key::Named(NamedKey::Enter) => self.action("add_go", el),
                        Key::Named(NamedKey::Backspace) if self.ctrl => s.add_text.clear(),
                        Key::Named(NamedKey::Backspace) => {
                            s.add_text.pop();
                        }
                        Key::Character(ch) if self.ctrl && ch.eq_ignore_ascii_case("v") => self.action("add_paste", el),
                        _ if !self.ctrl => {
                            if let Some(text) = &event.text {
                                for c in text.chars().filter(|c| !c.is_control() && !c.is_whitespace()) {
                                    if s.add_text.chars().count() < 300 {
                                        s.add_text.push(c);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                    return;
                }
                if event.logical_key == Key::Named(NamedKey::Escape) {
                    self.settings.manage_open = false;
                    self.settings.open = false;
                    self.settings.news_open = false;
                    self.settings.need_game = false;
                }
            }
            WindowEvent::MouseInput { state, button: MouseButton::Left, .. } => {
                self.last_input = Instant::now();
                self.pad_mode = false;
                let (x, y) = self.logical_mouse();
                let hit = self.r.as_ref().and_then(|r| r.hit_at(x, y)).map(|h| (h.id, h.on));
                match state {
                    ElementState::Pressed => match hit {
                        Some((id, _)) => self.down = Some(id),
                        None => {
                            if y < 64.0 {
                                if let Some(w) = &self.window {
                                    let _ = w.drag_window();
                                }
                            }
                        }
                    },
                    ElementState::Released => {
                        if let Some((id, true)) = hit {
                            if self.down == Some(id) {
                                self.action(id, el);
                            }
                        }
                        self.down = None;
                    }
                }
            }
            _ => {}
        }
    }

    fn user_event(&mut self, el: &ActiveEventLoop, _: ()) {
        self.tray_events(el);
    }

    fn about_to_wait(&mut self, el: &ActiveEventLoop) {
        self.tray_events(el);
        self.f8_sync();
        self.cursor_guard();
        let overlay = self.overlay_tick();
        // a newer launcher: looked for every 15 minutes while it runs (and at every start)
        if self.snapshot.is_none() && self.launcher_check.elapsed() > Duration::from_secs(900) {
            self.launcher_check = Instant::now();
            run_script(&self.work, "mk-repos.ps1", &["-CheckLauncher"], true);
        }
        // Memory almost full while playing (the game's memory grows): a note by the clock, once a game.
        let (game, pre, full) = self.status.lock().map(|s| (s.any_game, s.pre, s.any_game && (s.mem.nearly_full() || s.problem.starts_with("OUT OF MEMORY")))).unwrap_or((false, false, false));
        if full && !self.mem_told {
            self.mem_told = true;
            if let Some(tr) = &self.tray {
                tr.note("Memory is almost full", "Save and restart the game to get your fps back. A bigger page file helps (see HOME in the launcher).");
            }
        } else if !game {
            self.mem_told = false;
        }
        if let Some(for_game) = self.pending_hide.take() {
            self.hide(for_game);
        }
        if self.hidden {
            // In the tray: nothing to draw. Hidden for a game, look every 2 s whether it closed
            // (or never started); otherwise sleep until the tray icon is clicked.
            if let Some((since, seen)) = self.game_wait {
                if game {
                    self.game_wait = Some((since, true));
                } else if pre && !seen {
                    // shaders preloading before the first play: keep waiting for the game
                    self.game_wait = Some((Instant::now(), false));
                } else if seen || since.elapsed() > Duration::from_secs(90) {
                    self.show();
                }
            }
            if self.hidden {
                // (a game in front with mouse look: its mouse lock is looked at twice a second too)
                el.set_control_flow(if overlay || self.mouse_look != 0 {
                    ControlFlow::WaitUntil(Instant::now() + Duration::from_millis(500))
                } else if self.game_wait.is_some() || GAME_ON.load(Ordering::Relaxed) {
                    ControlFlow::WaitUntil(Instant::now() + Duration::from_secs(2))
                } else {
                    ControlFlow::Wait
                });
                return;
            }
        }
        let now = Instant::now();
        if self.focused && self.shown_window {
            self.poll_pad(el);
        }
        if !self.shown_window && self.window.is_some() {
            // a hidden window gets no paint messages: draw the first frame directly, then show it
            self.redraw(el);
        } else if now >= self.next {
            let minimized = self.window.as_ref().is_some_and(|w| w.is_minimized().unwrap_or(false));
            if !minimized && !self.occluded {
                if let Some(w) = &self.window {
                    w.request_redraw();
                }
            }
            // Frame rate: smooth while something moves or you are using it, slow when it just
            // sits there, very slow behind the game (its live figures change every 1.5 s anyway).
            let t = self.t();
            let set = &self.settings;
            let moving = t < 4.5
                || self.r.as_ref().is_some_and(|r| r.close_at > 0.0 || t - r.toast_t < 3.0)
                || (set.anim - if set.open { 1.0 } else { 0.0 }).abs() > 0.004
                || (set.news_anim - if set.news_open { 1.0 } else { 0.0 }).abs() > 0.004
                || (set.patch_anim - if set.patch_open { 1.0 } else { 0.0 }).abs() > 0.004
                || (set.manage_anim - if set.manage_open { 1.0 } else { 0.0 }).abs() > 0.004
                || set.del_armed > t
                || set.add_open
                || (set.page_anim - set.page as f32).abs() > 0.004;
            let recent = now.duration_since(self.last_input) < Duration::from_secs(3);
            let game = self.status.lock().map(|s| s.any_game).unwrap_or(false);
            let ms = if minimized || self.occluded {
                250
            } else if !self.focused {
                if game { 500 } else { 200 }
            } else if moving || recent {
                16
            } else {
                // nothing moving and no input: the sunset's slow drift needs no more than this
                66
            };
            self.next = now + Duration::from_millis(ms);
        }
        // the controller is read every 16 ms while focused, whatever the frame rate
        let mut wake = if self.focused { self.next.min(now + Duration::from_millis(16)) } else { self.next };
        if overlay {
            wake = wake.min(now + Duration::from_millis(500));
        }
        el.set_control_flow(ControlFlow::WaitUntil(wake));
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let (root, moved) = find_root();
    if let Some(i) = args.iter().position(|a| a == "--write-icon") {
        let path = args.get(i + 1).map(PathBuf::from).unwrap_or_else(|| root.join("project-mk.ico"));
        let mut text = Text::load();
        let _ = write_ico(&make_icon(256, &mut text), &path);
        return;
    }
    let snapshot = args.iter().position(|a| a == "--snapshot").and_then(|i| args.get(i + 1)).map(PathBuf::from);
    if args.iter().any(|a| a == "--uninstall") {
        uninstall(args.iter().any(|a| a == "--quiet"));
        return;
    }
    // --install-to <folder>: install without the screen (scripts, tests)
    if let Some(dir) = args.iter().position(|a| a == "--install-to").and_then(|i| args.get(i + 1)) {
        let mut text = Text::load();
        std::process::exit(if install_to(FsPath::new(dir), &mut text).is_ok() { 0 } else { 1 });
    }
    // started by the install screen: let it close first
    if let Some(pid) = args.iter().position(|a| a == "--wait-pid").and_then(|i| args.get(i + 1)).and_then(|v| v.parse().ok()) {
        wait_for_pid(pid);
    }
    let me = std::env::current_exe().unwrap_or_default();
    let exe_dir = me.parent().map(|p| p.to_path_buf()).unwrap_or_default();
    // the folder this exe would use on its own (not the remembered one)
    let own = if moved { exe_dir.clone() } else { root.clone() };
    let installed = installed_dir();
    let mut install_mode = snapshot.is_some() && (args.iter().any(|a| a == "--install-screen") || (moved && installed.is_none()));
    if snapshot.is_none() {
        match &installed {
            // A downloaded copy while Project MK is installed elsewhere: open the installed one. It never
            // copies itself over it (an unsigned exe replacing an installed program and its shortcuts looks
            // like malware to Windows Defender): updates come from the setup or the launcher's UPDATE.
            Some(l) if !same_dir(l, &own) && !has_builds(&own) => {
                let _ = std::process::Command::new(l.join(EXE_NAME)).current_dir(l).spawn();
                return;
            }
            // the installed launcher: keep its Apps-list entry (version) current
            Some(l) if same_dir(l, &own) => register_install(l),
            _ => {}
        }
        if installed.is_none() {
            // Not installed yet: always the install screen first. When builds are already in a
            // launcher folder (this one or the remembered one), it suggests that folder, so
            // installing keeps them all and replaces the old launcher.
            install_mode = true;
        }
        // what this start decided (kept short), to see why on a PC we can't look at
        let log = mk_dir().join("start-log.txt");
        let old = std::fs::read_to_string(&log).unwrap_or_default();
        let keep: Vec<&str> = old.lines().rev().take(30).collect::<Vec<_>>().into_iter().rev().collect();
        let line = format!("v{VERSION} exe={} root={} moved={moved} installed={:?} install_screen={install_mode}", me.display(), root.display(), installed);
        let _ = std::fs::create_dir_all(mk_dir());
        let _ = std::fs::write(&log, format!("{}\n{line}\n", keep.join("\n")).trim_start());
    }
    // the install screen runs even while an older launcher is open (installing closes that one)
    if snapshot.is_none() && !install_mode && !single_instance() {
        return;
    }
    let work = root.join("work");
    let status = Arc::new(Mutex::new(Status::default()));
    let engine = Arc::new(AtomicUsize::new(0));
    if !install_mode {
        unpack_scripts(&work);
        sync_engines(&work);
        engine.store(load_engine(&work), Ordering::Relaxed);
        let (w, e, s) = (work.clone(), engine.clone(), status.clone());
        std::thread::spawn(move || status_thread(w, e, s));
    }
    let gpu = gpu_name();
    let settings = SettingsUi {
        open: args.iter().any(|a| a == "--open-settings"),
        anim: 0.0,
        g_draft: load_game_settings(),
        g_saved: load_game_settings(),
        fg_max: fg_max(&gpu),
        l_draft: load_prefs(),
        l_saved: load_prefs(),
        gpu,
        news_open: args.iter().any(|a| a == "--news"),
        news_anim: 0.0,
        news_idx: 0,
        add_open: args.iter().any(|a| a == "--add"),
        add_anim: 0.0,
        add_text: args.iter().position(|a| a == "--add-text").and_then(|i| args.get(i + 1)).cloned().unwrap_or_default(),
        news_lines: if args.iter().any(|a| a == "--news") { load_news(&work, "VI-BR-PORT") } else { Vec::new() },
        page: if args.iter().any(|a| a == "--open-repos" || a == "--builds") { 1 } else { 0 },
        page_anim: if args.iter().any(|a| a == "--open-repos" || a == "--builds") { 1.0 } else { 0.0 },
        need_game: !install_mode && (!game_folder_ok() || args.iter().any(|a| a == "--first-run")),
        tools_missing: missing_tools(&work),
        tools_busy: false,
        tab: if args.iter().any(|a| a == "--launcher-tab") { 1 } else if args.iter().any(|a| a == "--display-tab") { 2 } else { 0 },
        best_why: if snapshot.is_some() && args.iter().any(|a| a == "--best") { best_settings(&gpu_name(), vram_gb(), screen_px(), mem_now().ram, &load_game_settings()).1 } else { Vec::new() },
        manage_open: args.iter().any(|a| a == "--manage"),
        manage_anim: 0.0,
        manage_idx: 0,
        del_armed: 0.0,
        repos: repos_root(&root),
        onedrive: in_onedrive(&repos_root(&root)),
        root: root.clone(),
        install_mode,
        install_dir: if moved || has_builds(&root) { root.to_string_lossy().into_owned() } else { default_install_dir().to_string_lossy().into_owned() },
        home_builds: (moved || has_builds(&root)).then(|| root.to_string_lossy().into_owned()),
        patch_open: args.iter().any(|a| a == "--patch-notes"),
        patch_anim: 0.0,
        patch_scroll: 0,
        patch_lines: if args.iter().any(|a| a == "--patch-notes") { patch_notes(&work) } else { Vec::new() },
        build_dlss: 0,
        inst_err: String::new(),
    };
    // Look for updates once at every start (fetch only; nothing is changed until UPDATE is pressed).
    if snapshot.is_none() && !install_mode {
        run_script(&work, "mk-repos.ps1", &["-Check"], true);
    }
    let el = EventLoop::new().expect("event loop");
    let _ = WAKE.set(Mutex::new(el.create_proxy()));
    let mut app = App {
        last_check: 0.0,
        picker: None,
        setup: None,
        pad_mode: args.iter().any(|a| a == "--pad"),
        focus: None,
        pad_idx: None,
        pad_prev: 0,
        pad_scan: Instant::now(),
        pad_rep: Instant::now(),
        last_input: Instant::now(),
        focused: true,
        ctrl: false,
        occluded: false,
        work,
        status,
        engine,
        snapshot,
        window: None,
        surface: None,
        r: None,
        start: Instant::now(),
        mouse: (0.0, 0.0),
        hover: None,
        down: None,
        next: Instant::now(),
        shown_window: false,
        override_until: 0.0,
        override_game: false,
        override_pre: false,
        settings,
        tray: None,
        hidden: false,
        pending_hide: None,
        game_wait: None,
        builds_pick: None,
        mem_told: false,
        last_delete: String::new(),
        start_note: moved.then(|| "USING YOUR BUILDS FROM THE LAST FOLDER THE LAUNCHER RAN IN".to_string()),
        inst_pick: None,
        launch_after: None,
        row_states: HashMap::new(),
        last_dlss: String::new(),
        overlay: None,
        overlay_t: Instant::now(),
        panel: None,
        f8_on: false,
        mouse_look: 0,
        guard_box: None,
        vram_total: vram_gb(),
        launcher_check: Instant::now(),
        fps_hist: std::collections::VecDeque::new(),
        hist_pid: 0,
    };
    let _ = el.run_app(&mut app);
    // installed: start the installed launcher (it waits for this one to be gone)
    if let Some(exe) = app.launch_after.take() {
        drop(app);
        let _ = std::process::Command::new(&exe).args(["--wait-pid", &std::process::id().to_string()]).current_dir(exe.parent().unwrap_or(FsPath::new("."))).spawn();
    }
}
