use eframe::egui;

use crate::app::{Action, ZtreamApp};
use crate::xtream::ContentKind;

use super::{fmt_date, paint_star};

impl ZtreamApp {
    pub fn main_ui(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        if !self.fullscreen {
            self.top_bar(ui, &mut actions);
            self.info_panel(ui);
        }
        self.video_area(ui, &mut actions);
        self.actions.extend(actions);
    }

    fn top_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        let Some(s) = &self.session else { return };
        let bar_fill = egui::Color32::from_gray(22);
        egui::Panel::top("top_bar")
            .exact_size(56.0)
            .frame(
                egui::Frame::new()
                    .fill(bar_fill)
                    .inner_margin(egui::Margin::symmetric(14, 8)),
            )
            .show(ui, |ui| {
                let rect = ui.max_rect();

                // Center: tabs choosing what the browse window shows (one shared window;
                // clicking the active tab closes it).
                let kinds = [ContentKind::Live, ContentKind::Movies, ContentKind::Series];
                let tip = |open: bool, name: &str| {
                    if open {
                        "Close the browse window".to_string()
                    } else {
                        format!("Browse {name}")
                    }
                };
                let tips = [
                    tip(self.live_win.open, "Live TV"),
                    tip(self.movies_win.open, "movies"),
                    tip(self.series_win.open, "series"),
                ];
                let tabs = [
                    Segment::new(TabIcon::Live, Some("Live TV"), self.live_win.open)
                        .tooltip(&tips[0]),
                    Segment::new(TabIcon::Movies, Some("Movies"), self.movies_win.open)
                        .tooltip(&tips[1]),
                    Segment::new(TabIcon::Series, Some("Series"), self.series_win.open)
                        .tooltip(&tips[2]),
                ];
                let center_w = segment_group_width(ui, &tabs);
                let center = egui::Rect::from_center_size(
                    rect.center(),
                    egui::vec2(center_w, rect.height()),
                );
                let mut cui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(center)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                if let Some(i) = segment_group(&mut cui, "tabs", &tabs) {
                    actions.push(Action::ToggleWindow(kinds[i]));
                }

                // Left: logo + account.
                let left = egui::Rect::from_min_max(
                    rect.min,
                    egui::pos2(center.left() - 16.0, rect.bottom()),
                );
                let mut lui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(left)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                lui.add(crate::logo().max_height(36.0));
                lui.add_space(6.0);
                lui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    ui.add_space(2.0);
                    ui.add(
                        egui::Label::new(egui::RichText::new(&s.profile.name).strong().size(15.0))
                            .truncate(),
                    );
                    let u = &s.auth.user_info;
                    let exp = u
                        .exp_date
                        .map(fmt_date)
                        .unwrap_or_else(|| "unlimited".into());
                    let cons = match (u.active_cons, u.max_connections) {
                        (Some(a), Some(m)) => format!(" · {a}/{m} conn."),
                        (None, Some(m)) => format!(" · max {m} conn."),
                        _ => String::new(),
                    };
                    ui.add(
                        egui::Label::new(
                            egui::RichText::new(format!("until {exp}{cons}"))
                                .weak()
                                .small(),
                        )
                        .truncate(),
                    );
                });

                // Right: status + buttons.
                let right = egui::Rect::from_min_max(
                    egui::pos2(center.right() + 16.0, rect.top()),
                    rect.max,
                );
                let mut rui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(right)
                        .layout(egui::Layout::right_to_left(egui::Align::Center)),
                );
                // Icon toggles; highlighted while their thing is shown.
                let active = self.downloads.active_count();
                let dl_tip = match active {
                    0 => "Downloads".to_string(),
                    n => format!("Downloads ({n} active)"),
                };
                let toggles = [
                    Segment::new(TabIcon::Manage, None, self.manage_win.open)
                        .tooltip("Sort & filter channels and categories"),
                    Segment::new(TabIcon::Download, None, self.show_downloads).tooltip(&dl_tip),
                    Segment::new(TabIcon::Settings, None, self.show_settings).tooltip("Settings"),
                ];
                let w = segment_group_width(&rui, &toggles);
                let (slot, _) = rui.allocate_exact_size(
                    egui::vec2(w, rui.available_height()),
                    egui::Sense::hover(),
                );
                let mut gui = rui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(slot)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                // Badge with the number of active downloads.
                if active > 0 {
                    let seg = egui::Rect::from_min_size(
                        egui::pos2(
                            slot.left() + GROUP_PAD + ICON_SEG_W,
                            slot.center().y - TAB_H / 2.0,
                        ),
                        egui::vec2(ICON_SEG_W, TAB_H),
                    );
                    let c = seg.right_top() + egui::vec2(-8.0, 7.0);
                    gui.painter()
                        .circle_filled(c, 7.0, gui.visuals().selection.bg_fill);
                    gui.painter().text(
                        c,
                        egui::Align2::CENTER_CENTER,
                        active.min(9).to_string(),
                        egui::FontId::proportional(10.0),
                        egui::Color32::WHITE,
                    );
                }
                match segment_group(&mut gui, "toggles", &toggles) {
                    Some(0) => actions.push(Action::ToggleManager),
                    Some(1) => self.show_downloads = !self.show_downloads,
                    Some(2) => {
                        self.show_settings = true;
                        self.login_error = None;
                        self.playback_draft = self.config.playback.clone();
                        self.downloads_draft = self.config.downloads.clone();
                    }
                    _ => {}
                }
                rui.add_space(8.0);
                self.updates.top_bar_button(&mut rui);
                if let Some((msg, error, _)) = &self.status {
                    let color = if *error {
                        rui.visuals().error_fg_color
                    } else {
                        rui.visuals().weak_text_color()
                    };
                    rui.add(egui::Label::new(egui::RichText::new(msg).color(color)).truncate());
                }
            });
    }
}

#[derive(Clone, Copy)]
pub(super) enum TabIcon {
    Live,
    Movies,
    Series,
    Settings,
    Star,
    Download,
    Manage,
    List,
    Sort,
    Filter,
}

/// One button of a segmented control: icon, optional label, selected state.
pub(super) struct Segment<'a> {
    icon: TabIcon,
    label: Option<&'a str>,
    selected: bool,
    tooltip: Option<&'a str>,
}

impl<'a> Segment<'a> {
    pub(super) fn new(icon: TabIcon, label: Option<&'a str>, selected: bool) -> Self {
        Self {
            icon,
            label,
            selected,
            tooltip: None,
        }
    }
    pub(super) fn tooltip(mut self, tip: &'a str) -> Self {
        self.tooltip = Some(tip);
        self
    }
}

const TAB_H: f32 = 34.0;
const TAB_PAD: f32 = 14.0;
const TAB_ICON: f32 = 18.0;
const TAB_GAP: f32 = 8.0;
const GROUP_PAD: f32 = 4.0;
/// Width of an icon-only segment.
const ICON_SEG_W: f32 = 40.0;

fn tab_text(ui: &egui::Ui, label: &str) -> std::sync::Arc<egui::Galley> {
    egui::WidgetText::from(egui::RichText::new(label).size(14.0).strong()).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    )
}

fn segment_width(ui: &egui::Ui, seg: &Segment) -> f32 {
    match seg.label {
        Some(label) => TAB_PAD * 2.0 + TAB_ICON + TAB_GAP + tab_text(ui, label).size().x,
        None => ICON_SEG_W,
    }
}

pub(super) fn segment_group_width(ui: &egui::Ui, segs: &[Segment]) -> f32 {
    segs.iter().map(|s| segment_width(ui, s)).sum::<f32>() + GROUP_PAD * 2.0
}

/// A pill-shaped segmented control; returns the index of the clicked segment.
pub(super) fn segment_group(ui: &mut egui::Ui, id: &str, segs: &[Segment]) -> Option<usize> {
    let w = segment_group_width(ui, segs);
    let (group, _) =
        ui.allocate_exact_size(egui::vec2(w, TAB_H + GROUP_PAD * 2.0), egui::Sense::hover());
    let painter = ui.painter().clone();
    painter.rect(
        group,
        egui::CornerRadius::same(((TAB_H + GROUP_PAD * 2.0) / 2.0) as u8),
        egui::Color32::from_gray(34),
        egui::Stroke::new(1.0, egui::Color32::from_gray(48)),
        egui::StrokeKind::Inside,
    );

    let accent = ui.visuals().selection.bg_fill;
    let mut clicked = None;
    let mut x = group.left() + GROUP_PAD;
    for (i, seg) in segs.iter().enumerate() {
        let sw = segment_width(ui, seg);
        let r = egui::Rect::from_min_size(
            egui::pos2(x, group.top() + GROUP_PAD),
            egui::vec2(sw, TAB_H),
        );
        x += sw;
        let resp = ui.interact(
            r,
            egui::Id::unique(("ztream_seg", id, i)),
            egui::Sense::click(),
        );
        let hover = resp.hovered() && !seg.selected;
        let t = ui.ctx().animate_bool(resp.id.with("sel"), seg.selected);

        let radius = egui::CornerRadius::same((TAB_H / 2.0) as u8);
        if t > 0.0 {
            painter.rect_filled(r, radius, accent.gamma_multiply(t));
        } else if hover {
            painter.rect_filled(r, radius, egui::Color32::from_white_alpha(12));
        }
        let color = if seg.selected || hover {
            egui::Color32::WHITE
        } else {
            egui::Color32::from_gray(170)
        };

        let icon_center = match seg.label {
            Some(_) => egui::pos2(r.left() + TAB_PAD + TAB_ICON / 2.0, r.center().y),
            None => r.center(),
        };
        let icon_rect = egui::Rect::from_center_size(icon_center, egui::vec2(TAB_ICON, TAB_ICON));
        paint_icon(&painter, icon_rect, seg.icon, color);
        if let Some(label) = seg.label {
            let galley = tab_text(ui, label);
            let text_pos = egui::pos2(
                icon_rect.right() + TAB_GAP,
                r.center().y - galley.size().y / 2.0,
            );
            painter.galley(text_pos, galley, color);
        }

        let mut resp = resp.on_hover_cursor(egui::CursorIcon::PointingHand);
        if let Some(tip) = seg.tooltip {
            resp = resp.on_hover_text(tip);
        }
        if resp.clicked() {
            clicked = Some(i);
        }
    }
    clicked
}

/// Small line icons drawn with the painter (no font glyphs needed).
fn paint_icon(p: &egui::Painter, r: egui::Rect, icon: TabIcon, color: egui::Color32) {
    use egui::{Stroke, pos2};
    let c = r.center();
    let s = r.width() / 18.0; // design grid is 18×18
    let pt = |x: f32, y: f32| pos2(c.x + x * s, c.y + y * s);
    let stroke = Stroke::new(1.6 * s, color);
    match icon {
        TabIcon::Live => {
            // TV with antenna.
            let body = egui::Rect::from_min_max(pt(-8.0, -4.0), pt(8.0, 7.0));
            p.rect_stroke(body, 2.5 * s, stroke, egui::StrokeKind::Middle);
            p.line_segment([pt(-4.0, -8.5), pt(0.0, -4.0)], stroke);
            p.line_segment([pt(4.0, -8.5), pt(0.0, -4.0)], stroke);
            p.circle_filled(pt(4.5, 1.5), 1.4 * s, egui::Color32::from_rgb(235, 80, 80));
        }
        TabIcon::Movies => {
            // Film frame with sprocket columns.
            let frame = egui::Rect::from_min_max(pt(-8.0, -7.0), pt(8.0, 7.0));
            p.rect_stroke(frame, 2.0 * s, stroke, egui::StrokeKind::Middle);
            p.line_segment([pt(-4.0, -7.0), pt(-4.0, 7.0)], stroke);
            p.line_segment([pt(4.0, -7.0), pt(4.0, 7.0)], stroke);
            for y in [-3.5, 0.0, 3.5] {
                p.line_segment([pt(-8.0, y), pt(-4.0, y)], Stroke::new(1.2 * s, color));
                p.line_segment([pt(4.0, y), pt(8.0, y)], Stroke::new(1.2 * s, color));
            }
        }
        TabIcon::Series => {
            // Stacked episodes with a play triangle.
            let front = egui::Rect::from_min_max(pt(-8.0, -4.0), pt(5.0, 7.5));
            p.rect_stroke(front, 2.0 * s, stroke, egui::StrokeKind::Middle);
            p.line_segment([pt(-5.0, -7.0), pt(8.0, -7.0)], stroke);
            p.line_segment([pt(8.0, -7.0), pt(8.0, 4.5)], stroke);
            let tri = vec![pt(-3.8, -1.0), pt(-3.8, 4.6), pt(1.3, 1.8)];
            p.add(egui::Shape::convex_polygon(tri, color, Stroke::NONE));
        }
        TabIcon::Star => paint_star(p, c, 8.5 * s, true, color),
        TabIcon::Download => {
            // Arrow down into a tray.
            p.line_segment([pt(0.0, -8.0), pt(0.0, 3.0)], stroke);
            p.line_segment([pt(-4.5, -1.5), pt(0.0, 3.0)], stroke);
            p.line_segment([pt(4.5, -1.5), pt(0.0, 3.0)], stroke);
            p.line(
                vec![pt(-8.0, 2.5), pt(-8.0, 7.5), pt(8.0, 7.5), pt(8.0, 2.5)],
                stroke,
            );
        }
        TabIcon::List => {
            // Bulleted list.
            for y in [-5.5, 0.0, 5.5] {
                p.circle_filled(pt(-6.5, y), 1.6 * s, color);
                p.line_segment([pt(-3.0, y), pt(8.0, y)], stroke);
            }
        }
        TabIcon::Sort => {
            // Arrow up and arrow down side by side.
            p.line_segment([pt(-4.0, 7.5), pt(-4.0, -7.5)], stroke);
            p.line(vec![pt(-7.5, -4.0), pt(-4.0, -7.5), pt(-0.5, -4.0)], stroke);
            p.line_segment([pt(4.0, -7.5), pt(4.0, 7.5)], stroke);
            p.line(vec![pt(0.5, 4.0), pt(4.0, 7.5), pt(7.5, 4.0)], stroke);
        }
        TabIcon::Filter => {
            // Funnel.
            p.line(
                vec![
                    pt(-8.0, -7.0),
                    pt(8.0, -7.0),
                    pt(2.0, 0.5),
                    pt(2.0, 7.5),
                    pt(-2.0, 5.5),
                    pt(-2.0, 0.5),
                    pt(-8.0, -7.0),
                ],
                stroke,
            );
        }
        TabIcon::Manage => {
            // Sliders: three lines with knobs at different positions.
            for (y, x) in [(-5.5, 3.0), (0.0, -3.0), (5.5, 1.0)] {
                p.line_segment([pt(-8.0, y), pt(8.0, y)], stroke);
                p.circle_filled(pt(x, y), 2.4 * s, color);
            }
        }
        TabIcon::Settings => {
            // Gear: eight teeth around a ring.
            for i in 0..8 {
                let a = i as f32 * std::f32::consts::TAU / 8.0;
                let (sin, cos) = a.sin_cos();
                p.line_segment(
                    [pt(cos * 5.0, sin * 5.0), pt(cos * 8.3, sin * 8.3)],
                    Stroke::new(2.6 * s, color),
                );
            }
            p.circle_stroke(c, 5.6 * s, Stroke::new(2.0 * s, color));
            p.circle_stroke(c, 2.2 * s, Stroke::new(1.6 * s, color));
        }
    }
}
