//! Shared pieces of the Live TV, Movies and Series windows: each is a separate
//! native window with a category column on the left and the content on the right.

use eframe::egui;

use crate::app::{CatKey, Loadable, Session};
use crate::xtream::ContentKind;

/// Target card width; the grid stretches cards slightly to fill the row.
pub const CARD_W: f32 = 150.0;
/// Corner rounding of the posters.
pub const POSTER_RADIUS: f32 = 13.0;
pub const CARD_GAP: f32 = 16.0;
/// Space under the poster for two title lines.
pub const CARD_TEXT_H: f32 = 48.0;

/// Builder for one of the content windows.
pub fn viewport(title: &str, app_id: &str) -> egui::ViewportBuilder {
    egui::ViewportBuilder::default()
        .with_title(format!("{title} — ztream"))
        .with_app_id(app_id)
        .with_inner_size([1100.0, 740.0])
        .with_min_inner_size([640.0, 420.0])
}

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
    ui.add_space(8.0);
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new("CATEGORIES")
                .small()
                .strong()
                .color(ui.visuals().weak_text_color()),
        );
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            out.reload = ui.small_button("⟳").on_hover_text("Reload").clicked();
        });
    });
    ui.add_space(4.0);
    ui.add(
        egui::TextEdit::singleline(cat_search)
            .hint_text("🔍 Search categories")
            .desired_width(f32::INFINITY),
    );
    ui.separator();

    let cats = match s.categories.get(&kind) {
        Some(Loadable::Ready(c)) => c,
        Some(Loadable::Failed(e)) => {
            ui.colored_label(ui.visuals().error_fg_color, e);
            return out;
        }
        _ => {
            ui.spinner();
            return out;
        }
    };
    let query = cat_search.trim().to_lowercase();
    let mut rows: Vec<(CatKey, String)> = Vec::new();
    if query.is_empty() {
        rows.push((
            CatKey::Favorites,
            format!("Favorites  ({})", favorites_count(s, kind)),
        ));
        rows.push((CatKey::All, all_label.into()));
    }
    rows.extend(
        cats.iter()
            .filter(|c| query.is_empty() || c.category_name.to_lowercase().contains(&query))
            .map(|c| (CatKey::Id(c.category_id.clone()), c.category_name.clone())),
    );
    if rows.is_empty() {
        ui.label(egui::RichText::new("No matching categories").weak());
        return out;
    }

    ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
    let row_h = 28.0;
    egui::ScrollArea::vertical().auto_shrink(false).show_rows(
        ui,
        row_h,
        rows.len(),
        |ui, range| {
            for (key, name) in &rows[range] {
                let selected = current == Some(key);
                let r = if *key == CatKey::Favorites {
                    super::star_label_row(ui, selected, name, row_h)
                } else {
                    super::list_row(ui, selected, name, row_h)
                };
                if r.clicked() && !selected {
                    out.selected = Some(key.clone());
                }
            }
        },
    );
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
    let cats = s.categories.get(&kind)?.ready()?;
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
            .map_or_else(|| all.to_string(), |c| c.category_name.clone()),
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
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.heading(title);
        ui.label(egui::RichText::new(count).color(ui.visuals().weak_text_color()));
        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
            egui::ComboBox::from_id_salt(id)
                .selected_text(label(*sort))
                .width(150.0)
                .show_ui(ui, |ui| {
                    for &s in sorts {
                        ui.selectable_value(sort, s, label(s));
                    }
                });
            ui.label(egui::RichText::new("Sort").color(ui.visuals().weak_text_color()));
            ui.add_space(12.0);
            let resp = ui.add(
                egui::TextEdit::singleline(search)
                    .hint_text(format!("🔍 {hint}"))
                    .desired_width(240.0),
            );
            if resp.has_focus() && ui.input(|i| i.key_pressed(egui::Key::Escape)) {
                search.clear();
            }
        });
    });
    ui.separator();
}

/// Layout of a responsive poster grid: as many cards per row as fit, stretched to fill the width.
pub struct Grid {
    pub cols: usize,
    pub card: egui::Vec2,
}

impl Grid {
    pub fn new(ui: &egui::Ui) -> Self {
        let avail = ui.available_width() - 12.0; // leave room for the scroll bar
        let cols = (((avail + CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).max(1);
        let card_w = (avail - CARD_GAP * (cols - 1) as f32) / cols as f32;
        Self {
            cols,
            card: egui::vec2(card_w, card_w * 1.5 + CARD_TEXT_H),
        }
    }

    /// Show `count` cards in a virtualized scroll area; `card` draws card `i`.
    pub fn show(
        &self,
        ui: &mut egui::Ui,
        count: usize,
        mut card: impl FnMut(&mut egui::Ui, usize),
    ) {
        let rows = count.div_ceil(self.cols);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            self.card.y + CARD_GAP,
            rows,
            |ui, range| {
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
            },
        );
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
    rating: Option<f64>,
    size: egui::Vec2,
    poster: Option<&egui::TextureHandle>,
    is_fav: bool,
    playing: bool,
    downloadable: bool,
) -> CardClick {
    let (rect, card) = ui.allocate_exact_size(size, egui::Sense::click());
    let visuals = ui.visuals().clone();
    let hovered = card.hovered();

    // Poster (filling the 2:3 frame, rounded) with a ring when hovered or playing.
    let poster_rect = egui::Rect::from_min_size(rect.min, egui::vec2(size.x, size.x * 1.5));
    ui.painter()
        .rect_filled(poster_rect, POSTER_RADIUS, egui::Color32::from_gray(32));
    match poster {
        Some(tex) => egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
            .corner_radius(POSTER_RADIUS)
            .paint_at(ui, poster_rect),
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
    if let Some(r) = rating.filter(|r| *r > 0.0) {
        let text = p.layout_no_wrap(
            format!("★ {r:.1}"),
            egui::FontId::proportional(12.0),
            egui::Color32::WHITE,
        );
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
