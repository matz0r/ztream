use std::collections::HashMap;
use std::time::{Duration, Instant};

use eframe::egui;

use crate::config::{Config, Profile};
use crate::curation::{AccountCuration, CurationStore};
use crate::favorites::{self, Favorites, FavoritesStore};
use crate::player::{Player, PlayerEvent};
use crate::xtream::*;

pub enum Loadable<T> {
    Loading,
    Ready(T),
    Failed(String),
}

impl<T> Loadable<T> {
    pub fn from_result(r: ApiResult<T>) -> Self {
        match r {
            Ok(v) => Loadable::Ready(v),
            Err(e) => Loadable::Failed(e),
        }
    }
    pub fn ready(&self) -> Option<&T> {
        match self {
            Loadable::Ready(v) => Some(v),
            _ => None,
        }
    }
}

/// Which list is shown for a tab.
#[derive(Clone, Debug, PartialEq, Eq, Hash)]
pub enum CatKey {
    Favorites,
    All,
    Id(String),
}

impl CatKey {
    /// The `category_id` to send to the server (`None` = all).
    fn from_api(id: Option<String>) -> Self {
        id.map_or(CatKey::All, CatKey::Id)
    }
}

#[derive(Clone, Debug)]
pub enum Playing {
    Live {
        stream_id: i64,
        category: CatKey,
    },
    Movie {
        stream_id: i64,
    },
    Episode {
        series_id: i64,
        episode_id: String,
        plot: Option<String>,
    },
}

#[derive(Clone, Debug)]
pub struct NowPlaying {
    pub what: Playing,
    pub title: String,
}

pub struct OpenSeries {
    pub series: Series,
    pub info: Loadable<SeriesInfo>,
    pub season: Option<i64>,
}

pub struct EpgState {
    pub stream_id: i64,
    pub listings: Loadable<Vec<EpgListing>>,
    pub fetched_at: Instant,
}

pub struct Session {
    pub profile: Profile,
    pub client: XtreamClient,
    pub auth: AuthResponse,
    pub categories: HashMap<ContentKind, Loadable<Vec<Category>>>,
    pub live: HashMap<CatKey, Loadable<Vec<LiveStream>>>,
    pub vod: HashMap<CatKey, Loadable<Vec<VodStream>>>,
    pub series: HashMap<CatKey, Loadable<Vec<Series>>>,
    pub vod_info: HashMap<i64, Loadable<VodInfo>>,
    pub open_series: Option<OpenSeries>,
    pub epg: Option<EpgState>,
    /// `username@server`, the key for this account's favorites.
    pub fav_account: String,
    pub favorites: Favorites,
    /// The user's order and filters for this account (see `curation.rs`).
    pub curation: AccountCuration,
    /// Bumped on every curation change, so cached lists get rebuilt.
    pub curation_rev: u64,
    /// Protected entries are shown (the PIN was entered this session).
    pub unlocked: bool,
}

impl Session {
    pub fn is_fav_live(&self, id: i64) -> bool {
        favorites::contains(&self.favorites.live, id)
    }
    pub fn is_fav_movie(&self, id: i64) -> bool {
        favorites::contains(&self.favorites.movies, id)
    }
    pub fn is_fav_series(&self, id: i64) -> bool {
        favorites::contains(&self.favorites.series, id)
    }

    /// Cache key part for lists that depend on the curation and the lock state.
    pub fn curation_key(&self) -> (u64, bool) {
        (self.curation_rev, self.unlocked)
    }

    /// Whether a category is shown in the browse window.
    pub fn cat_visible(&self, kind: ContentKind, id: &str) -> bool {
        self.curation
            .kind(kind)
            .cat_bucket(id)
            .visible(self.unlocked)
    }

    /// The categories to show, in the user's order, without hidden (and locked) ones.
    pub fn visible_categories(&self, kind: ContentKind) -> Option<Vec<&Category>> {
        let cats = self.categories.get(&kind)?.ready()?;
        let rules = self.curation.kind(kind);
        let mut idx: Vec<usize> = (0..cats.len())
            .filter(|&i| self.cat_visible(kind, &cats[i].category_id))
            .collect();
        crate::curation::apply_order(&rules.cat_order, &mut idx, |i| cats[i].category_id.clone());
        Some(idx.into_iter().map(|i| &cats[i]).collect())
    }

    /// Drop hidden (and locked) entries from `indices` (into `list`) and, if
    /// `custom_order` and `cat` is a real category, apply the user's order.
    pub fn curate_items<T>(
        &self,
        kind: ContentKind,
        cat: &CatKey,
        list: &[T],
        id: impl Fn(&T) -> i64,
        indices: &mut Vec<usize>,
        custom_order: bool,
    ) {
        let rules = self.curation.kind(kind);
        indices.retain(|&i| rules.item_bucket(id(&list[i])).visible(self.unlocked));
        if custom_order
            && let CatKey::Id(c) = cat
            && let Some(order) = rules.item_order.get(c)
        {
            crate::curation::apply_order(order, indices, |i| id(&list[i]));
        }
    }

    /// Mirror the favorites into the item maps so the lists, search and zapping just work.
    fn sync_favorite_lists(&mut self) {
        self.live.insert(
            CatKey::Favorites,
            Loadable::Ready(self.favorites.live.clone()),
        );
        self.vod.insert(
            CatKey::Favorites,
            Loadable::Ready(self.favorites.movies.clone()),
        );
        self.series.insert(
            CatKey::Favorites,
            Loadable::Ready(self.favorites.series.clone()),
        );
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum SettingsSection {
    Profiles,
    Playback,
    Downloads,
    Updates,
}

impl SettingsSection {
    pub const ALL: [SettingsSection; 4] = [
        SettingsSection::Profiles,
        SettingsSection::Playback,
        SettingsSection::Downloads,
        SettingsSection::Updates,
    ];

    pub fn title(self) -> &'static str {
        match self {
            SettingsSection::Profiles => "Profiles",
            SettingsSection::Playback => "Playback",
            SettingsSection::Downloads => "Downloads",
            SettingsSection::Updates => "Install & updates",
        }
    }
}

/// Retry state for a live stream that dropped.
pub struct Reconnect {
    pub attempt: u32,
    pub at: Instant,
}

/// Give up reconnecting after this many attempts in a row.
const MAX_RECONNECTS: u32 = 10;

/// Something the UI asked for; applied after the frame's UI is built.
pub enum Action {
    Connect(Profile),
    Logout,
    PlayMovie(i64),
    OpenSeries(Series),
    CloseSeries,
    SelectSeason(i64),
    PlayEpisode(Episode),
    Zap(i32),
    TogglePause,
    SeekRelative(f64),
    SeekAbsolute(f64),
    SetVolume(f64),
    ToggleMute,
    ToggleFullscreen,
    ExitFullscreen,
    Stop,
    /// Fetch a kind's categories and one of its lists again.
    Reload(ContentKind, CatKey),
    ToggleFavLive(LiveStream),
    ToggleFavMovie(VodStream),
    ToggleFavSeries(Series),
    /// Toggle whatever is playing (for episodes: the series).
    ToggleFavCurrent,
    /// Move a favorite channel from one position to another (insert index, before removal).
    MoveFavLive {
        from: usize,
        to: usize,
    },
    /// Play a channel and zap within the given list.
    PlayLiveIn(i64, CatKey),
    /// Switch back to the previously watched channel.
    PreviousChannel,
    SelectTrack(crate::player::TrackKind, Option<i64>),
    ApplyPlaybackSettings(crate::config::PlaybackSettings),
    ApplyDownloadSettings(crate::config::DownloadSettings),
    DownloadMovie(VodStream),
    /// Episodes of the open series.
    DownloadEpisodes(Vec<Episode>),
    /// Show Live TV, Movies or Series in the browse window (or close it).
    ToggleWindow(ContentKind),
    /// Show the sort & filter manager in the browse window (or close it).
    ToggleManager,
}

pub struct ZtreamApp {
    pub config: Config,
    pub favorites: FavoritesStore,
    pub curation: CurationStore,
    pub logos: crate::logos::Logos,
    pub downloads: crate::downloads::Downloads,
    /// The downloads window is open.
    pub show_downloads: bool,
    /// Unsaved edit of the download folder.
    pub downloads_draft: crate::config::DownloadSettings,
    pub backend: Backend,
    pub player: Option<Player>,
    pub player_init_error: Option<String>,

    // Login screen.
    pub form: Profile,
    pub form_editing: Option<usize>,
    pub connecting: Option<Profile>,
    pub login_error: Option<String>,

    pub session: Option<Session>,
    pub now_playing: Option<NowPlaying>,
    pub status: Option<(String, bool, Instant)>,
    pub fullscreen: bool,
    /// The settings dialog is open (while connected).
    pub show_settings: bool,
    /// Section shown in the settings (dialog and start screen).
    pub settings_section: SettingsSection,
    /// Unsaved edits of the playback settings.
    pub playback_draft: crate::config::PlaybackSettings,
    /// URL of the stream currently loaded (for reconnecting).
    pub current_url: Option<String>,
    /// Pending automatic reconnect of a dropped live stream.
    pub reconnect: Option<Reconnect>,
    /// When the current stream last started playing.
    pub loaded_at: Option<Instant>,
    /// The live channel watched before the current one ("back").
    pub previous_live: Option<(i64, CatKey)>,
    /// The content views, shown one at a time in the shared browse window.
    pub live_win: crate::ui::live_window::LiveWindow,
    pub movies_win: crate::ui::movies_window::MoviesWindow,
    pub series_win: crate::ui::series_window::SeriesWindow,
    /// The sort & filter manager (also shown in the browse window).
    pub manage_win: crate::ui::manage::ManageWindow,
    /// The PIN prompt for protected entries is open in the browse window.
    pub unlock_prompt: Option<crate::ui::manage::PinPrompt>,
    /// Connecting automatically at startup (shows a splash instead of the profile manager).
    pub auto_connecting: bool,
    pub last_activity: Instant,
    pub seek_drag: Option<f64>,
    pub actions: Vec<Action>,
    /// Self-update from GitHub releases (see `ui/updates.rs`).
    pub updates: crate::ui::updates::Updates,
}

impl ZtreamApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> anyhow::Result<Self> {
        let config = Config::load();
        let backend = Backend::new(cc.egui_ctx.clone())?;
        let (player, player_init_error) = match Player::new(cc, config.volume, &config.playback) {
            Ok(p) => (Some(p), None),
            Err(e) => (None, Some(format!("{e:#}"))),
        };

        let form = Profile {
            name: String::new(),
            server: String::new(),
            ..Default::default()
        };
        // Connect to the last used profile (or the first one) right away.
        let startup_profile = config
            .last_profile
            .as_ref()
            .and_then(|name| config.profiles.iter().find(|p| &p.name == name))
            .or(config.profiles.first())
            .cloned();
        let auto_connecting = startup_profile.is_some();
        let actions = startup_profile.map(Action::Connect).into_iter().collect();

        let logos = crate::logos::Logos::new(
            cc.egui_ctx.clone(),
            backend.handle(),
            config.playback.user_agent(),
        );
        let playback_draft = config.playback.clone();
        let downloads = crate::downloads::Downloads::new(
            cc.egui_ctx.clone(),
            backend.handle(),
            config.playback.user_agent(),
        );
        let downloads_draft = config.downloads.clone();

        Ok(Self {
            config,
            favorites: FavoritesStore::load(),
            curation: CurationStore::load(),
            logos,
            downloads,
            show_downloads: false,
            downloads_draft,
            backend,
            player,
            player_init_error,
            form,
            form_editing: None,
            connecting: None,
            login_error: None,
            session: None,
            now_playing: None,
            status: None,
            fullscreen: false,
            show_settings: false,
            settings_section: SettingsSection::Profiles,
            playback_draft,
            current_url: None,
            reconnect: None,
            loaded_at: None,
            previous_live: None,
            live_win: Default::default(),
            movies_win: Default::default(),
            series_win: Default::default(),
            manage_win: Default::default(),
            unlock_prompt: None,
            auto_connecting,
            last_activity: Instant::now(),
            seek_drag: None,
            actions,
            updates: crate::ui::updates::Updates::new(&cc.egui_ctx),
        })
    }

    pub fn set_status(&mut self, msg: impl Into<String>, error: bool) {
        self.status = Some((msg.into(), error, Instant::now()));
    }

    pub fn save_config(&mut self) {
        if let Err(e) = self.config.save() {
            self.set_status(format!("Could not save config: {e:#}"), true);
        }
    }

    // ---------------------------------------------------------------- requests

    pub(crate) fn request_categories(&mut self, kind: ContentKind) {
        let Some(s) = &mut self.session else { return };
        if matches!(
            s.categories.get(&kind),
            Some(Loadable::Ready(_) | Loadable::Loading)
        ) {
            return;
        }
        s.categories.insert(kind, Loadable::Loading);
        let client = s.client.clone();
        self.backend.spawn(async move {
            let r = match kind {
                ContentKind::Live => client.live_categories().await,
                ContentKind::Movies => client.vod_categories().await,
                ContentKind::Series => client.series_categories().await,
            };
            Response::Categories(kind, r.map_err(err_string))
        });
    }

    pub(crate) fn request_items(&mut self, kind: ContentKind, cat: CatKey) {
        let Some(s) = &mut self.session else { return };
        if cat == CatKey::Favorites {
            return; // local, always present
        }
        let api_cat = match &cat {
            CatKey::Id(id) => Some(id.clone()),
            _ => None,
        };
        let client = s.client.clone();
        macro_rules! fetch {
            ($map:ident, $method:ident, $variant:ident) => {{
                if matches!(
                    s.$map.get(&cat),
                    Some(Loadable::Ready(_) | Loadable::Loading)
                ) {
                    return;
                }
                s.$map.insert(cat.clone(), Loadable::Loading);
                self.backend.spawn(async move {
                    let r = client.$method(api_cat.as_deref()).await.map_err(err_string);
                    Response::$variant(api_cat, r)
                });
            }};
        }
        match kind {
            ContentKind::Live => fetch!(live, live_streams, Live),
            ContentKind::Movies => fetch!(vod, vod_streams, Vod),
            ContentKind::Series => fetch!(series, series, Series),
        }
    }

    fn request_epg(&mut self, stream_id: i64) {
        let Some(s) = &mut self.session else { return };
        let client = s.client.clone();
        s.epg = Some(EpgState {
            stream_id,
            listings: Loadable::Loading,
            fetched_at: Instant::now(),
        });
        self.backend.spawn(async move {
            Response::Epg(
                stream_id,
                client.short_epg(stream_id, 12).await.map_err(err_string),
            )
        });
    }

    fn request_vod_info(&mut self, vod_id: i64) {
        let Some(s) = &mut self.session else { return };
        if s.vod_info.contains_key(&vod_id) {
            return;
        }
        s.vod_info.insert(vod_id, Loadable::Loading);
        let client = s.client.clone();
        self.backend.spawn(async move {
            Response::VodInfo(vod_id, client.vod_info(vod_id).await.map_err(err_string))
        });
    }

    // --------------------------------------------------------------- responses

    fn handle_responses(&mut self) {
        while let Some(resp) = self.backend.try_recv() {
            if let Response::Auth(r) = resp {
                self.on_auth(r);
                continue;
            }
            let Some(s) = &mut self.session else { continue };
            match resp {
                Response::Auth(_) => unreachable!(),
                Response::Categories(kind, r) => {
                    // The windows pick their starting category once these are known.
                    s.categories.insert(kind, Loadable::from_result(r));
                }
                Response::Live(cat, r) => {
                    let changed = r
                        .as_ref()
                        .is_ok_and(|l| favorites::refresh(&mut s.favorites.live, l));
                    s.live
                        .insert(CatKey::from_api(cat), Loadable::from_result(r));
                    if changed {
                        self.favorites_refreshed();
                    }
                }
                Response::Vod(cat, r) => {
                    let changed = r
                        .as_ref()
                        .is_ok_and(|l| favorites::refresh(&mut s.favorites.movies, l));
                    s.vod
                        .insert(CatKey::from_api(cat), Loadable::from_result(r));
                    if changed {
                        self.favorites_refreshed();
                    }
                }
                Response::Series(cat, r) => {
                    let changed = r
                        .as_ref()
                        .is_ok_and(|l| favorites::refresh(&mut s.favorites.series, l));
                    s.series
                        .insert(CatKey::from_api(cat), Loadable::from_result(r));
                    if changed {
                        self.favorites_refreshed();
                    }
                }
                Response::VodInfo(id, r) => {
                    s.vod_info.insert(id, Loadable::from_result(r));
                }
                Response::SeriesInfo(id, r) => {
                    if let Some(open) = &mut s.open_series
                        && open.series.series_id == id
                    {
                        open.season = r
                            .as_ref()
                            .ok()
                            .and_then(|i| i.episodes.keys().next().copied());
                        open.info = Loadable::from_result(r);
                    }
                }
                Response::Epg(id, r) => {
                    if let Some(epg) = &mut s.epg
                        && epg.stream_id == id
                    {
                        epg.listings = Loadable::from_result(r);
                        epg.fetched_at = Instant::now();
                    }
                }
            }
        }
    }

    fn on_auth(&mut self, r: ApiResult<AuthResponse>) {
        let Some(profile) = self.connecting.take() else {
            return; // cancelled
        };
        self.auto_connecting = false;
        match r {
            Ok(auth) => {
                let client = match XtreamClient::new(
                    &profile.server,
                    &profile.username,
                    &profile.password,
                    self.config.playback.user_agent(),
                ) {
                    Ok(c) => c,
                    Err(e) => {
                        self.login_error = Some(format!("{e:#}"));
                        return;
                    }
                };
                self.config.last_profile = Some(profile.name.clone());
                self.save_config();
                let fav_account = format!(
                    "{}@{}",
                    profile.username.trim(),
                    crate::xtream::client::normalize_server(&profile.server)
                );
                let favorites = self.favorites.get(&fav_account);
                let curation = self.curation.get(&fav_account);
                let mut session = Session {
                    profile,
                    client,
                    auth,
                    categories: HashMap::new(),
                    live: HashMap::new(),
                    vod: HashMap::new(),
                    series: HashMap::new(),
                    vod_info: HashMap::new(),
                    open_series: None,
                    epg: None,
                    fav_account,
                    favorites,
                    curation,
                    curation_rev: 0,
                    unlocked: false,
                };
                session.sync_favorite_lists();
                // Switching accounts: stop whatever the old one was playing.
                if self.session.is_some() {
                    if let Some(p) = &mut self.player {
                        p.stop();
                    }
                    self.now_playing = None;
                    self.current_url = None;
                    self.reconnect = None;
                    self.previous_live = None;
                }
                self.session = Some(session);
                self.show_settings = false;
                // Start the windows fresh for the new account, keep open ones open.
                let open = [
                    (ContentKind::Live, self.live_win.open),
                    (ContentKind::Movies, self.movies_win.open),
                    (ContentKind::Series, self.series_win.open),
                ];
                self.unlock_prompt = None;
                self.live_win = Default::default();
                self.movies_win = Default::default();
                self.series_win = Default::default();
                for (kind, was_open) in open {
                    if was_open {
                        self.toggle_window(kind);
                    }
                }
                self.login_error = None;
                // Fetch the full lists in the background: refreshes stored favorites
                // (names, logos) and makes "All" instant. Movies/series lists can be
                // huge, so those are only fetched when there are favorites to refresh.
                self.request_items(ContentKind::Live, CatKey::All);
                if let Some(s) = &self.session {
                    let (movies, series) = (
                        !s.favorites.movies.is_empty(),
                        !s.favorites.series.is_empty(),
                    );
                    if movies {
                        self.request_items(ContentKind::Movies, CatKey::All);
                    }
                    if series {
                        self.request_items(ContentKind::Series, CatKey::All);
                    }
                }
            }
            Err(e) => self.login_error = Some(e),
        }
    }

    // ----------------------------------------------------------------- actions

    fn apply_actions(&mut self, ctx: &egui::Context) {
        for action in std::mem::take(&mut self.actions) {
            self.apply(ctx, action);
        }
    }

    fn play_url(&mut self, url: String, np: NowPlaying) {
        match &mut self.player {
            Some(p) => {
                p.load(&url);
                self.set_status(format!("Loading {}…", np.title), false);
                self.now_playing = Some(np);
                self.current_url = Some(url);
                self.reconnect = None;
                self.loaded_at = None;
            }
            None => self.set_status("Player unavailable (libmpv failed to load)", true),
        }
    }

    fn apply(&mut self, ctx: &egui::Context, action: Action) {
        match action {
            Action::Connect(profile) => {
                let client = match XtreamClient::new(
                    &profile.server,
                    &profile.username,
                    &profile.password,
                    self.config.playback.user_agent(),
                ) {
                    Ok(c) => c,
                    Err(e) => {
                        self.login_error = Some(format!("{e:#}"));
                        return;
                    }
                };
                self.login_error = None;
                self.connecting = Some(profile);
                self.backend.spawn(async move {
                    Response::Auth(client.authenticate().await.map_err(err_string))
                });
            }
            Action::Logout => {
                if let Some(p) = &mut self.player {
                    p.stop();
                }
                self.now_playing = None;
                self.session = None;
                self.current_url = None;
                self.reconnect = None;
                self.previous_live = None;
                self.fullscreen = false;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
            }
            Action::Reload(kind, cat) => {
                if let Some(s) = &mut self.session {
                    s.categories.remove(&kind);
                    match kind {
                        ContentKind::Live => drop(s.live.remove(&cat)),
                        ContentKind::Movies => drop(s.vod.remove(&cat)),
                        ContentKind::Series => drop(s.series.remove(&cat)),
                    }
                    s.sync_favorite_lists();
                    self.request_categories(kind);
                    self.request_items(kind, cat);
                }
            }
            Action::PlayLiveIn(stream_id, cat) => self.play_live_in(stream_id, cat),
            Action::MoveFavLive { from, to } => {
                let Some(s) = &mut self.session else { return };
                if favorites::move_item(&mut s.favorites.live, from, to) {
                    s.sync_favorite_lists();
                    if let Err(e) = self.favorites.set(&s.fav_account, &s.favorites) {
                        self.set_status(format!("Could not save favorites: {e:#}"), true);
                    }
                }
            }
            Action::PlayMovie(stream_id) => {
                let Some(s) = &self.session else { return };
                let movie = s
                    .vod
                    .values()
                    .filter_map(|l| l.ready())
                    .flat_map(|l| l.iter())
                    .find(|m| m.stream_id == stream_id)
                    .cloned();
                let (title, ext) = movie
                    .map(|m| (m.name, m.container_extension))
                    .unwrap_or_else(|| (format!("Movie {stream_id}"), None));
                let url = s.client.movie_url(stream_id, ext.as_deref());
                self.play_url(
                    url,
                    NowPlaying {
                        what: Playing::Movie { stream_id },
                        title,
                    },
                );
                self.request_vod_info(stream_id);
            }
            Action::OpenSeries(series) => {
                let Some(s) = &mut self.session else { return };
                let id = series.series_id;
                s.open_series = Some(OpenSeries {
                    series,
                    info: Loadable::Loading,
                    season: None,
                });
                let client = s.client.clone();
                self.backend.spawn(async move {
                    Response::SeriesInfo(id, client.series_info(id).await.map_err(err_string))
                });
            }
            Action::CloseSeries => {
                if let Some(s) = &mut self.session {
                    s.open_series = None;
                }
            }
            Action::SelectSeason(season) => {
                if let Some(open) = self.session.as_mut().and_then(|s| s.open_series.as_mut()) {
                    open.season = Some(season);
                }
            }
            Action::PlayEpisode(ep) => {
                let Some(s) = &self.session else { return };
                let Some(open) = &s.open_series else { return };
                let season = ep.season.or(open.season).unwrap_or(0);
                let num = ep
                    .episode_num
                    .map(|n| format!("E{n:02}"))
                    .unwrap_or_default();
                let title = format!("{} · S{season:02}{num} · {}", open.series.name, ep.title);
                let url = s
                    .client
                    .episode_url(&ep.id, ep.container_extension.as_deref());
                let what = Playing::Episode {
                    series_id: open.series.series_id,
                    episode_id: ep.id.clone(),
                    plot: ep.info.plot.clone(),
                };
                self.play_url(url, NowPlaying { what, title });
            }
            Action::Zap(delta) => self.zap(delta),
            Action::ToggleFavLive(item) => {
                self.toggle_favorite(|f| favorites::toggle(&mut f.live, &item), &item.name)
            }
            Action::ToggleFavMovie(item) => {
                self.toggle_favorite(|f| favorites::toggle(&mut f.movies, &item), &item.name)
            }
            Action::ToggleFavSeries(item) => {
                self.toggle_favorite(|f| favorites::toggle(&mut f.series, &item), &item.name)
            }
            Action::ToggleFavCurrent => {
                if let Some(a) = self.current_favorite_action() {
                    self.apply(ctx, a);
                }
            }
            Action::TogglePause => {
                if let Some(p) = &mut self.player {
                    p.toggle_pause();
                }
            }
            Action::SeekRelative(d) => {
                if let Some(p) = self.player.as_mut().filter(|p| p.state.active) {
                    p.seek_relative(d);
                }
            }
            Action::SeekAbsolute(t) => {
                if let Some(p) = self.player.as_mut().filter(|p| p.state.active) {
                    p.seek_absolute(t);
                }
            }
            Action::SetVolume(v) => {
                if let Some(p) = &mut self.player {
                    p.set_volume(v);
                    self.config.volume = p.state.volume;
                }
            }
            Action::ToggleMute => {
                if let Some(p) = &mut self.player {
                    let m = !p.state.muted;
                    p.set_muted(m);
                }
            }
            Action::ToggleFullscreen => {
                self.fullscreen = !self.fullscreen;
                ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(self.fullscreen));
            }
            Action::ExitFullscreen => {
                if self.fullscreen {
                    self.fullscreen = false;
                    ctx.send_viewport_cmd(egui::ViewportCommand::Fullscreen(false));
                }
            }
            Action::Stop => {
                if let Some(p) = &mut self.player {
                    p.stop();
                }
                self.now_playing = None;
                self.current_url = None;
                self.reconnect = None;
            }
            Action::ToggleWindow(kind) => self.toggle_window(kind),
            Action::ToggleManager => self.toggle_manager(),
            Action::PreviousChannel => {
                if let Some((id, cat)) = self.previous_live.take() {
                    self.play_live_in(id, cat);
                }
            }
            Action::SelectTrack(kind, id) => {
                if let Some(p) = &mut self.player {
                    p.select_track(kind, id);
                }
            }
            Action::ApplyPlaybackSettings(settings) => {
                self.config.playback = settings;
                self.save_config();
                let ua = self.config.playback.user_agent().to_string();
                if let Some(p) = &mut self.player {
                    p.apply_settings(&self.config.playback);
                }
                self.logos.set_user_agent(&ua);
                self.downloads.set_user_agent(&ua);
                if let Some(s) = &mut self.session {
                    let p = &s.profile;
                    if let Ok(c) = XtreamClient::new(&p.server, &p.username, &p.password, &ua) {
                        s.client = c;
                    }
                }
                self.set_status("Playback settings saved (apply to the next stream)", false);
            }
            Action::ApplyDownloadSettings(settings) => {
                self.config.downloads = settings;
                self.save_config();
                let dir = self.config.downloads.dir();
                self.set_status(format!("Downloads go to {}", dir.display()), false);
            }
            Action::DownloadMovie(m) => {
                let Some(s) = &self.session else { return };
                let url = s
                    .client
                    .movie_url(m.stream_id, m.container_extension.as_deref());
                let path = crate::downloads::movie_path(&m.name, m.container_extension.as_deref());
                let info = crate::downloads::DownloadInfo {
                    title: m.name,
                    subtitle: "Movie".into(),
                    image: m.stream_icon,
                };
                self.enqueue_download(info, url, path);
            }
            Action::DownloadEpisodes(eps) => {
                let Some(s) = &self.session else { return };
                let Some(open) = &s.open_series else { return };
                let series = open.series.name.clone();
                let image = open
                    .series
                    .cover
                    .clone()
                    .or_else(|| open.info.ready().and_then(|i| i.info.cover.clone()));
                let jobs: Vec<_> = eps
                    .iter()
                    .map(|ep| {
                        let season = ep.season.or(open.season).unwrap_or(0);
                        let ext = ep.container_extension.as_deref();
                        let path = crate::downloads::episode_path(
                            &series,
                            season,
                            ep.episode_num,
                            &ep.title,
                            ext,
                        );
                        let num = ep
                            .episode_num
                            .map(|n| format!("E{n:02}"))
                            .unwrap_or_default();
                        let title = if ep.title.trim().is_empty() {
                            format!("Episode {}", ep.episode_num.unwrap_or_default())
                        } else {
                            ep.title.clone()
                        };
                        let info = crate::downloads::DownloadInfo {
                            title,
                            subtitle: format!("{series} · S{season:02}{num}"),
                            image: image.clone(),
                        };
                        (info, s.client.episode_url(&ep.id, ext), path)
                    })
                    .collect();
                for (info, url, path) in jobs {
                    self.enqueue_download(info, url, path);
                }
            }
        }
    }

    /// Queue a download into the configured folder and report it in the status line.
    fn enqueue_download(
        &mut self,
        info: crate::downloads::DownloadInfo,
        url: String,
        rel: std::path::PathBuf,
    ) {
        let dir = self.config.downloads.dir();
        let title = info.title.clone();
        match self.downloads.enqueue(info, url, &dir, &rel) {
            Ok(_) => self.set_status(format!("Downloading {title}"), false),
            Err(e) => self.set_status(e, true),
        }
    }

    /// Switch to the previous/next channel in the list the current one came from.
    fn zap(&mut self, delta: i32) {
        let Some(NowPlaying {
            what: Playing::Live {
                stream_id,
                category,
            },
            ..
        }) = &self.now_playing
        else {
            return;
        };
        let Some(s) = &self.session else { return };
        let Some(list) = s.live.get(category).and_then(|l| l.ready()) else {
            return;
        };
        // Zap through what the list shows: the user's order, without hidden channels.
        let mut idx: Vec<usize> = (0..list.len()).collect();
        s.curate_items(
            ContentKind::Live,
            category,
            list,
            |c| c.stream_id,
            &mut idx,
            true,
        );
        if idx.is_empty() {
            return;
        }
        let pos = idx
            .iter()
            .position(|&i| list[i].stream_id == *stream_id)
            .unwrap_or(0) as i64;
        let next = (pos + delta as i64).rem_euclid(idx.len() as i64) as usize;
        let next_id = list[idx[next]].stream_id;
        // Keep zapping within the original list, even if the user browsed elsewhere.
        let category = category.clone();
        self.play_live_in(next_id, category);
    }

    /// Switch the browse window to Live TV, Movies or Series, opening it if needed.
    /// Clicking the view that is already shown closes the window.
    pub fn toggle_window(&mut self, kind: ContentKind) {
        let was_open = self.view_open() == Some(kind);
        self.close_views();
        if !was_open {
            match kind {
                ContentKind::Live => self.live_win.open = true,
                ContentKind::Movies => self.movies_win.open = true,
                ContentKind::Series => self.series_win.open = true,
            }
            self.request_categories(kind);
        }
    }

    /// The content view currently shown in the browse window, if any.
    pub fn view_open(&self) -> Option<ContentKind> {
        if self.live_win.open {
            Some(ContentKind::Live)
        } else if self.movies_win.open {
            Some(ContentKind::Movies)
        } else if self.series_win.open {
            Some(ContentKind::Series)
        } else {
            None
        }
    }

    /// Close the browse window (each view keeps its category, search and sort).
    pub fn close_views(&mut self) {
        self.live_win.open = false;
        self.movies_win.open = false;
        self.series_win.open = false;
        self.manage_win.open = false;
    }

    /// Show the sort & filter manager in the browse window (or close it if shown).
    pub fn toggle_manager(&mut self) {
        let was_open = self.manage_win.open;
        // Start on the kind that was being browsed.
        let kind = self.view_open();
        self.close_views();
        if !was_open {
            if let Some(kind) = kind {
                self.manage_win.kind = kind;
            }
            self.manage_win.open = true;
            self.request_categories(self.manage_win.kind);
        }
    }

    /// Lock protected entries again, or ask for the PIN to show them.
    pub fn toggle_lock(&mut self) {
        let Some(s) = &mut self.session else { return };
        if s.unlocked {
            s.unlocked = false;
        } else if s.curation.pin_hash.is_none() {
            s.unlocked = true;
        } else {
            self.unlock_prompt = Some(Default::default());
        }
    }

    /// Check a PIN; unlocks protected entries for this session if it is right.
    pub fn try_unlock(&mut self, pin: &str) -> bool {
        let Some(s) = &mut self.session else {
            return false;
        };
        let ok = s.curation.check_pin(&s.fav_account, pin);
        if ok {
            s.unlocked = true;
        }
        ok
    }

    /// Store the current account's curation and refresh the lists that use it.
    pub fn save_curation(&mut self) {
        let Some(s) = &mut self.session else { return };
        s.curation_rev += 1;
        if let Err(e) = self.curation.set(&s.fav_account, &s.curation) {
            self.set_status(format!("Could not save order and filters: {e:#}"), true);
        }
    }

    /// Play a channel; PgUp/PgDn will zap within `cat_key`'s list.
    fn play_live_in(&mut self, stream_id: i64, cat_key: CatKey) {
        // Remember the channel we're leaving for the "back" button.
        if let Some(NowPlaying {
            what:
                Playing::Live {
                    stream_id: cur,
                    category,
                },
            ..
        }) = &self.now_playing
            && *cur != stream_id
        {
            self.previous_live = Some((*cur, category.clone()));
        }
        let Some(s) = &self.session else { return };
        let name = s
            .live
            .get(&cat_key)
            .and_then(|l| l.ready())
            .and_then(|l| l.iter().find(|x| x.stream_id == stream_id))
            .map(|x| x.name.clone())
            .unwrap_or_else(|| format!("Channel {stream_id}"));
        let url = s.client.live_url(stream_id, s.profile.live_format);
        self.play_url(
            url,
            NowPlaying {
                what: Playing::Live {
                    stream_id,
                    category: cat_key,
                },
                title: name,
            },
        );
        self.request_epg(stream_id);
    }

    /// Stored favorites were updated with fresh server data: re-sync the lists and persist.
    fn favorites_refreshed(&mut self) {
        let Some(s) = &mut self.session else { return };
        s.sync_favorite_lists();
        if let Err(e) = self.favorites.set(&s.fav_account, &s.favorites) {
            eprintln!("ztream: could not save favorites: {e:#}");
        }
    }

    fn toggle_favorite(&mut self, f: impl FnOnce(&mut Favorites) -> bool, name: &str) {
        let Some(s) = &mut self.session else { return };
        let added = f(&mut s.favorites);
        s.sync_favorite_lists();
        let result = self.favorites.set(&s.fav_account, &s.favorites);
        match result {
            Ok(()) if added => self.set_status(format!("★ Added {name} to favorites"), false),
            Ok(()) => self.set_status(format!("Removed {name} from favorites"), false),
            Err(e) => self.set_status(format!("Could not save favorites: {e:#}"), true),
        }
    }

    /// The favorite toggle for what's currently playing, if the item is known.
    pub fn current_favorite_action(&self) -> Option<Action> {
        let s = self.session.as_ref()?;
        let np = self.now_playing.as_ref()?;
        match &np.what {
            Playing::Live { stream_id, .. } => s
                .live
                .values()
                .filter_map(|l| l.ready())
                .flatten()
                .find(|x| x.stream_id == *stream_id)
                .cloned()
                .map(Action::ToggleFavLive),
            Playing::Movie { stream_id } => s
                .vod
                .values()
                .filter_map(|l| l.ready())
                .flatten()
                .find(|x| x.stream_id == *stream_id)
                .cloned()
                .map(Action::ToggleFavMovie),
            Playing::Episode { series_id, .. } => s
                .open_series
                .as_ref()
                .map(|o| &o.series)
                .filter(|x| x.series_id == *series_id)
                .or_else(|| {
                    s.series
                        .values()
                        .filter_map(|l| l.ready())
                        .flatten()
                        .find(|x| x.series_id == *series_id)
                })
                .cloned()
                .map(Action::ToggleFavSeries),
        }
    }

    /// Whether what's currently playing is a favorite.
    pub fn current_is_favorite(&self) -> bool {
        let (Some(s), Some(np)) = (&self.session, &self.now_playing) else {
            return false;
        };
        match &np.what {
            Playing::Live { stream_id, .. } => s.is_fav_live(*stream_id),
            Playing::Movie { stream_id } => s.is_fav_movie(*stream_id),
            Playing::Episode { series_id, .. } => s.is_fav_series(*series_id),
        }
    }

    fn handle_player_events(&mut self) {
        let Some(p) = &mut self.player else { return };
        let events = p.poll();
        let live = matches!(
            self.now_playing,
            Some(NowPlaying {
                what: Playing::Live { .. },
                ..
            })
        );
        for ev in events {
            match ev {
                PlayerEvent::FileLoaded => {
                    self.status = None;
                    self.loaded_at = Some(Instant::now());
                }
                // Live streams drop now and then: reconnect with backoff instead of giving up.
                PlayerEvent::Ended(err) if live && self.current_url.is_some() => {
                    // Attempts only count as "in a row" if the stream didn't play for a while.
                    let played_long = self
                        .loaded_at
                        .is_some_and(|t| t.elapsed() > Duration::from_secs(30));
                    let attempt = match &self.reconnect {
                        Some(r) if !played_long => r.attempt + 1,
                        _ => 1,
                    };
                    self.loaded_at = None;
                    if attempt > MAX_RECONNECTS {
                        self.reconnect = None;
                        let why = err.map(|e| format!(": {e}")).unwrap_or_default();
                        self.set_status(format!("Stream lost{why}. Gave up reconnecting."), true);
                    } else {
                        let delay = Duration::from_secs((1u64 << (attempt - 1).min(3)).min(10));
                        self.reconnect = Some(Reconnect {
                            attempt,
                            at: Instant::now() + delay,
                        });
                        self.set_status(
                            format!(
                                "Stream lost, reconnecting in {}s (attempt {attempt}/{MAX_RECONNECTS})…",
                                delay.as_secs()
                            ),
                            true,
                        );
                    }
                }
                PlayerEvent::Ended(Some(err)) => {
                    self.set_status(format!("Playback failed: {err}"), true)
                }
                PlayerEvent::Ended(None) => {}
            }
        }
    }

    /// Fire a scheduled reconnect once its time has come.
    fn maybe_reconnect(&mut self, ctx: &egui::Context) {
        let Some(r) = &self.reconnect else { return };
        let now = Instant::now();
        if now < r.at {
            ctx.request_repaint_after(r.at - now);
            return;
        }
        let attempt = r.attempt;
        // Keep the Reconnect state (attempt count) until the stream plays again.
        self.reconnect = Some(Reconnect {
            attempt,
            at: now + Duration::from_secs(3600),
        });
        if let (Some(p), Some(url)) = (&mut self.player, &self.current_url) {
            p.load(url);
            self.set_status(
                format!("Reconnecting… (attempt {attempt}/{MAX_RECONNECTS})"),
                false,
            );
        }
    }

    fn handle_shortcuts(&mut self, ctx: &egui::Context) {
        if ctx.egui_wants_keyboard_input() {
            return;
        }
        use egui::Key;
        let pressed = |k: Key| ctx.input(|i| i.key_pressed(k));
        let live = matches!(
            self.now_playing,
            Some(NowPlaying {
                what: Playing::Live { .. },
                ..
            })
        );
        if pressed(Key::Space) {
            self.actions.push(Action::TogglePause);
        }
        if pressed(Key::F) || pressed(Key::F11) {
            self.actions.push(Action::ToggleFullscreen);
        }
        if pressed(Key::Escape) {
            self.actions.push(Action::ExitFullscreen);
        }
        if pressed(Key::M) {
            self.actions.push(Action::ToggleMute);
        }
        if !live {
            if pressed(Key::ArrowLeft) {
                self.actions.push(Action::SeekRelative(-10.0));
            }
            if pressed(Key::ArrowRight) {
                self.actions.push(Action::SeekRelative(10.0));
            }
        }
        if let Some(p) = &self.player {
            let v = p.state.volume;
            if pressed(Key::ArrowUp) {
                self.actions.push(Action::SetVolume(v + 5.0));
            }
            if pressed(Key::ArrowDown) {
                self.actions.push(Action::SetVolume(v - 5.0));
            }
        }
        if pressed(Key::Backspace) {
            self.actions.push(Action::PreviousChannel);
        }
        if pressed(Key::S) {
            self.actions.push(Action::ToggleFavCurrent);
        }
        if pressed(Key::PageUp) {
            self.actions.push(Action::Zap(-1));
        }
        if pressed(Key::PageDown) {
            self.actions.push(Action::Zap(1));
        }
    }

    fn maybe_refresh_epg(&mut self) {
        let Some(s) = &self.session else { return };
        let Some(epg) = &s.epg else { return };
        let stale = epg.fetched_at.elapsed() > Duration::from_secs(60)
            && !matches!(epg.listings, Loadable::Loading)
            && matches!(&self.now_playing, Some(NowPlaying { what: Playing::Live { stream_id, .. }, .. }) if *stream_id == epg.stream_id);
        if stale {
            let id = epg.stream_id;
            self.request_epg(id);
        }
    }
}

impl eframe::App for ZtreamApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.handle_responses();
        self.logos.poll();
        self.handle_player_events();
        self.maybe_reconnect(&ctx);
        self.maybe_refresh_epg();
        self.poll_update();

        if let Some((_, error, at)) = &self.status
            && at.elapsed() > Duration::from_secs(if *error { 12 } else { 6 })
        {
            self.status = None;
        }

        if self.session.is_some() {
            if !self.show_settings {
                self.handle_shortcuts(&ctx);
            }
            self.main_ui(ui);
            self.settings_modal(&ctx);
            self.downloads_window(&ctx);
            self.browse_window(&ctx);
        } else {
            self.start_screen(ui);
        }
        self.restart_modal(&ctx);

        self.apply_actions(&ctx);

        // Keep EPG progress and timers moving even when the video is paused.
        ctx.request_repaint_after(Duration::from_secs(1));
    }

    fn on_exit(&mut self, gl: Option<&eframe::glow::Context>) {
        self.save_config();
        self.downloads.shutdown();
        if let Some(p) = &mut self.player {
            p.shutdown(gl);
        }
    }
}
