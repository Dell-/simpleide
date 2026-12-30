//! The contrast of the palette: 4.5 for text and 3 for the marks that carry a meaning.

use gpui_kit::{Rgba, TestAppContext, rgb};

fn light(colour: Rgba) -> f32 {
    let part = |value: f32| if value <= 0.04045 { value / 12.92 } else { ((value + 0.055) / 1.055).powf(2.4) };
    0.2126 * part(colour.r) + 0.7152 * part(colour.g) + 0.0722 * part(colour.b)
}

fn ratio(a: Rgba, b: Rgba) -> f32 {
    let (a, b) = (light(a), light(b));
    (a.max(b) + 0.05) / (a.min(b) + 0.05)
}

// Breaks: a new colour that cannot be read, or a mark that cannot be seen, on what it is drawn on.
#[test]
fn texts_and_marks_stand_out_from_their_background() {
    let texts: &[(&str, u32, &[u32])] = &[
        ("a primary button", theme::FG_STRONG, &[theme::PRIMARY_BUTTON, theme::PRIMARY_BUTTON_HOVER]),
        ("the badge of a question", theme::BADGE_FG, &[theme::BADGE_BG]),
        ("text", theme::FG, &[theme::BG_MAIN, theme::BG_CHROME, theme::WIDGET_BG, theme::LIST_ACTIVE]),
        ("muted text", theme::FG_MUTED, &[theme::BG_MAIN, theme::BG_CHROME, theme::BG_WINDOW_BAR, theme::WIDGET_BG]),
        ("a line number", theme::LINE_NUMBER, &[theme::BG_MAIN]),
        ("a link", theme::LINK, &[theme::BG_MAIN, theme::BG_CHROME, theme::LIST_ACTIVE]),
    ];
    let states = [
        ("added", theme::GIT_ADDED),
        ("renamed", theme::GIT_RENAMED),
        ("untracked", theme::GIT_UNTRACKED),
        ("ignored", theme::GIT_IGNORED),
        ("conflicted", theme::GIT_CONFLICTED),
        ("deleted", theme::ERROR),
    ];
    let marks: &[(&str, u32, &[u32])] = &[
        ("the active panel's tab and the focus", theme::ACCENT, &[theme::BG_CHROME, theme::LIST_ACTIVE, theme::BG_MAIN]),
        ("the temporary tab", theme::ICON_INACTIVE, &[theme::BG_CHROME, theme::LIST_ACTIVE, theme::LIST_HOVER]),
    ];
    let mut low = Vec::new();
    let mut check = |name: &str, colour: Rgba, under: &[u32], least: f32| {
        for back in under {
            let found = ratio(colour, rgb(*back));
            if found < least {
                low.push(format!("{name} on {back:06x}: {found:.2}"));
            }
        }
    };
    for (name, colour, under) in texts {
        check(name, rgb(*colour), under, 4.5);
    }
    for (name, colour) in states {
        check(name, rgb(colour), &[theme::BG_CHROME, theme::LIST_HOVER, theme::LIST_ACTIVE, theme::LIST_INACTIVE], 4.5);
    }
    for class in ["keyword", "constant", "function", "type", "string", "string.escape", "number", "comment", "deleted"] {
        let colour = theme::syntax_style(class).color.expect("a colour of its own");
        check(class, colour.into(), &[theme::BG_MAIN, theme::CODE_BLOCK], 4.5);
    }
    for (name, colour, under) in marks {
        check(name, rgb(*colour), under, 3.);
    }
    assert!(low.is_empty(), "{low:#?}");
}

// Breaks: a switch whose thumb is lost in its track, off or on.
#[gpui_kit::test]
fn the_thumb_of_a_switch_stands_out_from_its_track(cx: &mut TestAppContext) {
    cx.update(theme::init);
    let [thumb, off, on] = cx.update(|cx| {
        let colors = gpui_kit::component::Theme::global(cx).colors;
        [colors.switch_thumb, colors.switch, colors.primary].map(Rgba::from)
    });
    for track in [off, on] {
        assert!(ratio(thumb, track) >= 3., "{thumb:?} on {track:?}: {:.2}", ratio(thumb, track));
    }
}
