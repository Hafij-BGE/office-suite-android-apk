//! A newer version of the app: looked for once a day a few seconds after the start, and offered in
//! a pop-up (Skip this version, Later, Update). Update downloads this app's own APK, compares its
//! SHA-256 with the one GitHub gives and hands it to Android, which asks before it installs: nothing
//! is downloaded or installed without a tap. The switch and Check now are at the foot of the What's
//! new sheet.
//!
//! The releases are asked from the developer's server, or from GitHub when it doesn't answer;
//! nothing is sent but the request. Every release of this repository is a prerelease, so they count.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::mpsc::{Receiver, TryRecvError, channel};
use std::time::Duration;

use egui::{Align2, Color32, CornerRadius, FontId, Sense, Stroke, StrokeKind, vec2};

use crate::suite::AppKind;
use crate::whatsnew::{Ink, now_secs};

const REPO: &str = "Hafij-BGE/office-suite-android-apk";
const SERVERS: [&str; 2] = ["https://app-counter.hafijbd.workers.dev/v1/github", "https://api.github.com"];
const TAG: &str = "android-v";
const DAY: u64 = 24 * 60 * 60;
/// After a check that failed (offline), how long until the next one.
const RETRY: u64 = 60 * 60;
/// How long after the start the first check waits.
const START: Duration = Duration::from_secs(5);
const NOTES: usize = 8;
/// The largest APK downloaded (they are about 30 MB).
const MAX_APK: u64 = 300 << 20;

/// A release this app can be updated to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Offer {
    version: String,
    notes: Vec<String>,
    /// The release's page.
    page: String,
    /// The APK to install; `None` when it isn't one this app may take.
    apk: Option<Apk>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Apk {
    url: String,
    /// Lower-case hex, from GitHub.
    sha256: String,
    size: u64,
}

/// The APK file name's start for each app.
fn apk_prefix(app: AppKind) -> &'static str {
    match app {
        AppKind::Writer => "OfficeWriter-",
        AppKind::Slides => "OfficeSlides-",
        AppKind::Sheets => "OfficeSheets-",
    }
}

/// `1.2.0-beta` as its numbers, and whether it is a final release (sorted after its betas).
fn version_key(v: &str) -> Option<(Vec<u64>, bool)> {
    let v = v.trim();
    let end = v.find(|c: char| !c.is_ascii_digit() && c != '.').unwrap_or(v.len());
    let (numbers, rest) = v.split_at(end);
    let mut list = numbers.trim_end_matches('.').split('.').map(|n| n.parse().ok()).collect::<Option<Vec<u64>>>()?;
    while list.last() == Some(&0) {
        list.pop();
    }
    Some((list, rest.is_empty() || rest.starts_with('+')))
}

fn newer(a: &str, b: &str) -> bool {
    matches!((version_key(a), version_key(b)), (Some(a), Some(b)) if a > b)
}

/// The newest release with a version above `current` that has an APK of `app`.
fn pick(releases: &serde_json::Value, app: Option<AppKind>, current: &str) -> Option<Offer> {
    let mut best: Option<Offer> = None;
    for r in releases.as_array()? {
        let Some(tag) = r["tag_name"].as_str() else { continue };
        let Some(version) = tag.strip_prefix(TAG) else { continue };
        // The tag becomes part of an address.
        let plain = version.chars().all(|c| c.is_ascii_alphanumeric() || ".-_".contains(c));
        if !plain || r["draft"].as_bool() == Some(true) || !newer(version, best.as_ref().map_or(current, |b| &b.version)) {
            continue;
        }
        let asset = app.and_then(|app| {
            let assets = r["assets"].as_array()?;
            assets.iter().find(|a| a["name"].as_str().is_some_and(|n| n.starts_with(apk_prefix(app)) && n.ends_with(".apk")))
        });
        if app.is_some() && asset.is_none() {
            continue;
        }
        best = Some(Offer {
            version: version.to_string(),
            notes: notes(r["body"].as_str().unwrap_or_default(), app),
            page: format!("https://github.com/{REPO}/releases/tag/{tag}"),
            apk: asset.and_then(|a| checked(a, tag)),
        });
    }
    best
}

/// A release file that may be installed: on this repository's release, with a SHA-256 from GitHub.
fn checked(asset: &serde_json::Value, tag: &str) -> Option<Apk> {
    let url = asset["browser_download_url"].as_str()?;
    let sha256 = asset["digest"].as_str()?.strip_prefix("sha256:")?;
    let ours = url.starts_with(&format!("https://github.com/{REPO}/releases/download/{tag}/"));
    let hash = sha256.len() == 64 && sha256.chars().all(|c| c.is_ascii_hexdigit());
    (ours && hash).then(|| Apk { url: url.to_string(), sha256: sha256.to_ascii_lowercase(), size: asset["size"].as_u64().unwrap_or(0) })
}

/// The first bullets of the newest section of the release notes, as plain text, without those about
/// the other apps ("**Slides:** …").
fn notes(body: &str, app: Option<AppKind>) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut open = false;
    for line in body.lines() {
        let text = line.trim();
        if text.starts_with('#') && !out.is_empty() {
            break;
        }
        if let Some(item) = line.strip_prefix("- ").or_else(|| line.strip_prefix("* ")) {
            out.push(item.trim().to_string());
            open = true;
        } else if open && !text.is_empty() && line.starts_with(' ') {
            // A bullet that goes on over the next line.
            if let Some(last) = out.last_mut() {
                last.push(' ');
                last.push_str(text.trim_start_matches("- "));
            }
        } else {
            open = false;
        }
    }
    let others = |s: &String| AppKind::ALL.into_iter().any(|k| app.is_some_and(|a| a != k) && s.starts_with(&format!("**{}:**", k.label())));
    out.retain(|s| !others(s));
    out.into_iter().take(NOTES).map(|s| s.replace("**", "").replace('`', "")).collect()
}

/// The releases from the first server that gives a list. `get` reads one address.
fn fetch(get: impl Fn(&str) -> Result<String, String>) -> Result<serde_json::Value, String> {
    let mut error = String::new();
    for server in SERVERS {
        match get(&format!("{server}/repos/{REPO}/releases?per_page=30"))
            .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).map_err(|e| e.to_string()))
        {
            Ok(v) if v.is_array() => return Ok(v),
            Ok(_) => error = format!("{server}: not a list of releases"),
            Err(e) => error = e,
        }
    }
    Err(error)
}

fn agent(limit: Duration) -> ureq::Agent {
    let tls = ureq::tls::TlsConfig::builder().root_certs(ureq::tls::RootCerts::WebPki).build();
    ureq::Agent::config_builder()
        .timeout_global(Some(limit))
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent("reefora-update")
        .tls_config(tls)
        .build()
        .into()
}

fn get(url: &str) -> Result<String, String> {
    let mut resp = agent(Duration::from_secs(20)).get(url).call().map_err(|e| e.to_string())?;
    resp.body_mut().with_config().limit(8 << 20).read_to_string().map_err(|e| e.to_string())
}

/// What the download thread shares with the pop-up.
#[derive(Default)]
struct Progress {
    done: AtomicU64,
    stop: AtomicBool,
}

/// Downloads `apk` to `file`, which is there only when its checksum is right.
fn download(apk: &Apk, file: &Path, progress: &Progress, step: impl Fn()) -> Result<(), String> {
    let mut resp = agent(Duration::from_secs(30 * 60)).get(&apk.url).call().map_err(|e| format!("The download failed: {e}"))?;
    let body = resp.body_mut().with_config().limit(MAX_APK).reader();
    store(body, &apk.sha256, file, progress, step)
}

fn store(mut from: impl Read, sha256: &str, file: &Path, progress: &Progress, step: impl Fn()) -> Result<(), String> {
    use sha2::Digest;
    let part = file.with_extension("part");
    let result = (|| {
        let mut out = std::fs::File::create(&part).map_err(|e| format!("The update couldn't be stored: {e}"))?;
        let mut hash = sha2::Sha256::new();
        let mut buf = vec![0; 128 * 1024];
        loop {
            if progress.stop.load(Ordering::Relaxed) {
                return Err(String::new());
            }
            let n = from.read(&mut buf).map_err(|e| format!("The download stopped: {e}"))?;
            let Some(data) = buf.get(..n).filter(|d| !d.is_empty()) else { break };
            hash.update(data);
            out.write_all(data).map_err(|e| format!("The update couldn't be stored: {e}"))?;
            progress.done.fetch_add(n as u64, Ordering::Relaxed);
            step();
        }
        let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
        if got != sha256 {
            return Err("The download doesn't match its checksum, so it was deleted.".to_string());
        }
        out.sync_all().and_then(|()| std::fs::rename(&part, file)).map_err(|e| format!("The update couldn't be stored: {e}"))
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&part);
    }
    result
}

/// The state of an update the user asked for.
enum Job {
    Loading { progress: Arc<Progress>, end: Receiver<Result<PathBuf, String>> },
    Failed(String),
}

/// What is kept in `update.json`.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
struct Kept {
    off: bool,
    /// When a check last got an answer (seconds since 1970).
    checked: u64,
    /// The version never to offer by itself again.
    skipped: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Status {
    #[default]
    Idle,
    Checking,
    UpToDate,
    Failed,
}

/// The check, and the pop-up that offers what it found.
#[derive(Default)]
pub struct Updates {
    version: String,
    app: Option<AppKind>,
    file: Option<PathBuf>,
    kept: Kept,
    /// When a check last started (seconds since 1970).
    tried: u64,
    running: Option<Receiver<Result<Option<Offer>, String>>>,
    status: Status,
    /// Check now was tapped: a skipped version is offered too.
    asked: bool,
    offer: Option<Offer>,
    /// The offer comes from Check now.
    found_now: bool,
    /// The pop-up is on screen.
    pub showing: bool,
    job: Option<Job>,
    /// A checked APK for the host to hand to Android.
    ready: Option<PathBuf>,
}

impl Updates {
    pub fn new(file: Option<PathBuf>, version: &str, app: Option<AppKind>) -> Updates {
        let v: serde_json::Value =
            file.as_ref().and_then(|f| std::fs::read_to_string(f).ok()).and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default();
        let kept = Kept {
            off: v["off"].as_bool().unwrap_or(false),
            checked: v["checked"].as_u64().unwrap_or(0),
            skipped: v["skipped"].as_str().unwrap_or_default().to_string(),
        };
        Updates { version: version.to_string(), app, file, kept, ..Default::default() }
    }

    fn keep(&self) {
        let Some(file) = &self.file else { return };
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let k = &self.kept;
        if let Err(e) = std::fs::write(file, serde_json::json!({ "off": k.off, "checked": k.checked, "skipped": k.skipped }).to_string()) {
            log::warn!("{}: {e}", file.display());
        }
    }

    fn due(&self, now: u64) -> bool {
        let since = |t: u64, wait: u64| now.checked_sub(t).is_none_or(|age| age >= wait);
        !self.kept.off && self.running.is_none() && self.offer.is_none() && since(self.kept.checked, DAY) && since(self.tried, RETRY)
    }

    /// The daily check, when it is due. The host calls it every frame; tests never do.
    pub fn daily(&mut self, ctx: &egui::Context) {
        let now = now_secs();
        if self.due(now) {
            let wait = if self.tried == 0 { START } else { Duration::ZERO };
            self.start(ctx, wait, now);
        }
    }

    fn check_now(&mut self, ctx: &egui::Context) {
        self.asked = true;
        self.status = Status::Checking;
        if self.running.is_none() {
            self.start(ctx, Duration::ZERO, now_secs());
        }
    }

    fn start(&mut self, ctx: &egui::Context, wait: Duration, now: u64) {
        self.tried = now;
        let (tx, rx) = channel();
        let (ctx, app, version) = (ctx.clone(), self.app, self.version.clone());
        let spawned = std::thread::Builder::new().name("update-check".into()).spawn(move || {
            std::thread::sleep(wait);
            let _ = tx.send(fetch(get).map(|list| pick(&list, app, &version)));
            ctx.request_repaint();
        });
        match spawned {
            Ok(_) => self.running = Some(rx),
            Err(e) => self.answered(Err(e.to_string()), now),
        }
    }

    fn poll(&mut self) {
        let answer = match self.running.as_ref().map(Receiver::try_recv) {
            Some(Ok(answer)) => answer,
            Some(Err(TryRecvError::Disconnected)) => Err("the check stopped".to_string()),
            Some(Err(TryRecvError::Empty)) | None => return,
        };
        self.running = None;
        self.answered(answer, now_secs());
    }

    fn answered(&mut self, answer: Result<Option<Offer>, String>, now: u64) {
        let asked = std::mem::take(&mut self.asked);
        self.status = match answer {
            Ok(found) => {
                self.kept.checked = now;
                self.keep();
                self.found_now = asked;
                let up_to_date = found.is_none();
                self.offer = found.filter(|o| asked || (!self.kept.off && o.version != self.kept.skipped));
                if asked && up_to_date { Status::UpToDate } else { Status::Idle }
            }
            Err(e) => {
                log::info!("update check: {e}");
                if asked { Status::Failed } else { Status::Idle }
            }
        };
    }

    /// Whether a new version waits to be shown.
    fn found(&self) -> bool {
        self.offer.is_some()
    }

    /// Whether Check now found one: the What's new sheet closes for it.
    pub fn found_now(&self) -> bool {
        self.found_now && self.found()
    }

    /// Start the download of the version shown.
    fn update(&mut self, ctx: &egui::Context, apk: Apk) {
        let (tx, end) = channel();
        let progress = Arc::new(Progress::default());
        let (ctx, shared) = (ctx.clone(), progress.clone());
        let file = std::env::temp_dir().join("reefora-update.apk");
        let spawned = std::thread::Builder::new().name("update-download".into()).spawn(move || {
            let step = || ctx.request_repaint_after(Duration::from_millis(100));
            let _ = tx.send(download(&apk, &file, &shared, step).map(|()| file));
            ctx.request_repaint();
        });
        self.job = Some(match spawned {
            Ok(_) => Job::Loading { progress, end },
            Err(e) => Job::Failed(e.to_string()),
        });
    }

    fn poll_job(&mut self) {
        let Some(Job::Loading { end, .. }) = &self.job else { return };
        let failed = match end.try_recv() {
            Ok(Ok(file)) => {
                self.ready = Some(file);
                self.later();
                return;
            }
            Ok(Err(e)) => e,
            Err(TryRecvError::Disconnected) => "The download stopped.".to_string(),
            Err(TryRecvError::Empty) => return,
        };
        log::warn!("update: {failed}");
        self.job = Some(Job::Failed(failed));
    }

    /// The downloaded and checked APK, once: the host opens Android's install screen for it.
    pub fn take_ready(&mut self) -> Option<PathBuf> {
        self.ready.take()
    }

    /// Close the pop-up (a download stops); the next day's check offers the version again.
    pub fn later(&mut self) {
        if let Some(Job::Loading { progress, .. }) = self.job.take() {
            progress.stop.store(true, Ordering::Relaxed);
        }
        self.offer = None;
        self.showing = false;
    }

    fn skip(&mut self) {
        if let Some(o) = &self.offer {
            self.kept.skipped = o.version.clone();
            self.keep();
        }
        self.later();
    }

    /// The switch and Check now, at the foot of the What's new sheet.
    pub fn settings(&mut self, ui: &mut egui::Ui, accent: Color32, ink: &Ink) {
        self.poll();
        let font = FontId::proportional;
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 50.0), Sense::click());
        let on = !self.kept.off;
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::CheckBox, true, on, "Check for new versions"));
        if resp.clicked() {
            self.kept.off = on;
            self.keep();
        }
        let track = egui::Rect::from_center_size(egui::pos2(r.max.x - 24.0, r.center().y), vec2(42.0, 24.0));
        let p = ui.painter();
        p.rect_filled(track, 12.0, if self.kept.off { ink.dim.gamma_multiply(0.5) } else { accent });
        let knob = if self.kept.off { track.min.x + 12.0 } else { track.max.x - 12.0 };
        p.circle_filled(egui::pos2(knob, track.center().y), 9.0, Color32::WHITE);
        p.text(egui::pos2(r.min.x, r.min.y + 15.0), Align2::LEFT_CENTER, "Check for new versions", font(15.0), ink.text);
        let hint = "Once a day; a new version installs only when you press Update";
        let hint = p.layout(hint.to_string(), font(12.0), ink.dim, track.min.x - r.min.x - 8.0);
        p.galley(egui::pos2(r.min.x, r.min.y + 25.0), hint, ink.dim);

        ui.add_space(6.0);
        let label = match self.status {
            Status::Idle => "Check now",
            Status::Checking => "Checking…",
            Status::UpToDate => "You have the newest version",
            Status::Failed => "The check failed. Tap to try again",
        };
        if button(ui, label, None, accent, ink).clicked() && self.status != Status::Checking {
            self.check_now(ui.ctx());
        }
    }

    /// Draws the pop-up when a new version was found; not while `wait` (something else is open).
    pub fn ui(&mut self, ctx: &egui::Context, wait: bool, accent: Color32, dark: bool) {
        self.poll();
        self.poll_job();
        let Some(offer) = self.offer.clone().filter(|_| self.showing || !wait) else { return };
        self.showing = true;
        let ink = Ink::of(dark);
        let screen = ctx.content_rect();
        let width = (screen.width() - 24.0).clamp(200.0, 460.0);
        let frame = egui::Frame::NONE.fill(ink.sheet).corner_radius(CornerRadius::same(20)).stroke(Stroke::new(1.0, ink.line)).inner_margin(18);
        let modal = egui::Modal::new(egui::Id::unique("update_offer")).frame(frame).show(ctx, |ui| {
            ui.set_width(width - 36.0);
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            let line = |ui: &mut egui::Ui, text: String, size: f32, color: Color32| {
                ui.add(egui::Label::new(egui::RichText::new(text).font(FontId::proportional(size)).color(color)).wrap().selectable(false));
            };
            let name = self.app.map_or(crate::suite::SUITE_NAME.to_string(), |a| format!("Reefora {}", a.label()));
            line(ui, format!("{name} {} is available", offer.version), 20.0, ink.text);
            ui.add_space(6.0);
            line(ui, format!("You have {}.", self.version), 14.0, ink.dim);
            ui.add_space(8.0);
            egui::ScrollArea::vertical().max_height((screen.height() - 290.0).clamp(60.0, 420.0)).show(ui, |ui| {
                for note in &offer.notes {
                    ui.add_space(6.0);
                    line(ui, format!("•  {note}"), 14.5, ink.text);
                }
            });
            ui.add_space(16.0);
            if let Some(Job::Loading { progress, .. }) = &self.job {
                let size = offer.apk.as_ref().map_or(0, |a| a.size);
                progress_bar(ui, progress.done.load(Ordering::Relaxed), size, accent, &ink);
                ui.add_space(12.0);
                if button(ui, "Cancel", None, accent, &ink).clicked() {
                    self.later();
                }
                return;
            }
            if let Some(Job::Failed(why)) = &self.job {
                line(ui, why.clone(), 14.0, if ink.dark { Color32::from_rgb(0xFF, 0x8A, 0x80) } else { Color32::from_rgb(0xB3, 0x26, 0x1E) });
                ui.add_space(12.0);
            }
            let label = if offer.apk.is_none() {
                "Open download page"
            } else if self.job.is_some() {
                "Try again"
            } else {
                "Update"
            };
            if button(ui, label, Some(accent), accent, &ink).clicked() {
                match offer.apk.clone() {
                    Some(apk) => self.update(ui.ctx(), apk),
                    None => {
                        ui.ctx().open_url(egui::OpenUrl::new_tab(&offer.page));
                        self.later();
                    }
                }
                return;
            }
            ui.add_space(8.0);
            ui.columns(2, |cols| {
                if let [skip, later] = cols {
                    if button(skip, "Skip this version", None, accent, &ink).clicked() {
                        self.skip();
                    }
                    if button(later, "Later", None, accent, &ink).clicked() {
                        self.later();
                    }
                }
            });
        });
        // A tap beside the pop-up doesn't stop a download (Cancel and Back do).
        if modal.should_close() && !matches!(self.job, Some(Job::Loading { .. })) {
            self.later();
        }
        if !self.showing || self.job.is_some() {
            ctx.request_repaint();
        }
    }
}

/// How much of the download is there, in words and as a bar.
fn progress_bar(ui: &mut egui::Ui, done: u64, size: u64, accent: Color32, ink: &Ink) {
    let mb = |n: u64| n as f64 / 1_000_000.0;
    let part = if size > 0 { (done as f32 / size as f32).clamp(0.0, 1.0) } else { 0.0 };
    let text = if size > 0 { format!("Downloading {:.1} of {:.1} MB", mb(done), mb(size)) } else { format!("Downloading {:.1} MB", mb(done)) };
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 34.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ProgressIndicator, true, &text));
    ui.painter().text(egui::pos2(r.min.x, r.min.y + 9.0), Align2::LEFT_CENTER, &text, FontId::proportional(14.0), ink.text);
    let track = egui::Rect::from_min_max(egui::pos2(r.min.x, r.max.y - 8.0), r.max);
    ui.painter().rect_filled(track, 4.0, ink.dim.gamma_multiply(0.3));
    ui.painter().rect_filled(egui::Rect::from_min_size(track.min, vec2(track.width() * part, 8.0)), 4.0, accent);
}

/// A button as wide as its place: filled with a colour, or outlined.
fn button(ui: &mut egui::Ui, label: &str, fill: Option<Color32>, accent: Color32, ink: &Ink) -> egui::Response {
    let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, label));
    let down = resp.is_pointer_button_down_on();
    let color = match fill {
        Some(c) => {
            ui.painter().rect_filled(r, 14.0, if down { c.gamma_multiply(0.8) } else { c });
            Color32::WHITE
        }
        None => {
            let back = if down { ink.press } else { ink.card };
            ui.painter().rect(r, 14.0, back, Stroke::new(1.0, ink.line), StrokeKind::Inside);
            if ink.dark { accent.lerp_to_gamma(Color32::WHITE, 0.45) } else { accent }
        }
    };
    ui.painter().text(r.center(), Align2::CENTER_CENTER, label, FontId::proportional(15.0), color);
    resp
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn release(version: &str, apps: &[&str]) -> serde_json::Value {
        let tag = format!("android-v{version}");
        let assets: Vec<_> = apps
            .iter()
            .map(|a| {
                let name = format!("Office{a}-{version}-android-release.apk");
                json!({ "name": name, "size": 5, "digest": format!("sha256:{}", "ab".repeat(32)),
                    "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{name}") })
            })
            .collect();
        json!({ "tag_name": tag, "prerelease": true, "draft": false, "body": "- Faster", "assets": assets })
    }

    #[test]
    fn versions_compare_as_numbers_and_a_beta_is_older_than_its_release() {
        assert!(newer("0.10.0", "0.9.12") && newer("1.2.0", "1.2.0-beta.3") && newer("1.2.1-beta", "1.2.0"));
        assert!(!newer("0.10", "0.10.0") && !newer("1.2.0-nightly", "1.2.0") && !newer("soon", "1.0") && !newer("1.0", "1.0"));
    }

    #[test]
    fn each_app_gets_its_own_apk_from_the_newest_prerelease_that_has_it() {
        let list = json!([release("0.10.1", &["Writer", "Sheets"]), release("0.12.0", &["Sheets"]), release("0.11.0", &["Writer"])]);
        let writer = pick(&list, Some(AppKind::Writer), "0.10.0").unwrap();
        assert_eq!(writer.version, "0.11.0");
        let apk = writer.apk.unwrap();
        assert!(apk.url.ends_with("/android-v0.11.0/OfficeWriter-0.11.0-android-release.apk"), "{}", apk.url);
        assert_eq!((apk.sha256, apk.size), ("ab".repeat(32), 5));
        assert_eq!(pick(&list, Some(AppKind::Sheets), "0.10.0").unwrap().version, "0.12.0");
        assert_eq!(pick(&list, Some(AppKind::Slides), "0.10.0"), None);
        assert_eq!(pick(&list, Some(AppKind::Writer), "0.11.0"), None);
        assert!(pick(&list, None, "0.10.0").unwrap().apk.is_none(), "the build with all three has no APK there");
        let mut draft = release("9.0.0", &["Writer"]);
        draft["draft"] = json!(true);
        assert_eq!(pick(&json!([draft]), Some(AppKind::Writer), "0.10.0"), None);
    }

    #[test]
    fn a_file_from_elsewhere_or_without_a_checksum_only_opens_the_release_page() {
        for (key, value) in
            [("digest", json!(null)), ("digest", json!("sha256:12")), ("browser_download_url", json!("https://example.com/OfficeWriter.apk"))]
        {
            let mut r = release("1.0.0", &["Writer"]);
            r["assets"][0][key] = value;
            let o = pick(&json!([r]), Some(AppKind::Writer), "0.10.0").unwrap();
            assert_eq!(o.page, "https://github.com/Hafij-BGE/office-suite-android-apk/releases/tag/android-v1.0.0");
            assert_eq!(o.apk, None);
        }
        let mut odd = release("1.0.0", &["Writer"]);
        odd["tag_name"] = json!("android-v1.0.0/../../x");
        assert_eq!(pick(&json!([odd]), Some(AppKind::Writer), "0.10.0"), None);
    }

    #[test]
    fn github_is_asked_when_the_server_does_not_answer() {
        let asked = std::cell::RefCell::new(Vec::new());
        let answer = |bad: Result<String, String>| {
            asked.borrow_mut().clear();
            fetch(|url| {
                asked.borrow_mut().push(url.to_string());
                if url.starts_with(SERVERS[0]) { bad.clone() } else { Ok("[]".into()) }
            })
        };
        for bad in [Err("offline".to_string()), Ok("<html>".to_string()), Ok("{}".to_string())] {
            assert_eq!(answer(bad), Ok(json!([])));
            assert_eq!(asked.borrow().len(), 2);
            assert!(asked.borrow()[1].starts_with("https://api.github.com/repos/Hafij-BGE/office-suite-android-apk/releases"));
        }
        assert!(answer(Ok("[]".into())).is_ok() && asked.borrow().len() == 1);
        assert!(fetch(|_| Err("offline".into())).is_err());
    }

    #[test]
    fn once_a_day_after_an_answer_and_never_a_skipped_version() {
        let file = std::env::temp_dir().join(format!("reefora-update-{}", std::process::id())).join("update.json");
        let _ = std::fs::remove_file(&file);
        let open = || Updates::new(Some(file.clone()), "0.10.0", Some(AppKind::Writer));
        let offer = pick(&json!([release("0.11.0", &["Writer"])]), Some(AppKind::Writer), "0.10.0");
        let t = 100 * DAY;
        let mut u = open();
        assert!(u.due(t));
        u.answered(Err("offline".into()), t);
        assert!(open().due(t + 60), "an offline start tries again");
        u.answered(Ok(offer.clone()), t);
        assert!(u.found() && !u.due(t + 2 * DAY), "one is waiting already");
        u.later();
        assert!(!open().due(t + DAY - 1) && open().due(t + DAY));
        u.answered(Ok(offer.clone()), t + DAY);
        assert!(u.found());
        u.skip();
        let mut u = open();
        u.answered(Ok(offer.clone()), t + 9 * DAY);
        assert!(!u.found());
        u.asked = true;
        u.answered(Ok(offer.clone()), t + 9 * DAY);
        assert!(u.found(), "Check now offers it all the same");
        u.later();
        u.kept.off = true;
        u.keep();
        assert!(!open().due(t + 99 * DAY));
        u.answered(Ok(offer), t);
        assert!(!u.found(), "turned off while a check ran");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn only_a_download_with_the_right_checksum_is_kept() {
        let dir = std::env::temp_dir().join(format!("reefora-update-apk-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let file = dir.join("u.apk");
        // SHA-256 of "abc" (FIPS 180-2).
        let sha = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";
        let progress = Progress::default();
        assert!(store(&b"abd"[..], sha, &file, &progress, || ()).unwrap_err().contains("checksum"));
        assert_eq!(std::fs::read_dir(&dir).unwrap().count(), 0, "nothing stays of a bad download");
        progress.stop.store(true, Ordering::Relaxed);
        assert!(store(&b"abc"[..], sha, &file, &progress, || ()).is_err() && !file.exists(), "cancelled");
        let progress = Progress::default();
        assert_eq!(store(&b"abc"[..], sha, &file, &progress, || ()), Ok(()));
        assert_eq!((std::fs::read(&file).unwrap(), progress.done.load(Ordering::Relaxed)), (b"abc".to_vec(), 3));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_finished_download_goes_to_the_host_once_and_a_failed_one_stays_in_the_pop_up() {
        let mut u = Updates::new(None, "0.10.0", Some(AppKind::Writer));
        u.answered(Ok(pick(&json!([release("0.11.0", &["Writer"])]), Some(AppKind::Writer), "0.10.0")), DAY);
        let (tx, end) = channel();
        u.job = Some(Job::Loading { progress: Arc::default(), end });
        u.poll_job();
        assert!(matches!(u.job, Some(Job::Loading { .. })) && u.take_ready().is_none());
        tx.send(Err("offline".into())).unwrap();
        u.poll_job();
        assert!(matches!(&u.job, Some(Job::Failed(e)) if e == "offline") && u.found());
        let (tx, end) = channel();
        u.job = Some(Job::Loading { progress: Arc::default(), end });
        tx.send(Ok("u.apk".into())).unwrap();
        u.poll_job();
        assert_eq!(u.take_ready(), Some("u.apk".into()));
        assert!(u.take_ready().is_none() && u.job.is_none() && !u.found());
    }

    #[test]
    fn notes_are_the_newest_sections_plain_bullets_for_this_app() {
        let body = "Intro\n\n## New in 2: a\n\n- **Writer:** a `b`\n  goes on\n- **Slides:** c\n- d\n\n## New in 1\n- old\n";
        assert_eq!(notes(body, Some(AppKind::Writer)), ["Writer: a b goes on", "d"]);
        assert_eq!(notes(body, None).len(), 3);
        assert_eq!(notes(&"- x\n".repeat(20), None).len(), NOTES);
    }

    #[test]
    fn the_pop_up_waits_while_something_else_is_open() {
        let ctx = egui::Context::default();
        let mut u = Updates::new(None, "0.10.0", Some(AppKind::Writer));
        u.answered(Ok(pick(&json!([release("0.11.0", &["Writer"])]), Some(AppKind::Writer), "0.10.0")), DAY);
        for (wait, showing) in [(true, false), (false, true), (true, true)] {
            let mut out = ctx.run_ui(egui::RawInput::default(), |ui| u.ui(ui.ctx(), wait, Color32::BLUE, false));
            out.textures_delta.clear();
            assert_eq!(u.showing, showing);
        }
    }
}
