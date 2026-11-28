//! The Live TV window: the channels of a category, in its own native window.

use eframe::egui;

use super::catalog::{self, NameSort};
use super::{RowLogo, fav_row, logo_size};
use crate::app::{Action, CatKey, Loadable, NowPlaying, Playing, ZtreamApp};
use crate::xtream::{ContentKind, LiveStream};

/// State of the Live TV window.
#[derive(Default)]
pub struct LiveWindow {
    pub open: bool,
    category: Option<CatKey>,
    search: String,
    cat_search: String,
    sort: NameSort,
    /// Cached search + sort result: indices into the current category's list.
    filtered: Vec<usize>,
    filter_key: Option<(CatKey, String, usize, NameSort)>,
}

/// Height of a channel row (fits the logo).
const ROW_H: f32 = 36.0;

impl ZtreamApp {
    /// Draw the Live TV window (a separate OS window) if it is open.
    pub fn live_window(&mut self, ctx: &egui::Context) {
        if !self.live_win.open || self.session.is_none() {
            return;
        }
        ctx.show_viewport_immediate(
            egui::ViewportId::from_hash_of("ztream_live"),
            catalog::viewport("Live TV", "ztream-live"),
            |ui, _class| {
                if ui.ctx().input(|i| i.viewport().close_requested()) {
                    self.live_win.open = false;
                    return;
                }
                if self.live_win.category.is_none()
                    && let Some(cat) = self
                        .session
                        .as_ref()
                        .and_then(|s| catalog::first_category(s, ContentKind::Live))
                {
                    self.live_select(cat);
                }
                catalog::category_panel(ui, "live_categories", |ui| {
                    let Some(s) = &self.session else { return };
                    let w = &mut self.live_win;
                    let click = catalog::category_column(
                        ui,
                        s,
                        ContentKind::Live,
                        &mut w.cat_search,
                        w.category.as_ref(),
                        "All channels",
                    );
                    if click.reload {
                        let cat = w.category.clone().unwrap_or(CatKey::All);
                        self.actions.push(Action::Reload(ContentKind::Live, cat));
                    }
                    if let Some(cat) = click.selected {
                        self.live_select(cat);
                    }
                });
                egui::CentralPanel::default().show(ui, |ui| self.live_list(ui));
            },
        );
    }

    fn live_select(&mut self, cat: CatKey) {
        self.live_win.category = Some(cat.clone());
        self.live_win.search.clear();
        self.request_items(ContentKind::Live, cat);
    }

    fn live_list(&mut self, ui: &mut egui::Ui) {
        let Some(cat) = self.live_win.category.clone() else {
            ui.spinner();
            return;
        };
        let Some(s) = &self.session else { return };
        let list = match s.live.get(&cat) {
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

        let w = &mut self.live_win;
        let query = w.search.trim().to_lowercase();
        let key = (cat.clone(), query.clone(), list.len(), w.sort);
        if w.filter_key.as_ref() != Some(&key) {
            let mut filtered = catalog::filter_by_name(list, |c| &c.name, &query);
            w.sort.apply(list, |c| &c.name, &mut filtered);
            w.filtered = filtered;
            w.filter_key = Some(key);
        }
        let title = catalog::category_title(
            s,
            ContentKind::Live,
            &cat,
            "Favorite channels",
            "All channels",
        );
        catalog::content_header(
            ui,
            "live_sort",
            title,
            format!("{} channels", w.filtered.len()),
            &mut w.search,
            "Search channels",
            &mut w.sort,
            &NameSort::ALL,
            NameSort::label,
        );

        if w.filtered.is_empty() {
            let text = if cat == CatKey::Favorites && list.is_empty() {
                "No favorite channels yet. Hover a channel and click its star, or press S while watching."
            } else {
                "No channels here"
            };
            ui.label(egui::RichText::new(text).weak());
            return;
        }

        let channels: Vec<LiveStream> = w
            .filtered
            .iter()
            .filter_map(|&i| list.get(i).cloned())
            .collect();
        let playing = match &self.now_playing {
            Some(NowPlaying {
                what: Playing::Live { stream_id, .. },
                ..
            }) => Some(*stream_id),
            _ => None,
        };
        ui.add_space(4.0);
        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        egui::ScrollArea::vertical().auto_shrink(false).show_rows(
            ui,
            ROW_H,
            channels.len(),
            |ui, range| {
                for ch in &channels[range] {
                    let is_fav = self
                        .session
                        .as_ref()
                        .is_some_and(|s| s.is_fav_live(ch.stream_id));
                    let text = match ch.num {
                        Some(n) => format!("{n:>4}  {}", ch.name),
                        None => ch.name.clone(),
                    };
                    let logo = RowLogo {
                        tex: self.logos.get(ch.stream_icon.as_deref()),
                        fallback: &ch.name,
                        size: logo_size(ROW_H),
                    };
                    let selected = playing == Some(ch.stream_id);
                    let (row, star) = fav_row(ui, selected, &text, ROW_H, is_fav, logo, "");
                    if star {
                        self.actions.push(Action::ToggleFavLive(ch.clone()));
                    } else if row.clicked() {
                        // PgUp/PgDn then zap within this category.
                        self.actions
                            .push(Action::PlayLiveIn(ch.stream_id, cat.clone()));
                    }
                }
            },
        );
    }
}
