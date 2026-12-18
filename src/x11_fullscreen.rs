use anyhow::Result;
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use x11rb::connection::Connection;
use x11rb::protocol::Event;
use x11rb::protocol::xproto::{
    Atom, AtomEnum, ChangeWindowAttributesAux, ClientMessageEvent, ConnectionExt, EventMask, Window,
};
use x11rb::rust_connection::RustConnection;

pub struct X11Fullscreen {
    connection: RustConnection,
    window: Window,
    root: Window,
    wm_state: Atom,
    fullscreen: Atom,
    refresh_pending: bool,
}

impl X11Fullscreen {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Result<Option<Self>> {
        let window = match cc.window_handle()?.as_raw() {
            RawWindowHandle::Xlib(handle) => handle.window.try_into()?,
            RawWindowHandle::Xcb(handle) => handle.window.get(),
            _ => return Ok(None),
        };
        let (connection, _) = x11rb::connect(None)?;
        let root = connection.get_geometry(window)?.reply()?.root;
        let wm_state = connection
            .intern_atom(false, b"_NET_WM_STATE")?
            .reply()?
            .atom;
        let fullscreen = connection
            .intern_atom(false, b"_NET_WM_STATE_FULLSCREEN")?
            .reply()?
            .atom;
        connection
            .change_window_attributes(
                window,
                &ChangeWindowAttributesAux::new().event_mask(EventMask::PROPERTY_CHANGE),
            )?
            .check()?;
        Ok(Some(Self {
            connection,
            window,
            root,
            wm_state,
            fullscreen,
            refresh_pending: true,
        }))
    }

    pub fn poll(&mut self) -> Result<Option<bool>> {
        while let Some(event) = self.connection.poll_for_event()? {
            if matches!(event, Event::PropertyNotify(event) if event.atom == self.wm_state) {
                self.refresh_pending = true;
            }
        }
        if !std::mem::take(&mut self.refresh_pending) {
            return Ok(None);
        }

        let state = self
            .connection
            .get_property(
                false,
                self.window,
                self.wm_state,
                AtomEnum::ATOM,
                0,
                u32::MAX,
            )?
            .reply()?;
        Ok(Some(state.value32().is_some_and(|mut atoms| {
            atoms.any(|atom| atom == self.fullscreen)
        })))
    }

    pub fn request(&self, fullscreen: bool) -> Result<()> {
        // Ask the window manager to add or remove only the fullscreen state.
        // Winit caches fullscreen on X11 and can skip an exit for a window made fullscreen externally.
        let event = ClientMessageEvent::new(
            32,
            self.window,
            self.wm_state,
            [u32::from(fullscreen), self.fullscreen, 0, 1, 0],
        );
        self.connection
            .send_event(
                false,
                self.root,
                EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY,
                event,
            )?
            .check()?;
        Ok(())
    }
}
