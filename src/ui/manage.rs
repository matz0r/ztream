//! The sort & filter manager, shown in the browse window: drag categories or the
//! entries of a category into the user's own order, or into the Protected / Hidden
//! lists (see `curation.rs`).

use eframe::egui;

use crate::app::{CatKey, Loadable, ZtreamApp};
use crate::curation::{Bucket, apply_order};
use crate::xtream::ContentKind;

/// What the manager changes: the order, or which list (normal/protected/hidden) things are in.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Mode {
    #[default]
    Sort,
    Filter,
}

/// Whether the manager works on the categories or on the entries of one category.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Scope {
    #[default]
    Categories,
    Items,
    /// The Live TV favorites (in their own order).
    Favorites,
}

/// A PIN text field and whether the last try was wrong.
#[derive(Default)]
pub struct PinPrompt {
    pub input: String,
    pub error: bool,
}

/// State of the manager.
pub struct ManageWindow {
    pub open: bool,
    pub kind: ContentKind,
    mode: Mode,
    scope: Scope,
    /// Category whose entries are managed (scope `Items`), per kind.
    item_cat: [Option<String>; 3],
    /// PIN entry when the manager is locked.
    unlock: PinPrompt,
    /// New PIN being typed in the PIN settings.
    new_pin: String,
    /// Search in the category picker.
    cat_search: String,
}

impl Default for ManageWindow {
    fn default() -> Self {
        Self {
            open: false,
            kind: ContentKind::Live,
            mode: Mode::default(),
            scope: Scope::default(),
            item_cat: Default::default(),
            unlock: PinPrompt::default(),
            new_pin: String::new(),
            cat_search: String::new(),
        }
    }
}

fn kind_index(kind: ContentKind) -> usize {
    match kind {
        ContentKind::Live => 0,
        ContentKind::Movies => 1,
        ContentKind::Series => 2,
    }
}

fn items_label(kind: ContentKind) -> &'static str {
    match kind {
        ContentKind::Live => "Channels",
        ContentKind::Movies => "Movies",
        ContentKind::Series => "Series",
    }
}

/// One row of the manager.
struct Entry<K> {
    id: K,
    name: String,
    icon: Option<String>,
    bucket: Bucket,
}

/// What the user did with the rows.
enum Change<K> {
    /// Sort mode: move the row at `from` before the row at `to` (`to == len`: to the end).
    Move { from: usize, to: usize },
    /// Filter mode: put an entry into a list.
    Bucket(K, Bucket),
}

const ROW_H: f32 = 32.0;

impl ZtreamApp {
    /// Draw the manager (inside the browse window).
    pub fn manage_view(&mut self, ui: &mut egui::Ui) {
        let Some(s) = &self.session else { return };
        let locked = s.curation.pin_hash.is_some() && !s.unlocked;
        let kind = self.manage_win.kind;
        self.request_categories(kind);

        egui::Panel::top("manage_top")
            .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 10)))
            .show(ui, |ui| self.manage_header(ui, locked));

        if locked {
            egui::CentralPanel::default().show(ui, |ui| self.manage_locked(ui));
            return;
        }
        if self.manage_win.mode == Mode::Filter {
            egui::Panel::bottom("manage_pin")
                .frame(egui::Frame::new().inner_margin(egui::Margin::symmetric(12, 8)))
                .show(ui, |ui| self.manage_pin_settings(ui));
        }
        egui::CentralPanel::default().show(ui, |ui| match self.manage_win.scope {
            Scope::Categories => self.manage_categories(ui),
            Scope::Items => self.manage_items(ui),
            Scope::Favorites => self.manage_favorites(ui),
        });
    }

    /// Live TV favorites: their own order (the Favorites list in Live TV) and filter lists.
    fn manage_favorites(&mut self, ui: &mut egui::Ui) {
        let Some(s) = &self.session else { return };
        let rules = &s.curation.live;
        let entries: Vec<Entry<i64>> = s
            .favorites
            .live
            .iter()
            .map(|c| Entry {
                id: c.stream_id,
                name: c.name.clone(),
                icon: c.stream_icon.clone(),
                bucket: rules.item_bucket(c.stream_id),
            })
            .collect();
        if entries.is_empty() {
            ui.label(
                egui::RichText::new(
                    "No favorite channels yet. Star channels in Live TV, or press S while watching.",
                )
                .weak(),
            );
            return;
        }
        let mode = self.manage_win.mode;
        let change = entry_lists(ui, mode, &entries, Some(&mut self.logos), "mfav");
        match change {
            // Reorders the stored favorites themselves.
            Some(Change::Move { from, to }) => {
                self.actions
                    .push(crate::app::Action::MoveFavLive { from, to });
            }
            Some(Change::Bucket(id, b)) => {
                if let Some(s) = &mut self.session {
                    s.curation.live.set_item_bucket(id, b);
                    self.save_curation();
                }
            }
            None => {}
        }
    }

    fn manage_header(&mut self, ui: &mut egui::Ui, locked: bool) {
        use super::browser::{Segment, TabIcon, segment_group, segment_group_width};
        let w = &mut self.manage_win;
        let before = (w.kind, w.scope);

        // Row 1: what to manage (left), sort or filter (right).
        ui.horizontal(|ui| {
            let kinds = [ContentKind::Live, ContentKind::Movies, ContentKind::Series];
            let segs = [
                Segment::new(TabIcon::Live, Some("Live TV"), w.kind == ContentKind::Live),
                Segment::new(
                    TabIcon::Movies,
                    Some("Movies"),
                    w.kind == ContentKind::Movies,
                ),
                Segment::new(
                    TabIcon::Series,
                    Some("Series"),
                    w.kind == ContentKind::Series,
                ),
            ];
            if let Some(i) = segment_group(ui, "manage_kind", &segs) {
                w.kind = kinds[i];
            }
            if locked {
                return;
            }
            let modes = [Mode::Sort, Mode::Filter];
            let segs = [
                Segment::new(TabIcon::Sort, Some("Sort"), w.mode == Mode::Sort)
                    .tooltip("Drag up and down to reorder"),
                Segment::new(TabIcon::Filter, Some("Filter"), w.mode == Mode::Filter)
                    .tooltip("Drag into Protected or Hidden"),
            ];
            let width = segment_group_width(ui, &segs);
            ui.add_space((ui.available_width() - width).max(0.0));
            if let Some(i) = segment_group(ui, "manage_mode", &segs) {
                w.mode = modes[i];
            }
        });
        if w.scope == Scope::Favorites && w.kind != ContentKind::Live {
            w.scope = Scope::Categories;
        }
        if locked {
            if w.kind != before.0 {
                let kind = w.kind;
                self.request_categories(kind);
            }
            return;
        }

        // Row 2: categories, their entries, or (Live TV) the favorites.
        ui.add_space(8.0);
        let items_icon = match w.kind {
            ContentKind::Live => TabIcon::Live,
            ContentKind::Movies => TabIcon::Movies,
            ContentKind::Series => TabIcon::Series,
        };
        let mut scopes = vec![Scope::Categories, Scope::Items];
        let mut segs = vec![
            Segment::new(
                TabIcon::List,
                Some("Categories"),
                w.scope == Scope::Categories,
            ),
            Segment::new(
                items_icon,
                Some(items_label(w.kind)),
                w.scope == Scope::Items,
            ),
        ];
        if w.kind == ContentKind::Live {
            scopes.push(Scope::Favorites);
            segs.push(
                Segment::new(
                    TabIcon::Star,
                    Some("Favorites"),
                    w.scope == Scope::Favorites,
                )
                .tooltip("The favorite channels (order of the Favorites list)"),
            );
        }
        if let Some(i) = segment_group(ui, "manage_scope", &segs) {
            w.scope = scopes[i];
        }
        if (w.kind, w.scope) != before {
            let kind = w.kind;
            self.request_categories(kind);
        }

        ui.add_space(6.0);
        let w = &self.manage_win;
        let what = match w.scope {
            Scope::Categories => "categories".to_string(),
            Scope::Items => items_label(w.kind).to_lowercase(),
            Scope::Favorites => "favorite channels".to_string(),
        };
        let help = match w.mode {
            Mode::Sort if w.scope == Scope::Favorites => {
                "Drag favorite channels up or down: this is the order of the Favorites list in Live TV.".to_string()
            }
            Mode::Sort => format!(
                "Drag {what} up or down. Anything you never moved keeps the provider's order below."
            ),
            Mode::Filter => format!(
                "Drag {what} between the lists. Hidden ones never show; protected ones show after entering the PIN (🔒 in the browse window)."
            ),
        };
        ui.label(egui::RichText::new(help).weak());
    }

    fn manage_locked(&mut self, ui: &mut egui::Ui) {
        ui.add_space(40.0);
        ui.vertical_centered(|ui| {
            ui.heading("🔒 Locked");
            ui.label("Enter the PIN to change the order and filters.");
            ui.add_space(8.0);
            if let Some(pin) = pin_field(ui, &mut self.manage_win.unlock) {
                let ok = self.try_unlock(&pin);
                self.manage_win.unlock = PinPrompt {
                    input: String::new(),
                    error: !ok,
                };
            }
        });
    }

    fn manage_pin_settings(&mut self, ui: &mut egui::Ui) {
        let Some(s) = &mut self.session else { return };
        let has_pin = s.curation.pin_hash.is_some();
        let mut changed = false;
        ui.horizontal(|ui| {
            ui.label(egui::RichText::new("PIN").strong());
            if !has_pin && s.curation.has_protected() {
                ui.label(
                    egui::RichText::new("No PIN set: protected entries open without one.")
                        .color(ui.visuals().warn_fg_color),
                );
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if has_pin && pill_button(ui, "Remove PIN", false).clicked() {
                    s.curation.set_pin(&s.fav_account, None);
                    changed = true;
                }
                let new_pin = self.manage_win.new_pin.trim().to_string();
                let label = if has_pin { "Change PIN" } else { "Set PIN" };
                if ui
                    .add_enabled_ui(new_pin.len() >= 4, |ui| pill_button(ui, label, true))
                    .inner
                    .on_disabled_hover_text("At least 4 characters")
                    .clicked()
                {
                    s.curation.set_pin(&s.fav_account, Some(&new_pin));
                    s.unlocked = true;
                    self.manage_win.new_pin.clear();
                    changed = true;
                }
                pill_text_edit(
                    ui,
                    "manage_new_pin",
                    &mut self.manage_win.new_pin,
                    if has_pin { "New PIN" } else { "PIN" },
                    160.0,
                    true,
                );
            });
        });
        if changed {
            self.save_curation();
            let msg = match self
                .session
                .as_ref()
                .and_then(|s| s.curation.pin_hash.as_ref())
            {
                Some(_) => "PIN saved",
                None => "PIN removed",
            };
            self.set_status(msg, false);
        }
    }

    fn manage_categories(&mut self, ui: &mut egui::Ui) {
        let kind = self.manage_win.kind;
        let Some(s) = &self.session else { return };
        let cats = match s.categories.get(&kind) {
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
        let rules = s.curation.kind(kind);
        let mut idx: Vec<usize> = (0..cats.len()).collect();
        apply_order(&rules.cat_order, &mut idx, |i| cats[i].category_id.clone());
        let entries: Vec<Entry<String>> = idx
            .into_iter()
            .map(|i| Entry {
                id: cats[i].category_id.clone(),
                name: cats[i].category_name.clone(),
                icon: None,
                bucket: rules.cat_bucket(&cats[i].category_id),
            })
            .collect();

        let mode = self.manage_win.mode;
        let change = entry_lists(ui, mode, &entries, None, "mcat");
        let Some(change) = change else { return };
        let Some(s) = &mut self.session else { return };
        let rules = s.curation.kind_mut(kind);
        match change {
            Change::Move { from, to } => {
                let mut ids: Vec<String> = entries.into_iter().map(|e| e.id).collect();
                if !crate::favorites::move_item(&mut ids, from, to) {
                    return;
                }
                rules.cat_order = ids;
            }
            Change::Bucket(id, b) => rules.set_cat_bucket(&id, b),
        }
        self.save_curation();
    }

    fn manage_items(&mut self, ui: &mut egui::Ui) {
        let kind = self.manage_win.kind;
        let ki = kind_index(kind);
        let Some(s) = &self.session else { return };
        let Some(cats) = s.categories.get(&kind).and_then(|c| c.ready()) else {
            ui.spinner();
            return;
        };
        if cats.is_empty() {
            ui.label(egui::RichText::new("No categories").weak());
            return;
        }

        // Category picker (all categories in the user's order, hidden ones marked).
        let rules = s.curation.kind(kind);
        let mut idx: Vec<usize> = (0..cats.len()).collect();
        apply_order(&rules.cat_order, &mut idx, |i| cats[i].category_id.clone());
        let current = self.manage_win.item_cat[ki]
            .clone()
            .filter(|id| cats.iter().any(|c| &c.category_id == id))
            .unwrap_or_else(|| cats[idx[0]].category_id.clone());
        let label = |id: &str| {
            let name = cats
                .iter()
                .find(|c| c.category_id == id)
                .map_or(id, |c| c.category_name.as_str());
            match rules.cat_bucket(id) {
                Bucket::Normal => name.to_string(),
                b => format!("{name}  ({})", b.label().to_lowercase()),
            }
        };
        let mut picked = current.clone();
        let search = &mut self.manage_win.cat_search;
        ui.add_space(2.0);
        let width = ui.available_width().min(460.0);
        let button = pill_dropdown(ui, "Category", &label(&current), width);
        let popup_id = egui::Popup::default_response_id(&button);
        egui::Popup::from_toggle_button_response(&button)
            .close_behavior(egui::PopupCloseBehavior::CloseOnClickOutside)
            .width(width)
            .gap(6.0)
            .frame(
                egui::Frame::popup(ui.style())
                    .corner_radius(14.0)
                    .inner_margin(10.0),
            )
            .show(|ui| {
                let r = pill_text_edit(
                    ui,
                    "manage_cat_search",
                    search,
                    "🔍  Search categories",
                    ui.available_width(),
                    false,
                );
                if !r.has_focus() && search.is_empty() {
                    r.request_focus();
                }
                ui.add_space(6.0);
                let query = search.trim().to_lowercase();
                let shown: Vec<usize> = idx
                    .iter()
                    .copied()
                    .filter(|&i| {
                        query.is_empty() || cats[i].category_name.to_lowercase().contains(&query)
                    })
                    .collect();
                if shown.is_empty() {
                    ui.label(egui::RichText::new("No matching categories").weak());
                    return;
                }
                ui.style_mut().wrap_mode = Some(egui::TextWrapMode::Truncate);
                let row_h = 30.0;
                egui::ScrollArea::vertical()
                    .id_salt("manage_item_cat_list")
                    .max_height(420.0)
                    .auto_shrink([false, true])
                    .show_rows(ui, row_h, shown.len(), |ui, range| {
                        for &i in &shown[range] {
                            let id = &cats[i].category_id;
                            if super::list_row(ui, *id == picked, &label(id), row_h).clicked() {
                                picked = id.clone();
                                egui::Popup::close_id(ui.ctx(), popup_id);
                            }
                        }
                    });
            });
        if picked != current {
            self.manage_win.cat_search.clear();
        }
        ui.add_space(8.0);
        self.manage_win.item_cat[ki] = Some(picked.clone());
        self.request_items(kind, CatKey::Id(picked.clone()));

        let Some(s) = &self.session else { return };
        let cat = CatKey::Id(picked.clone());
        let rows: Result<Option<Vec<(i64, String, Option<String>)>>, String> = match kind {
            ContentKind::Live => rows_of(s.live.get(&cat), |c| {
                (c.stream_id, c.name.clone(), c.stream_icon.clone())
            }),
            ContentKind::Movies => rows_of(s.vod.get(&cat), |m| {
                (m.stream_id, m.name.clone(), m.stream_icon.clone())
            }),
            ContentKind::Series => rows_of(s.series.get(&cat), |x| {
                (x.series_id, x.name.clone(), x.cover.clone())
            }),
        };
        let rows = match rows {
            Ok(Some(r)) => r,
            Ok(None) => {
                ui.spinner();
                return;
            }
            Err(e) => {
                ui.colored_label(ui.visuals().error_fg_color, e);
                return;
            }
        };
        let rules = s.curation.kind(kind);
        let mut idx: Vec<usize> = (0..rows.len()).collect();
        if let Some(order) = rules.item_order.get(&picked) {
            apply_order(order, &mut idx, |i| rows[i].0);
        }
        let entries: Vec<Entry<i64>> = idx
            .into_iter()
            .map(|i| Entry {
                id: rows[i].0,
                name: rows[i].1.clone(),
                icon: rows[i].2.clone(),
                bucket: rules.item_bucket(rows[i].0),
            })
            .collect();
        if entries.is_empty() {
            ui.label(egui::RichText::new("Nothing in this category").weak());
            return;
        }

        let mode = self.manage_win.mode;
        let change = entry_lists(ui, mode, &entries, Some(&mut self.logos), "mitem");
        let Some(change) = change else { return };
        let Some(s) = &mut self.session else { return };
        let rules = s.curation.kind_mut(kind);
        match change {
            Change::Move { from, to } => {
                let mut ids: Vec<i64> = entries.iter().map(|e| e.id).collect();
                if !crate::favorites::move_item(&mut ids, from, to) {
                    return;
                }
                rules.item_order.insert(picked, ids);
            }
            Change::Bucket(id, b) => rules.set_item_bucket(id, b),
        }
        self.save_curation();
    }

    /// The PIN dialog for showing protected entries in the browse window.
    pub fn unlock_modal(&mut self, ctx: &egui::Context) {
        let Some(prompt) = &mut self.unlock_prompt else {
            return;
        };
        let mut submitted = None;
        let resp = egui::Modal::new(egui::Id::unique("ztream_unlock")).show(ctx, |ui| {
            ui.set_width(260.0);
            ui.heading("🔒 Protected");
            ui.label("Enter the PIN to show protected entries.");
            ui.add_space(6.0);
            submitted = pin_field(ui, prompt);
        });
        if let Some(pin) = submitted {
            if self.try_unlock(&pin) {
                self.unlock_prompt = None;
            } else if let Some(p) = &mut self.unlock_prompt {
                *p = PinPrompt {
                    input: String::new(),
                    error: true,
                };
            }
        } else if resp.should_close() {
            self.unlock_prompt = None;
        }
    }
}

/// Rows of a loaded list, `Ok(None)` while it is loading.
#[allow(clippy::type_complexity)]
fn rows_of<T>(
    list: Option<&Loadable<Vec<T>>>,
    row: impl Fn(&T) -> (i64, String, Option<String>),
) -> Result<Option<Vec<(i64, String, Option<String>)>>, String> {
    match list {
        Some(Loadable::Ready(l)) => Ok(Some(l.iter().map(row).collect())),
        Some(Loadable::Failed(e)) => Err(e.clone()),
        _ => Ok(None),
    }
}

/// A password field with an Unlock button; returns the PIN when submitted.
pub fn pin_field(ui: &mut egui::Ui, prompt: &mut PinPrompt) -> Option<String> {
    let mut out = None;
    ui.horizontal(|ui| {
        let r = pill_text_edit(ui, "pin_prompt", &mut prompt.input, "PIN", 160.0, true);
        if !r.has_focus() && prompt.input.is_empty() {
            r.request_focus();
        }
        let enter = r.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter));
        if pill_button(ui, "Unlock", true).clicked() || enter {
            out = Some(prompt.input.clone());
        }
    });
    if prompt.error {
        ui.colored_label(ui.visuals().error_fg_color, "Wrong PIN");
    }
    out
}

/// The rows as one reorderable list (sort mode) or as three lists to drag between
/// (filter mode).
fn entry_lists<K: Clone + PartialEq + std::hash::Hash + std::fmt::Debug + Send + Sync + 'static>(
    ui: &mut egui::Ui,
    mode: Mode,
    entries: &[Entry<K>],
    mut logos: Option<&mut crate::logos::Logos>,
    salt: &str,
) -> Option<Change<K>> {
    match mode {
        Mode::Sort => sort_list(ui, entries, logos, salt),
        Mode::Filter => {
            let mut change = None;
            ui.columns(3, |cols| {
                for (col, bucket) in cols.iter_mut().zip(Bucket::ALL) {
                    let rows: Vec<&Entry<K>> =
                        entries.iter().filter(|e| e.bucket == bucket).collect();
                    let c = bucket_column(col, bucket, &rows, logos.as_deref_mut(), salt);
                    if c.is_some() {
                        change = c;
                    }
                }
            });
            change
        }
    }
}

/// Scroll a list while something is dragged near its top or bottom edge.
fn autoscroll_while_dragging(ui: &mut egui::Ui) {
    if !egui::DragAndDrop::has_any_payload(ui.ctx()) {
        return;
    }
    let Some(pos) = ui.ctx().pointer_hover_pos() else {
        return;
    };
    let clip = ui.clip_rect();
    if !clip.x_range().contains(pos.x) {
        return;
    }
    const EDGE: f32 = 40.0;
    let speed = if pos.y < clip.top() + EDGE && pos.y > clip.top() - EDGE {
        12.0
    } else if pos.y > clip.bottom() - EDGE && pos.y < clip.bottom() + EDGE {
        -12.0
    } else {
        return;
    };
    ui.scroll_with_delta(egui::vec2(0.0, speed));
    ui.ctx().request_repaint();
}

fn sort_list<K: Clone + PartialEq + std::hash::Hash + std::fmt::Debug + Send + Sync + 'static>(
    ui: &mut egui::Ui,
    entries: &[Entry<K>],
    mut logos: Option<&mut crate::logos::Logos>,
    salt: &str,
) -> Option<Change<K>> {
    let mut change = None;
    let gap = ui.spacing().item_spacing.y;
    egui::ScrollArea::vertical()
        .id_salt((salt, "sort"))
        .auto_shrink(false)
        .show_rows(ui, ROW_H + gap, entries.len(), |ui, range| {
            autoscroll_while_dragging(ui);
            // The row gap is part of each row, so drops never fall between rows.
            ui.spacing_mut().item_spacing.y = 0.0;
            for i in range {
                let e = &entries[i];
                let tex = logos
                    .as_deref_mut()
                    .and_then(|l| l.get(e.icon.as_deref()).cloned());
                let id = egui::Id::unique((salt, "sort_drag", i));
                let resp =
                    drag_source(ui, id, i, &e.name, |ui| row(ui, e, tex.as_ref(), gap, true));
                if let (Some(dragged), Some(pos)) = (
                    resp.dnd_hover_payload::<usize>(),
                    ui.ctx().pointer_interact_pos(),
                ) {
                    let below = pos.y > resp.rect.center().y;
                    let to = if below { i + 1 } else { i };
                    // Only mark places where dropping actually moves the row.
                    if to != *dragged && to != *dragged + 1 {
                        let y = if below {
                            resp.rect.bottom() - gap / 2.0
                        } else {
                            resp.rect.top() - gap / 2.0
                        };
                        drop_marker(ui, resp.rect.x_range(), y);
                    }
                    if let Some(from) = resp.dnd_release_payload::<usize>() {
                        change = Some(Change::Move { from: *from, to });
                    }
                }
            }
        });
    change
}

/// A drag source that keeps the target visible: while dragged, the row stays in place
/// as a faded placeholder and only a small label with its name follows the pointer,
/// beside it rather than on top (egui's own `dnd_drag_source` centers the whole row on
/// the pointer, hiding the drop marker).
pub(crate) fn drag_source<P: std::any::Any + Send + Sync>(
    ui: &mut egui::Ui,
    id: egui::Id,
    payload: P,
    label: &str,
    add: impl FnOnce(&mut egui::Ui),
) -> egui::Response {
    let dragging = ui.ctx().is_being_dragged(id);
    if dragging {
        egui::DragAndDrop::set_payload(ui.ctx(), payload);
    }
    let body = ui
        .scope(|ui| {
            if dragging {
                ui.set_opacity(0.3);
            }
            add(ui);
        })
        .response;
    let resp = ui.interact(body.rect, id, egui::Sense::drag());
    if !dragging {
        return resp.on_hover_cursor(egui::CursorIcon::Grab) | body;
    }

    ui.ctx().set_cursor_icon(egui::CursorIcon::Grabbing);
    if let Some(pos) = ui.ctx().pointer_interact_pos() {
        let painter = ui
            .ctx()
            .layer_painter(egui::LayerId::new(egui::Order::Tooltip, id));
        let galley = painter.layout(
            label.to_string(),
            egui::FontId::proportional(13.0),
            egui::Color32::WHITE,
            260.0,
        );
        let pad = egui::vec2(10.0, 5.0);
        let chip =
            egui::Rect::from_min_size(pos + egui::vec2(18.0, 8.0), galley.size() + pad * 2.0);
        painter.rect_filled(
            chip.translate(egui::vec2(0.0, 2.0)),
            8.0,
            egui::Color32::from_black_alpha(90),
        );
        painter.rect_filled(chip, 8.0, ui.visuals().selection.bg_fill);
        painter.galley(chip.min + pad, galley, egui::Color32::WHITE);
    }
    resp | body
}

/// Where a dragged row will land: a thick line with a dot at each end, drawn above
/// the rows (clipped to the list).
pub(crate) fn drop_marker(ui: &egui::Ui, x: egui::Rangef, y: f32) {
    let color = ui.visuals().selection.bg_fill;
    let painter = ui
        .ctx()
        .layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::unique("ztream_drop_marker"),
        ))
        .with_clip_rect(ui.clip_rect());
    let (l, r) = (x.min + 4.0, x.max - 4.0);
    painter.line_segment(
        [egui::pos2(l, y), egui::pos2(r, y)],
        egui::Stroke::new(3.0, color),
    );
    for px in [l, r] {
        painter.circle(
            egui::pos2(px, y),
            4.5,
            ui.visuals().extreme_bg_color,
            egui::Stroke::new(2.5, color),
        );
    }
}

/// Drag payload of the filter lists.
struct BucketDrag<K>(K);

fn bucket_column<
    K: Clone + PartialEq + std::hash::Hash + std::fmt::Debug + Send + Sync + 'static,
>(
    ui: &mut egui::Ui,
    bucket: Bucket,
    rows: &[&Entry<K>],
    mut logos: Option<&mut crate::logos::Logos>,
    salt: &str,
) -> Option<Change<K>> {
    ui.horizontal(|ui| {
        let icon = match bucket {
            Bucket::Normal => "",
            Bucket::Protected => "🔒 ",
            Bucket::Hidden => "🚫 ",
        };
        ui.label(egui::RichText::new(format!("{icon}{}", bucket.label())).strong());
        ui.label(egui::RichText::new(rows.len().to_string()).color(ui.visuals().weak_text_color()));
    });
    let frame = egui::Frame::new()
        .fill(ui.visuals().extreme_bg_color)
        .corner_radius(6.0)
        .inner_margin(4.0);
    let gap = ui.spacing().item_spacing.y;
    let (_, dropped) = ui.dnd_drop_zone::<BucketDrag<K>, ()>(frame, |ui| {
        ui.set_min_size(ui.available_size());
        if rows.is_empty() {
            ui.label(egui::RichText::new("Drop here").weak());
        }
        egui::ScrollArea::vertical()
            .id_salt((salt, "bucket", bucket.label()))
            .auto_shrink(false)
            .show_rows(ui, ROW_H + gap, rows.len(), |ui, range| {
                autoscroll_while_dragging(ui);
                ui.spacing_mut().item_spacing.y = 0.0;
                for e in &rows[range] {
                    let tex = logos
                        .as_deref_mut()
                        .and_then(|l| l.get(e.icon.as_deref()).cloned());
                    let id = egui::Id::unique((salt, "bucket_drag", &e.id));
                    drag_source(ui, id, BucketDrag(e.id.clone()), &e.name, |ui| {
                        row(ui, e, tex.as_ref(), gap, false)
                    });
                }
            });
    });
    let dropped = dropped?;
    let e = rows.iter().find(|e| e.id == dropped.0);
    // Dropping back into its own list changes nothing.
    if e.is_some() {
        return None;
    }
    Some(Change::Bucket(dropped.0.clone(), bucket))
}

/// A draggable row: grip, optional logo, name, and (in sort mode) its filter list.
fn row<K>(
    ui: &mut egui::Ui,
    e: &Entry<K>,
    tex: Option<&egui::TextureHandle>,
    gap: f32,
    show_bucket: bool,
) {
    let (outer, resp) = ui.allocate_exact_size(
        egui::vec2(ui.available_width(), ROW_H + gap),
        egui::Sense::hover(),
    );
    let rect = egui::Rect::from_min_size(outer.min, egui::vec2(outer.width(), ROW_H));
    let p = ui.painter();
    let visuals = ui.visuals();
    let fill = if resp.hovered() {
        visuals.widgets.hovered.weak_bg_fill
    } else {
        egui::Color32::from_gray(30)
    };
    p.rect_filled(rect, visuals.widgets.inactive.corner_radius, fill);

    let grip_x = rect.left() + 12.0;
    for dx in [-3.0, 3.0] {
        for dy in [-6.0, 0.0, 6.0] {
            p.circle_filled(
                egui::pos2(grip_x + dx, rect.center().y + dy),
                1.6,
                egui::Color32::from_gray(150),
            );
        }
    }

    let mut x = rect.left() + 26.0;
    if e.icon.is_some() || tex.is_some() {
        let size = super::logo_size(ROW_H);
        let logo = egui::Rect::from_min_size(egui::pos2(x, rect.center().y - size.y / 2.0), size);
        match tex {
            Some(tex) => crate::logos::paint_fitted(p, logo, tex),
            None => crate::logos::paint_badge(p, logo, &e.name),
        }
        x = logo.right() + 8.0;
    }

    let mut right = rect.right() - 8.0;
    let dim = e.bucket != Bucket::Normal;
    if show_bucket && dim {
        let tag = p.layout_no_wrap(
            e.bucket.label().to_string(),
            egui::FontId::proportional(11.0),
            visuals.weak_text_color(),
        );
        let pos = egui::pos2(right - tag.size().x, rect.center().y - tag.size().y / 2.0);
        right = pos.x - 8.0;
        p.galley(pos, tag, visuals.weak_text_color());
    }
    let galley = egui::WidgetText::from(e.name.as_str()).into_galley(
        ui,
        Some(egui::TextWrapMode::Truncate),
        (right - x).max(0.0),
        egui::TextStyle::Button,
    );
    let color = if dim {
        visuals.weak_text_color()
    } else {
        visuals.text_color()
    };
    p.galley(
        egui::pos2(x, rect.center().y - galley.size().y / 2.0),
        galley,
        color,
    );
}

/// A roomy pill button in the style of the top bar: a small caption, the current
/// value and a chevron. Click it to open a popup.
pub fn pill_dropdown(ui: &mut egui::Ui, caption: &str, value: &str, width: f32) -> egui::Response {
    let height = 42.0;
    let (rect, resp) = ui.allocate_exact_size(egui::vec2(width, height), egui::Sense::click());
    let id = egui::Popup::default_response_id(&resp);
    let open = egui::Popup::is_id_open(ui.ctx(), id);
    let hovered = resp.hovered();
    let p = ui.painter();
    let accent = ui.visuals().selection.bg_fill;
    p.rect(
        rect,
        egui::CornerRadius::same((height / 2.0) as u8),
        if hovered || open {
            egui::Color32::from_gray(40)
        } else {
            egui::Color32::from_gray(34)
        },
        egui::Stroke::new(
            1.0,
            if open {
                accent
            } else {
                egui::Color32::from_gray(48)
            },
        ),
        egui::StrokeKind::Inside,
    );

    let x = rect.left() + 18.0;
    let cap = p.layout_no_wrap(
        caption.to_uppercase(),
        egui::FontId::proportional(11.0),
        egui::Color32::from_gray(140),
    );
    let cap_w = cap.size().x;
    p.galley(
        egui::pos2(x, rect.center().y - cap.size().y / 2.0),
        cap,
        egui::Color32::from_gray(140),
    );

    // Chevron on the right, pointing up while open.
    let c = egui::pos2(rect.right() - 22.0, rect.center().y);
    let (dy, color) = (if open { -1.0 } else { 1.0 }, egui::Color32::from_gray(200));
    p.line(
        vec![
            c + egui::vec2(-5.0, -2.5 * dy),
            c + egui::vec2(0.0, 2.5 * dy),
            c + egui::vec2(5.0, -2.5 * dy),
        ],
        egui::Stroke::new(1.8, color),
    );

    let text_x = x + cap_w + 12.0;
    let galley = egui::WidgetText::from(egui::RichText::new(value).size(14.0).strong())
        .into_galley(
            ui,
            Some(egui::TextWrapMode::Truncate),
            (c.x - 16.0 - text_x).max(0.0),
            egui::TextStyle::Button,
        );
    ui.painter().galley(
        egui::pos2(text_x, rect.center().y - galley.size().y / 2.0),
        galley,
        egui::Color32::WHITE,
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// Height of the pill-shaped controls (matches the top bar's segmented controls).
const PILL_H: f32 = 42.0;

/// A roomy rounded text field in the pill style; the border lights up while focused.
pub fn pill_text_edit(
    ui: &mut egui::Ui,
    id_salt: &str,
    text: &mut String,
    hint: &str,
    width: f32,
    password: bool,
) -> egui::Response {
    let id = egui::Id::unique(("ztream_pill_edit", id_salt));
    let focused = ui.memory(|m| m.has_focus(id));
    let stroke = if focused {
        ui.visuals().selection.bg_fill
    } else {
        egui::Color32::from_gray(48)
    };
    let font = egui::FontId::proportional(14.0);
    let margin = egui::Margin::symmetric(16, 0);
    let frame = egui::Frame::new()
        .fill(egui::Color32::from_gray(30))
        .stroke(egui::Stroke::new(1.0, stroke))
        .corner_radius(PILL_H / 2.0)
        .inner_margin(margin);
    ui.add(
        egui::TextEdit::singleline(text)
            .id(id)
            .password(password)
            .hint_text(egui::RichText::new(hint).size(14.0))
            .font(font)
            .frame(frame)
            .align(egui::Align2::LEFT_CENTER)
            .min_size(egui::vec2(width, PILL_H))
            .desired_width(width - margin.sum().x),
    )
}

/// A roomy rounded button in the pill style; `primary` fills it with the accent color.
pub fn pill_button(ui: &mut egui::Ui, label: &str, primary: bool) -> egui::Response {
    let text = egui::RichText::new(label).size(14.0).strong();
    let (fill, stroke) = if primary {
        (ui.visuals().selection.bg_fill, egui::Stroke::NONE)
    } else {
        (
            egui::Color32::from_gray(34),
            egui::Stroke::new(1.0, egui::Color32::from_gray(48)),
        )
    };
    ui.add(
        egui::Button::new(if primary {
            text.color(egui::Color32::WHITE)
        } else {
            text
        })
        .fill(fill)
        .stroke(stroke)
        .corner_radius(PILL_H / 2.0)
        .min_size(egui::vec2(96.0, PILL_H)),
    )
    .on_hover_cursor(egui::CursorIcon::PointingHand)
}

/// `pill_button` that can be disabled.
pub fn pill_btn(ui: &mut egui::Ui, label: &str, primary: bool, enabled: bool) -> egui::Response {
    ui.add_enabled_ui(enabled, |ui| pill_button(ui, label, primary))
        .inner
}

/// A rounded panel grouping related settings.
pub fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(egui::Color32::from_gray(26))
        .stroke(egui::Stroke::new(1.0, egui::Color32::from_gray(40)))
        .corner_radius(16.0)
        .inner_margin(16.0)
}

/// An on/off switch with a label to its right.
pub fn toggle_switch(ui: &mut egui::Ui, on: &mut bool, label: &str) -> egui::Response {
    let size = egui::vec2(44.0, 24.0);
    let galley = egui::WidgetText::from(egui::RichText::new(label).size(14.0)).into_galley(
        ui,
        Some(egui::TextWrapMode::Extend),
        f32::INFINITY,
        egui::TextStyle::Button,
    );
    let total = egui::vec2(size.x + 12.0 + galley.size().x, size.y.max(galley.size().y));
    let (rect, mut resp) = ui.allocate_exact_size(total, egui::Sense::click());
    if resp.clicked() {
        *on = !*on;
        resp.mark_changed();
    }
    let t = ui.ctx().animate_bool(resp.id, *on);
    let track = egui::Rect::from_min_size(
        egui::pos2(rect.left(), rect.center().y - size.y / 2.0),
        size,
    );
    let p = ui.painter();
    let off = egui::Color32::from_gray(60);
    let accent = ui.visuals().selection.bg_fill;
    p.rect_filled(track, size.y / 2.0, off.lerp_to_gamma(accent, t));
    let x = egui::lerp(
        (track.left() + size.y / 2.0)..=(track.right() - size.y / 2.0),
        t,
    );
    p.circle_filled(
        egui::pos2(x, track.center().y),
        size.y / 2.0 - 3.0,
        egui::Color32::WHITE,
    );
    p.galley(
        egui::pos2(
            track.right() + 12.0,
            rect.center().y - galley.size().y / 2.0,
        ),
        galley,
        ui.visuals().text_color(),
    );
    resp.on_hover_cursor(egui::CursorIcon::PointingHand)
}
