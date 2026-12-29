//! What the parts give, as one list in the page's order.

use contract::shortcuts::{More, Place, Row, Section, ShortcutSet};

pub(crate) struct SectionRows {
    pub section: &'static Section,
    pub rows: Vec<&'static Row>,
}

pub(crate) struct Merged {
    /// The page's sections in order; one without a row is not among them.
    pub sections: Vec<SectionRows>,
    pub places: Vec<&'static Place>,
    /// What parts add to rows of another owner.
    pub more: Vec<&'static More>,
    /// The row ids of rows and additions that name a section or a row the build does not have.
    pub left_out: Vec<&'static str>,
}

/// `sets` in the order their parts rank: the frame's first, then by component id.
pub(crate) fn merge(sets: &[ShortcutSet]) -> Merged {
    let rows = || sets.iter().flat_map(|set| set.rows);
    let mut ordered: Vec<&'static Section> = sets.iter().flat_map(|set| set.sections).collect();
    // Stable: two sections of one order keep the order of their parts.
    ordered.sort_by_key(|section| section.order);
    let has_section = |id: &str| ordered.iter().any(|section| section.id == id);
    let has_row = |id: &str| rows().any(|row| row.id == id && has_section(row.section));
    let lost_rows = rows().filter(|row| !has_section(row.section)).map(|row| row.id);
    let lost_more = sets
        .iter()
        .flat_map(|set| set.more)
        .map(|more| match more {
            More::Acts { row, .. } | More::Binds { row, .. } => *row,
        })
        .filter(|row| !has_row(row));
    let left_out = lost_rows.chain(lost_more).collect();
    let sections = ordered
        .iter()
        .map(|&section| SectionRows { section, rows: rows().filter(|row| row.section == section.id).collect() })
        .filter(|section| !section.rows.is_empty())
        .collect();
    let places = sets.iter().flat_map(|set| set.places).collect();
    let more = sets.iter().flat_map(|set| set.more).collect();
    Merged { sections, places, more, left_out }
}
