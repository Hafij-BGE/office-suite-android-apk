//! What's new: the last releases and what changed in each, from `packaging/android/changelog.json`
//! (built into the app, so it works offline). It opens by itself once after the app's version
//! changes, and any time from the phone menu, the tablet's bar and the home screen. The latest
//! release's changes carry a red NEW tag for the first three days after the update.

use std::path::{Path, PathBuf};

use egui::{Align2, Color32, CornerRadius, FontId, Rect, Sense, Stroke, StrokeKind, pos2, vec2};

use crate::suite::AppKind;
use crate::update::Updates;

const CHANGELOG: &str = include_str!("../../../packaging/android/changelog.json");
/// How many releases the list shows: the installed one and the three before it.
const SHOWN: usize = 4;
/// How long after an update its changes are tagged NEW, in seconds.
const NEW_FOR: u64 = 3 * 24 * 60 * 60;
const RED: Color32 = Color32::from_rgb(0xD9, 0x30, 0x25);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    New,
    Improved,
    Fixed,
    Removed,
}

impl Kind {
    fn parse(s: &str) -> Kind {
        match s {
            "new" => Kind::New,
            "fixed" => Kind::Fixed,
            "removed" => Kind::Removed,
            _ => Kind::Improved,
        }
    }

    fn label(self) -> &'static str {
        match self {
            Kind::New => "New",
            Kind::Improved => "Improved",
            Kind::Fixed => "Fixed",
            Kind::Removed => "Removed",
        }
    }

    /// The label's ink on a light and on a dark card.
    fn ink(self, dark: bool) -> Color32 {
        match (self, dark) {
            (Kind::New, false) => Color32::from_rgb(0x1B, 0x7A, 0x43),
            (Kind::New, true) => Color32::from_rgb(0x6F, 0xD8, 0x9A),
            (Kind::Improved, false) => Color32::from_rgb(0x2B, 0x50, 0xC4),
            (Kind::Improved, true) => Color32::from_rgb(0x9D, 0xB2, 0xFF),
            (Kind::Fixed, false) => Color32::from_rgb(0x8F, 0x55, 0x00),
            (Kind::Fixed, true) => Color32::from_rgb(0xF0, 0xBE, 0x6B),
            (Kind::Removed, false) => Color32::from_rgb(0x5B, 0x61, 0x6E),
            (Kind::Removed, true) => Color32::from_gray(178),
        }
    }
}

#[derive(Clone, Debug)]
struct Change {
    kind: Kind,
    /// The app it is about; `None` for all three.
    app: Option<AppKind>,
    text: String,
}

#[derive(Clone, Debug)]
struct Release {
    version: String,
    date: String,
    changes: Vec<Change>,
}

/// The releases to show, newest first; with `only`, just the changes that touch that app.
fn releases(only: Option<AppKind>) -> Vec<Release> {
    let all: serde_json::Value = serde_json::from_str(CHANGELOG).unwrap_or_default();
    let text = |v: &serde_json::Value| v.as_str().unwrap_or_default().to_string();
    let list = all.as_array().map(Vec::as_slice).unwrap_or_default();
    list.iter()
        .take(SHOWN)
        .map(|r| Release {
            version: text(&r["version"]),
            date: long_date(r["date"].as_str().unwrap_or_default()),
            changes: r["changes"]
                .as_array()
                .map(Vec::as_slice)
                .unwrap_or_default()
                .iter()
                .map(|c| Change { kind: Kind::parse(c["kind"].as_str().unwrap_or_default()), app: app_of(&c["app"]), text: text(&c["text"]) })
                .filter(|c| only.is_none() || c.app.is_none() || c.app == only)
                .collect(),
        })
        .collect()
}

fn app_of(v: &serde_json::Value) -> Option<AppKind> {
    match v.as_str() {
        Some("writer") => Some(AppKind::Writer),
        Some("slides") => Some(AppKind::Slides),
        Some("sheets") => Some(AppKind::Sheets),
        _ => None,
    }
}

/// `2026-12-23` as "23 December 2026" (as it is when it isn't a date).
fn long_date(iso: &str) -> String {
    const MONTHS: [&str; 12] =
        ["January", "February", "March", "April", "May", "June", "July", "August", "September", "October", "November", "December"];
    let mut parts = iso.split('-').map(|p| p.parse::<usize>().ok());
    if let (Some(Some(y)), Some(Some(m)), Some(Some(d))) = (parts.next(), parts.next(), parts.next())
        && let Some(month) = m.checked_sub(1).and_then(|i| MONTHS.get(i))
    {
        return format!("{d} {month} {y}");
    }
    iso.to_string()
}

pub(crate) fn now_secs() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0)
}

/// The version that last ran and when it first did, from `file`.
fn read_seen(file: &Path) -> Option<(String, u64)> {
    let v: serde_json::Value = serde_json::from_str(&std::fs::read_to_string(file).ok()?).ok()?;
    Some((v["version"].as_str()?.to_string(), v["first_run"].as_u64()?))
}

/// The What's new sheet's state.
#[derive(Default)]
pub struct WhatsNew {
    pub open: bool,
    /// When this version first ran (seconds since 1970); `None` when that isn't kept.
    first_run: Option<u64>,
    /// Which releases are unfolded, by their place in the list.
    unfolded: [bool; SHOWN],
}

impl WhatsNew {
    /// Reads `file`, and opens the sheet when another version (or none) ran last. The current
    /// version is written there at once, so it opens by itself only once.
    pub fn new(file: Option<PathBuf>, version: &str) -> WhatsNew {
        WhatsNew::at(file, version, now_secs())
    }

    fn at(file: Option<PathBuf>, version: &str, now: u64) -> WhatsNew {
        let mut w = WhatsNew { unfolded: Self::latest_only(), ..Default::default() };
        let Some(file) = file else { return w };
        match read_seen(&file) {
            Some((seen, first_run)) if seen == version => w.first_run = Some(first_run),
            _ => {
                if let Some(dir) = file.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                match std::fs::write(&file, serde_json::json!({ "version": version, "first_run": now }).to_string()) {
                    Ok(()) => w.open = true,
                    // Not kept: opening by itself would repeat on every start.
                    Err(e) => log::warn!("{}: {e}", file.display()),
                }
                w.first_run = Some(now);
            }
        }
        w
    }

    const fn latest_only() -> [bool; SHOWN] {
        let mut u = [false; SHOWN];
        u[0] = true;
        u
    }

    pub fn show_now(&mut self) {
        self.open = true;
        self.unfolded = Self::latest_only();
    }

    /// Whether the latest release's changes still carry the NEW tag at `now`.
    fn tagged(&self, now: u64) -> bool {
        self.first_run.and_then(|t| now.checked_sub(t)).is_some_and(|age| age < NEW_FOR)
    }

    /// Draws the sheet over the app while it is open. `only`: the app of a single-app build;
    /// `updates`: the update check, whose switch and Check now are at the foot of the list.
    pub fn ui(&mut self, ctx: &egui::Context, only: Option<AppKind>, updates: &mut Updates, accent: Color32, dark: bool) {
        if !self.open {
            return;
        }
        let ink = Ink::of(dark);
        let screen = ctx.content_rect();
        let width = (screen.width() - 24.0).clamp(200.0, 560.0);
        let list_h = (screen.height() - 190.0).clamp(80.0, 620.0);
        let tagged = self.tagged(now_secs());
        let list = releases(only);
        let frame = egui::Frame::NONE.fill(ink.sheet).corner_radius(CornerRadius::same(20)).stroke(Stroke::new(1.0, ink.line)).inner_margin(16);
        let modal = egui::Modal::new(egui::Id::unique("whats_new")).frame(frame).show(ctx, |ui| {
            ui.set_width(width - 32.0);
            ui.spacing_mut().item_spacing = vec2(8.0, 0.0);
            let mut close = false;
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 40.0), Sense::hover());
            ui.painter().text(head.left_center(), Align2::LEFT_CENTER, "What's new", FontId::proportional(22.0), ink.text);
            let x = Rect::from_center_size(pos2(head.max.x - 20.0, head.center().y), vec2(40.0, 40.0));
            let resp = ui.interact(x, ui.scope_id().with("close"), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Close"));
            if resp.hovered() || resp.is_pointer_button_down_on() {
                ui.painter().rect_filled(x, 12.0, ink.press);
            }
            let (c, s) = (x.center(), Stroke::new(2.0, ink.dim));
            ui.painter().line_segment([c - vec2(6.0, 6.0), c + vec2(6.0, 6.0)], s);
            ui.painter().line_segment([c + vec2(-6.0, 6.0), c + vec2(6.0, -6.0)], s);
            close |= resp.clicked();
            ui.add_space(10.0);
            egui::ScrollArea::vertical().max_height(list_h).show(ui, |ui| {
                for (i, release) in list.iter().enumerate() {
                    let Some(open) = self.unfolded.get_mut(i) else { break };
                    release_card(ui, release, open, i == 0, i == 0 && tagged, accent, &ink);
                    ui.add_space(10.0);
                }
                updates.settings(ui, accent, &ink);
                ui.add_space(6.0);
            });
            ui.add_space(4.0);
            let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 46.0), Sense::click());
            resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Button, true, "Got it"));
            ui.painter().rect_filled(r, 14.0, if resp.is_pointer_button_down_on() { accent.gamma_multiply(0.8) } else { accent });
            ui.painter().text(r.center(), Align2::CENTER_CENTER, "Got it", FontId::proportional(16.0), Color32::WHITE);
            close | resp.clicked()
        });
        // A new version that Check now found shows in its own pop-up.
        if modal.inner || modal.should_close() || updates.found_now() {
            self.open = false;
            ctx.request_repaint();
        }
    }
}

pub struct Ink {
    pub(crate) dark: bool,
    pub(crate) sheet: Color32,
    pub(crate) card: Color32,
    pub(crate) text: Color32,
    pub(crate) dim: Color32,
    pub(crate) line: Color32,
    pub(crate) press: Color32,
}

impl Ink {
    pub(crate) fn of(dark: bool) -> Ink {
        if dark {
            Ink {
                dark,
                sheet: Color32::from_rgb(0x17, 0x19, 0x1D),
                card: Color32::from_rgb(0x22, 0x25, 0x2C),
                text: Color32::from_gray(238),
                dim: Color32::from_gray(168),
                line: Color32::from_white_alpha(22),
                press: Color32::from_white_alpha(24),
            }
        } else {
            Ink {
                dark,
                sheet: Color32::from_rgb(0xF3, 0xF4, 0xF7),
                card: Color32::WHITE,
                text: Color32::from_rgb(0x16, 0x18, 0x1D),
                dim: Color32::from_rgb(0x5B, 0x61, 0x6E),
                line: Color32::from_black_alpha(20),
                press: Color32::from_black_alpha(16),
            }
        }
    }
}

/// One release: its version and date (a tap folds and unfolds it), and its changes.
fn release_card(ui: &mut egui::Ui, release: &Release, open: &mut bool, installed: bool, tagged: bool, accent: Color32, ink: &Ink) {
    let edge = if installed { Stroke::new(1.5, accent) } else { Stroke::new(1.0, ink.line) };
    egui::Frame::NONE.fill(ink.card).corner_radius(CornerRadius::same(14)).stroke(edge).inner_margin(egui::Margin::symmetric(14, 6)).show(ui, |ui| {
        let (r, resp) = ui.allocate_exact_size(vec2(ui.available_width(), 48.0), Sense::click());
        let name = format!("Version {}", release.version);
        resp.widget_info(|| egui::WidgetInfo::selected(egui::Role::Button, true, *open, &name));
        if resp.clicked() {
            *open = !*open;
        }
        let p = ui.painter();
        let title = p.text(pos2(r.min.x, r.min.y + 15.0), Align2::LEFT_CENTER, &name, FontId::proportional(16.5), ink.text);
        if installed {
            p.text(pos2(title.max.x + 10.0, r.min.y + 16.0), Align2::LEFT_CENTER, "Installed", FontId::proportional(12.0), ink.dim);
        }
        p.text(pos2(r.min.x, r.min.y + 35.0), Align2::LEFT_CENTER, &release.date, FontId::proportional(12.5), ink.dim);
        let (c, d, s) = (pos2(r.max.x - 10.0, r.center().y), if *open { -3.0 } else { 3.0 }, Stroke::new(1.8, ink.dim));
        p.line_segment([pos2(c.x - 6.0, c.y - d), pos2(c.x, c.y + d)], s);
        p.line_segment([pos2(c.x, c.y + d), pos2(c.x + 6.0, c.y - d)], s);
        if !*open {
            return;
        }
        for change in &release.changes {
            ui.add_space(8.0);
            change_row(ui, change, tagged, ink);
        }
        ui.add_space(10.0);
    });
}

/// "New" / "Improved" / "Fixed" / "Removed", the red NEW tag while it lasts, and the change.
fn change_row(ui: &mut egui::Ui, change: &Change, tagged: bool, ink: &Ink) {
    let color = change.kind.ink(ink.dark);
    ui.horizontal(|ui| {
        ui.spacing_mut().item_spacing.x = 6.0;
        chip(ui, change.kind.label(), color, color.gamma_multiply(0.14));
        if tagged {
            chip(ui, "NEW", Color32::WHITE, RED);
        }
    });
    ui.add_space(4.0);
    ui.add(egui::Label::new(egui::RichText::new(&change.text).font(FontId::proportional(14.5)).color(ink.text)).wrap().selectable(false));
}

fn chip(ui: &mut egui::Ui, text: &str, ink: Color32, fill: Color32) {
    let galley = ui.painter().layout_no_wrap(text.to_string(), FontId::proportional(11.5), ink);
    let (r, resp) = ui.allocate_exact_size(galley.size() + vec2(14.0, 5.0), Sense::hover());
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::Label, true, text));
    ui.painter().rect(r, 6.0, fill, Stroke::NONE, StrokeKind::Inside);
    ui.painter().galley(r.center() - galley.size() / 2.0, galley, ink);
}

#[cfg(test)]
mod tests {
    use super::*;

    const VERSION: &str = include_str!("../../../packaging/android/VERSION");

    /// Never a release without its entry: the newest one is the version being built.
    #[test]
    fn the_changelog_starts_with_this_version_and_every_app_has_changes() {
        for only in [None, Some(AppKind::Writer), Some(AppKind::Slides), Some(AppKind::Sheets)] {
            let list = releases(only);
            assert_eq!(list.len(), SHOWN);
            assert_eq!(list[0].version, VERSION.trim());
            for r in &list {
                assert!(!r.changes.is_empty(), "{only:?} {}", r.version);
                assert!(r.date.contains(' '), "{}", r.date);
            }
        }
        assert!(releases(Some(AppKind::Sheets))[0].changes.iter().all(|c| c.app != Some(AppKind::Writer)));
    }

    #[test]
    fn it_opens_once_per_version_and_tags_for_three_days() {
        let file = std::env::temp_dir().join(format!("worksuite-whatsnew-{}", std::process::id())).join("whatsnew.json");
        let _ = std::fs::remove_file(&file);
        let day = 86_400;
        let first = WhatsNew::at(Some(file.clone()), "1.0.0", 100 * day);
        assert!(first.open && first.tagged(100 * day));
        let again = WhatsNew::at(Some(file.clone()), "1.0.0", 102 * day);
        assert!(!again.open && again.tagged(103 * day - 1) && !again.tagged(103 * day));
        assert!(!again.tagged(99 * day), "a clock set back shows no tags");
        let updated = WhatsNew::at(Some(file.clone()), "1.0.1", 200 * day);
        assert!(updated.open && updated.tagged(201 * day));
        assert!(!WhatsNew::at(None, "1.0.1", 0).open, "nowhere to remember it: never by itself");
        let _ = std::fs::remove_dir_all(file.parent().unwrap());
    }

    #[test]
    fn dates_read_as_words() {
        assert_eq!(long_date("2026-12-23"), "23 December 2026");
        assert_eq!(long_date("soon"), "soon");
        assert_eq!(long_date("2026-13-01"), "2026-13-01");
    }
}
