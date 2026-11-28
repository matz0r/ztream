//! "Movies X": an experimental movie browser in its own native window.
//! Self-contained on purpose — the regular Movies tab is untouched, so this can
//! be removed again by deleting this module and its few hooks (marked "Movies X").

use eframe::egui;

use crate::app::{Action, CatKey, Loadable, NowPlaying, Playing, ZtreamApp};
use crate::xtream::{ContentKind, VodStream};

/// State of the Movies X window.
#[derive(Default)]
pub struct MoviesX {
    pub open: bool,
    category: Option<CatKey>,
    search: String,
    cat_search: String,
    sort: Sort,
    /// Cached search + sort result: indices into the current category's list.
    filtered: Vec<usize>,
    filter_key: Option<(CatKey, String, usize, Sort)>,
}

/// Sort orders offered in the dropdown (what the Xtream data supports).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Sort {
    /// The provider's own order.
    #[default]
    Default,
    RecentlyAdded,
    TitleAsc,
    TitleDesc,
    Rating,
}

impl Sort {
    const ALL: [Sort; 5] = [
        Sort::Default,
        Sort::RecentlyAdded,
        Sort::TitleAsc,
        Sort::TitleDesc,
        Sort::Rating,
    ];

    fn label(self) -> &'static str {
        match self {
            Sort::Default => "Default order",
            Sort::RecentlyAdded => "Recently added",
            Sort::TitleAsc => "Title A–Z",
            Sort::TitleDesc => "Title Z–A",
            Sort::Rating => "Rating",
        }
    }

    /// Sort `indices` (into `list`) in place. Stable, so ties keep the provider order;
    /// unknown dates/ratings go last.
    fn apply(self, list: &[VodStream], indices: &mut [usize]) {
        let title = |i: &usize| list[*i].name.to_lowercase();
        match self {
            Sort::Default => {}
            Sort::RecentlyAdded => {
                indices.sort_by_key(|i| std::cmp::Reverse(list[*i].added.unwrap_or(i64::MIN)))
            }
            Sort::TitleAsc => indices.sort_by_key(title),
            Sort::TitleDesc => indices.sort_by_key(|i| std::cmp::Reverse(title(i))),
            Sort::Rating => indices.sort_by(|a, b| {
                let r = |i: &usize| list[*i].rating.unwrap_or(f64::NEG_INFINITY);
                r(b).total_cmp(&r(a))
            }),
        }
    }
}

/// Target card width; the grid stretches cards slightly to fill the row.
const CARD_W: f32 = 150.0;
/// Corner rounding of the posters.
const POSTER_RADIUS: f32 = 13.0;
const CARD_GAP: f32 = 16.0;
/// Space under the poster for two title lines.
const CARD_TEXT_H: f32 = 48.0;

impl ZtreamApp {
    pub fn toggle_movies_x(&mut self) {
        self.movies_x.open = !self.movies_x.open;
        if self.movies_x.open {
            self.request_categories(ContentKind::Movies);
        }
    }

    /// Draw the Movies X window (a separate OS window) if it is open.
    pub fn movies_x_window(&mut self, ctx: &egui::Context) {
        if !self.movies_x.open || self.session.is_none() {
            return;
        }
        let builder = egui::ViewportBuilder::default()
            .with_title("Movies X — ztream")
            .with_app_id("ztream-movies-x")
            .with_inner_size([1100.0, 740.0])
            .with_min_inner_size([640.0, 420.0]);
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("ztream_movies_x"),
            builder,
            |ui, _class| {
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    self.movies_x.open = false;
                    return;
                }
                self.movies_x_ensure_category();
                egui::Panel::left("mx_categories")
                    .resizable(true)
                    .default_size(240.0)
                    .size_range(160.0..=420.0)
                    .show(ui, |ui| {
                        ui.set_min_width(ui.available_width());
                        self.movies_x_categories(ui);
                    });
                egui::CentralPanel::default().show(ui, |ui| self.movies_x_list(ui));
            },
        );
    }

    /// Pick a starting category once the categories are known.
    fn movies_x_ensure_category(&mut self) {
        if self.movies_x.category.is_some() {
            return;
        }
        let Some(s) = &self.session else { return };
        let Some(cats) = s
            .categories
            .get(&ContentKind::Movies)
            .and_then(|c| c.ready())
        else {
            return;
        };
        let first = if !s.favorites.movies.is_empty() {
            CatKey::Favorites
        } else {
            cats.first()
                .map_or(CatKey::All, |c| CatKey::Id(c.category_id.clone()))
        };
        self.movies_x_select(first);
    }

    fn movies_x_select(&mut self, cat: CatKey) {
        self.movies_x.category = Some(cat.clone());
        self.movies_x.search.clear();
        self.request_items(ContentKind::Movies, cat);
    }

    fn movies_x_categories(&mut self, ui: &mut egui::Ui) {
        ui.add_space(8.0);
        ui.label(
            egui::RichText::new("CATEGORIES")
                .small()
                .strong()
                .color(ui.visuals().weak_text_color()),
        );
        ui.add_space(4.0);
        ui.add(
            egui::TextEdit::singleline(&mut self.movies_x.cat_search)
                .hint_text("🔍 Search categories")
                .desired_width(f32::INFINITY),
        );
        ui.separator();

        let Some(s) = &self.session else { return };
        let cats = match s.categories.get(&ContentKind::Movies) {
            Some(Loadable::Ready(c)) => c,
            Some(Loadable::Failed(e)) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return;
            }
            _ => {
                ui.spinner();
                return;
            }
        };
        let query = self.movies_x.cat_search.trim().to_lowercase();
        let mut rows: Vec<(CatKey, String)> = Vec::new();
        if query.is_empty() {
            rows.push((
                CatKey::Favorites,
                format!("★  Favorites  ({})", s.favorites.movies.len()),
            ));
            rows.push((CatKey::All, "All movies".into()));
        }
        rows.extend(
            cats.iter()
                .filter(|c| query.is_empty() || c.category_name.to_lowercase().contains(&query))
                .map(|c| (CatKey::Id(c.category_id.clone()), c.category_name.clone())),
        );

        let mut clicked = None;
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let row_h = 28.0;
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            row_h,
            rows.len(),
            |ui, range| {
                for (key, name) in &rows[range] {
                    let selected = self.movies_x.category.as_ref() == Some(key);
                    if super::list_row(ui, selected, name, row_h).clicked() && !selected {
                        clicked = Some(key.clone());
                    }
                }
            },
        );
        if let Some(cat) = clicked {
            self.movies_x_select(cat);
        }
    }

    fn movies_x_list(&mut self, ui: &mut egui::Ui) {
        let Some(cat) = self.movies_x.category.clone() else {
            ui.spinner();
            return;
        };
        let Some(s) = &self.session else { return };
        let list = match s.vod.get(&cat) {
            Some(Loadable::Ready(l)) => l,
            Some(Loadable::Failed(e)) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return;
            }
            _ => {
                ui.spinner();
                return;
            }
        };

        // Header: title, count, search.
        let query = self.movies_x.search.trim().to_lowercase();
        let key = (cat.clone(), query.clone(), list.len(), self.movies_x.sort);
        if self.movies_x.filter_key.as_ref() != Some(&key) {
            let terms: Vec<&str> = query.split_whitespace().collect();
            let mut filtered: Vec<usize> = list
                .iter()
                .enumerate()
                .filter(|(_, m)| {
                    let name = m.name.to_lowercase();
                    terms.iter().all(|t| name.contains(t))
                })
                .map(|(i, _)| i)
                .collect();
            self.movies_x.sort.apply(list, &mut filtered);
            self.movies_x.filtered = filtered;
            self.movies_x.filter_key = Some(key);
        }
        let title = match &cat {
            CatKey::Favorites => "Favorite movies".to_string(),
            CatKey::All => "All movies".to_string(),
            CatKey::Id(id) => s
                .categories
                .get(&ContentKind::Movies)
                .and_then(|c| c.ready())
                .and_then(|c| c.iter().find(|c| &c.category_id == id))
                .map_or_else(|| "Movies".to_string(), |c| c.category_name.clone()),
        };
        ui.add_space(6.0);
        ui.horizontal(|ui| {
            ui.heading(title);
            ui.label(
                egui::RichText::new(format!("{} movies", self.movies_x.filtered.len()))
                    .color(ui.visuals().weak_text_color()),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt("mx_sort")
                    .selected_text(self.movies_x.sort.label())
                    .width(150.0)
                    .show_ui(ui, |ui| {
                        for sort in Sort::ALL {
                            ui.selectable_value(&mut self.movies_x.sort, sort, sort.label());
                        }
                    });
                ui.label(egui::RichText::new("Sort").color(ui.visuals().weak_text_color()));
                ui.add_space(12.0);
                ui.add(
                    egui::TextEdit::singleline(&mut self.movies_x.search)
                        .hint_text("🔍 Search movies")
                        .desired_width(240.0),
                );
            });
        });
        ui.separator();

        if self.movies_x.filtered.is_empty() {
            ui.label(egui::RichText::new("No movies here").weak());
            return;
        }

        // Clone the visible slice so we can borrow `self` mutably for logos/actions.
        let movies: Vec<VodStream> = self
            .movies_x
            .filtered
            .iter()
            .filter_map(|&i| list.get(i).cloned())
            .collect();
        let playing = match &self.now_playing {
            Some(NowPlaying {
                what: Playing::Movie { stream_id },
                ..
            }) => Some(*stream_id),
            _ => None,
        };
        // Responsive grid: as many cards per row as fit, stretched to fill the width.
        ui.add_space(8.0);
        let avail = ui.available_width() - 12.0; // leave room for the scroll bar
        let cols = (((avail + CARD_GAP) / (CARD_W + CARD_GAP)).floor() as usize).max(1);
        let card_w = (avail - CARD_GAP * (cols - 1) as f32) / cols as f32;
        let card_h = card_w * 1.5 + CARD_TEXT_H;
        let rows = movies.len().div_ceil(cols);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            card_h + CARD_GAP,
            rows,
            |ui, range| {
                for row in range {
                    ui.horizontal(|ui| {
                        ui.spacing_mut().item_spacing.x = CARD_GAP;
                        for m in movies.iter().skip(row * cols).take(cols) {
                            let is_fav = self
                                .session
                                .as_ref()
                                .is_some_and(|s| s.is_fav_movie(m.stream_id));
                            let poster = self.logos.get(m.stream_icon.as_deref()).cloned();
                            let (card, star, download) = movie_card(
                                ui,
                                m,
                                egui::vec2(card_w, card_h),
                                poster.as_ref(),
                                is_fav,
                                playing == Some(m.stream_id),
                            );
                            if download {
                                self.actions.push(Action::DownloadMovie(m.clone()));
                            } else if star {
                                self.actions.push(Action::ToggleFavMovie(m.clone()));
                            } else if card.clicked() {
                                self.actions.push(Action::PlayMovie(m.stream_id));
                            }
                        }
                    });
                    ui.add_space(CARD_GAP - ui.spacing().item_spacing.y);
                }
            },
        );
    }
}

/// A movie card: poster on top (2:3), up to two title lines and the rating below.
/// Returns the card response and whether the favorite / download button was clicked.
fn movie_card(
    ui: &mut egui::Ui,
    m: &VodStream,
    size: egui::Vec2,
    poster: Option<&egui::TextureHandle>,
    is_fav: bool,
    playing: bool,
) -> (egui::Response, bool, bool) {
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
        None => crate::logos::paint_badge(ui.painter(), poster_rect, &m.name),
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
        m.name.clone(),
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
    if let Some(r) = m.rating.filter(|r| *r > 0.0) {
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
    let star = ui.interact(star_rect, card.id.with("mx_fav"), egui::Sense::click());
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
    let dl_rect = egui::Rect::from_center_size(
        poster_rect.left_bottom() + egui::vec2(20.0, -20.0),
        egui::vec2(32.0, 32.0),
    );
    let dl = ui.interact(dl_rect, card.id.with("mx_dl"), egui::Sense::click());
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
    let dl = dl
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Download");

    let card = card.on_hover_cursor(egui::CursorIcon::PointingHand);
    (card, star.clicked(), dl.clicked())
}
