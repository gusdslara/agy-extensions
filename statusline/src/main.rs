//! Status line do Antigravity CLI (`agy`): uso do plano (5h/7d), outras sessões esperando,
//! e repos/branches/PRs trabalhados na sessão ativa — com suporte nativo ao tmux multi-janela/sessão.
//!
//! Uso:
//!   agy-statusline                  barra ANSI para terminal atual
//!   agy-statusline --statusline     linha dentro do próprio agy (lê no stdin o JSON que ele envia)
//!   agy-statusline --tmux [...]     2ª row do tmux, só com um painel do agy em foco
//!   agy-statusline --watch          painel ao vivo no terminal (atualiza a cada 5s)
//!   agy-statusline --install        configura o settings.json do agy e, se houver tmux, o ~/.tmux.conf
//!   agy-statusline --uninstall      desfaz o --install

use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::os::unix::process::CommandExt;
use std::path::{Component, Path, PathBuf};
use std::process::{Command, Stdio};
use std::time::{SystemTime, UNIX_EPOCH};

const TZ_OFF: i64 = -4 * 3600; // GMT-4
const USAGE_TTL: f64 = 60.0; // segundos entre consultas a `agy usage`
const PR_TTL: f64 = 60.0; // segundos entre consultas ao GitHub
const FALLBACK_COLS: usize = 100;
const TITLE_MAX: usize = 28;
const NAME_MIN: usize = 24;
const NAME_MAX: usize = 60;
const IDLE_MAX: f64 = 2.0 * 3600.0;
const TAIL_BYTES: u64 = 1024 * 1024;
const DIAS: [&str; 7] = ["seg", "ter", "qua", "qui", "sex", "sáb", "dom"];
const MAINS: [&str; 5] = ["main", "master", "develop", "dev", "HEAD"];

type Rgb = (u8, u8, u8);
const GREEN: Rgb = (86, 211, 100);
const PURPLE: Rgb = (188, 140, 255);
const RED: Rgb = (255, 123, 114);
const RED_DIM: Rgb = (218, 54, 51);
const GRAY: Rgb = (177, 186, 196);
const YELLOW: Rgb = (227, 179, 65);
const BLUE: Rgb = (121, 192, 255);
const ORANGE: Rgb = (232, 132, 84);
const TMUX_BG: &str = "#161b22";
const TMUX_FG: &str = "#e6edf3";

#[derive(Clone, Copy, PartialEq, Eq)]
enum OutputMode {
    Ansi,
    Tmux,
}

fn c(mode: OutputMode, rgb: Rgb, s: &str) -> String {
    match mode {
        OutputMode::Ansi => format!("\x1b[38;2;{};{};{}m{}\x1b[0m", rgb.0, rgb.1, rgb.2, s),
        OutputMode::Tmux => {
            let escaped = s.replace('#', "##");
            format!("#[fg=#{:02x}{:02x}{:02x},bg={TMUX_BG}]{escaped}#[fg={TMUX_FG},bg={TMUX_BG}]", rgb.0, rgb.1, rgb.2)
        }
    }
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_secs_f64()).unwrap_or(0.0)
}
fn home() -> PathBuf {
    PathBuf::from(std::env::var("HOME").unwrap_or_else(|_| "/tmp".into()))
}
fn agy_dir() -> PathBuf {
    std::env::var("AGY_CONFIG_DIR")
        .ok()
        .filter(|d| !d.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| home().join(".gemini/antigravity-cli"))
}
fn cache_dir() -> PathBuf {
    home().join(".cache/agy-statusline")
}
fn hash(s: &str) -> String {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(0x100000001b3);
    }
    format!("{:012x}", h & 0xffff_ffff_ffff)
}
fn run(args: &[&str], cwd: &str) -> Option<String> {
    let o = Command::new(args[0])
        .args(&args[1..])
        .current_dir(cwd)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()?;
    if o.status.success() {
        Some(String::from_utf8_lossy(&o.stdout).trim().to_string())
    } else {
        None
    }
}
fn rjson(p: &Path) -> Option<Value> {
    serde_json::from_str(&fs::read_to_string(p).ok()?).ok()
}
fn wjson(p: &Path, v: &Value) {
    if let Some(d) = p.parent() {
        let _ = fs::create_dir_all(d);
    }
    let tmp = p.with_extension(format!("tmp{}", std::process::id()));
    if fs::write(&tmp, v.to_string()).is_ok() {
        let _ = fs::rename(&tmp, p);
    }
}

// ---------- largura do terminal e medição de texto ----------
#[repr(C)]
struct WinSize {
    row: u16,
    col: u16,
    xpixel: u16,
    ypixel: u16,
}
extern "C" {
    fn ioctl(fd: std::ffi::c_int, request: std::ffi::c_ulong, ...) -> std::ffi::c_int;
}
#[cfg(any(target_os = "macos", target_os = "ios", target_os = "freebsd"))]
const TIOCGWINSZ: std::ffi::c_ulong = 0x4008_7468;
#[cfg(not(any(target_os = "macos", target_os = "ios", target_os = "freebsd")))]
const TIOCGWINSZ: std::ffi::c_ulong = 0x5413;

fn tty_cols() -> Option<usize> {
    use std::os::unix::io::AsRawFd;
    let ask = |fd: i32| -> Option<usize> {
        let mut ws = WinSize { row: 0, col: 0, xpixel: 0, ypixel: 0 };
        let r = unsafe { ioctl(fd, TIOCGWINSZ, &mut ws as *mut WinSize) };
        let _ = (ws.row, ws.xpixel, ws.ypixel);
        if r == 0 && ws.col > 0 { Some(ws.col as usize) } else { None }
    };
    if let Ok(f) = fs::File::open("/dev/tty") {
        if let Some(n) = ask(f.as_raw_fd()) {
            return Some(n);
        }
    }
    ask(2)
}
fn term_cols() -> usize {
    if let Some(n) = std::env::var("COLUMNS").ok().and_then(|v| v.trim().parse::<usize>().ok()).filter(|n| *n > 0) {
        return n;
    }
    if let Some(n) = tty_cols() {
        return n;
    }
    FALLBACK_COLS
}
fn char_width(ch: char) -> usize {
    let u = ch as u32;
    if u < 0x20 || (0x7f..0xa0).contains(&u) {
        return 0;
    }
    if (0x300..=0x36f).contains(&u) || (0x200b..=0x200f).contains(&u) || (0xfe00..=0xfe0f).contains(&u) || u == 0x20e3 {
        return 0;
    }
    const WIDE: [(u32, u32); 46] = [
        (0x1100, 0x115f), (0x231a, 0x231b), (0x23e9, 0x23ec), (0x23f0, 0x23f0), (0x23f3, 0x23f3), (0x25fd, 0x25fe),
        (0x2614, 0x2615), (0x2648, 0x2653), (0x267f, 0x267f), (0x2693, 0x2693), (0x26a1, 0x26a1), (0x26aa, 0x26ab),
        (0x26bd, 0x26be), (0x26c4, 0x26c5), (0x26ce, 0x26ce), (0x26d4, 0x26d4), (0x26ea, 0x26ea), (0x26f2, 0x26f3),
        (0x26f5, 0x26f5), (0x26fa, 0x26fa), (0x26fd, 0x26fd), (0x2705, 0x2705), (0x270a, 0x270b), (0x2728, 0x2728),
        (0x274c, 0x274c), (0x274e, 0x274e), (0x2753, 0x2755), (0x2757, 0x2757), (0x2795, 0x2797), (0x27b0, 0x27b0),
        (0x27bf, 0x27bf), (0x2b1b, 0x2b1c), (0x2b50, 0x2b50), (0x2b55, 0x2b55), (0x2e80, 0x303e), (0x3041, 0xa4cf),
        (0xac00, 0xd7a3), (0xf900, 0xfaff), (0xfe30, 0xfe6f), (0xff00, 0xff60), (0xffe0, 0xffe6), (0x1f004, 0x1f004),
        (0x1f0cf, 0x1f0cf), (0x1f18e, 0x1f19a), (0x1f200, 0x1faff), (0x20000, 0x3fffd),
    ];
    if WIDE.iter().any(|(a, b)| (*a..=*b).contains(&u)) { 2 } else { 1 }
}

/// Percorre texto ignorando sequências ANSI (CSI/OSC) e tags tmux `#[...]` na medição visual.
fn walk_visible(s: &str, mut f: impl FnMut(&str, usize) -> bool) {
    let b = s.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == 0x1b && i + 1 < b.len() {
            let start = i;
            if b[i + 1] == b'[' {
                i += 2;
                while i < b.len() && !(0x40..=0x7e).contains(&b[i]) {
                    i += 1;
                }
                i = (i + 1).min(b.len());
            } else if b[i + 1] == b']' {
                i += 2;
                while i < b.len() && b[i] != 0x07 && !(b[i] == 0x1b && i + 1 < b.len() && b[i + 1] == b'\\') {
                    i += 1;
                }
                i = if i < b.len() && b[i] == 0x07 { i + 1 } else { (i + 2).min(b.len()) };
            } else {
                i += 2;
            }
            if !f(&s[start..i], 0) {
                return;
            }
            continue;
        }
        if b[i] == b'#' && i + 1 < b.len() && b[i + 1] == b'[' {
            let start = i;
            i += 2;
            while i < b.len() && b[i] != b']' {
                i += 1;
            }
            i = (i + 1).min(b.len());
            if !f(&s[start..i], 0) {
                return;
            }
            continue;
        }
        if b[i] == b'#' && i + 1 < b.len() && b[i + 1] == b'#' {
            if !f("##", 1) {
                return;
            }
            i += 2;
            continue;
        }
        let ch = s[i..].chars().next().unwrap();
        let n = ch.len_utf8();
        if !f(&s[i..i + n], char_width(ch)) {
            return;
        }
        i += n;
    }
}
fn vis_width(s: &str) -> usize {
    let mut w = 0;
    walk_visible(s, |_, cw| {
        w += cw;
        true
    });
    w
}
fn truncate_vis(s: &str, max: usize, mode: OutputMode) -> String {
    if vis_width(s) <= max {
        return s.to_string();
    }
    let (mut out, mut w) = (String::new(), 0);
    walk_visible(s, |part, cw| {
        if cw > 0 && w + cw > max.saturating_sub(1) {
            return false;
        }
        out.push_str(part);
        w += cw;
        true
    });
    match mode {
        OutputMode::Ansi => out + "…\x1b[0m\x1b]8;;\x07",
        OutputMode::Tmux => out + "…#[default]",
    }
}

struct Seg {
    head: String,
    items: Vec<String>,
    isep: String,
}
fn seg_width(s: &Seg) -> usize {
    vis_width(&s.head)
        + s.items.iter().map(|i| vis_width(i)).sum::<usize>()
        + vis_width(&s.isep) * s.items.len().saturating_sub(1)
}
fn layout(segs: &[Seg], w: usize, mode: OutputMode) -> Vec<String> {
    let sep = c(mode, GRAY, " │ ");
    let sep_w = 3;
    let (mut lines, mut cur, mut used) = (vec![], String::new(), 0usize);
    for s in segs {
        let sw = seg_width(s);
        if !cur.is_empty() && used + sep_w + sw > w && sw <= w {
            lines.push(std::mem::take(&mut cur));
            used = 0;
        }
        for (k, it) in s.items.iter().enumerate() {
            let mut atom = if k == 0 { format!("{}{}", s.head, it) } else { it.clone() };
            let mut aw = vis_width(&atom);
            if aw > w {
                atom = truncate_vis(&atom, w, mode);
                aw = vis_width(&atom);
            }
            let (sp, spw) = if cur.is_empty() {
                ("", 0)
            } else if k == 0 {
                (sep.as_str(), sep_w)
            } else {
                (s.isep.as_str(), vis_width(&s.isep))
            };
            if !cur.is_empty() && used + spw + aw > w {
                lines.push(std::mem::take(&mut cur));
                cur = atom;
                used = aw;
            } else {
                cur.push_str(sp);
                cur.push_str(&atom);
                used += spw + aw;
            }
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    lines
}

// ---------- uso do plano (`agy usage`, com cache em background) ----------
fn usage_cache() -> PathBuf {
    cache_dir().join("usage.json")
}

fn find_agy_bin() -> String {
    let local = home().join(".local/bin/agy");
    if local.exists() {
        return local.to_string_lossy().into();
    }
    "agy".into()
}

/// Faz parse da saída de `agy usage`:
/// Gemini Models          Weekly Limit Remaining     96%   2026-12-27 15:23 -04
/// Gemini Models          Five Hour Limit Remaining  93%   2026-12-20 20:23 -04
fn parse_agy_usage(out: &str) -> Value {
    let mut gemini = json!({});
    let mut claude = json!({});
    for line in out.lines() {
        let l = line.trim();
        let (target, rest) = if let Some(r) = l.strip_prefix("Gemini Models") {
            (&mut gemini, r.trim())
        } else if let Some(r) = l.strip_prefix("Claude and GPT models") {
            (&mut claude, r.trim())
        } else {
            continue;
        };
        let win = if rest.contains("Five Hour Limit") {
            "five_hour"
        } else if rest.contains("Weekly Limit") {
            "seven_day"
        } else {
            continue;
        };
        let tokens: Vec<&str> = rest.split_whitespace().collect();
        let Some(pct_idx) = tokens.iter().position(|t| t.ends_with('%')) else { continue };
        let Ok(rem) = tokens[pct_idx].trim_end_matches('%').parse::<f64>() else { continue };
        let used = (100.0 - rem).clamp(0.0, 100.0);
        let reset_str = if pct_idx + 2 < tokens.len() {
            format!("{} {}", tokens[pct_idx + 1], tokens[pct_idx + 2])
        } else {
            String::new()
        };
        target[win] = json!({
            "used_percentage": used,
            "remaining_percentage": rem,
            "reset_local": reset_str,
        });
    }
    json!({
        "ts": now(),
        "gemini": gemini,
        "claude": claude,
    })
}

fn refresh_usage() {
    let agy = find_agy_bin();
    let cache = usage_cache();
    if let Some(out) = run(&[&agy, "usage"], "/") {
        let parsed = parse_agy_usage(&out);
        if parsed["gemini"]["five_hour"].is_object() || parsed["claude"]["five_hour"].is_object() {
            wjson(&cache, &parsed);
        }
    }
    let _ = fs::remove_file(cache.with_extension("lock"));
}

fn get_usage() -> Value {
    let p = usage_cache();
    let d = rjson(&p);
    let stale = d.as_ref().map(|v| now() - v["ts"].as_f64().unwrap_or(0.0) > USAGE_TTL).unwrap_or(true);
    if stale {
        spawn_bg(&["--refresh-usage"], &p);
    }
    d.unwrap_or_else(|| json!({}))
}

/// Epoch -> "2026-12-20 20:23" em GMT-4, o formato que `agy usage` imprime.
fn local_stamp(epoch: i64) -> String {
    let t = epoch + TZ_OFF;
    let (days, sec) = (t.div_euclid(86400), t.rem_euclid(86400));
    let z = days + 719468;
    let (era, doe) = (z.div_euclid(146097), z.rem_euclid(146097));
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + if m <= 2 { 1 } else { 0 };
    format!("{:04}-{:02}-{:02} {:02}:{:02}", y, m, d, sec / 3600, sec % 3600 / 60)
}

/// Uso a partir do campo `quota` que o agy envia à statusLine. None se ele não trouxer nenhuma janela conhecida.
fn usage_from_quota(q: &Value) -> Option<Value> {
    let mut out = json!({"gemini": {}, "claude": {}});
    let mut any = false;
    for (bucket, group, win) in [
        ("gemini-5h", "gemini", "five_hour"),
        ("gemini-weekly", "gemini", "seven_day"),
        ("3p-5h", "claude", "five_hour"),
        ("3p-weekly", "claude", "seven_day"),
    ] {
        let Some(rem) = q[bucket]["remaining_fraction"].as_f64() else { continue };
        let reset = q[bucket]["reset_time"].as_str().and_then(iso_epoch).map(local_stamp).unwrap_or_default();
        out[group][win] = json!({"used_percentage": ((1.0 - rem) * 100.0).clamp(0.0, 100.0), "reset_local": reset});
        any = true;
    }
    any.then_some(out)
}

fn format_reset_local(s: &str) -> String {
    // "2026-12-20 20:23"
    if s.len() < 16 {
        return String::new();
    }
    let Some(epoch) = iso_epoch(&format!("{}T{}:00Z", &s[0..10], &s[11..16])) else {
        return s[11..16].to_string();
    };
    let day = epoch.div_euclid(86400);
    let today = (now() as i64 + TZ_OFF).div_euclid(86400);
    let hm = &s[11..16];
    if day == today {
        hm.to_string()
    } else {
        format!("{} {}", DIAS[(day + 3).rem_euclid(7) as usize], hm)
    }
}

/// Ícone circular de progresso (1 coluna em fontes monospace).
fn circle_icon(pct: f64) -> &'static str {
    let p = pct.clamp(0.0, 100.0);
    if p < 12.5 {
        "○"
    } else if p < 37.5 {
        "◔"
    } else if p < 62.5 {
        "◑"
    } else if p < 87.5 {
        "◕"
    } else {
        "●"
    }
}

fn usage_segs(u: &Value, width: usize, mode: OutputMode) -> Vec<Seg> {
    let groups: [(&str, &str, &str, Rgb); 2] = [
        ("gemini", "✦ Gem", "✦ Gemini", BLUE),
        ("claude", "✻ Ant", "✻ Anthropic", ORANGE),
    ];
    let mut all_items = vec![];
    let show_reset = width >= 68;
    let show_all_resets = width >= 95;

    for (gkey, short_lbl, long_lbl, gcolor) in groups {
        let glabel = if width >= 95 { long_lbl } else { short_lbl };
        let g = &u[gkey];
        let mut parts = vec![];
        for (wkey, wlabel) in [("five_hour", "5h"), ("seven_day", "7d")] {
            let w = &g[wkey];
            let Some(pct) = w["used_percentage"].as_f64() else { continue };
            let col = if pct < 50.0 { GREEN } else if pct < 80.0 { YELLOW } else { RED };
            let icon = circle_icon(pct);
            let mut s = c(mode, GRAY, &format!("{} ", wlabel))
                + &c(mode, col, &format!("{}{}%", icon, pct.round() as i64));
            if show_reset && (show_all_resets || wkey == "five_hour") {
                if let Some(rl) = w["reset_local"].as_str().filter(|x| !x.is_empty()) {
                    let lbl = format_reset_local(rl);
                    if !lbl.is_empty() {
                        s += &c(mode, GRAY, &format!(" ↻{}", lbl));
                    }
                }
            }
            parts.push(s);
        }
        if !parts.is_empty() {
            all_items.push(c(mode, gcolor, &format!("{} ", glabel)) + &parts.join(" "));
        }
    }
    if all_items.is_empty() {
        all_items.push(c(mode, GRAY, "uso: carregando…"));
    }
    vec![Seg { head: String::new(), items: all_items, isep: c(mode, GRAY, " · ") }]
}

// ---------- git direto nos arquivos ----------
fn toplevel(p: &Path) -> Option<String> {
    let mut d = Some(p);
    while let Some(x) = d {
        if x.as_os_str().len() > 1 && x.join(".git").exists() {
            return Some(x.to_string_lossy().into());
        }
        d = x.parent();
    }
    None
}
fn git_dirs(repo: &str) -> Option<(PathBuf, PathBuf)> {
    let g = Path::new(repo).join(".git");
    if fs::metadata(&g).ok()?.is_dir() {
        return Some((g.clone(), g));
    }
    let txt = fs::read_to_string(&g).ok()?;
    let p = txt.trim().strip_prefix("gitdir:")?.trim();
    let gd = if Path::new(p).is_absolute() { PathBuf::from(p) } else { Path::new(repo).join(p) };
    let common = match fs::read_to_string(gd.join("commondir")) {
        Ok(cd) if Path::new(cd.trim()).is_absolute() => PathBuf::from(cd.trim()),
        Ok(cd) => gd.join(cd.trim()),
        Err(_) => gd.clone(),
    };
    Some((gd, common))
}
fn head_branch(repo: &str) -> Option<String> {
    let (gd, _) = git_dirs(repo)?;
    fs::read_to_string(gd.join("HEAD"))
        .ok()?
        .trim()
        .strip_prefix("ref: refs/heads/")
        .map(String::from)
}
fn branch_exists(repo: &str, name: &str) -> bool {
    let Some((_, common)) = git_dirs(repo) else { return false };
    if common.join("refs/heads").join(name).is_file() || common.join("refs/remotes/origin").join(name).is_file() {
        return true;
    }
    fs::read_to_string(common.join("packed-refs"))
        .map(|t| {
            t.lines()
                .any(|l| l.ends_with(&format!(" refs/heads/{}", name)) || l.ends_with(&format!(" refs/remotes/origin/{}", name)))
        })
        .unwrap_or(false)
}
fn norm_slug(u: &str) -> Option<String> {
    let s = u.trim().trim_end_matches('/');
    let s = s.strip_suffix(".git").unwrap_or(s);
    let parts: Vec<&str> = s.split(['/', ':']).filter(|x| !x.is_empty()).collect();
    if parts.len() < 2 {
        return None;
    }
    Some(format!("{}/{}", parts[parts.len() - 2], parts[parts.len() - 1]).to_lowercase())
}
fn slug_of(repo: &str) -> Option<String> {
    let (_, common) = git_dirs(repo)?;
    let cfg = fs::read_to_string(common.join("config")).ok()?;
    let mut inside = false;
    for l in cfg.lines() {
        let l = l.trim();
        if l.starts_with('[') {
            inside = l.replace(' ', "") == "[remote\"origin\"]";
            continue;
        }
        if inside {
            if let Some((k, v)) = l.split_once('=') {
                if k.trim() == "url" {
                    return norm_slug(v);
                }
            }
        }
    }
    None
}
fn is_slug(k: &str) -> bool {
    !k.starts_with('/') && k.contains('/')
}

fn git_cache(repo: &str) -> PathBuf {
    cache_dir().join(format!("git-{}.json", hash(repo)))
}
fn compute_git(repo: &str) -> Value {
    let branch = run(&["git", "symbolic-ref", "--short", "HEAD"], repo)
        .or_else(|| run(&["git", "rev-parse", "--short", "HEAD"], repo))
        .unwrap_or("?".into());
    let dirty = run(&["git", "--no-optional-locks", "status", "--porcelain"], repo)
        .map(|s| s.lines().count())
        .unwrap_or(0);
    let v = json!({"ts": now(), "branch": branch, "dirty": dirty});
    wjson(&git_cache(repo), &v);
    v
}
fn git_info(repo: &str) -> (String, usize) {
    let p = git_cache(repo);
    let v = match rjson(&p) {
        Some(v) => {
            if now() - v["ts"].as_f64().unwrap_or(0.0) > 5.0 {
                spawn_bg(&["--git", repo], &p);
            }
            v
        }
        None => compute_git(repo),
    };
    let branch = head_branch(repo).unwrap_or_else(|| v["branch"].as_str().unwrap_or("?").to_string());
    (branch, v["dirty"].as_u64().unwrap_or(0) as usize)
}
fn spawn_bg(args: &[&str], cache: &Path) {
    let lock = cache.with_extension("lock");
    let fresh = fs::metadata(&lock)
        .and_then(|m| m.modified())
        .ok()
        .and_then(|t| t.elapsed().ok())
        .map(|e| e.as_secs() < 30)
        .unwrap_or(false);
    if fresh {
        return;
    }
    if let Some(d) = lock.parent() {
        let _ = fs::create_dir_all(d);
    }
    let _ = fs::write(&lock, "");
    if let Ok(exe) = std::env::current_exe() {
        let _ = Command::new(exe)
            .args(args)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .process_group(0)
            .spawn();
    }
}
fn short_names(repos: &[String]) -> Vec<String> {
    let names: Vec<String> = repos
        .iter()
        .map(|r| Path::new(r).file_name().map(|n| n.to_string_lossy().into()).unwrap_or_default())
        .collect();
    let mut count: BTreeMap<&str, usize> = BTreeMap::new();
    for n in &names {
        if let Some(i) = n.find('-') {
            *count.entry(&n[..=i]).or_default() += 1;
        }
    }
    let best = count.into_iter().filter(|(_, k)| *k >= 2).max_by_key(|(_, k)| *k).map(|(p, _)| p.to_string());
    names
        .iter()
        .map(|n| match &best {
            Some(p) if n.starts_with(p.as_str()) && n.len() > p.len() => n[p.len()..].to_string(),
            _ => n.clone(),
        })
        .collect()
}

// ---------- leitura de comandos de shell ----------
fn shell_cmds(src: &str) -> Vec<Vec<String>> {
    let ch: Vec<char> = src.chars().collect();
    let mut cmds: Vec<Vec<String>> = vec![];
    let mut words: Vec<String> = vec![];
    let mut cur = String::new();
    let mut has = false;
    let mut heredocs: Vec<String> = vec![];
    let mut i = 0;
    macro_rules! endw {
        () => {
            if has {
                words.push(std::mem::take(&mut cur));
                has = false;
            }
        };
    }
    macro_rules! endc {
        () => {
            endw!();
            if !words.is_empty() {
                cmds.push(std::mem::take(&mut words));
            }
        };
    }
    while i < ch.len() {
        let ch_i = ch[i];
        match ch_i {
            ' ' | '\t' => {
                endw!();
            }
            '\n' => {
                endc!();
                for delim in std::mem::take(&mut heredocs) {
                    loop {
                        let s = i + 1;
                        if s >= ch.len() {
                            i = ch.len();
                            break;
                        }
                        let mut e = s;
                        while e < ch.len() && ch[e] != '\n' {
                            e += 1;
                        }
                        let line: String = ch[s..e].iter().collect();
                        i = e;
                        if line.trim() == delim || e >= ch.len() {
                            break;
                        }
                    }
                }
            }
            ';' | '|' | '(' | ')' | '`' => {
                endc!();
            }
            '&' => {
                if (i > 0 && ch[i - 1] == '>') || (i + 1 < ch.len() && ch[i + 1] == '>') {
                    cur.push(ch_i);
                    has = true;
                } else {
                    endc!();
                }
            }
            '\'' => {
                has = true;
                i += 1;
                while i < ch.len() && ch[i] != '\'' {
                    cur.push(ch[i]);
                    i += 1;
                }
            }
            '"' => {
                has = true;
                i += 1;
                while i < ch.len() && ch[i] != '"' {
                    if ch[i] == '\\' && i + 1 < ch.len() && matches!(ch[i + 1], '"' | '\\' | '$' | '`' | '\n') {
                        i += 1;
                        if ch[i] != '\n' {
                            cur.push(ch[i]);
                        }
                    } else {
                        cur.push(ch[i]);
                    }
                    i += 1;
                }
            }
            '\\' => {
                if i + 1 < ch.len() {
                    i += 1;
                    if ch[i] != '\n' {
                        cur.push(ch[i]);
                        has = true;
                    }
                }
            }
            '#' if !has => {
                while i < ch.len() && ch[i] != '\n' {
                    i += 1;
                }
                continue;
            }
            '<' if i + 1 < ch.len()
                && ch[i + 1] == '<'
                && !(i + 2 < ch.len() && ch[i + 2] == '<')
                && !(i > 0 && ch[i - 1] == '<') =>
            {
                endw!();
                i += 2;
                if i < ch.len() && ch[i] == '-' {
                    i += 1;
                }
                while i < ch.len() && (ch[i] == ' ' || ch[i] == '\t') {
                    i += 1;
                }
                let mut d = String::new();
                while i < ch.len() && !matches!(ch[i], ' ' | '\t' | '\n' | ';' | '|' | '&' | ')' | '<' | '>') {
                    if !matches!(ch[i], '\'' | '"' | '\\') {
                        d.push(ch[i]);
                    }
                    i += 1;
                }
                if !d.is_empty() {
                    heredocs.push(d);
                }
                continue;
            }
            _ => {
                cur.push(ch_i);
                has = true;
            }
        }
        i += 1;
    }
    if has {
        words.push(cur);
    }
    if !words.is_empty() {
        cmds.push(words);
    }
    cmds
}
fn resolve(dir: &Option<PathBuf>, arg: &str) -> Option<PathBuf> {
    if arg == "-" || arg.contains('$') || arg.contains('*') {
        return None;
    }
    let p = if arg == "~" {
        home()
    } else if let Some(r) = arg.strip_prefix("~/") {
        home().join(r)
    } else if arg.starts_with('/') {
        PathBuf::from(arg)
    } else {
        dir.as_ref()?.join(arg)
    };
    let mut out = PathBuf::new();
    for comp in p.components() {
        match comp {
            Component::ParentDir => {
                out.pop();
            }
            Component::CurDir => {}
            other => out.push(other.as_os_str()),
        }
    }
    Some(out)
}
fn positional<'a>(args: &'a [String], valued: &[&str]) -> Vec<&'a str> {
    let mut out = vec![];
    let mut i = 0;
    while i < args.len() {
        let a = args[i].as_str();
        if a == "--" {
            break;
        }
        if a.starts_with('-') && a.len() > 1 {
            if valued.contains(&a) {
                i += 1;
            }
        } else {
            out.push(a);
        }
        i += 1;
    }
    out
}
fn flag_value<'a>(args: &'a [String], flags: &[&str]) -> Option<&'a str> {
    args.iter().position(|a| flags.contains(&a.as_str())).and_then(|i| args.get(i + 1)).map(|s| s.as_str())
}
fn take_name(s: &str) -> String {
    let n: String = s.chars().take_while(|c| c.is_ascii_alphanumeric() || "._/-+".contains(*c)).collect();
    n.trim_end_matches(['.', '/']).to_string()
}
fn ok_branch(n: &str) -> bool {
    !n.is_empty()
        && n.len() <= 120
        && !n.starts_with('-')
        && !MAINS.contains(&n)
        && n.chars().all(|c| c.is_ascii_alphanumeric() || "._/-+@#".contains(c))
}
fn parse_pr_urls(text: &str, found: &mut BTreeSet<String>) {
    let mut rest = text;
    while let Some(i) = rest.find("github.com/") {
        rest = &rest[i + 11..];
        let mut end = rest.len().min(200);
        while !rest.is_char_boundary(end) {
            end -= 1;
        }
        let seg: Vec<&str> = rest[..end].splitn(5, '/').collect();
        if seg.len() >= 4 && seg[2] == "pull" && !seg[0].is_empty() && !seg[1].is_empty() {
            let num: String = seg[3].chars().take_while(|c| c.is_ascii_digit()).collect();
            if !num.is_empty() {
                found.insert(format!("{}/{}#{}", seg[0], seg[1], num).to_lowercase());
            }
        }
    }
}
fn branches_from_output(text: &str) -> Vec<(String, bool)> {
    let mut out = vec![];
    for (pat, new) in [
        ("Switched to a new branch '", true),
        ("Switched to branch '", false),
        ("Switched to and reset branch '", false),
    ] {
        let mut rest = text;
        while let Some(i) = rest.find(pat) {
            rest = &rest[i + pat.len()..];
            out.push((take_name(rest), new));
        }
    }
    for line in text.lines() {
        let l = line.trim_start();
        if let Some(r) = l.strip_prefix("* [new branch]") {
            let r = r.trim_start();
            let n = take_name(r);
            if take_name(r[n.len()..].trim_start().trim_start_matches("->").trim_start()) == n {
                out.push((n, true));
            }
        }
        if let Some(r) = l.strip_prefix('[') {
            let n = take_name(r);
            let after = r[n.len()..].trim_start().trim_start_matches("(root-commit)").trim_start();
            let sha: String = after.chars().take_while(|c| c.is_ascii_hexdigit()).collect();
            if !n.is_empty() && r[n.len()..].starts_with(' ') && sha.len() >= 7 && after[sha.len()..].starts_with(']') {
                out.push((n, false));
            }
        }
    }
    out
}
fn iso_epoch(s: &str) -> Option<i64> {
    let n = |a: usize, z: usize| s.get(a..z)?.parse::<i64>().ok();
    let (y, m, d, h, mi, se) = (n(0, 4)?, n(5, 7)?, n(8, 10)?, n(11, 13)?, n(14, 16)?, n(17, 19)?);
    let y2 = if m <= 2 { y - 1 } else { y };
    let (era, yoe) = (y2.div_euclid(400), y2.rem_euclid(400));
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some((era * 146097 + doe - 719468) * 86400 + h * 3600 + mi * 60 + se)
}

// ---------- estado da sessão do agy ----------
#[derive(Default)]
struct State {
    offsets: BTreeMap<String, u64>,
    repos: Vec<String>,
    br: BTreeMap<String, BTreeMap<String, bool>>,
    prs: BTreeSet<String>,
    slugs: BTreeMap<String, String>,
    model: String,
}
fn load_state(p: &Path) -> State {
    let v = rjson(p).unwrap_or(json!({}));
    let strs = |x: &Value| -> Vec<String> {
        x.as_array().map(|a| a.iter().filter_map(|s| s.as_str().map(String::from)).collect()).unwrap_or_default()
    };
    let obj = |x: &Value| x.as_object().cloned().unwrap_or_default();
    State {
        offsets: obj(&v["offsets"]).into_iter().map(|(k, x)| (k, x.as_u64().unwrap_or(0))).collect(),
        repos: strs(&v["repos"]),
        br: obj(&v["br"])
            .into_iter()
            .map(|(k, x)| (k, obj(&x).into_iter().map(|(b, n)| (b, n.as_bool().unwrap_or(false))).collect()))
            .collect(),
        prs: strs(&v["prs"]).into_iter().collect(),
        slugs: obj(&v["slugs"]).into_iter().filter_map(|(k, x)| x.as_str().map(|s| (k, s.to_string()))).collect(),
        model: v["model"].as_str().unwrap_or("").to_string(),
    }
}
fn save_state(p: &Path, s: &State) {
    wjson(
        p,
        &json!({
            "offsets": s.offsets,
            "repos": s.repos,
            "br": s.br,
            "prs": s.prs,
            "slugs": s.slugs,
            "model": s.model,
        }),
    );
}

struct Scan<'a> {
    st: &'a mut State,
    proj_dir: String,
    tops: BTreeMap<PathBuf, Option<String>>,
}

/// Remove aspas extras que o transcript do agy coloca em `args.CommandLine` (string JSON-escapada).
fn unquote_arg(s: &str) -> String {
    if s.starts_with('"') && s.ends_with('"') && s.len() >= 2 {
        serde_json::from_str::<String>(s).unwrap_or_else(|_| s[1..s.len() - 1].to_string())
    } else {
        s.to_string()
    }
}

impl Scan<'_> {
    fn top(&mut self, p: &Path) -> Option<String> {
        if let Some(t) = self.tops.get(p) {
            return t.clone();
        }
        let t = toplevel(p);
        self.tops.insert(p.to_path_buf(), t.clone());
        t
    }
    fn key(&mut self, repo: &str) -> String {
        if let Some(s) = self.st.slugs.get(repo) {
            return s.clone();
        }
        match slug_of(repo) {
            Some(s) => {
                self.st.slugs.insert(repo.to_string(), s.clone());
                s
            }
            None => repo.to_string(),
        }
    }
    fn touch(&mut self, repo: &str) {
        if !self.st.repos.iter().any(|r| r == repo) {
            self.st.repos.push(repo.to_string());
        }
    }
    fn branch(&mut self, key: &str, name: &str, new: bool) {
        let name = name.strip_prefix("refs/heads/").unwrap_or(name);
        if !ok_branch(name) {
            return;
        }
        let e = self.st.br.entry(key.to_string()).or_default().entry(name.to_string()).or_insert(false);
        *e = *e || new;
    }
    fn cur_branch(&mut self, repo: &str, key: &str) {
        if let Some(b) = head_branch(repo) {
            self.branch(key, &b, false);
        }
    }
    fn bash(&mut self, cmd: &str) {
        let mut dir: Option<PathBuf> = if self.proj_dir.is_empty() { None } else { Some(PathBuf::from(&self.proj_dir)) };
        for words in shell_cmds(cmd) {
            let mut w: &[String] = &words;
            while let Some(f) = w.first() {
                let assign = f
                    .split_once('=')
                    .map(|(k, _)| !k.is_empty() && k.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
                    .unwrap_or(false);
                if assign || ["{", "!", "then", "do", "else", "if", "while", "time", "sudo", "command", "exec", "env"].contains(&f.as_str()) {
                    w = &w[1..];
                } else {
                    break;
                }
            }
            match w.first().map(|s| s.as_str()) {
                Some("cd") | Some("pushd") => {
                    dir = match w.get(1) {
                        None => Some(home()),
                        Some(a) => resolve(&dir, a),
                    };
                }
                Some("git") => self.git(&w[1..], &dir),
                Some("gh") => self.gh(&w[1..], &dir),
                _ => {}
            }
        }
    }
    fn git(&mut self, a: &[String], dir0: &Option<PathBuf>) {
        let mut dir = dir0.clone();
        let mut i = 0;
        while i < a.len() {
            match a[i].as_str() {
                "-C" => {
                    dir = a.get(i + 1).and_then(|p| resolve(&dir, p));
                    i += 2;
                }
                "-c" => i += 2,
                s if s.starts_with('-') => i += 1,
                _ => break,
            }
        }
        let Some(sub) = a.get(i).map(|s| s.as_str()) else { return };
        let args = &a[i + 1..];
        let has = |f: &[&str]| args.iter().any(|x| f.contains(&x.as_str()));
        let Some(repo) = dir.as_ref().and_then(|d| self.top(d)) else { return };
        let key = self.key(&repo);
        match sub {
            "commit" | "merge" | "rebase" | "cherry-pick" | "revert" | "am" => {
                if has(&["--abort", "--dry-run", "--quit"]) {
                    return;
                }
                self.touch(&repo);
                self.cur_branch(&repo, &key);
            }
            "push" => {
                self.touch(&repo);
                let del = has(&["--delete", "-d"]);
                let pos = positional(args, &["-o", "--push-option", "--repo", "--receive-pack", "--exec"]);
                let mut named = false;
                for r in pos.iter().skip(1) {
                    let src = r.trim_start_matches('+').split(':').next().unwrap_or("");
                    if del || src.is_empty() || src == "HEAD" {
                        continue;
                    }
                    self.branch(&key, src, false);
                    named = true;
                }
                if !named && !del {
                    self.cur_branch(&repo, &key);
                }
            }
            "checkout" => {
                if let Some(n) = flag_value(args, &["-b", "-B", "--orphan"]) {
                    self.branch(&key, n, true);
                } else {
                    let pos = positional(args, &["--conflict", "--pathspec-from-file"]);
                    if pos.len() != 1 {
                        return;
                    }
                    let n = if has(&["-t", "--track"]) { pos[0].strip_prefix("origin/").unwrap_or(pos[0]) } else { pos[0] };
                    if !ok_branch(n) || !branch_exists(&repo, n) {
                        return;
                    }
                    self.branch(&key, n, false);
                }
                self.touch(&repo);
            }
            "switch" => {
                if let Some(n) = flag_value(args, &["-c", "-C", "--create", "--force-create", "--orphan"]) {
                    self.branch(&key, n, true);
                } else {
                    if has(&["-d", "--detach"]) {
                        return;
                    }
                    let pos = positional(args, &["--conflict"]);
                    let Some(n) = pos.first() else { return };
                    let n = n.strip_prefix("origin/").unwrap_or(n);
                    if !ok_branch(n) {
                        return;
                    }
                    self.branch(&key, n, false);
                }
                self.touch(&repo);
            }
            "branch" => {
                let pos = positional(args, &["-u", "--set-upstream-to", "--sort", "--format", "--contains", "--no-contains", "--merged", "--no-merged", "--points-at"]);
                if has(&["-m", "-M", "--move", "-c", "-C", "--copy"]) {
                    let Some(n) = pos.last() else { return };
                    self.branch(&key, n, true);
                } else {
                    let only_create = args.iter().all(|x| !x.starts_with('-') || ["-f", "--force", "-q", "--quiet", "--track", "--no-track", "-t"].contains(&x.as_str()));
                    let Some(n) = pos.first() else { return };
                    if !only_create {
                        return;
                    }
                    self.branch(&key, n, true);
                }
                self.touch(&repo);
            }
            "worktree" => {
                if args.first().map(|s| s.as_str()) != Some("add") {
                    return;
                }
                let rest = &args[1..];
                let pos = positional(rest, &["-b", "-B", "--reason"]);
                let Some(path) = pos.first() else { return };
                let Some(wt) = resolve(&dir, path) else { return };
                if let Some(n) = flag_value(rest, &["-b", "-B"]) {
                    self.branch(&key, n, true);
                } else if let Some(n) = pos.get(1) {
                    self.branch(&key, n.strip_prefix("origin/").unwrap_or(n), false);
                } else if let Some(n) = wt.file_name() {
                    self.branch(&key, &n.to_string_lossy(), true);
                }
                let wt = wt.to_string_lossy().to_string();
                self.st.slugs.insert(wt.clone(), key.clone());
                self.touch(&wt);
            }
            _ => {}
        }
    }
    fn gh(&mut self, a: &[String], dir0: &Option<PathBuf>) {
        if a.first().map(|s| s.as_str()) != Some("pr") {
            return;
        }
        let Some(sub) = a.get(1).map(|s| s.as_str()) else { return };
        if !["create", "merge", "edit", "ready", "close", "reopen", "checkout"].contains(&sub) {
            return;
        }
        let args = &a[2..];
        let rslug = flag_value(args, &["-R", "--repo"])
            .or_else(|| args.iter().find_map(|x| x.strip_prefix("--repo=")))
            .and_then(norm_slug);
        let repo = dir0.as_ref().and_then(|d| self.top(d));
        let rkey = repo.as_ref().map(|r| self.key(r));
        let Some(key) = rslug.clone().or(rkey.clone()) else { return };
        let local = repo.filter(|_| rkey.as_deref() == Some(key.as_str()));
        if let Some(r) = &local {
            self.touch(r);
        }
        if sub == "create" {
            match flag_value(args, &["--head", "-H"]) {
                Some(h) => self.branch(&key, h.rsplit(':').next().unwrap_or(h), false),
                None => {
                    if let Some(r) = &local {
                        self.cur_branch(r, &key);
                    }
                }
            }
            return;
        }
        let is_sel = |x: &str| x.contains("/pull/") || (!x.is_empty() && x.chars().all(|c| c.is_ascii_digit()));
        let sel = match args.first().map(|s| s.as_str()) {
            Some(x) if !x.starts_with('-') => Some(x),
            _ => args.last().map(|s| s.as_str()).filter(|x| is_sel(x)),
        };
        match sel {
            Some(x) if x.contains("/pull/") => parse_pr_urls(x, &mut self.st.prs),
            Some(x) if is_sel(x) => {
                if is_slug(&key) {
                    self.st.prs.insert(format!("{}#{}", key, x));
                }
            }
            Some(x) => self.branch(&key, x.rsplit(':').next().unwrap_or(x), false),
            None => {
                if let Some(r) = &local {
                    self.cur_branch(r, &key);
                }
            }
        }
    }

    fn line(&mut self, line: &str) {
        if line.len() < 20 {
            return;
        }
        let Ok(j) = serde_json::from_str::<Value>(line) else { return };
        match j["type"].as_str() {
            Some("PLANNER_RESPONSE") => {
                if let Some(m) = j["model"].as_str().filter(|s| !s.is_empty()) {
                    self.st.model = m.to_string();
                }
                let Some(calls) = j["tool_calls"].as_array() else { return };
                for tc in calls {
                    let name = tc["name"].as_str().unwrap_or("");
                    let args = &tc["args"];
                    match name {
                        "run_command" => {
                            if let Some(cmd) = args["CommandLine"].as_str() {
                                let clean = unquote_arg(cmd);
                                self.bash(&clean);
                            }
                        }
                        "write_file" | "edit_file" | "write_to_file" | "replace_file_content" | "multi_replace_file_content" => {
                            let f = args["Path"].as_str().or(args["TargetFile"].as_str()).map(unquote_arg);
                            if let Some(fp) = f {
                                if let Some(parent) = Path::new(&fp).parent() {
                                    if let Some(repo) = self.top(parent) {
                                        self.key(&repo);
                                        self.touch(&repo);
                                    }
                                }
                            }
                        }
                        _ => {}
                    }
                }
            }
            Some("GENERIC") => {
                if let Some(txt) = j["content"].as_str() {
                    parse_pr_urls(txt, &mut self.st.prs);
                    for (b, new) in branches_from_output(txt) {
                        if let Some(repo) = self.st.repos.last().cloned() {
                            let key = self.key(&repo);
                            self.branch(&key, &b, new);
                        }
                    }
                }
            }
            Some("USER_INPUT") => {
                if let Some(txt) = j["content"].as_str() {
                    parse_pr_urls(txt, &mut self.st.prs);
                }
            }
            _ => {}
        }
    }
}

fn transcript_path(sid: &str) -> PathBuf {
    agy_dir().join("brain").join(sid).join(".system_generated/logs/transcript.jsonl")
}

fn session_state(sid: &str, proj_dir: &str) -> State {
    let path = cache_dir().join("sessions").join(format!("{}.v1.json", sid));
    let mut st = load_state(&path);
    let tf = transcript_path(sid);
    let fkey = tf.to_string_lossy().to_string();
    if let Ok(mut fh) = fs::File::open(&tf) {
        let size = fh.metadata().map(|m| m.len()).unwrap_or(0);
        let mut off = *st.offsets.get(&fkey).unwrap_or(&0);
        if off > size {
            off = 0;
        }
        if size > off {
            let mut buf = Vec::new();
            if fh.seek(SeekFrom::Start(off)).is_ok() && fh.read_to_end(&mut buf).is_ok() {
                if let Some(last_nl) = buf.iter().rposition(|b| *b == b'\n') {
                    buf.truncate(last_nl + 1);
                    st.offsets.insert(fkey, off + buf.len() as u64);
                    let text = String::from_utf8_lossy(&buf);
                    let mut sc = Scan { st: &mut st, proj_dir: proj_dir.to_string(), tops: BTreeMap::new() };
                    for line in text.lines() {
                        sc.line(line);
                    }
                    save_state(&path, &st);
                }
            }
        }
    }
    st
}

// ---------- PRs ----------
const PR_FIELDS: &str = "number,title,state,isDraft,reviewDecision,headRefName,url,statusCheckRollup";
fn ci_state(pr: &Value) -> &'static str {
    let Some(checks) = pr["statusCheckRollup"].as_array() else { return "" };
    if checks.is_empty() {
        return "";
    }
    let (mut fail, mut pend) = (0, 0);
    for ch in checks {
        let concl = ch["conclusion"].as_str().filter(|s| !s.is_empty()).or(ch["state"].as_str()).unwrap_or("").to_uppercase();
        let status = ch["status"].as_str().unwrap_or("").to_uppercase();
        if ["FAILURE", "ERROR", "TIMED_OUT", "CANCELLED", "ACTION_REQUIRED", "STARTUP_FAILURE"].contains(&concl.as_str()) {
            fail += 1;
        } else if ["IN_PROGRESS", "QUEUED", "PENDING", "WAITING"].contains(&status.as_str())
            || ["PENDING", "EXPECTED", ""].contains(&concl.as_str())
        {
            pend += 1;
        }
    }
    if fail > 0 { "fail" } else if pend > 0 { "pend" } else { "ok" }
}
fn slim(pr: &Value) -> Value {
    json!({"n": pr["number"], "t": pr["title"], "s": pr["state"], "d": pr["isDraft"], "r": pr["reviewDecision"],
           "h": pr["headRefName"], "u": pr["url"], "ci": ci_state(pr)})
}
fn refresh_prs(cache: &Path, slug: &str, wants: &[String]) {
    let mut prs: Vec<Value> = vec![];
    let mut failed = false;
    for w in wants.iter().take(20) {
        let out = if let Some(b) = w.strip_prefix("b:") {
            run(&["gh", "pr", "list", "-R", slug, "--head", b, "--state", "all", "--limit", "5", "--json", PR_FIELDS], "/")
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
        } else if let Some(n) = w.strip_prefix("n:") {
            run(&["gh", "pr", "view", n, "-R", slug, "--json", PR_FIELDS], "/")
                .and_then(|s| serde_json::from_str::<Value>(&s).ok())
                .map(|v| json!([v]))
        } else {
            continue;
        };
        match out.as_ref().and_then(|v| v.as_array()) {
            Some(a) => {
                for p in a {
                    if !prs.iter().any(|x| x["n"] == p["number"]) {
                        prs.push(slim(p));
                    }
                }
            }
            None => failed = true,
        }
    }
    if failed {
        if let Some(old) = rjson(cache) {
            for p in old["prs"].as_array().cloned().unwrap_or_default() {
                if !prs.iter().any(|x| x["n"] == p["n"]) {
                    prs.push(p);
                }
            }
        }
    }
    wjson(cache, &json!({"ts": now(), "want": wants.join(" "), "prs": prs, "ok": !failed}));
    let _ = fs::remove_file(cache.with_extension("lock"));
}
fn get_prs(sid: &str, slug: &str, wants: &[String]) -> Vec<Value> {
    let p = cache_dir().join(format!("prs-{}.json", hash(&format!("{}|{}", sid, slug))));
    let d = rjson(&p);
    let sig = wants.join(" ");
    let stale = d
        .as_ref()
        .map(|d| now() - d["ts"].as_f64().unwrap_or(0.0) > PR_TTL || d["want"].as_str() != Some(sig.as_str()))
        .unwrap_or(true);
    if stale {
        let ps = p.to_string_lossy().to_string();
        let mut a: Vec<&str> = vec!["--refresh", &ps, slug];
        a.extend(wants.iter().map(|s| s.as_str()));
        spawn_bg(&a, &p);
    }
    d.and_then(|d| d["prs"].as_array().cloned()).unwrap_or_default()
}
fn is_open(pr: &Value) -> bool {
    pr["s"].as_str() == Some("OPEN")
}
fn pr_badge(pr: &Value, prefix: &str, nivel: u8, mode: OutputMode) -> String {
    let (col, sym, word) = match pr["s"].as_str().unwrap_or("") {
        "MERGED" => (PURPLE, "◆", "mergeado"),
        "CLOSED" => (RED_DIM, "⊘", "fechado"),
        _ if pr["d"].as_bool().unwrap_or(false) => (GRAY, "◌", "rascunho"),
        _ => match (pr["r"].as_str().unwrap_or(""), pr["ci"].as_str().unwrap_or("")) {
            ("CHANGES_REQUESTED", _) => (RED, "✖", "bloqueante"),
            (_, "fail") => (RED, "✖", "com erro"),
            ("APPROVED", _) => (GREEN, "✔", "aprovado"),
            _ => (GREEN, "●", "aberto"),
        },
    };
    let mut s = String::new();
    if !prefix.is_empty() {
        s += &c(mode, GRAY, &format!("{} ", prefix));
    }
    s += &c(mode, col, &format!("{} #{}", sym, pr["n"].as_i64().unwrap_or(0)));
    if nivel >= 2 {
        let t = pr["t"].as_str().unwrap_or("").trim();
        if !t.is_empty() {
            let short: String = t.chars().take(TITLE_MAX).collect();
            let short = if t.chars().count() > TITLE_MAX { format!("{}…", short.trim_end()) } else { short };
            s += &c(mode, GRAY, &format!(" {}", short));
        }
    }
    if nivel >= 1 {
        s += &c(mode, col, &format!(" {}", word));
        if is_open(pr) {
            match pr["ci"].as_str().unwrap_or("") {
                "fail" if word != "com erro" => s += &c(mode, RED, " CI✖"),
                "pend" => s += &c(mode, YELLOW, " CI…"),
                "ok" => s += &c(mode, GREEN, " CI✔"),
                _ => {}
            }
        }
    }
    if mode == OutputMode::Ansi {
        if let Some(u) = pr["u"].as_str().filter(|u| !u.is_empty()) {
            return format!("\x1b]8;;{}\x07{}\x1b]8;;\x07", u, s);
        }
    }
    s
}
fn pr_seg(prs: &[(String, Value)], nivel: u8, mode: OutputMode) -> Seg {
    let nopen = prs.iter().filter(|(_, p)| is_open(p)).count();
    let done: Vec<&Value> = prs.iter().map(|(_, p)| p).filter(|p| !is_open(p)).collect();
    let (mut items, mut shown_open, mut last): (Vec<String>, usize, Option<&str>) = (vec![], 0, None);
    for (pre, p) in prs {
        if is_open(p) {
            if shown_open >= 6 {
                continue;
            }
            shown_open += 1;
        } else if done.len() > 3 {
            continue;
        }
        items.push(pr_badge(p, if last == Some(pre.as_str()) { "" } else { pre }, nivel, mode));
        last = Some(pre);
    }
    if nopen > shown_open {
        items.push(c(mode, GREEN, &format!("+{} abertos", nopen - shown_open)));
    }
    if done.len() > 3 {
        let m = done.iter().filter(|p| p["s"].as_str() == Some("MERGED")).count();
        if m > 0 {
            items.push(c(mode, PURPLE, &format!("◆ {} mergeado{}", m, if m > 1 { "s" } else { "" })));
        }
        if done.len() > m {
            items.push(c(mode, RED_DIM, &format!("⊘ {} fechado{}", done.len() - m, if done.len() - m > 1 { "s" } else { "" })));
        }
    }
    Seg { head: c(mode, GRAY, "PRs "), items, isep: c(mode, GRAY, " · ") }
}

// ---------- sessões do agy (ativa + esperando) ----------
#[derive(Clone, Debug)]
struct AgySession {
    id: String,
    title: String,
    status: String,
    last_modified_epoch: f64,
    workspace: String,
    has_presence: bool,
}

fn parse_sqlite_ts(s: &str) -> Option<f64> {
    // "2026-12-20 20:50:04.793279457+00:00" -> epoch
    if s.len() < 19 {
        return None;
    }
    let iso = format!("{}T{}Z", &s[0..10], &s[11..19]);
    iso_epoch(&iso).map(|e| e as f64)
}

fn load_agy_sessions() -> Vec<AgySession> {
    let db = agy_dir().join("conversation_summaries.db");
    if !db.exists() {
        return vec![];
    }
    let presence_dir = agy_dir().join("presence");
    let mut active_locks = BTreeSet::new();
    if let Ok(rd) = fs::read_dir(&presence_dir) {
        for e in rd.flatten() {
            if let Some(name) = e.path().file_stem().and_then(|s| s.to_str()) {
                active_locks.insert(name.to_string());
            }
        }
    }
    let sql = "SELECT conversation_id, title, status, last_modified_time, workspace_uris FROM conversation_summaries WHERE parent_conversation_id = '' ORDER BY last_modified_time DESC LIMIT 20;";
    let Some(out) = run(&["sqlite3", "-readonly", "-json", db.to_str().unwrap_or(""), sql], "/") else {
        return vec![];
    };
    let Ok(Value::Array(rows)) = serde_json::from_str::<Value>(&out) else {
        return vec![];
    };
    let mut res = vec![];
    for r in rows {
        let id = r["conversation_id"].as_str().unwrap_or("").to_string();
        if id.is_empty() {
            continue;
        }
        let title = r["title"].as_str().unwrap_or("").trim().to_string();
        let status = r["status"].as_str().unwrap_or("").to_string();
        let ts = r["last_modified_time"].as_str().and_then(parse_sqlite_ts).unwrap_or(0.0);
        let ws = serde_json::from_str::<Value>(r["workspace_uris"].as_str().unwrap_or("[]"))
            .ok()
            .and_then(|a| a.as_array()?.first()?.as_str().map(|s| s.strip_prefix("file://").unwrap_or(s).to_string()))
            .unwrap_or_default();
        let has_presence = active_locks.contains(&id);
        res.push(AgySession { id, title, status, last_modified_epoch: ts, workspace: ws, has_presence });
    }
    res
}

fn pick_active_session<'a>(sessions: &'a [AgySession], pane_title: Option<&str>, pane_cwd: Option<&str>) -> Option<&'a AgySession> {
    if let Some(t) = pane_title {
        // Ex.: "Antigravity CLI · Git Authentication Setup"
        if let Some(clean) = t.strip_prefix("Antigravity CLI · ").map(str::trim).filter(|s| !s.is_empty()) {
            if let Some(s) = sessions.iter().find(|s| s.title == clean) {
                return Some(s);
            }
        }
    }
    if let Some(cwd) = pane_cwd.filter(|s| !s.is_empty()) {
        if let Some(s) = sessions.iter().find(|s| s.has_presence && !s.workspace.is_empty() && (cwd == s.workspace || cwd.starts_with(&s.workspace))) {
            return Some(s);
        }
    }
    sessions.iter().find(|s| s.has_presence).or_else(|| sessions.first())
}

fn ago(secs: f64) -> String {
    let m = (secs / 60.0) as i64;
    if m < 1 { "agora".into() } else if m < 60 { format!("há {} min", m) } else { format!("há {}h{:02}", m / 60, m % 60) }
}

#[allow(dead_code)]
#[derive(Debug, PartialEq, Clone, Copy)]
enum Fim {
    Pergunta,
    Pedido,
    Erro,
    Interrompida,
    Concluiu,
}
const PEDIDOS: [&str; 8] = [
    "me avise quando", "me avisa quando", "aguardo seu", "aguardo sua", "aguardo você",
    "quando você mandar", "preciso que você", "let me know when",
];
fn last_paragraph(text: &str) -> String {
    let (mut pars, mut cur, mut fenced) = (vec![], String::new(), false);
    for line in text.lines() {
        if line.trim_start().starts_with("```") {
            fenced = !fenced;
            continue;
        }
        if fenced {
            continue;
        }
        if line.trim().is_empty() {
            pars.push(std::mem::take(&mut cur));
            continue;
        }
        let parts: Vec<&str> = line.split('`').collect();
        let open = parts.len() % 2 == 0;
        for (i, part) in parts.iter().enumerate() {
            if i % 2 == 0 || (open && i == parts.len() - 1) {
                cur.push_str(part);
            }
        }
        cur.push('\n');
    }
    pars.push(cur);
    let last = pars.into_iter().rev().find(|p| !p.trim().is_empty()).unwrap_or_default();
    last.split_whitespace()
        .map(|w| match w.find("http://").or_else(|| w.find("https://")) {
            Some(i) => format!("{}{}", &w[..i], w[i..].rsplit_once(')').map(|(_, r)| r).unwrap_or("")),
            None => w.to_string(),
        })
        .collect::<Vec<_>>()
        .join(" ")
}
fn classify(text: &str) -> Fim {
    let p = last_paragraph(text);
    if p.split(' ').any(|w| w.trim_end_matches(['*', '_', ')', '"', '”', '»', '\'']).ends_with('?')) {
        return Fim::Pergunta;
    }
    let low = p.to_lowercase();
    if PEDIDOS.iter().any(|x| low.contains(x)) { Fim::Pedido } else { Fim::Concluiu }
}

fn agy_session_ending(sid: &str) -> Option<Fim> {
    let p = transcript_path(sid);
    let mut fh = fs::File::open(p).ok()?;
    let size = fh.metadata().ok()?.len();
    fh.seek(SeekFrom::Start(size.saturating_sub(TAIL_BYTES))).ok()?;
    let mut buf = Vec::new();
    fh.read_to_end(&mut buf).ok()?;
    let tail = String::from_utf8_lossy(&buf);
    for line in tail.lines().rev() {
        let Ok(m) = serde_json::from_str::<Value>(line) else { continue };
        match m["type"].as_str() {
            Some("PLANNER_RESPONSE") => {
                if let Some(txt) = m["content"].as_str().filter(|s| !s.trim().is_empty()) {
                    return Some(classify(txt));
                }
            }
            Some("USER_INPUT") => return None,
            _ => {}
        }
    }
    None
}

struct Wait {
    idle: bool,
    done: bool,
    age: f64,
    name: String,
    what: String,
}
fn waiting_sessions(sessions: &[AgySession], me_id: &str) -> Vec<Wait> {
    let mut found = vec![];
    let t_now = now();
    for s in sessions {
        if s.id == me_id || s.title.is_empty() {
            continue;
        }
        let age = (t_now - s.last_modified_epoch).max(0.0);
        if age > IDLE_MAX {
            continue;
        }
        let is_waiting = s.status.contains("WAITING");
        let is_idle = s.status.contains("IDLE") && s.has_presence;
        if !is_waiting && !is_idle {
            continue;
        }
        let fim = if is_idle { agy_session_ending(&s.id) } else { None };
        let done = matches!(fim, Some(Fim::Concluiu | Fim::Interrompida));
        let what = if is_waiting {
            "pede atenção".to_string()
        } else {
            format!(
                "{} {}",
                match fim {
                    Some(Fim::Pergunta) => "fez uma pergunta",
                    Some(Fim::Pedido) => "fez um pedido",
                    Some(Fim::Erro) => "parou com erro",
                    Some(Fim::Interrompida) => "interrompida",
                    Some(Fim::Concluiu) => "concluiu",
                    None => "respondeu",
                },
                ago(age)
            )
        };
        found.push(Wait { idle: is_idle, done, age, name: s.title.clone(), what });
    }
    found.sort_by(|a, b| a.done.cmp(&b.done).then(a.idle.cmp(&b.idle)).then(a.age.total_cmp(&b.age)));
    found
}
fn waiting_seg(ws: &[Wait], max: usize, mode: OutputMode) -> Seg {
    let mut items: Vec<String> = ws
        .iter()
        .take(3)
        .map(|s| {
            let short = if vis_width(&s.name) > max {
                let (mut out, mut w) = (String::new(), 0);
                for ch in s.name.chars() {
                    w += char_width(ch);
                    if w > max - 1 {
                        break;
                    }
                    out.push(ch);
                }
                out.trim_end().to_string() + "…"
            } else {
                s.name.clone()
            };
            if s.done {
                return c(mode, GRAY, &format!("✔ {} {}", short, s.what));
            }
            c(mode, if s.idle { YELLOW } else { RED }, &format!("{} espera por você", short))
                + &if s.what.is_empty() { String::new() } else { c(mode, GRAY, &format!(" ({})", s.what)) }
        })
        .collect();
    if ws.len() > 3 {
        items.push(c(mode, GRAY, &format!("+{}", ws.len() - 3)));
    }
    let head = if ws.iter().all(|s| s.done) { String::new() } else { c(mode, YELLOW, "⏳ ") };
    Seg { head, items, isep: c(mode, GRAY, " · ") }
}

#[allow(dead_code)]
fn format_model_name(raw: &str) -> String {
    if raw.is_empty() {
        if let Some(s) = rjson(&agy_dir().join("settings.json")) {
            if let Some(m) = s["model"].as_str() {
                return m.to_string();
            }
        }
        return "agy".to_string();
    }
    // "gemini-4-hydrogen-medium" -> "Hydrogen (M)"
    let low = raw.to_lowercase();
    if low.contains("hydrogen") {
        let eff = if low.contains("high") { "H" } else if low.contains("low") { "L" } else { "M" };
        return format!("Hydrogen ({})", eff);
    }
    if low.contains("neon") {
        return "Neon".to_string();
    }
    if low.contains("carbon") {
        return "Carbon".to_string();
    }
    raw.to_string()
}

// ---------- renderização ----------
struct Opts {
    mode: OutputMode,
    pane_title: Option<String>,
    pane_cwd: Option<String>,
    width_override: Option<usize>,
    /// Conversa exata, quando conhecida; Some("") = agy aberto sem conversa ainda.
    conversation: Option<String>,
    usage: Option<Value>,
}

fn render(opts: &Opts) -> Vec<String> {
    let sessions = load_agy_sessions();
    let active = match opts.conversation.as_deref() {
        Some(id) => sessions.iter().find(|s| s.id == id),
        None => pick_active_session(&sessions, opts.pane_title.as_deref(), opts.pane_cwd.as_deref()),
    };
    let sid = opts
        .conversation
        .as_deref()
        .or_else(|| active.map(|s| s.id.as_str()))
        .filter(|s| !s.is_empty())
        .unwrap_or("nosession");
    let proj = opts
        .pane_cwd
        .clone()
        .filter(|s| !s.is_empty())
        .or_else(|| active.map(|s| s.workspace.clone()))
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| std::env::current_dir().map(|p| p.to_string_lossy().into()).unwrap_or_default());

    let st = if sid != "nosession" { session_state(sid, &proj) } else { State::default() };

    let cols = opts.width_override.unwrap_or_else(term_cols);
    let width = if opts.mode == OutputMode::Tmux {
        // Na 2ª row do tmux (status 2), a barra usa a largura inteira do cliente
        cols.max(30)
    } else {
        cols.saturating_sub(2).max(20)
    };

    let u = opts.usage.clone().unwrap_or_else(get_usage);
    let mut segs = usage_segs(&u, width, opts.mode);

    let waits = waiting_sessions(&sessions, sid);
    let wait_at = segs.len();

    let proj_repo = toplevel(Path::new(&proj));
    struct Shown {
        path: String,
        key: String,
        branch: String,
        dirty: usize,
    }
    let mut shown: Vec<Shown> = vec![];
    for r in proj_repo.iter().chain(st.repos.iter()) {
        if shown.iter().any(|s| &s.path == r) || !Path::new(r).join(".git").exists() {
            continue;
        }
        let (branch, dirty) = git_info(r);
        let key = st.slugs.get(r).cloned().or_else(|| slug_of(r)).unwrap_or_else(|| r.clone());
        shown.push(Shown { path: r.clone(), key, branch, dirty });
    }

    let multi = proj_repo.is_none() || shown.len() > 1;
    let names = short_names(&shown.iter().map(|s| s.path.clone()).collect::<Vec<_>>());
    if !shown.is_empty() {
        let mut items: Vec<String> = shown
            .iter()
            .zip(names.iter())
            .map(|(s, name)| {
                let label = if multi { format!("{}:{}", name, s.branch) } else { s.branch.clone() };
                c(opts.mode, GREEN, &label) + &if s.dirty > 0 { c(opts.mode, YELLOW, &format!("±{}", s.dirty)) } else { String::new() }
            })
            .collect();
        let nnew = st.br.values().flat_map(|m| m.values()).filter(|n| **n).count();
        if nnew > 0 {
            items.push(c(opts.mode, BLUE, &format!("+{} nova{}", nnew, if nnew > 1 { "s" } else { "" })));
        }
        segs.push(Seg { head: c(opts.mode, GREEN, "🌿 "), items, isep: " ".into() });
    }

    // PRs
    let mut wants: BTreeMap<String, (BTreeSet<String>, BTreeSet<i64>)> = BTreeMap::new();
    for (key, bs) in &st.br {
        if is_slug(key) {
            wants.entry(key.clone()).or_default().0.extend(bs.keys().cloned());
        }
    }
    for p in &st.prs {
        if let Some((slug, n)) = p.rsplit_once('#') {
            if let Ok(n) = n.parse::<i64>() {
                wants.entry(slug.to_string()).or_default().1.insert(n);
            }
        }
    }
    let cur = proj_repo
        .as_ref()
        .and_then(|r| shown.iter().find(|s| &s.path == r))
        .filter(|s| is_slug(&s.key) && ok_branch(&s.branch))
        .map(|s| (s.key.clone(), s.branch.clone()));
    let mut prs: Vec<(String, Value)> = vec![];
    let many = wants.len() + cur.iter().filter(|(k, _)| !wants.contains_key(k)).count() > 1;
    let mut all_slugs: Vec<String> = wants.keys().cloned().collect();
    if let Some((k, _)) = &cur {
        if !all_slugs.contains(k) {
            all_slugs.push(k.clone());
        }
    }
    for slug in &all_slugs {
        let (bs, ns) = wants.get(slug).cloned().unwrap_or_default();
        let cur_b = cur.as_ref().filter(|(k, _)| k == slug).map(|(_, b)| b.clone());
        let mut w: Vec<String> = bs.iter().map(|b| format!("b:{}", b)).collect();
        if let Some(b) = &cur_b {
            if !bs.contains(b) {
                w.push(format!("b:{}", b));
            }
        }
        w.extend(ns.iter().map(|n| format!("n:{}", n)));
        if w.is_empty() {
            continue;
        }
        let got = get_prs(sid, slug, &w);
        let pre = if many {
            shown
                .iter()
                .zip(names.iter())
                .find(|(s, _)| &s.key == slug)
                .map(|(_, n)| n.clone())
                .unwrap_or_else(|| slug.rsplit('/').next().unwrap_or(slug).to_string())
        } else {
            String::new()
        };
        for p in &got {
            let n = p["n"].as_i64().unwrap_or(-1);
            let head = p["h"].as_str().unwrap_or("");
            let by_branch = bs.contains(head) || (cur_b.as_deref() == Some(head) && is_open(p));
            let newest = !got
                .iter()
                .any(|o| o["h"] == p["h"] && (is_open(o) && !is_open(p) || is_open(o) == is_open(p) && o["n"].as_i64().unwrap_or(-1) > n));
            if ns.contains(&n) || (by_branch && newest) {
                prs.push((pre.clone(), p.clone()));
            }
        }
    }
    let order: Vec<String> = prs.iter().map(|(pre, _)| pre.clone()).collect::<BTreeSet<_>>().into_iter().collect();
    prs.sort_by_key(|(pre, p)| (order.iter().position(|o| o == pre), !is_open(p), -p["n"].as_i64().unwrap_or(0)));

    let build = |nivel: u8, nome: usize| -> Vec<String> {
        let mut all: Vec<Seg> = segs.iter().map(|s| Seg { head: s.head.clone(), items: s.items.clone(), isep: s.isep.clone() }).collect();
        if !waits.is_empty() {
            all.insert(wait_at, waiting_seg(&waits, nome, opts.mode));
        }
        if !prs.is_empty() {
            all.push(pr_seg(&prs, nivel, opts.mode));
        }
        layout(&all, width, opts.mode)
    };
    let base = build(0, NAME_MIN);
    let cabe = |n: usize| {
        let s = waiting_seg(&waits, n, opts.mode);
        s.items.iter().all(|i| vis_width(&s.head) + vis_width(i) <= width)
    };
    let nome = if waits.is_empty() {
        NAME_MIN
    } else {
        (NAME_MIN..=NAME_MAX).rev().find(|n| cabe(*n) && build(0, *n).len() <= base.len()).unwrap_or(NAME_MIN)
    };
    let lines = [2u8, 1, 0].iter().map(|n| build(*n, nome)).find(|l| l.len() <= base.len()).unwrap_or(base);
    if opts.mode == OutputMode::Tmux {
        // a row do tmux tem uma linha só; prioriza a primeira
        vec![lines.into_iter().next().unwrap_or_default()]
    } else {
        lines
    }
}

// ---------- linha dentro do agy (statusLine do settings.json) ----------
/// Onde fica anotada a conversa aberta em cada painel do tmux. TMUX = "socket,pid,sessão".
fn pane_file(pane: &str) -> Option<PathBuf> {
    let t = std::env::var("TMUX").ok()?;
    let (server, _) = t.rsplit_once(',')?;
    Some(cache_dir().join("panes").join(format!("{}.json", hash(&format!("{server} {pane}")))))
}

/// A barra do tmux deste painel está visível e tem a row do agy?
fn tmux_shows_agy(pane: &str) -> bool {
    let fmt = "#{status}|#{status-format[1]}";
    run(&["tmux", "display-message", "-p", "-t", pane, fmt], "/").is_some_and(|o| row_visible(&o))
}
fn row_visible(o: &str) -> bool {
    let (status, format) = o.split_once('|').unwrap_or(("", ""));
    status.parse::<u8>().is_ok_and(|n| n >= 2) && format.contains("@agy-linha")
}

/// Chamada pelo próprio agy a cada mudança de estado. No tmux com a row do agy, só anota a conversa do painel e não repete a linha.
fn statusline() {
    let mut raw = String::new();
    let _ = std::io::stdin().read_to_string(&mut raw);
    let d: Value = serde_json::from_str(&raw).unwrap_or_else(|_| json!({}));
    let conversation = d["conversation_id"].as_str().unwrap_or("").to_string();
    if let Some(pane) = std::env::var("TMUX_PANE").ok().filter(|p| !p.is_empty()) {
        if let Some(f) = pane_file(&pane) {
            wjson(&f, &json!({"conversation": conversation}));
        }
        if tmux_shows_agy(&pane) {
            return;
        }
    }
    let opts = Opts {
        mode: OutputMode::Ansi,
        pane_title: None,
        pane_cwd: d["workspace"]["project_dir"].as_str().or(d["cwd"].as_str()).map(String::from),
        width_override: d["terminal_width"].as_u64().map(|n| n as usize).filter(|n| *n > 0),
        conversation: Some(conversation),
        usage: usage_from_quota(&d["quota"]),
    };
    println!("{}", render(&opts).join("\n"));
}

// ---------- instalação ----------
const START_MARK: &str = "# >>> agy-extensions: statusline >>>";
const END_MARK: &str = "# <<< agy-extensions: statusline <<<";

fn tmux_conf() -> PathBuf {
    let (a, b) = (home().join(".tmux.conf"), home().join(".config/tmux/tmux.conf"));
    if !a.exists() && b.exists() { b } else { a }
}

/// Row 0 = barra padrão do tmux (outras extensões podem usá-la); row 1 = agy, só com um painel dele em foco.
/// `#{q:}` protege título e pasta, que vêm de fora, ao passar pelo shell.
fn tmux_block(exe: &str) -> String {
    format!(
        "{START_MARK}\n\
# Segunda linha da barra: uso e sessão do agy, só quando o painel em foco é um agy. Nos outros ela fica vazia.\n\
if-shell -F '#{{m:*agy-statusline*,#{{status-right}}}}' 'set -gu status-right'\n\
set -g status 2\n\
set -g status-interval 5\n\
set -g @agy-linha '#[fill={TMUX_BG},bg={TMUX_BG},fg={TMUX_FG},align=left]#({exe} --tmux --pane=#{{pane_id}} --title=#{{q:pane_title}} --cwd=#{{q:pane_current_path}} --width=#{{client_width}})'\n\
set -g status-format[1] '#{{?#{{==:#{{pane_current_command}},agy}},#{{E:@agy-linha}},#[fill=default#,bg=default]}}'\n\
{END_MARK}\n"
    )
}

fn without_block(conf: &str) -> String {
    let (Some(a), Some(b)) = (conf.find(START_MARK), conf.find(END_MARK)) else { return conf.to_string() };
    let end = b + END_MARK.len();
    let end = if conf[end..].starts_with('\n') { end + 1 } else { end };
    format!("{}{}", &conf[..a], &conf[end..])
}
fn with_block(conf: &str, block: &str) -> String {
    if let (Some(a), Some(_)) = (conf.find(START_MARK), conf.find(END_MARK)) {
        let rest = without_block(conf);
        return format!("{}{}{}", &rest[..a], block, &rest[a..]);
    }
    let sep = if conf.is_empty() || conf.ends_with('\n') { "" } else { "\n" };
    format!("{conf}{sep}{block}")
}

/// Aplica comandos no tmux aberto, se houver, sem reler o resto do ~/.tmux.conf.
fn tmux_apply(commands: &str) {
    if run(&["tmux", "list-sessions"], "/").is_none() {
        return;
    }
    let Ok(mut child) = Command::new("tmux").args(["source-file", "-"]).stdin(Stdio::piped()).spawn() else { return };
    if let Some(mut i) = child.stdin.take() {
        let _ = i.write_all(commands.as_bytes());
    }
    if child.wait().is_ok_and(|s| s.success()) {
        println!("Já vale no tmux aberto.");
    }
}

fn install_tmux(exe: &str) {
    if run(&["tmux", "-V"], "/").is_none() {
        println!("Sem tmux: a linha aparece só dentro do agy.");
        return;
    }
    let conf = tmux_conf();
    let block = tmux_block(exe);
    let existing = fs::read_to_string(&conf).unwrap_or_default();
    fs::write(&conf, with_block(&existing, &block)).expect("falha ao gravar o tmux.conf");
    println!("Barra do tmux configurada em {}", conf.display());
    tmux_apply(&block);
}

/// None = settings.json existe e não é um JSON válido: não mexer.
fn read_settings(path: &Path) -> Option<Value> {
    match fs::read_to_string(path) {
        Ok(t) if !t.trim().is_empty() => serde_json::from_str::<Value>(&t).ok().filter(Value::is_object),
        _ => Some(json!({})),
    }
}
fn is_ours(s: &Value) -> bool {
    s["statusLine"]["command"].as_str().is_some_and(|c| c.contains("agy-statusline"))
}
fn write_settings(path: &Path, s: &Value) {
    if let Some(d) = path.parent() {
        let _ = fs::create_dir_all(d);
    }
    fs::write(path, serde_json::to_string_pretty(s).unwrap() + "\n").expect("falha ao gravar settings.json");
}

fn install_agy(exe: &str) {
    let path = agy_dir().join("settings.json");
    let Some(mut s) = read_settings(&path) else {
        eprintln!("{} não é um JSON válido. Nada foi alterado nele.", path.display());
        return;
    };
    if s["statusLine"]["command"].as_str().is_some_and(|c| !c.is_empty()) && !is_ours(&s) {
        println!("O agy já tem outra statusLine em {}. Nada foi alterado nela.", path.display());
        return;
    }
    s["statusLine"] = json!({"type": "command", "command": format!("{exe} --statusline"), "stack_with_default": true});
    write_settings(&path, &s);
    println!("statusLine do agy configurada em {} (vale nos próximos agy abertos)", path.display());
}

fn install() {
    let exe = std::env::current_exe().map(|p| p.to_string_lossy().to_string()).unwrap_or_else(|_| "agy-statusline".into());
    install_agy(&exe);
    install_tmux(&exe);
}

fn uninstall() {
    let path = agy_dir().join("settings.json");
    if let Some(mut s) = read_settings(&path).filter(is_ours) {
        if let Some(o) = s.as_object_mut() {
            o.remove("statusLine");
        }
        write_settings(&path, &s);
        println!("statusLine removida de {}", path.display());
    }
    let conf = tmux_conf();
    let existing = fs::read_to_string(&conf).unwrap_or_default();
    if existing.contains(START_MARK) {
        fs::write(&conf, without_block(&existing)).expect("falha ao gravar o tmux.conf");
        println!("Barra removida de {}", conf.display());
        tmux_apply("set -gu status\nset -gu status-interval\nset -gu status-format[1]\nset -gu @agy-linha\n");
    }
}

fn watch_loop(opts: &Opts) {
    loop {
        print!("\x1b[2J\x1b[H");
        let lines = render(opts);
        println!("{}", lines.join("\n"));
        std::thread::sleep(std::time::Duration::from_secs(5));
    }
}

fn parse_args(args: &[String]) -> Opts {
    let mut opts = Opts {
        mode: OutputMode::Ansi,
        pane_title: None,
        pane_cwd: None,
        width_override: None,
        conversation: None,
        usage: None,
    };
    // aceita "--title X" e "--title=X"
    let mut it = args.iter().skip(1);
    while let Some(a) = it.next() {
        let (name, inline) = match a.split_once('=') {
            Some((n, v)) if n.starts_with("--") => (n, Some(v.to_string())),
            _ => (a.as_str(), None),
        };
        if name == "--tmux" {
            opts.mode = OutputMode::Tmux;
            continue;
        }
        if !["--title", "--cwd", "--width", "--pane"].contains(&name) {
            continue;
        }
        let Some(v) = inline.or_else(|| it.next().cloned()) else { break };
        match name {
            "--title" => opts.pane_title = Some(v),
            "--cwd" => opts.pane_cwd = Some(v),
            "--width" => opts.width_override = v.parse::<usize>().ok().filter(|w| *w > 0),
            // a statusLine do agy anotou qual conversa está neste painel
            _ => opts.conversation = pane_file(&v).and_then(|f| rjson(&f)).and_then(|j| j["conversation"].as_str().map(String::from)),
        }
    }
    opts
}

fn main() {
    let a: Vec<String> = std::env::args().collect();
    match a.get(1).map(|s| s.as_str()) {
        Some("--refresh-usage") => refresh_usage(),
        Some("--refresh") if a.len() > 3 => refresh_prs(Path::new(&a[2]), &a[3], &a[4..]),
        Some("--git") if a.len() > 2 => {
            compute_git(&a[2]);
            let _ = fs::remove_file(git_cache(&a[2]).with_extension("lock"));
        }
        Some("--statusline") => statusline(),
        Some("--install") => install(),
        Some("--uninstall") => uninstall(),
        Some("--watch") | Some("-w") => {
            let opts = parse_args(&a);
            watch_loop(&opts);
        }
        _ => {
            let opts = parse_args(&a);
            let lines = render(&opts);
            println!("{}", lines.join("\n"));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_usage_output() {
        let sample = "\
Quota:
Gemini Models          Weekly Limit Remaining     96%   2026-12-27 15:23 -04
Gemini Models          Five Hour Limit Remaining  93%   2026-12-20 20:23 -04
Claude and GPT models  Weekly Limit Remaining     100%
Claude and GPT models  Five Hour Limit Remaining  80%   2026-12-20 21:00 -04
";
        let v = parse_agy_usage(sample);
        assert_eq!(v["gemini"]["five_hour"]["used_percentage"].as_f64(), Some(7.0));
        assert_eq!(v["gemini"]["seven_day"]["used_percentage"].as_f64(), Some(4.0));
        assert_eq!(v["gemini"]["five_hour"]["reset_local"].as_str(), Some("2026-12-20 20:23"));
        assert_eq!(v["claude"]["five_hour"]["used_percentage"].as_f64(), Some(20.0));
    }

    #[test]
    fn tmux_width_ignores_style_tags() {
        let s = c(OutputMode::Tmux, GREEN, "main#1");
        assert_eq!(vis_width(&s), 6);
    }

    #[test]
    fn classify_questions_and_done() {
        assert_eq!(classify("Pronto.\n\nPosso abrir o PR?"), Fim::Pergunta);
        assert_eq!(classify("Feito.\n\nMe avise quando reiniciar."), Fim::Pedido);
        assert_eq!(classify("Tudo atualizado na main."), Fim::Concluiu);
        assert_eq!(classify("Veja https://example.com/a?b=1"), Fim::Concluiu);
    }

    #[test]
    fn circle_icons_progress() {
        assert_eq!(circle_icon(0.0), "○");
        assert_eq!(circle_icon(20.0), "◔");
        assert_eq!(circle_icon(50.0), "◑");
        assert_eq!(circle_icon(75.0), "◕");
        assert_eq!(circle_icon(98.0), "●");
    }

    #[test]
    fn format_model_names() {
        assert_eq!(format_model_name("gemini-4-hydrogen-medium"), "Hydrogen (M)");
        assert_eq!(format_model_name("gemini-4-hydrogen-high"), "Hydrogen (H)");
        assert_eq!(format_model_name("gemini-4-neon"), "Neon");
    }

    #[test]
    fn quota_payload_to_usage() {
        let q = json!({"gemini-5h": {"remaining_fraction": 0.75, "reset_time": "2026-12-21T20:31:49Z"}, "3p-weekly": {"remaining_fraction": 1}});
        let u = usage_from_quota(&q).unwrap();
        assert_eq!(u["gemini"]["five_hour"]["used_percentage"], 25.0);
        assert_eq!(u["gemini"]["five_hour"]["reset_local"], "2026-12-21 16:31");
        assert_eq!(u["claude"]["seven_day"]["used_percentage"], 0.0);
        assert!(u["claude"]["five_hour"].is_null());
        assert!(usage_from_quota(&json!({})).is_none());
        assert!(usage_from_quota(&Value::Null).is_none());
    }

    #[test]
    fn local_stamp_crosses_year() {
        assert_eq!(local_stamp(iso_epoch("2027-01-01T02:00:00Z").unwrap()), "2026-12-31 22:00");
        assert_eq!(local_stamp(iso_epoch("2028-02-29T12:05:00Z").unwrap()), "2028-02-29 08:05");
    }

    #[test]
    fn row_only_counts_when_visible() {
        assert!(row_visible("2|x #{E:@agy-linha}"));
        assert!(!row_visible("on|x #{E:@agy-linha}"));
        assert!(!row_visible("off|x #{E:@agy-linha}"));
        assert!(!row_visible("2|padrão do tmux"));
        assert!(!row_visible(""));
    }

    #[test]
    fn block_is_replaced_and_removed_in_place() {
        let block = tmux_block("/x/agy-statusline");
        let one = with_block("antes", &block);
        assert!(one.starts_with("antes\n# >>>"));
        let mid = format!("{one}depois\n");
        assert_eq!(with_block(&mid, &block), mid);
        assert_eq!(without_block(&mid), "antes\ndepois\n");
    }

    #[test]
    fn args_with_equals_and_empty_title() {
        let v: Vec<String> = ["x", "--tmux", "--title=", "--cwd=/a b", "--width", "90"].iter().map(|s| s.to_string()).collect();
        let o = parse_args(&v);
        assert_eq!(o.pane_title.as_deref(), Some(""));
        assert_eq!(o.pane_cwd.as_deref(), Some("/a b"));
        assert_eq!(o.width_override, Some(90));
    }
}
