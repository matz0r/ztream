use eframe::egui;

use crate::app::{Action, CatKey, Loadable, NowPlaying, Playing, Session, ZtreamApp};
use crate::xtream::ContentKind;

use super::{
    RowLogo, fav_row, fmt_date, list_row, logo_size, paint_star, poster_size, star_button,
    star_label_row,
};

impl ZtreamApp {
    pub fn main_ui(&mut self, ui: &mut egui::Ui) {
        let mut actions = Vec::new();
        if !self.fullscreen {
            self.top_bar(ui, &mut actions);
            if self.show_panels
                && let Some(s) = &mut self.session
            {
                let playing = self.now_playing.as_ref();
                let logos = &mut self.logos;
                if self.fav_sidebar {
                    let edit = &mut self.fav_edit;
                    egui::Panel::left("fav_sidebar")
                        .resizable(true)
                        .default_size(400.0)
                        .size_range(240.0..=640.0)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            favorites_sidebar(ui, s, playing, logos, edit, &mut actions)
                        });
                } else {
                    egui::Panel::left("categories")
                        .resizable(true)
                        .default_size(220.0)
                        .size_range(140.0..=420.0)
                        .show(ui, |ui| {
                            // Fill the panel even while empty/loading, otherwise it shrinks to its minimum.
                            ui.set_min_width(ui.available_width());
                            categories_panel(ui, s, &mut actions)
                        });
                    egui::Panel::left("items")
                        .resizable(true)
                        .default_size(380.0)
                        .size_range(200.0..=600.0)
                        .show(ui, |ui| {
                            ui.set_min_width(ui.available_width());
                            items_panel(ui, s, playing, logos, &mut actions)
                        });
                }
            }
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

                // Center: content tabs.
                let kinds = [ContentKind::Live, ContentKind::Movies, ContentKind::Series];
                // In favorites mode no content tab is highlighted.
                let on = |k| !self.fav_sidebar && s.tab == k;
                let tabs = [
                    Segment::new(TabIcon::Live, Some("Live TV"), on(ContentKind::Live)),
                    Segment::new(TabIcon::Movies, Some("Movies"), on(ContentKind::Movies)),
                    Segment::new(TabIcon::Series, Some("Series"), on(ContentKind::Series)),
                ];
                let fav = [Segment::new(TabIcon::Star, None, self.fav_sidebar)
                    .tooltip("Favorite channels")];
                const GAP: f32 = 10.0;
                // Movies X (experimental): opens the separate movie browser window.
                let mx = [
                    Segment::new(TabIcon::Movies, Some("Movies X"), self.movies_x.open)
                        .tooltip("Experimental movie browser (separate window)"),
                ];
                let center_w = segment_group_width(ui, &tabs)
                    + GAP
                    + segment_group_width(ui, &fav)
                    + GAP
                    + segment_group_width(ui, &mx);
                let center = egui::Rect::from_center_size(
                    rect.center(),
                    egui::vec2(center_w, rect.height()),
                );
                let mut cui = ui.new_child(
                    egui::UiBuilder::new()
                        .max_rect(center)
                        .layout(egui::Layout::left_to_right(egui::Align::Center)),
                );
                cui.spacing_mut().item_spacing.x = GAP;
                if let Some(i) = segment_group(&mut cui, "tabs", &tabs)
                    && (kinds[i] != s.tab || self.fav_sidebar)
                {
                    actions.push(Action::SelectTab(kinds[i]));
                }
                if segment_group(&mut cui, "fav", &fav).is_some() {
                    actions.push(Action::ToggleFavSidebar);
                }
                if segment_group(&mut cui, "movies_x", &mx).is_some() {
                    actions.push(Action::ToggleMoviesX);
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
                    Segment::new(TabIcon::Lists, None, self.show_panels).tooltip(
                        if self.show_panels {
                            "Hide lists (Tab)"
                        } else {
                            "Show lists (Tab)"
                        },
                    ),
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
                    Some(0) => self.show_panels = !self.show_panels,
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
enum TabIcon {
    Live,
    Movies,
    Series,
    Lists,
    Settings,
    Star,
    Download,
}

/// One button of a segmented control: icon, optional label, selected state.
struct Segment<'a> {
    icon: TabIcon,
    label: Option<&'a str>,
    selected: bool,
    tooltip: Option<&'a str>,
}

impl<'a> Segment<'a> {
    fn new(icon: TabIcon, label: Option<&'a str>, selected: bool) -> Self {
        Self {
            icon,
            label,
            selected,
            tooltip: None,
        }
    }
    fn tooltip(mut self, tip: &'a str) -> Self {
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

fn segment_group_width(ui: &egui::Ui, segs: &[Segment]) -> f32 {
    segs.iter().map(|s| segment_width(ui, s)).sum::<f32>() + GROUP_PAD * 2.0
}

/// A pill-shaped segmented control; returns the index of the clicked segment.
fn segment_group(ui: &mut egui::Ui, id: &str, segs: &[Segment]) -> Option<usize> {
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
        TabIcon::Lists => {
            // Window with a sidebar: the side lists.
            let frame = egui::Rect::from_min_max(pt(-8.0, -6.5), pt(8.0, 6.5));
            p.rect_stroke(frame, 2.0 * s, stroke, egui::StrokeKind::Middle);
            p.line_segment([pt(-2.5, -6.5), pt(-2.5, 6.5)], stroke);
            for y in [-3.0, 0.0, 3.0] {
                p.line_segment([pt(-6.0, y), pt(-4.5, y)], Stroke::new(1.3 * s, color));
            }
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

fn categories_panel(ui: &mut egui::Ui, s: &mut Session, actions: &mut Vec<Action>) {
    column_header(ui, "CATEGORIES", |ui| {
        if ui.small_button("⟳").on_hover_text("Reload").clicked() {
            actions.push(Action::Reload);
        }
    });
    search_field(ui, &mut s.cat_search, "Search categories");
    ui.separator();

    let selected: Option<&CatKey> = s.selected_cat.get(&s.tab);
    match s.categories.get(&s.tab) {
        None | Some(Loadable::Loading) => {
            ui.spinner();
        }
        Some(Loadable::Failed(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
        }
        Some(Loadable::Ready(cats)) => {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            let row_h = ui.spacing().interact_size.y;
            let fav_count = match s.tab {
                ContentKind::Live => s.favorites.live.len(),
                ContentKind::Movies => s.favorites.movies.len(),
                ContentKind::Series => s.favorites.series.len(),
            };
            // Rows: Favorites and All (only when not searching), then matching categories.
            let query = s.cat_search.trim().to_lowercase();
            let mut rows: Vec<(CatKey, String)> = Vec::with_capacity(cats.len() + 2);
            if query.is_empty() {
                rows.push((CatKey::Favorites, format!("Favorites  ({fav_count})")));
                rows.push((CatKey::All, "All".to_string()));
            }
            rows.extend(
                cats.iter()
                    .filter(|c| query.is_empty() || c.category_name.to_lowercase().contains(&query))
                    .map(|c| (CatKey::Id(c.category_id.clone()), c.category_name.clone())),
            );
            if rows.is_empty() {
                ui.label(egui::RichText::new("No matching categories").weak());
                return;
            }
            egui::ScrollArea::vertical().auto_shrink(false).show_rows(
                ui,
                row_h,
                rows.len(),
                |ui, range| {
                    for (key, name) in rows[range].iter().cloned() {
                        let is_sel = selected == Some(&key);
                        let r = if key == CatKey::Favorites {
                            star_label_row(ui, is_sel, &name, row_h)
                        } else {
                            list_row(ui, is_sel, &name, row_h)
                        };
                        if r.clicked() && !is_sel {
                            actions.push(Action::SelectCategory(key));
                        }
                    }
                },
            );
        }
    }
}

/// Names of the items in the current list, for filtering.
fn current_names(s: &Session, cat: &CatKey) -> Option<Vec<String>> {
    let names: Vec<String> = match s.tab {
        ContentKind::Live => s
            .live
            .get(cat)?
            .ready()?
            .iter()
            .map(|x| x.name.to_lowercase())
            .collect(),
        ContentKind::Movies => s
            .vod
            .get(cat)?
            .ready()?
            .iter()
            .map(|x| x.name.to_lowercase())
            .collect(),
        ContentKind::Series => s
            .series
            .get(cat)?
            .ready()?
            .iter()
            .map(|x| x.name.to_lowercase())
            .collect(),
    };
    Some(names)
}

fn list_len(s: &Session, cat: &CatKey) -> Option<usize> {
    match s.tab {
        ContentKind::Live => s.live.get(cat)?.ready().map(Vec::len),
        ContentKind::Movies => s.vod.get(cat)?.ready().map(Vec::len),
        ContentKind::Series => s.series.get(cat)?.ready().map(Vec::len),
    }
}

/// Recompute the filtered index list when the list or the query changed.
fn update_filter(s: &mut Session, cat: &CatKey) {
    let Some(len) = list_len(s, cat) else {
        s.filtered.clear();
        s.filter_key = None;
        return;
    };
    let query = s.search.trim().to_lowercase();
    let key = (s.tab, cat.clone(), query.clone(), len);
    if s.filter_key.as_ref() == Some(&key) {
        return;
    }
    s.filtered = if query.is_empty() {
        (0..len).collect()
    } else {
        let terms: Vec<&str> = query.split_whitespace().collect();
        current_names(s, cat)
            .unwrap_or_default()
            .iter()
            .enumerate()
            .filter(|(_, n)| terms.iter().all(|t| n.contains(t)))
            .map(|(i, _)| i)
            .collect()
    };
    s.filter_key = Some(key);
}

fn items_panel(
    ui: &mut egui::Ui,
    s: &mut Session,
    playing: Option<&NowPlaying>,
    logos: &mut crate::logos::Logos,
    actions: &mut Vec<Action>,
) {
    if s.tab == ContentKind::Series && s.open_series.is_some() {
        series_detail(ui, s, playing, logos, actions);
        return;
    }
    let Some(cat) = s.selected_cat.get(&s.tab).cloned() else {
        ui.add_space(8.0);
        ui.label("Select a category");
        return;
    };

    let state = match s.tab {
        ContentKind::Live => s.live.get(&cat).map(|l| matches!(l, Loadable::Loading)),
        ContentKind::Movies => s.vod.get(&cat).map(|l| matches!(l, Loadable::Loading)),
        ContentKind::Series => s.series.get(&cat).map(|l| matches!(l, Loadable::Loading)),
    };
    let error = match s.tab {
        ContentKind::Live => s.live.get(&cat).and_then(failed),
        ContentKind::Movies => s.vod.get(&cat).and_then(failed),
        ContentKind::Series => s.series.get(&cat).and_then(failed),
    };
    let loaded = state == Some(false) && error.is_none();
    if loaded {
        update_filter(s, &cat);
    }
    let total = list_len(s, &cat).unwrap_or(0);

    let title = match s.tab {
        ContentKind::Live => "CHANNELS",
        ContentKind::Movies => "MOVIES",
        ContentKind::Series => "SERIES",
    };
    let count = if !loaded {
        String::new()
    } else if s.search.trim().is_empty() {
        format!("{total}")
    } else {
        format!("{} of {total}", s.filtered.len())
    };
    column_header(ui, title, |ui| {
        ui.label(
            egui::RichText::new(count)
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    });
    let hint = match s.tab {
        ContentKind::Live => "Search channels",
        ContentKind::Movies => "Search movies",
        ContentKind::Series => "Search series",
    };
    search_field(ui, &mut s.search, hint);
    ui.separator();

    if state != Some(false) {
        ui.spinner();
        return;
    }
    if let Some(e) = error {
        ui.colored_label(ui.visuals().error_fg_color, e);
        if ui.button("Retry").clicked() {
            actions.push(Action::Reload);
        }
        return;
    }
    if cat == CatKey::Favorites && total == 0 {
        ui.add_space(8.0);
        ui.label(egui::RichText::new("No favorites yet").strong());
        ui.label(
            egui::RichText::new("Hover an entry and click its star, or press S while watching.")
                .weak(),
        );
        return;
    }
    if s.filtered.is_empty() {
        ui.label(egui::RichText::new("Nothing matches your search").weak());
        return;
    }

    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    // Live rows are taller to fit channel logos, movie rows to fit posters.
    let row_h = match s.tab {
        ContentKind::Live => 30.0,
        ContentKind::Movies => 54.0,
        ContentKind::Series => 54.0,
    };
    let filtered = &s.filtered;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, filtered.len(), |ui, range| {
        for &idx in &filtered[range] {
            match s.tab {
                ContentKind::Live => {
                    let Some(ch) = s.live.get(&cat).and_then(|l| l.ready()).and_then(|l| l.get(idx)) else {
                        continue;
                    };
                    let sel = matches!(playing, Some(NowPlaying { what: Playing::Live { stream_id, .. }, .. }) if *stream_id == ch.stream_id);
                    let text = match ch.num {
                        Some(n) => format!("{n:>4}  {}", ch.name),
                        None => ch.name.clone(),
                    };
                    let logo = RowLogo {
                        tex: logos.get(ch.stream_icon.as_deref()),
                        fallback: &ch.name,
                        size: logo_size(row_h),
                    };
                    let (r, star) = fav_row(ui, sel, &text, row_h, s.is_fav_live(ch.stream_id), logo, "");
                    if star {
                        actions.push(Action::ToggleFavLive(ch.clone()));
                    } else if r.clicked() {
                        actions.push(Action::PlayLive(ch.stream_id));
                    }
                }
                ContentKind::Movies => {
                    let Some(m) = s.vod.get(&cat).and_then(|l| l.ready()).and_then(|l| l.get(idx)) else {
                        continue;
                    };
                    let sel = matches!(playing, Some(NowPlaying { what: Playing::Movie { stream_id }, .. }) if *stream_id == m.stream_id);
                    let poster = RowLogo {
                        tex: logos.get(m.stream_icon.as_deref()),
                        fallback: &m.name,
                        size: poster_size(row_h),
                    };
                    let rating = m.rating.filter(|r| *r > 0.0).map(|r| format!("★ {r:.1}")).unwrap_or_default();
                    let (r, star) = fav_row(ui, sel, &m.name, row_h, s.is_fav_movie(m.stream_id), poster, &rating);
                    if star {
                        actions.push(Action::ToggleFavMovie(m.clone()));
                    } else if r.clicked() {
                        actions.push(Action::PlayMovie(m.stream_id));
                    }
                }
                ContentKind::Series => {
                    let Some(sr) = s.series.get(&cat).and_then(|l| l.ready()).and_then(|l| l.get(idx)) else {
                        continue;
                    };
                    let sel = matches!(playing, Some(NowPlaying { what: Playing::Episode { series_id, .. }, .. }) if *series_id == sr.series_id);
                    let cover = RowLogo {
                        tex: logos.get(sr.cover.as_deref()),
                        fallback: &sr.name,
                        size: poster_size(row_h),
                    };
                    let (r, star) = fav_row(ui, sel, &sr.name, row_h, s.is_fav_series(sr.series_id), cover, "›");
                    if star {
                        actions.push(Action::ToggleFavSeries(sr.clone()));
                    } else if r.clicked() {
                        actions.push(Action::OpenSeries(sr.clone()));
                    }
                }
            }
        }
    });
}

fn failed<T>(l: &Loadable<T>) -> Option<String> {
    match l {
        Loadable::Failed(e) => Some(e.clone()),
        _ => None,
    }
}

fn series_detail(
    ui: &mut egui::Ui,
    s: &mut Session,
    playing: Option<&NowPlaying>,
    logos: &mut crate::logos::Logos,
    actions: &mut Vec<Action>,
) {
    let Some(open) = &s.open_series else { return };
    column_header(ui, "SERIES", |_| {});
    ui.horizontal(|ui| {
        if ui.button("‹ Back").clicked() {
            actions.push(Action::CloseSeries);
        }
        let is_fav = s.is_fav_series(open.series.series_id);
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if star_button(ui, is_fav, 22.0).clicked() {
                actions.push(Action::ToggleFavSeries(open.series.clone()));
            }
            ui.add(egui::Label::new(egui::RichText::new(&open.series.name).strong()).truncate());
        });
    });
    ui.separator();

    let info = match &open.info {
        Loadable::Loading => {
            ui.spinner();
            return;
        }
        Loadable::Failed(e) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return;
        }
        Loadable::Ready(info) => info,
    };

    // Cover with genre / year / plot next to it.
    let cover = logos.get(open.series.cover.as_deref().or(info.info.cover.as_deref()));
    ui.horizontal_top(|ui| {
        let (r, _) = ui.allocate_exact_size(egui::vec2(72.0, 108.0), egui::Sense::hover());
        match cover {
            Some(tex) => crate::logos::paint_fitted(ui.painter(), r, tex),
            None => crate::logos::paint_badge(ui.painter(), r, &open.series.name),
        }
        ui.vertical(|ui| {
            let genre = info.info.genre.as_ref().or(open.series.genre.as_ref());
            let meta: Vec<&str> = [
                genre,
                info.info.release_date.as_ref(),
                info.info.rating.as_ref(),
            ]
            .into_iter()
            .flatten()
            .map(String::as_str)
            .collect();
            if !meta.is_empty() {
                ui.label(egui::RichText::new(meta.join(" · ")).weak().small());
            }
            if let Some(plot) = info.info.plot.as_ref().or(open.series.plot.as_ref()) {
                // Keep the episode list visible: show at most a few lines, full text on hover.
                let short: String = plot.chars().take(220).collect();
                let text = if short.len() < plot.len() {
                    format!("{short}…")
                } else {
                    short
                };
                ui.add(egui::Label::new(egui::RichText::new(text).small()).wrap())
                    .on_hover_text(plot);
            }
        });
    });
    ui.add_space(4.0);
    if info.episodes.is_empty() {
        ui.label("No episodes available");
        return;
    }

    let season = open
        .season
        .or_else(|| info.episodes.keys().next().copied())
        .unwrap_or(0);
    let eps = info
        .episodes
        .get(&season)
        .map(Vec::as_slice)
        .unwrap_or_default();
    ui.horizontal(|ui| {
        egui::ComboBox::from_id_salt("season")
            .selected_text(format!("Season {season}"))
            .show_ui(ui, |ui| {
                for (&n, eps) in &info.episodes {
                    if ui
                        .selectable_label(
                            n == season,
                            format!("Season {n}  ({} episodes)", eps.len()),
                        )
                        .clicked()
                    {
                        actions.push(Action::SelectSeason(n));
                    }
                }
            });
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            if ui
                .add_enabled(!eps.is_empty(), egui::Button::new("Download season"))
                .on_hover_text("Download all episodes of this season")
                .clicked()
            {
                actions.push(Action::DownloadEpisodes(eps.to_vec()));
            }
        });
    });
    ui.separator();

    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    let row_h = ui.spacing().interact_size.y;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(ui, row_h, eps.len(), |ui, range| {
        for ep in &eps[range] {
            let sel = matches!(playing, Some(NowPlaying { what: Playing::Episode { episode_id, .. }, .. }) if *episode_id == ep.id);
            let num = ep.episode_num.map(|n| format!("{n:>3}. ")).unwrap_or_default();
            let r = list_row(ui, sel, &format!("{num}{}", ep.title), row_h);
            let r = match &ep.info.plot {
                Some(plot) => r.on_hover_text(plot),
                None => r,
            };
            r.context_menu(|ui| {
                if ui.button("Play").clicked() {
                    actions.push(Action::PlayEpisode(ep.clone()));
                    ui.close();
                }
                if ui.button("Download").clicked() {
                    actions.push(Action::DownloadEpisodes(vec![ep.clone()]));
                    ui.close();
                }
            });
            if r.clicked() {
                actions.push(Action::PlayEpisode(ep.clone()));
            }
        }
    });
}

/// Height of the header row so both columns line up exactly.
const HEADER_H: f32 = 24.0;

/// Section title on the left, optional widgets on the right — shared by both list columns.
fn column_header(ui: &mut egui::Ui, title: &str, right: impl FnOnce(&mut egui::Ui)) {
    ui.add_space(6.0);
    let size = egui::vec2(ui.available_width(), HEADER_H);
    ui.allocate_ui_with_layout(
        size,
        egui::Layout::left_to_right(egui::Align::Center),
        |ui| {
            ui.label(
                egui::RichText::new(title)
                    .small()
                    .strong()
                    .color(ui.visuals().weak_text_color()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), right);
        },
    );
    ui.add_space(2.0);
}

/// Full-width search box with a clear button, identical in both columns.
fn search_field(ui: &mut egui::Ui, text: &mut String, hint: &str) {
    ui.horizontal(|ui| {
        let clear_w = if text.is_empty() { 0.0 } else { 24.0 };
        let edit = egui::TextEdit::singleline(text)
            .hint_text(format!("🔍 {hint}"))
            .desired_width(ui.available_width() - clear_w);
        let resp = ui.add(edit);
        if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            text.clear();
        }
        if !text.is_empty() && ui.small_button("✕").on_hover_text("Clear").clicked() {
            text.clear();
        }
    });
}

/// The favorite-channels sidebar: play in favorites order, or reorder by drag and drop.
fn favorites_sidebar(
    ui: &mut egui::Ui,
    s: &mut Session,
    playing: Option<&NowPlaying>,
    logos: &mut crate::logos::Logos,
    edit: &mut bool,
    actions: &mut Vec<Action>,
) {
    let count = s.favorites.live.len();
    column_header(ui, "FAVORITE CHANNELS", |ui| {
        if count > 1 {
            let label = if *edit { "Done" } else { "Edit" };
            let btn = egui::Button::new(egui::RichText::new(label).small())
                .corner_radius(10.0)
                .selected(*edit);
            if ui
                .add(btn)
                .on_hover_text("Reorder by drag and drop")
                .clicked()
            {
                *edit = !*edit;
            }
        }
        ui.label(
            egui::RichText::new(format!("{count}"))
                .small()
                .color(ui.visuals().weak_text_color()),
        );
    });
    ui.separator();

    if count == 0 {
        ui.add_space(8.0);
        ui.label(egui::RichText::new("No favorite channels yet").strong());
        ui.label(
            egui::RichText::new("Star channels in Live TV, or press S while watching.").weak(),
        );
        return;
    }

    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    let row_h = 34.0;
    let favs = s.favorites.live.clone();
    egui::ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
        // In edit mode the row gap becomes part of each row (so drops never fall
        // between rows) while keeping exactly the same row positions as normal mode.
        let gap = ui.spacing().item_spacing.y;
        if *edit {
            ui.spacing_mut().item_spacing.y = 0.0;
        }
        for (i, ch) in favs.iter().enumerate() {
            let tex = logos.get(ch.stream_icon.as_deref());
            let text = match ch.num {
                Some(n) => format!("{n:>4}  {}", ch.name),
                None => ch.name.clone(),
            };
            let sel = matches!(playing, Some(NowPlaying { what: Playing::Live { stream_id, .. }, .. }) if *stream_id == ch.stream_id);

            if !*edit {
                let logo = RowLogo { tex, fallback: &ch.name, size: logo_size(row_h) };
                let (r, star) = fav_row(ui, sel, &text, row_h, true, logo, "");
                if star {
                    actions.push(Action::ToggleFavLive(ch.clone()));
                } else if r.clicked() {
                    actions.push(Action::PlayLiveIn(ch.stream_id, CatKey::Favorites));
                }
                continue;
            }

            // Edit mode: the whole row is a drag source carrying its index.
            let id = egui::Id::unique(("ztream_fav_drag", ch.stream_id));
            let resp = ui
                .dnd_drag_source(id, i, |ui| edit_row(ui, &text, &ch.name, tex, row_h, gap, sel))
                .response;

            // Drop target: insert above or below this row depending on the pointer.
            if let (Some(dragged), Some(pos)) =
                (resp.dnd_hover_payload::<usize>(), ui.ctx().pointer_interact_pos())
            {
                let below = pos.y > resp.rect.center().y;
                let y = if below { resp.rect.bottom() } else { resp.rect.top() };
                if *dragged != i {
                    ui.painter().hline(
                        resp.rect.x_range(),
                        y,
                        egui::Stroke::new(2.0, ui.visuals().selection.bg_fill),
                    );
                }
                if let Some(from) = resp.dnd_release_payload::<usize>() {
                    let to = if below { i + 1 } else { i };
                    actions.push(Action::MoveFavLive { from: *from, to });
                }
            }
        }
    });
}

/// A reorderable row: grip handle, logo, name.
fn edit_row(
    ui: &mut egui::Ui,
    text: &str,
    fallback: &str,
    tex: Option<&egui::TextureHandle>,
    height: f32,
    gap: f32,
    selected: bool,
) {
    let (outer, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), height + gap),
        egui::Sense::hover(),
    );
    // The visible row, matching a normal-mode row's rect.
    let rect = egui::Rect::from_min_size(outer.min, egui::vec2(outer.width(), height));
    let p = ui.painter();
    let visuals = ui.visuals();
    let fill = if selected {
        visuals.selection.bg_fill
    } else if resp.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        egui::Color32::from_gray(30)
    };
    p.rect_filled(rect, visuals.widgets.inactive.corner_radius, fill);

    // Grip: two columns of dots.
    let grip_x = rect.left() + 14.0;
    for dx in [-3.0, 3.0] {
        for dy in [-6.0, 0.0, 6.0] {
            p.circle_filled(
                egui::pos2(grip_x + dx, rect.center().y + dy),
                1.6,
                egui::Color32::from_gray(150),
            );
        }
    }

    let logo_rect = egui::Rect::from_min_size(
        egui::pos2(rect.left() + 30.0, rect.center().y - height * 0.4),
        logo_size(height),
    );
    match tex {
        Some(tex) => crate::logos::paint_fitted(p, logo_rect, tex),
        None => crate::logos::paint_badge(p, logo_rect, fallback),
    }

    let text_pos = egui::pos2(logo_rect.right() + 10.0, rect.center().y);
    let max_w = (rect.right() - text_pos.x - 8.0).max(0.0);
    let galley = egui::WidgetText::from(text).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        max_w,
        egui::TextStyle::Button,
    );
    p.galley(
        text_pos - egui::vec2(0.0, galley.size().y / 2.0),
        galley,
        visuals.text_color(),
    );
}
