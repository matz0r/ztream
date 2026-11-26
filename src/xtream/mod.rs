pub mod client;
pub mod de;
pub mod models;

use std::future::Future;
use std::sync::mpsc::{Receiver, Sender, channel};

use eframe::egui;

pub use client::{LiveFormat, XtreamClient};
pub use models::*;

pub type ApiResult<T> = Result<T, String>;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum ContentKind {
    Live,
    Movies,
    Series,
}

/// Results of background requests, delivered to the UI thread.
pub enum Response {
    Auth(ApiResult<AuthResponse>),
    Categories(ContentKind, ApiResult<Vec<Category>>),
    Live(Option<String>, ApiResult<Vec<LiveStream>>),
    Vod(Option<String>, ApiResult<Vec<VodStream>>),
    Series(Option<String>, ApiResult<Vec<Series>>),
    VodInfo(i64, ApiResult<VodInfo>),
    SeriesInfo(i64, ApiResult<SeriesInfo>),
    Epg(i64, ApiResult<Vec<EpgListing>>),
}

pub fn err_string(e: anyhow::Error) -> String {
    format!("{e:#}")
}

/// Runs HTTP requests on a tokio runtime and hands results back over a channel.
pub struct Backend {
    rt: tokio::runtime::Runtime,
    tx: Sender<Response>,
    rx: Receiver<Response>,
    ctx: egui::Context,
}

impl Backend {
    pub fn new(ctx: egui::Context) -> anyhow::Result<Self> {
        let rt = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .thread_name("ztream-net")
            .build()?;
        let (tx, rx) = channel();
        Ok(Self { rt, tx, rx, ctx })
    }

    pub fn spawn<F>(&self, fut: F)
    where
        F: Future<Output = Response> + Send + 'static,
    {
        let tx = self.tx.clone();
        let ctx = self.ctx.clone();
        self.rt.spawn(async move {
            let resp = fut.await;
            let _ = tx.send(resp);
            ctx.request_repaint();
        });
    }

    pub fn handle(&self) -> tokio::runtime::Handle {
        self.rt.handle().clone()
    }

    pub fn try_recv(&self) -> Option<Response> {
        self.rx.try_recv().ok()
    }
}
