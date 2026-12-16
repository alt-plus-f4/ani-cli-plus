//! The shapes passed between providers, search, playback and the JSON output.

/// one search / history / picker row. The cache files keep these tab separated in this column order
#[derive(Clone, Default, Debug)]
pub struct Row {
    pub id: String,
    pub title: String,
    pub poster: String,
    pub sub: String,
    pub dub: String,
    pub eps: String,
    pub desc: String,
    pub hint: String,
}

impl Row {
    pub fn from_tsv(line: &str) -> Option<Row> {
        let f: Vec<&str> = line.split('\t').collect();
        let g = |i: usize| f.get(i).copied().unwrap_or("").to_string();
        if g(0).is_empty() {
            return None;
        }
        Some(Row { id: g(0), title: g(1), poster: g(2), sub: g(3), dub: g(4), eps: g(5), desc: g(6), hint: g(7) })
    }
    /// 7 columns (anime) or 8 (with the hint)
    pub fn to_tsv(&self, with_hint: bool) -> String {
        let mut s = [&self.id, &self.title, &self.poster, &self.sub, &self.dub, &self.eps, &self.desc].map(|x| x.as_str()).join("\t");
        if with_hint {
            s.push('\t');
            s.push_str(&self.hint);
        }
        s
    }
}

pub fn rows_tsv(rows: &[Row], with_hint: bool) -> String {
    rows.iter().map(|r| r.to_tsv(with_hint) + "\n").collect()
}

pub fn rows_from(text: &str) -> Vec<Row> {
    text.lines().filter_map(Row::from_tsv).collect()
}

/// an episode: the provider's key (hianime episode id, or the number itself) and its number
#[derive(Clone, Debug)]
pub struct Ep {
    pub key: String,
    pub num: String,
}

/// a subtitle another host offers: origin + referer headers ("" = none), its url and its language ("" = English)
#[derive(Clone, Debug, Default)]
pub struct SubCand {
    pub origin: String,
    pub referer: String,
    pub url: String,
    pub lang: String,
}

impl SubCand {
    /// the two-letter language: "en-US", "eng", "English" and "" all count as "en"
    pub fn lang2(&self) -> String {
        lang2(&self.lang)
    }
}

/// a language code or name, down to its two-letter code ("" = "en")
pub fn lang2(l: &str) -> String {
    let l = l.trim().to_lowercase();
    let l = l.split(['-', '_']).next().unwrap_or("");
    match l {
        "" | "eng" | "english" => "en".into(),
        "bul" | "bulgarian" => "bg".into(),
        "spa" | "spanish" => "es".into(),
        "fre" | "fra" | "french" => "fr".into(),
        "ger" | "deu" | "german" => "de".into(),
        "ita" | "italian" => "it".into(),
        "por" | "portuguese" => "pt".into(),
        "rus" | "russian" => "ru".into(),
        "ara" | "arabic" => "ar".into(),
        "tur" | "turkish" => "tr".into(),
        "kor" | "korean" => "ko".into(),
        "jpn" | "japanese" => "ja".into(),
        "chi" | "zho" | "chinese" => "zh".into(),
        "dut" | "nld" | "dutch" => "nl".into(),
        "pol" | "polish" => "pl".into(),
        "rum" | "ron" | "romanian" => "ro".into(),
        "gre" | "ell" | "greek" => "el".into(),
        "srp" | "serbian" => "sr".into(),
        "hrv" | "croatian" => "hr".into(),
        "ind" | "indonesian" => "id".into(),
        "vie" | "vietnamese" => "vi".into(),
        "tha" | "thai" => "th".into(),
        "heb" | "hebrew" => "he".into(),
        "per" | "fas" | "persian" => "fa".into(),
        "hin" | "hindi" => "hi".into(),
        "may" | "msa" | "malay" => "ms".into(),
        "fil" | "tgl" | "filipino" | "tagalog" => "tl".into(),
        x if x.len() == 2 => x.into(),
        x => x.chars().take(2).collect(),
    }
}

/// everything needed to play an episode
#[derive(Clone, Debug, Default)]
pub struct Stream {
    /// ("1080p", url), best first
    pub links: Vec<(String, String)>,
    pub audio: String,
    pub sub: String,
    pub sub_cands: Vec<SubCand>,
    pub referer: String,
    /// one extra header, "Origin: https://…"
    pub hdr: String,
    pub ua: String,
    /// extra mpv options, "prop=value|prop=value"
    pub opts: String,
    pub note: String,
    pub mal_id: String,
    /// other sources, best first: the player moves on to the next one when a stream fails to open or stalls
    pub alts: Vec<Alt>,
    /// links[0]'s HLS master cut down for mpv (see cine::trim_master); "" = play links[0] as it is
    pub hls: String,
}

/// a fallback stream for the player
#[derive(Clone, Debug, Default)]
pub struct Alt {
    pub link: String,
    pub referer: String,
    pub hdr: String,
    pub ua: String,
    pub opts: String,
    pub note: String,
}

impl Alt {
    /// one `alt=` line of the load file: tab separated, mpv's ani.lua splits it again
    pub fn line(&self) -> String {
        let f = [&self.link, &self.referer, &self.hdr, &self.ua, &self.opts, &self.note].map(|x| x.replace(['\t', '\n'], " "));
        format!("alt={}\n", f.join("\t"))
    }
}

pub fn prov_of(id: &str) -> &'static str {
    if id.strip_prefix("miruro-").map(|r| r.starts_with(|c: char| c.is_ascii_digit())).unwrap_or(false) {
        "miruro"
    } else if is_cine(id) {
        "cine"
    } else {
        "hianime"
    }
}

pub fn is_cine(id: &str) -> bool {
    (id.starts_with("mv-tt") || id.starts_with("tv-tt")) && id[5..].starts_with(|c: char| c.is_ascii_digit())
}

/// fills links from an HLS master playlist (`text`, fetched from `base`): one per variant, best first, plus the default
/// audio rendition
pub fn parse_master(text: &str, base: &str) -> (Vec<(String, String)>, String) {
    let mut links: Vec<(u32, String)> = Vec::new();
    let mut want: Option<u32> = None;
    let mut audio = String::new();
    for l in text.lines() {
        let l = l.trim();
        if l.starts_with("#EXT-X-STREAM-INF") {
            want = Some(height(l).unwrap_or(0));
        } else if l.starts_with("#EXT-X-MEDIA:TYPE=AUDIO,") && audio.is_empty() && l.contains("DEFAULT=YES") {
            audio = resolve(base, crate::util::between(l, "URI=\"", "\""));
        } else if !l.is_empty() && !l.starts_with('#') {
            if let Some(h) = want.take() {
                links.push((h, resolve(base, l)));
            }
        }
    }
    links.sort_by_key(|x| std::cmp::Reverse(x.0));
    (links.into_iter().map(|(h, u)| (format!("{h}p"), u)).collect(), audio)
}

/// the variant height of an #EXT-X-STREAM-INF line
pub fn height(l: &str) -> Option<u32> {
    let r = crate::util::after(l, "RESOLUTION=");
    let r = r.split(',').next()?;
    r.split('x').nth(1)?.trim().parse().ok()
}

/// a playlist entry relative to the playlist url
pub fn resolve(base: &str, u: &str) -> String {
    if u.starts_with("http://") || u.starts_with("https://") || u.is_empty() {
        return u.to_string();
    }
    let scheme_end = base.find("://").map(|i| i + 3).unwrap_or(0);
    let host_end = base[scheme_end..].find('/').map(|i| i + scheme_end).unwrap_or(base.len());
    if u.starts_with('/') {
        return format!("{}{}", &base[..host_end], u);
    }
    let path = base.split(['?', '#']).next().unwrap_or(base);
    let dir = match path.rfind('/') {
        Some(i) if i >= host_end => &path[..=i],
        _ => return format!("{}/{}", &base[..host_end], u),
    };
    format!("{dir}{u}")
}

/// best / worst / "720" / "720p": the url to play, best when the wanted quality is missing
pub fn select_quality(links: &[(String, String)], q: &str) -> Option<String> {
    let first = links.first().map(|l| l.1.clone());
    let found = match q {
        "best" | "" => first.clone(),
        "worst" => links.iter().rev().find(|l| l.0.len() >= 4 && l.0.starts_with(|c: char| c.is_ascii_digit())).map(|l| l.1.clone()),
        _ => {
            let w = q.trim().trim_end_matches('p');
            links.iter().find(|l| l.0.trim_end_matches('p') == w).map(|l| l.1.clone())
        }
    };
    if found.is_none() && first.is_some() {
        crate::config::warn(&format!("{q} not found, defaulting to best"));
    }
    found.or(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn master() {
        let m = "#EXTM3U\n#EXT-X-MEDIA:TYPE=AUDIO,GROUP-ID=\"a\",DEFAULT=YES,URI=\"aud/x.m3u8\"\n#EXT-X-STREAM-INF:BANDWIDTH=1,RESOLUTION=1280x720\n720/i.m3u8\n#EXT-X-STREAM-INF:BANDWIDTH=2,RESOLUTION=1920x1080,CODECS=\"x\"\nhttps://h/1080.m3u8\n";
        let (l, a) = parse_master(m, "https://cdn.x/p/master.m3u8?t=1");
        assert_eq!(l[0], ("1080p".into(), "https://h/1080.m3u8".into()));
        assert_eq!(l[1].1, "https://cdn.x/p/720/i.m3u8");
        assert_eq!(a, "https://cdn.x/p/aud/x.m3u8");
        assert_eq!(resolve("https://a.b/c/d.m3u8", "/e.ts"), "https://a.b/e.ts");
        assert_eq!(select_quality(&l, "720").unwrap(), "https://cdn.x/p/720/i.m3u8");
        assert!(is_cine("tv-tt123") && !is_cine("tv-x") && prov_of("miruro-5") == "miruro");
    }
}
