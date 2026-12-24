//! What the strip handed to paint: in a normal build nothing is kept; with `test-support` every tab and
//! action button of the last draw records its look and, once painted, its rectangle, and `strip` reads them back.

use gpui_kit::assets::IconName;
use gpui_kit::*;
use layout::{ItemId, PanelId};

/// A rectangle the draw records.
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
pub(super) enum Part {
    Panel(PanelId),
    Tab(ItemId),
    Label(ItemId),
    Description(ItemId),
    Lock(ItemId),
    Slot(ItemId),
    Glyph(ItemId),
    Action(PanelId, &'static str),
}

/// What the close slot holds.
#[derive(Clone, Copy, PartialEq)]
pub(super) enum Glyph {
    Empty,
    Dot,
    Close,
}

#[cfg(not(feature = "test-support"))]
mod off {
    use super::*;
    use contract::TabLook;

    #[derive(Clone, Default)]
    pub(in super::super) struct Drawn;

    impl Drawn {
        pub(in super::super) fn begin(&self, _: PanelId) {}
        pub(in super::super) fn tab(&self, _: ItemId, _: &TabLook, _: Glyph, _: &str) {}
        pub(in super::super) fn tooltip(&self, _: ItemId, _: &(String, Option<String>), _: Option<&str>) {}
        pub(in super::super) fn action(&self, _: PanelId, _: &'static str, _: IconName, _: bool, _: &str) {}
        pub(in super::super) fn probe(&self, _: Part) -> impl IntoElement + use<> {
            Empty
        }
        pub(in super::super) fn probe_box(&self, _: Part, _: Pixels, _: Pixels) -> impl IntoElement + use<> {
            Empty
        }
        pub(in super::super) fn probe_text(&self, _: Part, _: &str) -> impl IntoElement + use<> {
            Empty
        }
    }
}
#[cfg(not(feature = "test-support"))]
pub(super) use off::Drawn;

#[cfg(feature = "test-support")]
mod on {
    use std::cell::RefCell;
    use std::collections::HashMap;
    use std::rc::Rc;

    use contract::TabLook;

    use super::super::queries::{DrawnAction, DrawnRect, DrawnSlot, DrawnStrip, DrawnTab, DrawnText};
    use super::*;

    struct TabNote {
        look: TabLook,
        tooltip: Option<(String, Option<String>)>,
        tooltip_hint: Option<String>,
        glyph: Glyph,
        close_tooltip: String,
    }

    struct ActionNote {
        icon: IconName,
        disabled: bool,
        tooltip: String,
    }

    #[derive(Default)]
    struct Notes {
        bounds: HashMap<Part, Bounds<Pixels>>,
        cut: HashMap<Part, bool>,
        /// The painted text's style: italic, struck through.
        styles: HashMap<Part, (bool, bool)>,
        tabs: HashMap<ItemId, TabNote>,
        actions: HashMap<(PanelId, &'static str), ActionNote>,
    }

    #[derive(Clone, Default)]
    pub(in super::super) struct Drawn(Rc<RefCell<Notes>>);

    fn rect(bounds: Bounds<Pixels>) -> DrawnRect {
        DrawnRect {
            x: f32::from(bounds.origin.x),
            y: f32::from(bounds.origin.y),
            w: f32::from(bounds.size.width),
            h: f32::from(bounds.size.height),
        }
    }

    impl Drawn {
        /// A new draw of the panel's strip: what the last one recorded is stale.
        pub(in super::super) fn begin(&self, panel: PanelId) {
            let mut notes = self.0.borrow_mut();
            notes.actions.retain(|(of, _), _| *of != panel);
            notes.bounds.retain(|part, _| !matches!(part, Part::Action(of, _) if *of == panel));
        }

        pub(in super::super) fn tab(&self, item: ItemId, look: &TabLook, glyph: Glyph, close: &str) {
            let note = TabNote {
                look: look.clone(),
                tooltip: None,
                tooltip_hint: None,
                glyph,
                close_tooltip: close.to_string(),
            };
            let mut notes = self.0.borrow_mut();
            for part in [Part::Tab, Part::Label, Part::Description, Part::Lock, Part::Slot, Part::Glyph] {
                notes.bounds.remove(&part(item));
                notes.cut.remove(&part(item));
                notes.styles.remove(&part(item));
            }
            notes.tabs.insert(item, note);
        }

        pub(in super::super) fn action(
            &self,
            panel: PanelId,
            id: &'static str,
            icon: IconName,
            disabled: bool,
            tip: &str,
        ) {
            let note = ActionNote { icon, disabled, tooltip: tip.to_string() };
            self.0.borrow_mut().actions.insert((panel, id), note);
        }

        /// The tab draws this tooltip over its label.
        pub(in super::super) fn tooltip(&self, item: ItemId, tooltip: &(String, Option<String>), hint: Option<&str>) {
            if let Some(note) = self.0.borrow_mut().tabs.get_mut(&item) {
                note.tooltip = Some(tooltip.clone());
                note.tooltip_hint = hint.map(str::to_string);
            }
        }

        /// An invisible child that records where its parent was painted.
        pub(in super::super) fn probe(&self, part: Part) -> impl IntoElement + use<> {
            let notes = self.0.clone();
            canvas(move |bounds, _, _| _ = notes.borrow_mut().bounds.insert(part, bounds), |_, _, _, _| {})
                .absolute()
                .top_0()
                .left_0()
                .size_full()
        }

        /// A probe for a parent with borders: they lie outside the probe's box, so the recorded box grows by them.
        pub(in super::super) fn probe_box(
            &self,
            part: Part,
            right: Pixels,
            bottom: Pixels,
        ) -> impl IntoElement + use<> {
            let notes = self.0.clone();
            canvas(
                move |mut bounds, _, _| {
                    bounds.size.width += right;
                    bounds.size.height += bottom;
                    notes.borrow_mut().bounds.insert(part, bounds);
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        }

        /// The same, and whether `text` in the parent's text style is wider than the parent (cut with an ellipsis).
        pub(in super::super) fn probe_text(&self, part: Part, text: &str) -> impl IntoElement + use<> {
            let notes = self.0.clone();
            let text = SharedString::from(text.to_string());
            canvas(
                move |bounds, window, _| {
                    let style = window.text_style();
                    let size = style.font_size.to_pixels(window.rem_size());
                    let run = style.to_run(text.len());
                    let wide = window.text_system().shape_line(text.clone(), size, &[run], None).width;
                    let mut notes = notes.borrow_mut();
                    notes.bounds.insert(part, bounds);
                    notes.cut.insert(part, wide > bounds.size.width + px(0.5));
                    notes.styles.insert(part, (style.font_style == FontStyle::Italic, style.strikethrough.is_some()));
                },
                |_, _, _, _| {},
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full()
        }

        /// The strip of the panel as the last draw left it; `None` before its first paint.
        pub(in super::super) fn strip(
            &self,
            panel: PanelId,
            items: &[ItemId],
            actions: &[&'static str],
        ) -> Option<DrawnStrip> {
            let notes = self.0.borrow();
            let at = |part: Part| notes.bounds.get(&part).copied();
            let text = |part: Part, text: &str| {
                Some(DrawnText { text: text.to_string(), rect: rect(at(part)?), cut: notes.cut.get(&part).copied()? })
            };
            let tabs = items
                .iter()
                .map(|item| {
                    let note = notes.tabs.get(item)?;
                    let look = &note.look;
                    let style = notes.styles.get(&Part::Label(*item)).copied()?;
                    let slot = match (note.glyph, at(Part::Glyph(*item))) {
                        (Glyph::Dot, Some(bounds)) => DrawnSlot::Dot(rect(bounds)),
                        (Glyph::Close, Some(bounds)) => DrawnSlot::Close(rect(bounds)),
                        _ => DrawnSlot::Empty,
                    };
                    Some(DrawnTab {
                        item: item.0,
                        rect: rect(at(Part::Tab(*item))?),
                        label: text(Part::Label(*item), &look.label)?,
                        description: look.description.as_ref().and_then(|d| text(Part::Description(*item), d)),
                        lock: at(Part::Lock(*item)).map(rect),
                        slot,
                        slot_rect: rect(at(Part::Slot(*item))?),
                        italic: style.0,
                        strike: style.1,
                        lead: look.lead.clone(),
                        tooltip: note.tooltip.clone().unwrap_or_default(),
                        tooltip_hint: note.tooltip_hint.clone(),
                        close_tooltip: note.close_tooltip.clone(),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            let actions = actions
                .iter()
                .map(|id| {
                    let note = notes.actions.get(&(panel, *id))?;
                    Some(DrawnAction {
                        id,
                        rect: rect(at(Part::Action(panel, id))?),
                        icon: note.icon,
                        disabled: note.disabled,
                        tooltip: note.tooltip.clone(),
                    })
                })
                .collect::<Option<Vec<_>>>()?;
            Some(DrawnStrip { panel_rect: rect(at(Part::Panel(panel))?), tabs, actions })
        }
    }
}
#[cfg(feature = "test-support")]
pub(super) use on::Drawn;
