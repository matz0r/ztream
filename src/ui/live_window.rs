//! The Live TV view: the channels of a category, shown in the browse window.

use eframe::egui;

use super::catalog::{self, NameSort};
use crate::app::{Action, CatKey, Loadable, NowPlaying, Playing, ZtreamApp};
use crate::xtream::{ContentKind, LiveStream};

/// State of the Live TV view.
#[derive(Default)]
pub struct LiveWindow {
    pub open: bool,
    category: Option<CatKey>,
    reset_scroll: bool,
    search: String,
    cat_search: String,
    sort: NameSort,
    /// Cached search + sort result: indices into the current category's list.
    filtered: Vec<usize>,
    filter_key: Option<catalog::FilterKey<NameSort>>,
}

impl ZtreamApp {
    /// Draw the Live TV view (inside the browse window).
    pub fn live_view(&mut self, ui: &mut egui::Ui) {
        if self.session.is_none() {
            return;
        }
        // The category was hidden (or locked) in the meantime: start over.
        if let (Some(CatKey::Id(id)), Some(s)) = (&self.live_win.category, &self.session)
            && !s.cat_visible(ContentKind::Live, id)
        {
            self.live_win.category = None;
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
            if click.lock {
                self.toggle_lock();
            }
            if let Some(cat) = click.selected {
                self.live_select(cat);
            }
        });
        egui::CentralPanel::default().show(ui, |ui| self.live_list(ui));
    }

    fn live_select(&mut self, cat: CatKey) {
        self.live_win.category = Some(cat.clone());
        self.live_win.reset_scroll = true;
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
        let key = (
            cat.clone(),
            query.clone(),
            list.len(),
            w.sort,
            s.curation_key(),
        );
        if w.filter_key.as_ref() != Some(&key) {
            let mut filtered = catalog::filter_by_name(list, |c| &c.name, &query);
            // Without hidden entries, in the user's order (the sort below overrides it).
            s.curate_items(
                ContentKind::Live,
                &cat,
                list,
                |c| c.stream_id,
                &mut filtered,
                true,
            );
            w.sort.apply(list, |c| &c.name, &mut filtered);
            // Unlocked protected entries on top, whatever the sort.
            s.unlocked_first(ContentKind::Live, list, |c| c.stream_id, &mut filtered);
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
        ui.add_space(8.0);
        // Logo cards: wider than tall, like the logos themselves.
        let grid = catalog::Grid::with(ui, 170.0, 0.68);
        let reset_scroll = std::mem::take(&mut w.reset_scroll);
        grid.show(ui, reset_scroll, channels.len(), |ui, i| {
            let ch = &channels[i];
            let is_fav = self
                .session
                .as_ref()
                .is_some_and(|s| s.is_fav_live(ch.stream_id));
            let unlocked = self
                .session
                .as_ref()
                .is_some_and(|s| s.item_unlocked(ContentKind::Live, ch.stream_id));
            let logo = self.logos.get(ch.stream_icon.as_deref()).cloned();
            let click = catalog::channel_card(
                ui,
                &catalog::unlocked_name(&ch.name, unlocked),
                ch.num,
                grid.card,
                logo.as_ref(),
                is_fav,
                playing == Some(ch.stream_id),
            );
            if click.star {
                self.actions.push(Action::ToggleFavLive(ch.clone()));
            } else if click.card.clicked() {
                // PgUp/PgDn then zap within this category.
                self.actions
                    .push(Action::PlayLiveIn(ch.stream_id, cat.clone()));
            }
        });
    }
}
