//! What was copied, newest first: texts, files, pictures, codes from messages.
use crate::color::Color;
use crate::i18n::tr;
use crate::search::fold;
use serde::{Deserialize, Serialize, Serializer};
use std::time::{Duration, Instant};

/// The clipboard can report the same capture more than once. Use the stash's
/// content identity, never a global cooldown that would swallow different shots.
#[derive(Default)]
pub struct ShotOffers(Option<(u64, Instant)>);

impl ShotOffers {
    pub fn accept(&mut self, id: u64, now: Instant) -> bool {
        if self.0.is_some_and(|(last, at)| last == id && now.saturating_duration_since(at) < Duration::from_millis(1250)) {
            return false;
        }
        self.0 = Some((id, now));
        true
    }

    pub fn recent(&self, now: Instant) -> bool {
        self.0.is_some_and(|(_, at)| now.saturating_duration_since(at) < Duration::from_secs(5))
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum StashKind {
    Text(String),
    Files(Vec<String>),
    /// A PNG in the stash folder.
    Image(String),
    Code {
        code: String,
        from: String,
    },
}

/// What is known about a picture besides its name.
#[derive(Clone, Copy, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Picture {
    pub w: u32,
    pub h: u32,
    pub bytes: u64,
    /// Taken of the screen, and not copied from somewhere.
    pub shot: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct StashItem {
    pub id: u64,
    pub at: i64,
    pub pinned: bool,
    pub kind: StashKind,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub picture: Option<Picture>,
}

/// A part of the list.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Sort {
    #[default]
    All,
    Pictures,
    Texts,
    Files,
}
impl Sort {
    pub const ALL: [Sort; 4] = [Sort::All, Sort::Pictures, Sort::Texts, Sort::Files];
}

impl StashItem {
    /// The picture that stands for it: itself, or the first one among copied files.
    pub fn face(&self) -> Option<&str> {
        match &self.kind {
            StashKind::Image(p) => Some(p),
            StashKind::Files(f) => f.iter().find(|f| is_picture(f)).map(String::as_str),
            _ => None,
        }
    }
    pub fn shot(&self) -> bool {
        self.picture.is_some_and(|p| p.shot)
    }
    /// The address, when the text is nothing else.
    pub fn link(&self) -> Option<&str> {
        let StashKind::Text(t) = &self.kind else { return None };
        let t = t.trim();
        ((t.starts_with("https://") || t.starts_with("http://")) && t.len() > 10 && !t.contains(char::is_whitespace)).then_some(t)
    }
    /// The colour, when the text is `#rrggbb` and nothing else.
    pub fn color(&self) -> Option<Color> {
        let StashKind::Text(t) = &self.kind else { return None };
        let t = t.trim();
        (t.len() == 7 && t.starts_with('#')).then(|| Color::parse(t)).flatten()
    }
    /// The beginning of a text in one line.
    pub fn line(&self) -> String {
        let t = match &self.kind {
            StashKind::Text(t) => t,
            StashKind::Code { code, .. } => code,
            _ => return String::new(),
        };
        // Someone may have copied a book.
        let head: String = t.trim_start().chars().take(400).collect();
        head.split_whitespace().collect::<Vec<_>>().join(" ")
    }
    pub fn is(&self, s: Sort) -> bool {
        match s {
            Sort::All => true,
            Sort::Pictures => self.face().is_some(),
            Sort::Texts => matches!(self.kind, StashKind::Text(_) | StashKind::Code { .. }),
            Sort::Files => matches!(self.kind, StashKind::Files(_)),
        }
    }
    /// What a search looks through.
    fn words(&self) -> String {
        const FAR: usize = 20_000;
        let mut t = match &self.kind {
            StashKind::Text(t) => t.chars().take(FAR).collect(),
            StashKind::Files(f) => f.iter().flat_map(|f| [f.as_str(), "\n"]).collect(),
            StashKind::Code { code, from } => format!("{code}\n{from}\ncode\n{}", tr("Code")),
            StashKind::Image(_) => String::new(),
        };
        if self.face().is_some() {
            t += &format!("\npicture\n{}", tr("Picture"));
        }
        if self.shot() {
            t += &format!("\nscreenshot\n{}", tr("Screenshot"));
        }
        if self.link().is_some() {
            t += "\nlink";
        }
        t.chars().map(fold).collect()
    }
    fn weight(&self) -> u64 {
        match &self.kind {
            StashKind::Image(_) => self.picture.map_or(0, |p| p.bytes),
            StashKind::Text(t) => t.len() as u64,
            _ => 0,
        }
    }
    /// Something that is worthless in a few minutes, and nobody's business.
    fn passing(&self) -> bool {
        matches!(self.kind, StashKind::Code { .. }) && !self.pinned
    }
    fn is_image(&self) -> bool {
        matches!(self.kind, StashKind::Image(_))
    }
}

/// Is this file a picture, by its name?
pub fn is_picture(path: &str) -> bool {
    let end = path.rsplit(['\\', '/']).next().and_then(|n| n.rsplit_once('.')).map(|(_, e)| e.to_ascii_lowercase());
    matches!(end.as_deref(), Some("png" | "jpg" | "jpeg" | "gif" | "webp" | "bmp" | "tif" | "tiff" | "heic" | "avif" | "ico"))
}

/// Did a picture on the clipboard come from a program that takes screenshots? Windows does some of it
/// through helpers; for those `keys` counts, the seconds since the keys for a screenshot were pressed.
pub fn is_shot(program: &str, keys: Option<u64>) -> bool {
    let p = program.rsplit(['\\', '/']).next().unwrap_or("").to_ascii_lowercase();
    let p = p.strip_suffix(".exe").unwrap_or(&p);
    const TAKERS: [&str; 16] = [
        "snippingtool",
        "screenclippinghost",
        "screensketch",
        "sharex",
        "greenshot",
        "lightshot",
        "flameshot",
        "picpick",
        "snagit",
        "snipaste",
        "pixpin",
        "ksnip",
        "gyazo",
        "monosnap",
        "fscapture",
        "winsnap",
    ];
    const HELPERS: [&str; 7] = ["", "explorer", "csrss", "svchost", "dllhost", "shellexperiencehost", "applicationframehost"];
    TAKERS.iter().any(|t| p.starts_with(t)) || HELPERS.contains(&p) && keys.is_some_and(|s| s <= 60)
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Stash {
    #[serde(serialize_with = "lasting")]
    pub items: Vec<StashItem>,
    next: u64,
}

/// Login codes are never written down, unless somebody pinned one.
fn lasting<S: Serializer>(items: &[StashItem], s: S) -> Result<S::Ok, S::Error> {
    s.collect_seq(items.iter().filter(|i| !i.passing()))
}

impl Stash {
    /// How many are kept, not counting pinned ones: pictures, and everything else.
    pub const PICTURES: usize = 60;
    pub const OTHERS: usize = 150;
    /// How much all of them may take.
    const PICTURE_BYTES: u64 = 400_000_000;
    const TEXT_BYTES: u64 = 1_500_000;

    /// The same thing copied again moves up. Returns image files that fell out.
    pub fn push(&mut self, kind: StashKind, at: i64, picture: Option<Picture>) -> Vec<String> {
        let mut new = match self.items.iter().position(|x| x.kind == kind) {
            Some(i) => self.items.remove(i),
            None => {
                self.next += 1;
                StashItem { id: self.next, at, pinned: false, kind, picture: None }
            }
        };
        new.at = at;
        if let Some(p) = picture {
            new.picture = Some(Picture { shot: p.shot || new.shot(), ..p });
        }
        let image = new.is_image();
        self.items.insert(0, new);
        self.trim(image)
    }
    /// Let go of the oldest ones of a kind while there are too many. The newest always stays.
    fn trim(&mut self, image: bool) -> Vec<String> {
        let (most, bytes) = if image { (Self::PICTURES, Self::PICTURE_BYTES) } else { (Self::OTHERS, Self::TEXT_BYTES) };
        let mut gone = vec![];
        loop {
            let of: Vec<usize> = (0..self.items.len()).filter(|&i| !self.items[i].pinned && self.items[i].is_image() == image).collect();
            let sum: u64 = of.iter().map(|&i| self.items[i].weight()).sum();
            match of.last() {
                Some(&last) if of.len() > 1 && (of.len() > most || sum > bytes) => gone.push(self.items.remove(last)),
                _ => return images(&gone),
            }
        }
    }
    pub fn get(&self, id: u64) -> Option<&StashItem> {
        self.items.iter().find(|i| i.id == id)
    }
    pub fn remove(&mut self, id: u64) -> Vec<String> {
        let (gone, keep) = std::mem::take(&mut self.items).into_iter().partition(|i| i.id == id);
        self.items = keep;
        images(&gone)
    }
    /// Older versions wrote login codes down. True if there were any.
    pub fn forget_codes(&mut self) -> bool {
        let n = self.items.len();
        self.items.retain(|i| !i.passing());
        self.items.len() < n
    }
    /// Pinned things survive.
    pub fn clear(&mut self) -> Vec<String> {
        let (keep, gone) = std::mem::take(&mut self.items).into_iter().partition(|i| i.pinned);
        self.items = keep;
        images(&gone)
    }
    /// What fits a query, pinned ones first, then the newest. Every word has to be in there somewhere.
    pub fn find(&self, query: &str, sort: Sort) -> Vec<u64> {
        let words: Vec<String> = query.split_whitespace().map(|w| w.chars().map(fold).collect()).collect();
        let mut v: Vec<&StashItem> = self.items.iter().filter(|i| i.is(sort)).collect();
        if !words.is_empty() {
            v.retain(|i| {
                let t = i.words();
                words.iter().all(|w| t.contains(w.as_str()))
            });
        }
        v.sort_by_key(|i| !i.pinned);
        v.iter().map(|i| i.id).collect()
    }
}

fn images(v: &[StashItem]) -> Vec<String> {
    v.iter()
        .filter_map(|i| match &i.kind {
            StashKind::Image(f) => Some(f.clone()),
            _ => None,
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn one_flight_per_capture_not_one_per_clipboard_message() {
        let mut offers = ShotOffers::default();
        let now = Instant::now();
        let at = |ms| now + Duration::from_millis(ms);
        assert!(!offers.recent(now));
        assert!(offers.accept(1, now));
        assert!(!offers.accept(1, at(140)));
        assert!(!offers.accept(1, at(600)));
        assert!(offers.accept(2, at(610)));
        assert!(!offers.accept(2, at(700)));
        assert!(offers.accept(2, at(1910)));
        assert!(offers.recent(at(1920)));
        assert!(!offers.recent(at(6910)));
    }

    fn text(t: &str) -> StashKind {
        StashKind::Text(t.into())
    }
    fn image(n: impl std::fmt::Display) -> StashKind {
        StashKind::Image(format!("{n}.png"))
    }
    const SHOT: Picture = Picture { w: 8, h: 6, bytes: 900, shot: true };

    #[test]
    fn moves_up_and_forgets() {
        let mut s = Stash::default();
        for i in 0..Stash::OTHERS {
            assert!(s.push(text(&format!("{i}")), 2, None).is_empty());
        }
        let id = s.items[5].id;
        let again = s.items[5].kind.clone();
        s.push(again, 3, None);
        assert_eq!((s.items.len(), s.items[0].id, s.items[0].at), (Stash::OTHERS, id, 3), "the same thing, higher up");
        s.push(text("one more"), 4, None);
        assert_eq!((s.items.len(), s.items.iter().any(|i| i.kind == text("0"))), (Stash::OTHERS, false));
        s.items[0].pinned = true;
        s.clear();
        assert_eq!(s.items.len(), 1);
    }
    #[test]
    fn texts_do_not_push_pictures_out() {
        let mut s = Stash::default();
        s.push(image("a"), 1, Some(SHOT));
        for i in 0..Stash::OTHERS + 5 {
            assert!(s.push(text(&format!("{i}")), 2, None).is_empty());
        }
        let gone: Vec<_> = (0..Stash::PICTURES).flat_map(|i| s.push(image(i), 3, Some(SHOT))).collect();
        assert_eq!(gone, ["a.png"]);
    }
    #[test]
    fn big_pictures_make_room() {
        let big = Some(Picture { bytes: Stash::PICTURE_BYTES / 2, ..SHOT });
        let mut s = Stash::default();
        assert!(s.push(image(1), 1, big).is_empty() && s.push(image(2), 2, big).is_empty());
        s.items[1].pinned = true;
        assert!(s.push(image(3), 3, big).is_empty(), "what is pinned does not count");
        assert_eq!(s.push(image(4), 4, big), ["2.png"]);
        assert_eq!(s.push(image(5), 5, Some(Picture { bytes: Stash::PICTURE_BYTES * 2, ..SHOT })), ["3.png", "4.png"], "the newest stays, whatever it weighs");
    }
    #[test]
    fn a_picture_stays_a_screenshot() {
        let mut s = Stash::default();
        s.push(image(1), 1, Some(SHOT));
        s.push(image(1), 2, Some(Picture { shot: false, ..SHOT }));
        s.push(image(1), 3, None);
        assert_eq!((s.items.len(), s.items[0].picture), (1, Some(SHOT)));
    }
    #[test]
    fn finds() {
        let mut s = Stash::default();
        s.push(text("Zażółć gęślą jaźń"), 1, None);
        s.push(image(1), 2, Some(SHOT));
        s.push(image(2), 3, Some(Picture { shot: false, ..SHOT }));
        s.push(StashKind::Files(vec![r"C:\Trip\Beach.JPG".into(), r"C:\Trip\plan.pdf".into()]), 4, None);
        s.push(text("https://example.com/plan"), 5, None);
        s.items[4].pinned = true;
        let all: Vec<u64> = s.find("", Sort::All);
        assert_eq!(all, [1, 5, 4, 3, 2], "pinned first, then the newest");
        assert_eq!(s.find("gesla ZAZ", Sort::All), [1]);
        assert_eq!(s.find("screenshot", Sort::All), [2]);
        assert_eq!(s.find("picture", Sort::All), [4, 3, 2]);
        assert_eq!(s.find("plan", Sort::All), [5, 4]);
        assert_eq!(s.find("plan", Sort::Files), [4]);
        assert_eq!(s.find("", Sort::Pictures), [4, 3, 2]);
        assert_eq!(s.find("", Sort::Texts), [1, 5]);
        assert!(s.find("plan nothing", Sort::All).is_empty());
    }
    #[test]
    fn knows_what_it_is() {
        let of = |k| StashItem { id: 1, at: 0, pinned: false, kind: k, picture: None };
        assert_eq!(of(text(" https://a.example/x \n")).link(), Some("https://a.example/x"));
        assert_eq!(of(text("see https://a.example/x")).link(), None);
        assert!(of(text("#7aa2f7")).color().is_some() && of(text("#7aa2f")).color().is_none() && of(text("#general")).color().is_none());
        assert_eq!(of(text("  one\r\n\ttwo  ")).line(), "one two");
        assert_eq!(of(StashKind::Files(vec!["a.txt".into(), "b.png".into()])).face(), Some("b.png"));
        assert!(is_picture(r"C:\a.b\c.PnG") && !is_picture(r"C:\a.png\c") && !is_picture("png"));
    }
    #[test]
    fn screenshots() {
        for (program, keys, is) in [
            (r"C:\Program Files\WindowsApps\Microsoft.ScreenSketch\SnippingTool\SnippingTool.exe", None, true),
            ("ShareX.exe", None, true),
            (r"C:\Windows\explorer.exe", Some(3), true),
            ("", Some(60), true),
            ("", Some(61), false),
            ("", None, false),
            // Someone pressed the keys, gave up, and copied a picture from a page.
            ("msedge.exe", Some(5), false),
        ] {
            assert_eq!(is_shot(program, keys), is, "{program}");
        }
    }
    #[test]
    fn login_codes_are_not_written_down() {
        let code = |c: &str| StashKind::Code { code: c.into(), from: "Bank".into() };
        let mut s = Stash::default();
        s.push(text("a"), 1, None);
        s.push(code("111222"), 2, None);
        s.push(code("333444"), 3, None);
        s.items[0].pinned = true;
        let kept = serde_json::to_string(&s).unwrap();
        assert!(!kept.contains("111222") && kept.contains("333444") && s.items.len() == 3, "{kept}");
        assert_eq!(serde_json::from_str::<Stash>(&kept).unwrap().next, 3, "the next one gets a number of its own");
        assert!(s.forget_codes() && !s.forget_codes() && s.items.len() == 2);
    }
    #[test]
    fn reads_what_older_versions_wrote() {
        let s: Stash = serde_json::from_str(r#"{"items":[{"id":7,"at":5,"pinned":true,"kind":{"Image":"x.png"}}],"next":7}"#).unwrap();
        assert_eq!((s.items[0].picture, s.items[0].pinned), (None, true));
        assert!(!serde_json::to_string(&s).unwrap().contains("picture"));
    }
}
