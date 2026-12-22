//! The Movies view: a poster grid of the movies in a category, shown in the browse window.

use eframe::egui;

use super::catalog::{self, Grid};
use crate::app::{Action, CatKey, Loadable, NowPlaying, Playing, ZtreamApp};
use crate::progress::ProgressKey;
use crate::xtream::{ContentKind, VodStream};

/// State of the Movies view.
#[derive(Default)]
pub struct MoviesWindow {
    pub open: bool,
    category: Option<CatKey>,
    reset_scroll: bool,
    search: String,
    cat_search: String,
    sort: Sort,
    /// Cached search + sort result: indices into the current category's list.
    filtered: Vec<usize>,
    filter_key: Option<catalog::FilterKey<Sort>>,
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

impl ZtreamApp {
    /// Draw the Movies view (inside the browse window).
    pub fn movies_view(&mut self, ui: &mut egui::Ui) {
        if self.session.is_none() {
            return;
        }
        // The category was hidden (or locked) in the meantime: start over.
        if let (Some(CatKey::Id(id)), Some(s)) = (&self.movies_win.category, &self.session)
            && !s.cat_visible(ContentKind::Movies, id)
        {
            self.movies_win.category = None;
        }
        if self.movies_win.category.is_none()
            && let Some(cat) = self
                .session
                .as_ref()
                .and_then(|s| catalog::first_category(s, ContentKind::Movies))
        {
            self.movies_select(cat);
        }
        catalog::category_panel(ui, "movies_categories", |ui| {
            let Some(s) = &self.session else { return };
            let w = &mut self.movies_win;
            let click = catalog::category_column(
                ui,
                s,
                ContentKind::Movies,
                &mut w.cat_search,
                w.category.as_ref(),
                "All movies",
            );
            if click.reload {
                let cat = w.category.clone().unwrap_or(CatKey::All);
                self.actions.push(Action::Reload(ContentKind::Movies, cat));
            }
            if click.lock {
                self.toggle_lock();
            }
            if let Some(cat) = click.selected {
                self.movies_select(cat);
            }
        });
        egui::CentralPanel::default().show(ui, |ui| self.movies_list(ui));
    }

    fn movies_select(&mut self, cat: CatKey) {
        self.movies_win.category = Some(cat.clone());
        self.movies_win.reset_scroll = true;
        self.movies_win.search.clear();
        self.request_items(ContentKind::Movies, cat);
    }

    fn movies_list(&mut self, ui: &mut egui::Ui) {
        let Some(cat) = self.movies_win.category.clone() else {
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

        let w = &mut self.movies_win;
        let query = w.search.trim().to_lowercase();
        let key = (
            cat.clone(),
            query.clone(),
            list.len(),
            w.sort,
            s.curation_key(),
        );
        if w.filter_key.as_ref() != Some(&key) {
            let mut filtered = catalog::filter_by_name(list, |m| &m.name, &query);
            // Without hidden entries, in the user's order (the sort below overrides it).
            s.curate_items(
                ContentKind::Movies,
                &cat,
                list,
                |m| m.stream_id,
                &mut filtered,
                true,
            );
            w.sort.apply(list, &mut filtered);
            // Unlocked protected entries on top, whatever the sort.
            s.unlocked_first(ContentKind::Movies, list, |m| m.stream_id, &mut filtered);
            w.filtered = filtered;
            w.filter_key = Some(key);
        }
        let title = catalog::category_title(
            s,
            ContentKind::Movies,
            &cat,
            "Favorite movies",
            "All movies",
        );
        catalog::content_header(
            ui,
            "movies_sort",
            title,
            format!("{} movies", w.filtered.len()),
            &mut w.search,
            "Search movies",
            &mut w.sort,
            &Sort::ALL,
            Sort::label,
        );

        if w.filtered.is_empty() {
            let text = if cat == CatKey::Favorites && list.is_empty() {
                "No favorite movies yet. Hover a poster and click its star."
            } else {
                "No movies here"
            };
            ui.label(egui::RichText::new(text).weak());
            return;
        }

        // Clone the visible slice so we can borrow `self` mutably for logos/actions.
        let movies: Vec<VodStream> = w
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
        ui.add_space(8.0);
        let grid = Grid::new(ui);
        let reset_scroll = std::mem::take(&mut w.reset_scroll);
        grid.show(ui, reset_scroll, movies.len(), |ui, i| {
            let m = &movies[i];
            let s = self.session.as_ref();
            let is_fav = s.is_some_and(|s| s.is_fav_movie(m.stream_id));
            // Where it was left off (protected movies keep none).
            let progress = s
                .filter(|s| {
                    !s.curation.is_protected(
                        ContentKind::Movies,
                        m.stream_id,
                        m.category_id.as_deref(),
                    )
                })
                .and_then(|s| s.progress.movie(m.stream_id))
                .cloned();
            let unlocked = s.is_some_and(|s| s.item_unlocked(ContentKind::Movies, m.stream_id));
            let poster = self.logos.get(m.stream_icon.as_deref()).cloned();
            let click = catalog::poster_card(
                ui,
                &catalog::unlocked_name(&m.name, unlocked),
                catalog::rating_pill(m.rating),
                progress.as_ref(),
                grid.card,
                poster.as_ref(),
                is_fav,
                playing == Some(m.stream_id),
                true,
            );
            let actions = &mut self.actions;
            click.card.context_menu(|ui| {
                let resume = progress.as_ref().and_then(|e| e.resume_at());
                let play = match resume {
                    Some(at) => format!("Continue at {}", crate::ui::fmt_time(at)),
                    None => "Play".into(),
                };
                if ui.button(play).clicked() {
                    actions.push(Action::PlayMovie(m.stream_id));
                }
                if resume.is_some() && ui.button("Play from the beginning").clicked() {
                    actions.push(Action::RestartMovie(m.stream_id));
                }
                if progress.is_some() && ui.button("Mark as unwatched").clicked() {
                    actions.push(Action::ClearProgress(ProgressKey::Movie(m.stream_id)));
                }
                if ui.button("Download").clicked() {
                    actions.push(Action::DownloadMovie(m.clone()));
                }
            });
            if click.download {
                self.actions.push(Action::DownloadMovie(m.clone()));
            } else if click.star {
                self.actions.push(Action::ToggleFavMovie(m.clone()));
            } else if click.card.clicked() {
                self.actions.push(Action::PlayMovie(m.stream_id));
            }
        });
    }
}
