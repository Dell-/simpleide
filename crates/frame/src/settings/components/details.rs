//! What an open row says under its line: why the part cannot run, what it adds, what it needs and who needs it.

use component_set::RowState;
use gpui_kit::*;

use crate::registry::PartRow;

/// Lines under a heading; the reason and the fix of a part that cannot run have none.
pub(super) struct Block {
    pub(super) heading: Option<&'static str>,
    pub(super) lines: Vec<String>,
}

pub(super) fn blocks(row: &PartRow) -> Vec<Block> {
    let mut blocks = Vec::new();
    if let RowState::CannotRun(cannot) = &row.state {
        blocks.push(Block { heading: None, lines: vec![cannot.reason.clone(), cannot.fix.clone()] });
    }
    let adds = row.adds.iter().map(|added| match added.idle_host {
        Some(host) => format!("{} (idle: {host} is off)", added.what),
        None => added.what.to_owned(),
    });
    let named = |names: &[&str]| names.iter().map(|name| (*name).to_owned()).collect();
    let listed = [("Adds", adds.collect()), ("Needs", named(&row.needs)), ("Needed by", named(&row.needed_by))];
    for (heading, lines) in listed {
        let lines: Vec<String> = lines;
        if !lines.is_empty() {
            blocks.push(Block { heading: Some(heading), lines });
        }
    }
    blocks
}

pub(super) fn draw(row: &PartRow) -> Div {
    let block = |block: Block| {
        let lines = div().children(block.lines.into_iter().map(|line| div().child(line)));
        let Some(heading) = block.heading else { return lines };
        let heading = div().w(px(78.)).flex_none().text_color(rgb(theme::FG_MUTED)).child(heading);
        div().flex().items_start().gap(px(10.)).child(heading).child(lines.flex_1().min_w_0())
    };
    div().flex().flex_col().gap(px(4.)).pt(px(6.)).children(blocks(row).into_iter().map(block))
}
