//! The error toast of the tree's acts.

use contract::{Notice, Tone};
use gpui_kit::App;

pub(crate) fn post_error(ports: &contract::Ports, title: String, detail: String, cx: &mut App) {
    let notice =
        Notice { title, detail, path: None, detail_path: None, tone: Tone::Error, actions: Vec::new() };
    ports.notices.post(notice, cx);
}
