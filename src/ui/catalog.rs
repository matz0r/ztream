//! The browse window and the shared pieces of its Live TV, Movies and Series views.
//! One separate native window shows whichever view is selected in the top bar, with a
//! category column on the left and the content on the right.

use eframe::egui;

use crate::app::{CatKey, Loadable, Session, ZtreamApp};
use crate::progress::Entry;
use crate::xtream::ContentKind;

/// What a view's cached search + sort result was computed for: category, search text,
/// list length, sort order and the progress/lock state it depends on.
pub type FilterKey<S> = (CatKey, String, usize, S, (u64, bool));

impl ZtreamApp {
    /// Draw the browse window (one separate OS window) if a view is selected.
    /// Switching between Live TV, Movies and Series changes its content in place.
    pub fn browse_window(&mut self, ctx: &egui::Context) {
        let manage = self.manage_win.open;
        let kind = self.view_open();
        if (!manage && kind.is_none()) || self.session.is_none() {
            return;
        }
        let title = match kind {
            _ if manage => "Sort & filter",
            Some(ContentKind::Live) => "Live TV",
            Some(ContentKind::Movies) => "Movies",
            Some(ContentKind::Series) | None => "Series",
        };
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("ztream_browse"),
            egui::ViewportBuilder::default()
                .with_title(format!("{title} — ztream"))
                .with_app_id("ztream-browse")
                .with_inner_size([1100.0, 740.0])
                .with_min_inner_size([640.0, 420.0]),
            |ui, class| {
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    self.close_views();
                    return;
                }
                if std::mem::take(&mut self.focus_browse) && class == egui::ViewportClass::Immediate
                {
                    if ui.ctx().input(|i| i.viewport().minimized == Some(true)) {
                        ui.ctx()
                            .send_viewport_cmd(egui::ViewportCommand::Minimized(false));
                    }
                    ui.ctx().send_viewport_cmd(egui::ViewportCommand::Focus);
                }
                match kind {
                    _ if manage => self.manage_view(ui),
                    Some(ContentKind::Live) => self.live_view(ui),
                    Some(ContentKind::Movies) => self.movies_view(ui),
                    Some(ContentKind::Series) => self.series_view(ui),
                    None => {}
                }
                self.unlock_modal(ui.ctx());
            },
        );
    }
}

/// Target card width; the grid stretches cards slightly to fill the row.
pub const CARD_W: f32 = 150.0;
/// Corner rounding of the posters.
pub const POSTER_RADIUS: f32 = 13.0;
pub const CARD_GAP: f32 = 16.0;
/// Space under the poster for two title lines.
pub const CARD_TEXT_H: f32 = 48.0;

/// Show the category column in a resizable left panel of a content window.
pub fn category_panel(ui: &mut egui::Ui, id: &'static str, add: impl FnOnce(&mut egui::Ui)) {
    egui::Panel::left(id)
        .resizable(true)
        .default_size(240.0)
        .size_range(160.0..=420.0)
        .show(ui, |ui| {
            ui.set_min_width(ui.available_width());
            add(ui);
        });
}

/// What the user did in the category column.
#[derive(Default)]
pub struct CategoryClick {
    pub selected: Option<CatKey>,
    pub reload: bool,
    /// The lock button was clicked (unlock protected entries, or lock them again).
    pub lock: bool,
}

/// The category column: search, "Favorites", "All …", then the provider's categories.
pub fn category_column(
    ui: &mut egui::Ui,
    s: &Session,
    kind: ContentKind,
    cat_search: &mut String,
    current: Option<&CatKey>,
    all_label: &str,
) -> CategoryClick {
    let mut out = CategoryClick::default();
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("CATEGORIES")
                .small()
                .strong()
                .color(ui.visuals().weak_text_color()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            out.reload = round_icon_button(ui, "⟳", "Reload").clicked();
            if s.curation.kind(kind).has_protected() {
                let (icon, tip) = if s.unlocked {
                    ("🔓", "Hide protected entries again")
                } else {
                    ("🔒", "Show protected entries (PIN)")
                };
                out.lock = round_icon_button(ui, icon, tip).clicked();
            }
        });
    });
    ui.add_space(8.0);
    crate::ui::manage::pill_text_edit(
        ui,
        &format!("cat_search_{kind:?}"),
        cat_search,
        "🔍  Search categories",
        ui.available_width(),
        false,
    );
    ui.add_space(8.0);

    match s.categories.get(&kind) {
        Some(Loadable::Ready(_)) => {}
        Some(Loadable::Failed(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return out;
        }
        _ => {
            ui.spinner();
            return out;
        }
    };
    // In the user's order, without hidden (and locked protected) categories.
    let cats = s.visible_categories(kind).unwrap_or_default();
    let query = cat_search.trim().to_lowercase();
    let rows: Vec<_> = cats
        .iter()
        .filter(|c| query.is_empty() || c.category_name.to_lowercase().contains(&query))
        .collect();
    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    let row_h = 36.0;
    if query.is_empty() {
        let favorites_selected = current == Some(&CatKey::Favorites);
        let favorites_label = format!("Favorites  ({})", favorites_count(s, kind));
        if super::star_label_row(ui, favorites_selected, &favorites_label, row_h).clicked()
            && !favorites_selected
        {
            out.selected = Some(CatKey::Favorites);
        }

        let all_selected = current == Some(&CatKey::All);
        let all_label = egui::RichText::new(all_label).strong();
        if super::list_row(ui, all_selected, all_label, row_h).clicked() && !all_selected {
            out.selected = Some(CatKey::All);
        }

        if !rows.is_empty() {
            ui.separator();
        }
    }
    if rows.is_empty() {
        if !query.is_empty() {
            ui.label(egui::RichText::new("No matching categories").weak());
        }
        return out;
    }

    egui::ScrollArea::vertical()
        .id_salt("provider_categories")
        .auto_shrink(false)
        .show_rows(ui, row_h, rows.len(), |ui, range| {
            for c in &rows[range] {
                let key = CatKey::Id(c.category_id.clone());
                let selected = current == Some(&key);
                let name = unlocked_name(&c.category_name, s.cat_unlocked(kind, &c.category_id));
                if super::list_row(ui, selected, &name, row_h).clicked() && !selected {
                    out.selected = Some(key);
                }
            }
        });
    out
}

pub fn favorites_count(s: &Session, kind: ContentKind) -> usize {
    match kind {
        ContentKind::Live => s.favorites.live.len(),
        ContentKind::Movies => s.favorites.movies.len(),
        ContentKind::Series => s.favorites.series.len(),
    }
}

/// The category a window starts with once the categories are known: the favorites
/// if there are any, otherwise the first category.
pub fn first_category(s: &Session, kind: ContentKind) -> Option<CatKey> {
    let cats = s.visible_categories(kind)?;
    Some(if favorites_count(s, kind) > 0 {
        CatKey::Favorites
    } else {
        cats.first()
            .map_or(CatKey::All, |c| CatKey::Id(c.category_id.clone()))
    })
}

/// Heading for the selected category.
pub fn category_title(
    s: &Session,
    kind: ContentKind,
    cat: &CatKey,
    favorites: &str,
    all: &str,
) -> String {
    match cat {
        CatKey::Favorites => favorites.to_string(),
        CatKey::All => all.to_string(),
        CatKey::Id(id) => s
            .categories
            .get(&kind)
            .and_then(|c| c.ready())
            .and_then(|c| c.iter().find(|c| &c.category_id == id))
            .map_or_else(
                || all.to_string(),
                |c| unlocked_name(&c.category_name, s.cat_unlocked(kind, id)),
            ),
    }
}

/// The name as listed: with an open padlock in front if it is a protected entry
/// that is shown because the PIN was entered.
pub fn unlocked_name(name: &str, unlocked: bool) -> String {
    if unlocked {
        format!("🔓 {name}")
    } else {
        name.to_string()
    }
}

/// Indices of the entries whose name contains every word of `query` (already lowercase).
pub fn filter_by_name<T>(list: &[T], name: impl Fn(&T) -> &str, query: &str) -> Vec<usize> {
    let terms: Vec<&str> = query.split_whitespace().collect();
    list.iter()
        .enumerate()
        .filter(|(_, x)| {
            let n = name(x).to_lowercase();
            terms.iter().all(|t| n.contains(t))
        })
        .map(|(i, _)| i)
        .collect()
}

/// Sort orders for lists that only have a name to sort by.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum NameSort {
    /// The provider's own order.
    #[default]
    Default,
    TitleAsc,
    TitleDesc,
}

impl NameSort {
    pub const ALL: [NameSort; 3] = [NameSort::Default, NameSort::TitleAsc, NameSort::TitleDesc];

    pub fn label(self) -> &'static str {
        match self {
            NameSort::Default => "Default order",
            NameSort::TitleAsc => "Title A–Z",
            NameSort::TitleDesc => "Title Z–A",
        }
    }

    /// Sort `indices` (into `list`) in place.
    pub fn apply<T>(self, list: &[T], name: impl Fn(&T) -> &str, indices: &mut [usize]) {
        let title = |i: &usize| name(&list[*i]).to_lowercase();
        match self {
            NameSort::Default => {}
            NameSort::TitleAsc => indices.sort_by_key(title),
            NameSort::TitleDesc => indices.sort_by_key(|i| std::cmp::Reverse(title(i))),
        }
    }
}

/// Header row of the content area: title and count on the left, sort and search on the right.
#[allow(clippy::too_many_arguments)]
pub fn content_header<S: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    title: String,
    count: String,
    search: &mut String,
    hint: &str,
    sort: &mut S,
    sorts: &[S],
    label: fn(S) -> &'static str,
) {
    ui.add_space(12.0);
    ui.horizontal(|ui| {
        ui.add_space(4.0);
        ui.label(egui::RichText::new(title).size(22.0).strong());
        ui.add_space(4.0);
        ui.label(
            egui::RichText::new(count)
                .size(14.0)
                .color(ui.visuals().weak_text_color()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            ui.spacing_mut().item_spacing.x = 10.0;
            let options: Vec<(S, String)> =
                sorts.iter().map(|&s| (s, label(s).to_string())).collect();
            pill_select(ui, id, "Sort", 230.0, &options, sort);
            let width = (ui.available_width() - 16.0).clamp(160.0, 300.0);
            let resp = crate::ui::manage::pill_text_edit(
                ui,
                &format!("{id}_search"),
                search,
                &format!("🔍  {hint}"),
                width,
                false,
            );
            if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                search.clear();
            }
        });
    });
    ui.add_space(10.0);
}

/// A pill dropdown choosing one of `options`; returns `true` if the choice changed.
pub fn pill_select<T: Copy + PartialEq>(
    ui: &mut egui::Ui,
    id: &str,
    caption: &str,
    width: f32,
    options: &[(T, String)],
    value: &mut T,
) -> bool {
    let current = options
        .iter()
        .find(|(v, _)| v == value)
        .map_or("", |(_, l)| l.as_str());
    let button = crate::ui::manage::pill_dropdown(ui, caption, current, width);
    let popup_id = egui::Popup::default_response_id(&button);
    let mut changed = false;
    egui::Popup::from_toggle_button_response(&button)
        .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
        .width(width.max(200.0))
        .gap(6.0)
        .frame(
            egui::Frame::popup(ui.style())
                .corner_radius(14.0)
                .inner_margin(8.0),
        )
        .show(|ui| {
            ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
            egui::ScrollArea::vertical()
                .id_salt((id, "pill_select"))
                .max_height(400.0)
                .show(ui, |ui| {
                    for (v, l) in options {
                        if super::list_row(ui, v == value, l, 34.0).clicked() {
                            changed = *v != *value;
                            *value = *v;
                            egui::Popup::close_id(ui.ctx(), popup_id);
                        }
                    }
                });
        });
    changed
}

/// Layout of a responsive poster grid: as many cards per row as fit, stretched to fill the width.
pub struct Grid {
    pub cols: usize,
    pub card: egui::Vec2,
}

impl Grid {
    /// Grid of poster cards (2:3).
    pub fn new(ui: &egui::Ui) -> Self {
        Self::with(ui, CARD_W, 1.5)
    }

    /// Cards about `card_w` wide whose image is `ratio` × the width tall.
    pub fn with(ui: &egui::Ui, card_w: f32, ratio: f32) -> Self {
        let avail = ui.available_width() - 12.0; // leave room for the scroll bar
        let cols = (((avail + CARD_GAP) / (card_w + CARD_GAP)).floor() as usize).max(1);
        let card_w = (avail - CARD_GAP * (cols - 1) as f32) / cols as f32;
        Self {
            cols,
            card: egui::vec2(card_w, card_w * ratio + CARD_TEXT_H),
        }
    }

    /// Show `count` cards in a virtualized scroll area; `card` draws card `i`.
    pub fn show(
        &self,
        ui: &mut egui::Ui,
        reset_scroll: bool,
        count: usize,
        mut card: impl FnMut(&mut egui::Ui, usize),
    ) {
        let rows = count.div_ceil(self.cols);
        let mut scroll = egui::ScrollArea::vertical().auto_shrink(false);
        if reset_scroll {
            scroll = scroll.vertical_scroll_offset(0.0);
        }
        scroll.show_rows(ui, self.card.y + CARD_GAP, rows, |ui, range| {
            for row in range {
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = CARD_GAP;
                    let start = row * self.cols;
                    for i in start..(start + self.cols).min(count) {
                        card(ui, i);
                    }
                });
                ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
            }
        });
    }
}

/// What was clicked on a poster card.
pub struct CardClick {
    pub card: egui::Response,
    pub star: bool,
    pub download: bool,
}

/// A poster card: poster on top (2:3), up to two title lines below, rating pill,
/// favorite star and (optionally) a download button on the poster.
#[allow(clippy::too_many_arguments)]
pub fn poster_card(
    ui: &mut egui::Ui,
    name: &str,
    pill: Option<String>,
    progress: Option<&Entry>,
    size: egui::Vec2,
    poster: Option<&egui::TextureHandle>,
    is_fav: bool,
    playing: bool,
    downloadable: bool,
) -> CardClick {
    let click = card(
        ui,
        name,
        pill,
        size,
        poster,
        false,
        is_fav,
        playing,
        downloadable,
    );
    if let Some(e) = progress {
        let poster_rect = egui::Rect::from_min_size(
            click.card.rect.min,
            egui::vec2(size.x, (size.y - CARD_TEXT_H).max(1.0)),
        );
        paint_progress(ui, poster_rect, e);
    }
    click
}

/// The rating as a poster pill.
pub fn rating_pill(rating: Option<f64>) -> Option<String> {
    rating.filter(|r| *r > 0.0).map(|r| format!("★ {r:.1}"))
}

/// Where a movie or episode was left off, on its poster: a bar along the bottom
/// edge and, once finished, a "Watched" pill in the top-left corner.
fn paint_progress(ui: &egui::Ui, poster: egui::Rect, e: &Entry) {
    let p = ui.painter();
    let accent = ui.visuals().selection.bg_fill;
    let track = egui::Rect::from_min_max(
        egui::pos2(poster.left() + 8.0, poster.bottom() - 7.0),
        egui::pos2(poster.right() - 8.0, poster.bottom() - 3.0),
    );
    p.rect_filled(track, 2.0, egui::Color32::from_black_alpha(170));
    let mut done = track;
    done.set_width(track.width() * e.fraction());
    p.rect_filled(done, 2.0, accent);
    if e.finished() {
        let text = p.layout_no_wrap(
            "Watched".into(),
            egui::FontId::proportional(12.0),
            egui::Color32::WHITE,
        );
        let size = text.size() + egui::vec2(12.0, 6.0);
        let pill = egui::Rect::from_min_size(poster.left_top() + egui::vec2(8.0, 8.0), size);
        p.rect_filled(pill, size.y / 2.0, accent);
        p.galley(
            pill.center() - text.size() / 2.0,
            text,
            egui::Color32::WHITE,
        );
    }
}

/// Text for an episode row: time left, or "Watched".
pub fn progress_text(e: &Entry) -> String {
    if e.finished() {
        "Watched".into()
    } else {
        let left = ((e.duration - e.pos) / 60.0).ceil().max(1.0);
        format!("{left:.0} min left")
    }
}

/// The progress bar along the bottom of a list row.
pub fn paint_row_progress(ui: &egui::Ui, row: egui::Rect, e: &Entry, selected: bool) {
    let p = ui.painter();
    let track = egui::Rect::from_min_max(
        egui::pos2(row.left() + 10.0, row.bottom() - 4.0),
        egui::pos2(row.right() - 10.0, row.bottom() - 2.0),
    );
    let (bg, fg) = if selected {
        (egui::Color32::from_black_alpha(90), egui::Color32::WHITE)
    } else {
        (egui::Color32::from_gray(50), ui.visuals().selection.bg_fill)
    };
    p.rect_filled(track, 1.0, bg);
    let mut done = track;
    done.set_width(track.width() * e.fraction());
    p.rect_filled(done, 1.0, fg);
}

/// A channel card: the logo fitted into a dark tile, the name below, the channel
/// number as a pill and the favorite star.
pub fn channel_card(
    ui: &mut egui::Ui,
    name: &str,
    num: Option<i64>,
    size: egui::Vec2,
    logo: Option<&egui::TextureHandle>,
    is_fav: bool,
    playing: bool,
) -> CardClick {
    let pill = num.map(|n| n.to_string());
    card(ui, name, pill, size, logo, true, is_fav, playing, false)
}

/// Shared card layout. The image takes the card's width and the height left above
/// the title; `fit` letterboxes it (logos) instead of filling the frame (posters).
#[allow(clippy::too_many_arguments)]
fn card(
    ui: &mut egui::Ui,
    name: &str,
    pill: Option<String>,
    size: egui::Vec2,
    poster: Option<&egui::TextureHandle>,
    fit: bool,
    is_fav: bool,
    playing: bool,
    downloadable: bool,
) -> CardClick {
    let (rect, card) = ui.allocate_exact_size(size, egui::Sense::click());
    let visuals = ui.visuals().clone();
    let hovered = card.hovered();

    // Image (rounded) with a ring when hovered or playing.
    let poster_rect = egui::Rect::from_min_size(
        rect.min,
        egui::vec2(size.x, (size.y - CARD_TEXT_H).max(1.0)),
    );
    let tile = if fit {
        egui::Color32::from_gray(if hovered { 44 } else { 36 })
    } else {
        egui::Color32::from_gray(32)
    };
    ui.painter().rect_filled(poster_rect, POSTER_RADIUS, tile);
    match poster {
        Some(tex) if fit => {
            let inner = poster_rect.shrink2(poster_rect.size() * egui::vec2(0.16, 0.2));
            crate::logos::paint_fitted(ui.painter(), inner, tex);
        }
        Some(tex) => egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
            .corner_radius(POSTER_RADIUS)
            .paint_at(ui, poster_rect),
        None if fit => {
            let inner = poster_rect.shrink2(poster_rect.size() * egui::vec2(0.25, 0.22));
            crate::logos::paint_badge(ui.painter(), inner, name);
        }
        None => crate::logos::paint_badge(ui.painter(), poster_rect, name),
    }
    let p = ui.painter();
    if playing || hovered {
        let (width, color) = if playing {
            (3.0, visuals.selection.bg_fill)
        } else {
            (2.0, egui::Color32::from_white_alpha(140))
        };
        p.rect_stroke(
            poster_rect,
            POSTER_RADIUS,
            egui::Stroke::new(width, color),
            egui::StrokeKind::Inside,
        );
    }

    // Title: up to two lines, elided with "…".
    let mut job = egui::text::LayoutJob::single_section(
        name.to_string(),
        egui::TextFormat {
            font_id: egui::FontId::proportional(14.0),
            color: visuals.strong_text_color(),
            ..Default::default()
        },
    );
    job.wrap = egui::text::TextWrapping {
        max_width: size.x,
        max_rows: 2,
        break_anywhere: false,
        overflow_character: Some('…'),
    };
    // Centered: with halign Center the galley is laid out around the given x.
    job.halign = egui::Align::Center;
    let title = p.layout_job(job);
    p.galley(
        egui::pos2(rect.center().x, poster_rect.bottom() + 6.0),
        title,
        visuals.strong_text_color(),
    );

    // Rating as a small translucent pill in the poster's bottom-right corner.
    if let Some(text) = pill {
        let text = p.layout_no_wrap(text, egui::FontId::proportional(12.0), egui::Color32::WHITE);
        let pill_size = text.size() + egui::vec2(12.0, 6.0);
        let pill = egui::Rect::from_min_size(
            poster_rect.right_bottom() - pill_size - egui::vec2(8.0, 8.0),
            pill_size,
        );
        p.rect_filled(
            pill,
            pill.height() / 2.0,
            egui::Color32::from_black_alpha(165),
        );
        p.galley(
            pill.center() - text.size() / 2.0,
            text,
            egui::Color32::WHITE,
        );
    }

    // Favorite star in the poster's top-right corner (registered after the card → on top).
    let star_rect = egui::Rect::from_center_size(
        poster_rect.right_top() + egui::vec2(-20.0, 20.0),
        egui::vec2(32.0, 32.0),
    );
    let star = ui.interact(star_rect, card.id.with("card_fav"), egui::Sense::click());
    if is_fav || hovered || star.hovered() {
        ui.painter().circle_filled(
            star_rect.center(),
            15.0,
            egui::Color32::from_black_alpha(150),
        );
        let color = if is_fav {
            super::FAV_COLOR
        } else if star.hovered() {
            egui::Color32::WHITE
        } else {
            egui::Color32::from_gray(190)
        };
        super::paint_star(ui.painter(), star_rect.center(), 9.0, is_fav, color);
    }
    let star = star.on_hover_cursor(egui::CursorIcon::PointingHand);

    // Download button in the poster's bottom-left corner (rating pill sits bottom-right).
    let mut download = false;
    if downloadable {
        let dl_rect = egui::Rect::from_center_size(
            poster_rect.left_bottom() + egui::vec2(20.0, -20.0),
            egui::vec2(32.0, 32.0),
        );
        let dl = ui.interact(dl_rect, card.id.with("card_dl"), egui::Sense::click());
        if hovered || dl.hovered() {
            let bg = if dl.hovered() {
                visuals.selection.bg_fill
            } else {
                egui::Color32::from_black_alpha(150)
            };
            ui.painter().circle_filled(dl_rect.center(), 15.0, bg);
            let color = if dl.hovered() {
                egui::Color32::WHITE
            } else {
                egui::Color32::from_gray(190)
            };
            super::paint_download_icon(ui.painter(), dl_rect.center(), 16.0, color);
        }
        download = dl
            .on_hover_cursor(egui::CursorIcon::PointingHand)
            .on_hover_text("Download")
            .clicked();
    }

    CardClick {
        card: card.on_hover_cursor(egui::CursorIcon::PointingHand),
        star: star.clicked(),
        download,
    }
}

/// A round icon button for the column headers (reload, lock).
fn round_icon_button(ui: &mut egui::Ui, icon: &str, tip: &str) -> egui::Response {
    ui.add(
        egui::Button::new(egui::RichText::new(icon).size(14.0))
            .fill(egui::Color32::from_gray(34))
            .stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(48)))
            .corner_radius(14.0)
            .min_size(egui::vec2(28.0, 28.0)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
    .on_hover_text(tip)
}

#[test]
fn grid_resets_only_when_requested() {
    let ctx = egui::Context::default();
    for reset in [None, Some(false), Some(true)] {
        let mut output = ctx.run_ui(Default::default(), |ui| {
            ui.set_max_size(egui::vec2(600.0, 400.0));
            if let Some(reset) = reset {
                let grid = Grid::new(ui);
                let mut first = None;
                grid.show(ui, reset, 500, |ui, i| {
                    first.get_or_insert(i);
                    ui.allocate_space(grid.card);
                });
                assert_eq!(first.unwrap() == 0, reset);
            } else {
                egui::ScrollArea::vertical()
                    .vertical_scroll_offset(2000.0)
                    .show(ui, |ui| ui.add_space(50000.0));
            }
        });
        output.textures_delta.clear();
    }
}
