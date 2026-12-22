//! The Series view: a cover grid of the series in a category and, once one is
//! opened, its seasons and episodes, shown in the browse window.

use eframe::egui;

use super::catalog::{self, Grid, NameSort};
use super::{list_row_right, star_button};
use crate::app::{Action, CatKey, Loadable, NowPlaying, Playing, ZtreamApp};
use crate::progress::ProgressKey;
use crate::xtream::{ContentKind, Episode, Series};

/// State of the Series view. The opened series lives in the session
/// (`Session::open_series`), since playing and downloading episodes use it.
#[derive(Default)]
pub struct SeriesWindow {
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
    /// Draw the Series view (inside the browse window).
    pub fn series_view(&mut self, ui: &mut egui::Ui) {
        if self.session.is_none() {
            return;
        }
        // The category was hidden (or locked) in the meantime: start over.
        if let (Some(CatKey::Id(id)), Some(s)) = (&self.series_win.category, &self.session)
            && !s.cat_visible(ContentKind::Series, id)
        {
            self.series_win.category = None;
        }
        if self.series_win.category.is_none()
            && let Some(cat) = self
                .session
                .as_ref()
                .and_then(|s| catalog::first_category(s, ContentKind::Series))
        {
            self.series_select(cat);
        }
        catalog::category_panel(ui, "series_categories", |ui| {
            let Some(s) = &self.session else { return };
            let w = &mut self.series_win;
            let click = catalog::category_column(
                ui,
                s,
                ContentKind::Series,
                &mut w.cat_search,
                w.category.as_ref(),
                "All series",
            );
            if click.reload {
                let cat = w.category.clone().unwrap_or(CatKey::All);
                self.actions.push(Action::Reload(ContentKind::Series, cat));
            }
            if click.lock {
                self.toggle_lock();
            }
            if let Some(cat) = click.selected {
                self.series_select(cat);
                self.actions.push(Action::CloseSeries);
            }
        });
        egui::CentralPanel::default().show(ui, |ui| {
            if self
                .session
                .as_ref()
                .is_some_and(|s| s.open_series.is_some())
            {
                self.series_detail(ui);
            } else {
                self.series_list(ui);
            }
        });
    }

    fn series_select(&mut self, cat: CatKey) {
        self.series_win.category = Some(cat.clone());
        self.series_win.reset_scroll = true;
        self.series_win.search.clear();
        self.request_items(ContentKind::Series, cat);
    }

    fn series_list(&mut self, ui: &mut egui::Ui) {
        let Some(cat) = self.series_win.category.clone() else {
            ui.spinner();
            return;
        };
        let Some(s) = &self.session else { return };
        let list = match s.series.get(&cat) {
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

        let w = &mut self.series_win;
        let query = w.search.trim().to_lowercase();
        let key = (
            cat.clone(),
            query.clone(),
            list.len(),
            w.sort,
            s.curation_key(),
        );
        if w.filter_key.as_ref() != Some(&key) {
            let mut filtered = catalog::filter_by_name(list, |x| &x.name, &query);
            // Without hidden entries, in the user's order (the sort below overrides it).
            s.curate_items(
                ContentKind::Series,
                &cat,
                list,
                |x| x.series_id,
                &mut filtered,
                true,
            );
            w.sort.apply(list, |x| &x.name, &mut filtered);
            // Unlocked protected entries on top, whatever the sort.
            s.unlocked_first(ContentKind::Series, list, |x| x.series_id, &mut filtered);
            w.filtered = filtered;
            w.filter_key = Some(key);
        }
        let title = catalog::category_title(
            s,
            ContentKind::Series,
            &cat,
            "Favorite series",
            "All series",
        );
        catalog::content_header(
            ui,
            "series_sort",
            title,
            format!("{} series", w.filtered.len()),
            &mut w.search,
            "Search series",
            &mut w.sort,
            &NameSort::ALL,
            NameSort::label,
        );

        if w.filtered.is_empty() {
            let text = if cat == CatKey::Favorites && list.is_empty() {
                "No favorite series yet. Hover a cover and click its star."
            } else {
                "No series here"
            };
            ui.label(egui::RichText::new(text).weak());
            return;
        }

        let series: Vec<Series> = w
            .filtered
            .iter()
            .filter_map(|&i| list.get(i).cloned())
            .collect();
        let playing = match &self.now_playing {
            Some(NowPlaying {
                what: Playing::Episode { series_id, .. },
                ..
            }) => Some(*series_id),
            _ => None,
        };
        ui.add_space(8.0);
        let grid = Grid::new(ui);
        let reset_scroll = std::mem::take(&mut w.reset_scroll);
        grid.show(ui, reset_scroll, series.len(), |ui, i| {
            let sr = &series[i];
            let is_fav = self
                .session
                .as_ref()
                .is_some_and(|s| s.is_fav_series(sr.series_id));
            // The episode watched last, with its position (none for protected series).
            let latest = self
                .session
                .as_ref()
                .filter(|s| {
                    !s.curation.is_protected(
                        ContentKind::Series,
                        sr.series_id,
                        sr.category_id.as_deref(),
                    )
                })
                .and_then(|s| s.progress.latest_episode(sr.series_id))
                .cloned();
            let unlocked = self
                .session
                .as_ref()
                .is_some_and(|s| s.item_unlocked(ContentKind::Series, sr.series_id));
            let cover = self.logos.get(sr.cover.as_deref()).cloned();
            let click = catalog::poster_card(
                ui,
                &catalog::unlocked_name(&sr.name, unlocked),
                latest.as_ref().and_then(|e| e.label.clone()),
                latest.as_ref(),
                grid.card,
                cover.as_ref(),
                is_fav,
                playing == Some(sr.series_id),
                false,
            );
            if click.star {
                self.actions.push(Action::ToggleFavSeries(sr.clone()));
            } else if click.card.clicked() {
                self.actions.push(Action::OpenSeries(sr.clone()));
            }
        });
    }

    /// The opened series: cover and info, season picker, episode list.
    fn series_detail(&mut self, ui: &mut egui::Ui) {
        let Some(s) = &self.session else { return };
        let Some(open) = &s.open_series else { return };
        let playing = self.now_playing.as_ref();
        let actions = &mut self.actions;

        ui.add_space(12.0);
        ui.horizontal(|ui| {
            if crate::ui::manage::pill_button(ui, "‹  Back", false).clicked() {
                actions.push(Action::CloseSeries);
            }
            ui.add_space(6.0);
            let name = catalog::unlocked_name(
                &open.series.name,
                s.item_unlocked(ContentKind::Series, open.series.series_id),
            );
            ui.label(egui::RichText::new(name).size(22.0).strong());
            let is_fav = s.is_fav_series(open.series.series_id);
            if star_button(ui, is_fav, 28.0).clicked() {
                actions.push(Action::ToggleFavSeries(open.series.clone()));
            }
        });
        ui.add_space(12.0);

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

        // Cover with genre / year / rating / plot next to it.
        let cover = self
            .logos
            .get(open.series.cover.as_deref().or(info.info.cover.as_deref()));
        ui.horizontal_top(|ui| {
            let size = egui::vec2(140.0, 210.0);
            let (r, _) = ui.allocate_exact_size(size, egui::Sense::hover());
            match cover {
                Some(tex) => egui::Image::from_texture(egui::load::SizedTexture::from_handle(tex))
                    .corner_radius(catalog::POSTER_RADIUS)
                    .paint_at(ui, r),
                None => crate::logos::paint_badge(ui.painter(), r, &open.series.name),
            }
            ui.add_space(8.0);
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
                    ui.label(egui::RichText::new(meta.join(" · ")).weak());
                }
                if let Some(plot) = info.info.plot.as_ref().or(open.series.plot.as_ref()) {
                    ui.add_space(4.0);
                    egui::ScrollArea::vertical()
                        .id_salt("series_plot")
                        .max_height(size.y - 30.0)
                        .show(ui, |ui| ui.add(egui::Label::new(plot.as_str()).wrap()));
                }
            });
        });
        ui.add_space(8.0);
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
            let options: Vec<(i64, String)> = info
                .episodes
                .iter()
                .map(|(&n, eps)| (n, format!("Season {n}  ·  {} episodes", eps.len())))
                .collect();
            let mut picked = season;
            if catalog::pill_select(ui, "series_season", "Season", 280.0, &options, &mut picked) {
                actions.push(Action::SelectSeason(picked));
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui
                    .add_enabled_ui(!eps.is_empty(), |ui| {
                        crate::ui::manage::pill_button(ui, "Download season", false)
                    })
                    .inner
                    .on_hover_text("Download all episodes of this season")
                    .clicked()
                {
                    actions.push(Action::DownloadEpisodes(eps.to_vec()));
                }
            });
        });
        ui.separator();

        ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
        let row_h = 38.0;
        // Where each episode was left off (protected series keep none).
        let protected = s.curation.is_protected(
            ContentKind::Series,
            open.series.series_id,
            open.series.category_id.as_deref(),
        );
        let progress_of = |ep: &Episode| (!protected).then(|| s.progress.episode(&ep.id)).flatten();
        egui::ScrollArea::vertical()
            .id_salt("series_episodes")
            .auto_shrink(false)
            .show_rows(ui, row_h, eps.len(), |ui, range| {
                for ep in &eps[range] {
                    let sel = matches!(playing, Some(NowPlaying { what: Playing::Episode { episode_id, .. }, .. }) if *episode_id == ep.id);
                    let num = ep
                        .episode_num
                        .map(|n| format!("{n:>3}. "))
                        .unwrap_or_default();
                    let progress = progress_of(ep);
                    let right = progress.map(catalog::progress_text).unwrap_or_default();
                    let r = list_row_right(ui, sel, &format!("{num}{}", ep.title), &right, row_h);
                    if let Some(e) = progress {
                        catalog::paint_row_progress(ui, r.rect, e, sel);
                    }
                    let r = match &ep.info.plot {
                        Some(plot) => r.on_hover_text(plot),
                        None => r,
                    };
                    r.context_menu(|ui| {
                        let resume = progress.and_then(|e| e.resume_at());
                        let play = match resume {
                            Some(at) => format!("Continue at {}", crate::ui::fmt_time(at)),
                            None => "Play".into(),
                        };
                        if ui.button(play).clicked() {
                            actions.push(Action::PlayEpisode(ep.clone()));
                            ui.close();
                        }
                        if resume.is_some() && ui.button("Play from the beginning").clicked() {
                            actions.push(Action::RestartEpisode(ep.clone()));
                            ui.close();
                        }
                        if progress.is_some() && ui.button("Mark as unwatched").clicked() {
                            actions.push(Action::ClearProgress(ProgressKey::Episode(
                                ep.id.clone(),
                            )));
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
}
