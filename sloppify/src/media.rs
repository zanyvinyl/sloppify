use crate::app::Msg;
use eframe::egui;
use souvlaki::{MediaControls, PlatformConfig};
use std::sync::mpsc::Sender;

pub fn init(tx: Sender<Msg>, ctx: egui::Context, name: &str, hwnd: Option<*mut std::ffi::c_void>) -> Option<MediaControls> {
    let cfg = PlatformConfig {
        dbus_name: "sloppify",
        display_name: name,
        hwnd,
    };
    let mut c = MediaControls::new(cfg).ok()?;
    c.attach(move |e| {
        let _ = tx.send(Msg::Media(e));
        ctx.request_repaint();
    })
    .ok()?;
    Some(c)
}
