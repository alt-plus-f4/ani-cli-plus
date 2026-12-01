//! Poster cards for the Raycast grid (ani --card-json): Raycast cannot draw over a grid image, so the badges and the
//! cinejoy-style hover overlay are baked into two PNGs per title, cached by what is on them.
//!   card   the poster, the kind (anime / movie / series) top left, the rating top right
//!   hover  the same, zoomed a little and darkened towards the bottom, with a play button, the title and
//!          "year ★ rating" (the selected one)
//! No in-between frames: Raycast blanks a grid cell while it loads a new image, so flipping through them flickers.

use crate::config::cfg;
use crate::http;
use crate::util::{hash_of, vstr};
use resvg::{tiny_skia, usvg};
use serde_json::{json, Value};
use std::path::{Path, PathBuf};

const W: f32 = 400.0;
const H: f32 = 600.0;
const BOLD: &[u8] = include_bytes!("../mpv-ui/fonts/Nunito-Bold.ttf");
/// bump when the drawing changes, so cached cards are drawn again
const VERSION: &str = "2";

/// {title, poster, kind, rating, year} -> {"card": png, "hover": png}, or null when the poster can't be had
pub fn card_json(arg: &str) -> Value {
    let v: Value = serde_json::from_str(arg).unwrap_or(Value::Null);
    let (title, poster, kind, rating, year) = (vstr(&v["title"]), vstr(&v["poster"]), vstr(&v["kind"]), vstr(&v["rating"]), vstr(&v["year"]));
    if poster.is_empty() {
        return Value::Null;
    }
    let dir = cfg().c("cards");
    let key = hash_of(&format!("{VERSION}\t{title}\t{poster}\t{kind}\t{rating}\t{year}"));
    // t = 0 is the card, 1 the hover
    let ts = [0.0f32, 1.0];
    let files: Vec<PathBuf> = ts.iter().map(|t| dir.join(format!("{key}-{:.0}.png", t * 100.0))).collect();
    if files.iter().all(|f| f.is_file()) {
        return paths(&files);
    }
    let Some(img) = http::get(&poster).timeout(15.0).bytes() else { return Value::Null };
    let mime = if img.starts_with(&[0x89, b'P']) { "png" } else if img.get(8..12) == Some(b"WEBP") { "webp" } else { "jpeg" };
    let href = format!("data:image/{mime};base64,{}", b64(&img));
    let _ = std::fs::create_dir_all(&dir);
    // both drawn side by side
    let ok = std::thread::scope(|sc| {
        let jobs: Vec<_> = ts
            .iter()
            .zip(&files)
            .map(|(&t, f)| {
                let s = svg(&href, &title, &kind, &rating, &year, t);
                sc.spawn(move || render(&s, f))
            })
            .collect();
        jobs.into_iter().all(|j| j.join().unwrap_or(false))
    });
    if ok { paths(&files) } else { Value::Null }
}

fn paths(files: &[PathBuf]) -> Value {
    json!({ "card": files[0], "hover": files[1] })
}

fn render(svg: &str, out: &Path) -> bool {
    let mut opt = usvg::Options { font_family: "Nunito".into(), ..Default::default() };
    opt.fontdb_mut().load_font_data(BOLD.to_vec());
    let Ok(tree) = usvg::Tree::from_str(svg, &opt) else { return false };
    let Some(mut pix) = tiny_skia::Pixmap::new(W as u32, H as u32) else { return false };
    resvg::render(&tree, tiny_skia::Transform::default(), &mut pix.as_mut());
    // written next to the target and renamed, so Raycast never shows half a file
    let tmp = out.with_extension("tmp");
    pix.save_png(&tmp).is_ok() && std::fs::rename(&tmp, out).is_ok()
}

/// `t`: 0 is the plain card, 1 the selected one (overlay shown, poster zoomed a little); in between is still drawable
fn svg(href: &str, title: &str, kind: &str, rating: &str, year: &str, t: f32) -> String {
    let z = 1.0 + 0.06 * t;
    let mut s = format!(
        r##"<svg xmlns="http://www.w3.org/2000/svg" width="{W}" height="{H}" viewBox="0 0 {W} {H}"><defs><linearGradient id="shade" x1="0" y1="0" x2="0" y2="1"><stop offset="0" stop-color="#000" stop-opacity=".28"/><stop offset=".5" stop-color="#000" stop-opacity=".6"/><stop offset="1" stop-color="#000" stop-opacity=".93"/></linearGradient></defs><rect width="{W}" height="{H}" fill="#1e1e2e"/><image href="{href}" width="{W}" height="{H}" preserveAspectRatio="xMidYMid slice" transform="translate(200 300) scale({z:.4}) translate(-200 -300)"/>"##
    );
    // kind, top left (Catppuccin: anime mauve, movie peach, series blue)
    if !kind.is_empty() {
        let fill = match kind { "movie" => "#fab387", "series" => "#89b4fa", _ => "#cba6f7" };
        let t = kind.to_uppercase();
        let bw = text_w(&t, 17.0) + 20.0;
        s += &format!(r##"<rect x="14" y="14" width="{bw:.0}" height="32" rx="8" fill="{fill}"/><text x="{:.0}" y="36.5" font-size="17" font-weight="700" fill="#1e1e2e" text-anchor="middle">{}</text>"##, 14.0 + bw / 2.0, esc(&t));
    }
    // rating, top right: a drawn star (Nunito has no ★) and the number
    if !rating.is_empty() {
        let bw = text_w(rating, 21.0) + 50.0;
        let x = W - 14.0 - bw;
        s += &format!(r##"<rect x="{x:.0}" y="14" width="{bw:.0}" height="34" rx="8" fill="#000" fill-opacity=".68"/>{}<text x="{:.0}" y="38.5" font-size="21" font-weight="700" fill="#f9e2af">{}</text>"##, star(x + 21.0, 31.0, 10.0), x + 36.0, esc(rating));
    }
    if t > 0.0 {
        s += &format!(r##"<g opacity="{t:.3}"><rect width="{W}" height="{H}" fill="url(#shade)"/><g transform="translate(0 {:.1})"><circle cx="200" cy="262" r="44" fill="#fff"/><path d="M186 238 L222 262 L186 286 Z" fill="#111"/>"##, (1.0 - t) * 18.0);
        let lines = wrap(title, 32.0, W - 56.0, 3);
        let mut y = 352.0;
        for l in &lines {
            s += &format!(r##"<text x="200" y="{y:.0}" font-size="32" font-weight="700" fill="#fff" text-anchor="middle">{}</text>"##, esc(l));
            y += 38.0;
        }
        // "2024 ★ 8.5", centred as one run
        let yw = if year.is_empty() { 0.0 } else { text_w(year, 22.0) + 14.0 };
        let rw = if rating.is_empty() { 0.0 } else { 26.0 + text_w(rating, 22.0) };
        let mut x = 200.0 - (yw + rw) / 2.0;
        if !year.is_empty() {
            s += &format!(r##"<text x="{x:.0}" y="{:.0}" font-size="22" font-weight="700" fill="#ddd">{}</text>"##, y + 6.0, esc(year));
            x += yw;
        }
        if !rating.is_empty() {
            s += &star(x + 10.0, y - 1.0, 10.0);
            s += &format!(r##"<text x="{:.0}" y="{:.0}" font-size="22" font-weight="700" fill="#ddd">{}</text>"##, x + 26.0, y + 6.0, esc(rating));
        }
        s += "</g></g>";
    }
    s + "</svg>"
}

/// a five-pointed star, centred at (cx, cy)
fn star(cx: f32, cy: f32, r: f32) -> String {
    let pts: Vec<String> = (0..10)
        .map(|i| {
            let a = std::f32::consts::PI / 5.0 * i as f32 - std::f32::consts::FRAC_PI_2;
            let rr = if i % 2 == 0 { r } else { r * 0.45 };
            format!("{:.1},{:.1}", cx + rr * a.cos(), cy + rr * a.sin())
        })
        .collect();
    format!(r##"<polygon points="{}" fill="#f9e2af"/>"##, pts.join(" "))
}

/// Nunito Bold runs about 0.56 em a character (digits and capitals a little wider)
fn text_w(t: &str, size: f32) -> f32 {
    t.chars().map(|c| if c.is_ascii_uppercase() || c.is_ascii_digit() { 0.64 } else if c == ' ' || c == '.' { 0.28 } else { 0.55 }).sum::<f32>() * size
}

/// word-wrapped into at most `max` lines of `width`, the last one cut with an ellipsis
fn wrap(t: &str, size: f32, width: f32, max: usize) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    let mut cur = String::new();
    for w in t.split_whitespace() {
        let next = if cur.is_empty() { w.to_string() } else { format!("{cur} {w}") };
        if text_w(&next, size) > width && !cur.is_empty() {
            lines.push(std::mem::replace(&mut cur, w.to_string()));
        } else {
            cur = next;
        }
    }
    if !cur.is_empty() {
        lines.push(cur);
    }
    if lines.len() > max {
        lines.truncate(max);
        let last = &mut lines[max - 1];
        while text_w(&format!("{last}…"), size) > width && last.pop().is_some() {}
        last.push('…');
    }
    lines
}

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

fn b64(data: &[u8]) -> String {
    const A: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16 | (*c.get(1).unwrap_or(&0) as u32) << 8 | *c.get(2).unwrap_or(&0) as u32;
        for i in 0..4 {
            out.push(if i <= c.len() { A[(n >> (18 - 6 * i) & 63) as usize] as char } else { '=' });
        }
    }
    out
}
