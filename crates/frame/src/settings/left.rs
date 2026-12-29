//! The left list: the search field, the pages and under the chosen one its groups.

use contract::settings::PageGroup;
use gpui_kit::assets::IconName as Lucide;
use gpui_kit::component::input::Input;
use gpui_kit::component::{Icon, v_flex};
use gpui_kit::prelude::FluentBuilder as _;
use gpui_kit::*;

use super::host::Settings;
use super::controls::{consume_key, unmodified};

#[derive(Clone, Copy, PartialEq)]
enum Goal {
    Page(usize),
    /// Of the chosen page.
    Group(usize),
}

struct Item {
    goal: Goal,
    id: SharedString,
    name: SharedString,
    icons: Option<[Option<Lucide>; 2]>,
}

/// While a search is on, the pages without a match are left out, but for the one that says that nothing is found.
fn items(settings: &Settings, cx: &App) -> Vec<Item> {
    let mut items = Vec::new();
    for (at, page) in settings.pages.iter().enumerate() {
        let chosen = settings.is_chosen(at);
        if !chosen && !page.page.matches(cx) {
            continue;
        }
        let groups = page.page.groups(cx);
        let fold = if chosen { Lucide::ChevronDown } else { Lucide::ChevronRight };
        items.push(Item {
            goal: Goal::Page(at),
            id: format!("settings-nav-page-{}", page.id).into(),
            name: page.title.into(),
            icons: Some([(!groups.is_empty() || page.id == "shortcuts").then_some(fold), Some(page.icon)]),
        });
        if chosen {
            items.extend(groups.into_iter().enumerate().map(|(at, PageGroup { id, name })| Item {
                goal: Goal::Group(at),
                id: format!("settings-nav-{id}").into(),
                name,
                icons: None,
            }));
        }
    }
    items
}

/// The chosen entry's place among `items`.
fn place(settings: &Settings, items: &[Item], cx: &App) -> usize {
    let page = settings.chosen_page().page.clone();
    let group = page.group_in_sight(cx).map(Goal::Group);
    let is_chosen = |goal: Goal| match (goal, group) {
        (goal, Some(group)) => goal == group,
        (Goal::Page(at), None) => settings.is_chosen(at),
        (Goal::Group(_), None) => false,
    };
    items.iter().position(|item| is_chosen(item.goal)).unwrap_or_default()
}

fn go(settings: &Entity<Settings>, goal: Goal, window: &mut Window, cx: &mut App) {
    settings.update(cx, |settings, cx| match goal {
        Goal::Page(at) => settings.choose(at, window, cx),
        Goal::Group(at) => {
            settings.chosen_page().page.go_to(Some(at), cx);
            cx.notify();
        }
    });
}

fn nav_key(settings: &Entity<Settings>, event: &KeyDownEvent, window: &mut Window, cx: &mut App) {
    let (at, goals) = {
        let settings = settings.read(cx);
        let items = items(settings, cx);
        (place(settings, &items, cx), items.iter().map(|item| item.goal).collect::<Vec<_>>())
    };
    let next = match unmodified(event) {
        Some("up") => at.saturating_sub(1),
        Some("down") => (at + 1).min(goals.len().saturating_sub(1)),
        _ => return,
    };
    consume_key(window, cx);
    if let Some(goal) = goals.get(next) {
        go(settings, *goal, window, cx);
    }
    // Another page brings its groups and takes the other's away.
    let settings = settings.read(cx);
    settings.nav_scroll.scroll_to_item(place(settings, &items(settings, cx), cx));
}

fn entry(item: &Item, chosen: bool, narrow: bool) -> Stateful<Div> {
    // A page's title fills a narrow list.
    let (side, gap) = if narrow { (12., 4.) } else { (14., 6.) };
    let entry = div()
        .id(item.id.clone())
        .role(Role::ListItem)
        .aria_selected(chosen)
        .h(px(28.))
        .flex()
        .flex_none()
        .items_center()
        .gap(px(gap))
        .px(px(8.))
        .rounded(px(5.))
        .when(chosen, |entry| entry.bg(rgb(theme::LIST_ACTIVE)).text_color(rgb(0xffffff)))
        .when(!chosen, |entry| entry.hover(|style| style.bg(rgb(theme::LIST_HOVER))));
    let entry = match item.icons {
        None => entry.pl(px(36.)),
        Some(icons) => entry.children(icons.map(|icon| match icon {
            Some(icon) => Icon::new(icon).size(px(side)).flex_none().into_any_element(),
            None => div().size(px(side)).flex_none().into_any_element(),
        })),
    };
    entry.child(item.name.clone())
}

pub(super) fn left_list(settings: &Entity<Settings>, narrow: bool, window: &mut Window, cx: &App) -> impl IntoElement {
    let this = settings.read(cx);
    let items = items(this, cx);
    let chosen = place(this, &items, cx);
    let outlined = theme::focus_visible(&this.nav_focus, window, cx).then_some(chosen);
    let entries = items.iter().enumerate().map(|(at, item)| {
        let (goal, clicked) = (item.goal, settings.clone());
        let entry = entry(item, at == chosen, narrow).on_click(move |_, window, cx| go(&clicked, goal, window, cx));
        div()
            .relative()
            .child(entry.test_support())
            .when(outlined == Some(at), |entry| entry.child(theme::focus_outline("settings-nav-focus")))
    });
    let pressed = settings.clone();
    let nav = div()
        .id("settings-nav")
        .track_focus(&this.nav_focus)
        .flex_1()
        .min_h_0()
        .overflow_y_scroll()
        .track_scroll(&this.nav_scroll)
        .on_key_down(move |event, window, cx| nav_key(&pressed, event, window, cx))
        .children(entries);
    let glass = Icon::new(Lucide::Search).size(px(16.)).text_color(rgb(theme::FG_MUTED));
    let search =
        div().id("settings-search").flex_none().child(Input::new(&this.search).h(px(28.)).prefix(glass)).test_support();
    v_flex()
        .id("settings-left")
        .test_support()
        .w(px(if narrow { 180. } else { 220. }))
        .flex_none()
        .min_h_0()
        .px(px(8.))
        .py(px(10.))
        .gap(px(10.))
        .bg(rgb(theme::BG_CHROME))
        .border_r_1()
        .border_color(rgb(theme::BORDER))
        .child(search)
        .child(nav)
}
