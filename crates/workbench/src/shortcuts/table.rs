use std::collections::{BTreeMap, HashMap};

use super::{
    Changes, Clash, Edit, Fault, InForce, Key, Kind, Layout, Level, Levels, LineFault, Lines, Place, PlaceRule,
    Refusal, Row, System,
};

pub(super) const MAX_KEYS: usize = 8;

#[derive(Clone)]
pub struct Table {
    system: System,
    places: Vec<PlaceRule>,
    entries: Vec<Entry>,
}

#[derive(Clone)]
struct Entry {
    row: Row,
    /// `row.keys` as keys, less those a fault took.
    keys: Vec<Key>,
}

impl Entry {
    fn value<'a>(&'a self, levels: &'a Levels, seen: Level) -> (&'a [Key], Level) {
        if self.row.kind == Kind::Changeable {
            for (level, changes) in [(Level::Project, &levels.project), (Level::Global, &levels.global)] {
                if level <= seen
                    && let Some(keys) = changes.get(self.row.id)
                {
                    return (keys, level);
                }
            }
        }
        (&self.keys, Level::Default)
    }
}

fn same_place(a: Place, b: Place) -> bool {
    a == b || a == Place::Anywhere || b == Place::Anywhere
}

impl Table {
    pub fn new(system: System, places: Vec<PlaceRule>, rows: Vec<Row>) -> (Table, Vec<Fault>) {
        let mut table = Table { system, places, entries: Vec::new() };
        let mut faults = Vec::new();
        for row in rows {
            if table.entry(row.id).is_some() {
                faults.push(Fault::TwoRows { row: row.id });
                continue;
            }
            if let Place::In(id) = row.place
                && !table.places.iter().any(|place| place.id == id)
            {
                faults.push(Fault::NoPlace { row: row.id });
                continue;
            }
            let mut keys = Vec::new();
            if row.kind != Kind::Changeable {
                for &text in &row.keys {
                    match Key::parse(text) {
                        Some(key) => keys.push(key),
                        None => faults.push(Fault::BadKey { row: row.id, key: text }),
                    }
                }
            }
            table.entries.push(Entry { row, keys });
        }
        // Defaults are checked once every fixed row is in: one given later owns its key too.
        for index in 0..table.entries.len() {
            let row = &table.entries[index].row;
            if row.kind != Kind::Changeable {
                continue;
            }
            let mut keys = Vec::new();
            for &text in &row.keys {
                match table.check(row.id, text) {
                    Ok(key) => match table.holder(row.place, &key, &[Kind::Changeable]) {
                        Some(other) => faults.push(Fault::SameKey { row: row.id, other }),
                        None => keys.push(key),
                    },
                    Err(Refusal::Fixed { row: other }) => faults.push(Fault::SameKey { row: row.id, other }),
                    Err(Refusal::NotAKey | Refusal::Alone) => faults.push(Fault::BadKey { row: row.id, key: text }),
                }
            }
            table.entries[index].keys = keys;
        }
        (table, faults)
    }

    pub(super) fn system(&self) -> System {
        self.system
    }

    /// A row the table does not have takes no key.
    pub fn check(&self, row: &str, key: &str) -> Result<Key, Refusal> {
        let key = Key::parse(key).ok_or(Refusal::NotAKey)?;
        let entry = self.entry(row).ok_or(Refusal::NotAKey)?;
        let place = entry.row.place;
        let text = key.as_str();
        if !["ctrl-", "alt-", "cmd-"].iter().any(|modifier| text.starts_with(modifier)) {
            let (shift, name) = match text.strip_prefix("shift-") {
                Some(name) => (true, name),
                None => (false, text),
            };
            // `f` alone is the letter; a longer name that starts with it is a function key.
            let function_key = name.len() > 1 && name.starts_with('f');
            let bare_delete = self.places.iter().any(|rule| Place::In(rule.id) == place && rule.bare_delete);
            let editing_key = matches!(name, "insert" | "delete" | "backspace") && (shift || bare_delete);
            if !function_key && !editing_key {
                return Err(Refusal::Alone);
            }
        }
        match self.holder(place, &key, &[Kind::Bound, Kind::Handler]) {
            Some(row) => Err(Refusal::Fixed { row }),
            None => Ok(key),
        }
    }

    /// The changes that the lines of the table's system hold. `Err`: every refused line, in the file's order; the level
    /// is not used.
    pub fn read(&self, lines: &Lines) -> Result<Changes, Vec<LineFault>> {
        let own: Vec<(&str, &Row, &[u8])> = lines
            .0
            .iter()
            .filter_map(|(line, value)| {
                let row = line.strip_prefix(self.system.prefix())?.strip_prefix('.')?;
                let row = &self.entry(row)?.row;
                (row.kind == Kind::Changeable).then_some((line.as_str(), row, value.as_slice()))
            })
            .collect();
        let mut named: HashMap<&str, usize> = HashMap::new();
        for (line, ..) in &own {
            *named.entry(line).or_default() += 1;
        }
        let mut changes = BTreeMap::new();
        let mut faults = Vec::new();
        for (line, row, value) in own {
            if named[line] > 1 {
                faults.push(LineFault::Twice { line: line.to_string() });
                continue;
            }
            match self.line_keys(row.id, line, value) {
                Ok(keys) => _ = changes.insert(row.id.to_string(), keys),
                Err(fault) => faults.push(fault),
            }
        }
        if faults.is_empty() { Ok(Changes(changes)) } else { Err(faults) }
    }

    fn line_keys(&self, row: &str, line: &str, value: &[u8]) -> Result<Vec<Key>, LineFault> {
        let refused = |refusal| LineFault::Refused { line: line.to_string(), refusal };
        let text = std::str::from_utf8(value).map_err(|_| refused(Refusal::NotAKey))?;
        let mut keys = Vec::new();
        if text.is_empty() {
            return Ok(keys);
        }
        // A comma alone does not separate: `ctrl-,` is a key.
        for item in text.split(", ") {
            let key = self.check(row, item).map_err(refused)?;
            if !keys.contains(&key) {
                keys.push(key);
            }
            if keys.len() > MAX_KEYS {
                return Err(LineFault::TooMany { line: line.to_string() });
            }
        }
        Ok(keys)
    }

    /// The row's keys and the level they come from, with the levels above `seen` left out.
    pub fn keys(&self, row: &str, levels: &Levels, seen: Level) -> (Vec<Key>, Level) {
        let Some((index, entry)) = self.entries.iter().enumerate().find(|(_, entry)| entry.row.id == row) else {
            return (Vec::new(), Level::Default);
        };
        let (own, level) = entry.value(levels, seen);
        let taken = |key| self.winners(index, level, key, levels, seen).next().is_some();
        (own.iter().filter(|key| !taken(key)).cloned().collect(), level)
    }

    /// The rows that have `key` over the row at `index`, were its keys from `level`.
    fn winners<'a>(
        &'a self,
        index: usize,
        level: Level,
        key: &'a Key,
        levels: &'a Levels,
        seen: Level,
    ) -> impl Iterator<Item = &'a Entry> {
        let place = self.entries[index].row.place;
        let wins = move |(at, other): &(usize, &'a Entry)| {
            let (keys, from) = other.value(levels, seen);
            // Defaults are left out: two fixed rows may show one key.
            let higher = from > level || (from == level && level > Level::Default && *at < index);
            *at != index && higher && same_place(other.row.place, place) && keys.contains(key)
        };
        self.entries.iter().enumerate().filter(wins).map(|(_, other)| other)
    }

    /// What giving `key` to `row` meets, the rows of the same place first; the levels above `seen` are left out.
    pub fn clashes(&self, row: &str, key: &Key, levels: &Levels, seen: Level) -> Vec<Clash> {
        let Some(entry) = self.entry(row) else {
            return Vec::new();
        };
        let place = entry.row.place;
        let kept = |rule: &PlaceRule| rule.keeps.and_then(|keeps| keeps(key.as_str()));
        let kept_in = |at: Place| self.places.iter().any(|rule| Place::In(rule.id) == at && kept(rule).is_some());
        let holders = self
            .entries
            .iter()
            .filter(|other| other.row.id != row && self.keys(other.row.id, levels, seen).0.contains(key));
        let mut clashes: Vec<Clash> = holders
            .filter_map(|other| {
                let (there, id) = (other.row.place, other.row.id);
                if other.row.kind == Kind::Program {
                    let lost = there == place || (place == Place::Window && !kept_in(there));
                    return lost.then_some(Clash::FromProgram { row: id });
                }
                match (place, there) {
                    _ if place == there => (other.row.kind == Kind::Changeable).then_some(Clash::SamePlace { row: id }),
                    (Place::Window, Place::In(_)) => Some(Clash::InnerWins { row: id }),
                    (Place::In(_), Place::Window) => (!kept_in(place)).then_some(Clash::WinsOver { row: id }),
                    _ => None,
                }
            })
            .collect();
        clashes.sort_by_key(|clash| !matches!(clash, Clash::SamePlace { .. }));
        // The row that loses the key already has it over the window's row, so nothing stops working there.
        if matches!(clashes.first(), Some(Clash::SamePlace { .. })) {
            clashes.retain(|clash| !matches!(clash, Clash::WinsOver { .. }));
        }
        if place == Place::Window {
            clashes.extend(self.places.iter().filter_map(|rule| {
                let note = kept(rule)?;
                // A row of that place on the key wins over what the place keeps.
                let bound = self.entries.iter().any(|other| {
                    other.row.place == Place::In(rule.id)
                        && matches!(other.row.kind, Kind::Changeable | Kind::Bound)
                        && self.keys(other.row.id, levels, seen).0.contains(key)
                });
                (!bound).then_some(Clash::Kept { place: rule.id, note })
            }));
        }
        clashes
    }

    /// What saving `keys` at `at` changes: the row, and the rows of the same place that lose a key by it.
    pub fn edits(&self, row: &str, keys: Vec<Key>, levels: &Levels, at: Level) -> Vec<Edit> {
        let Some((edited, entry)) = self.entries.iter().enumerate().find(|(_, entry)| entry.row.id == row) else {
            return Vec::new();
        };
        let below = if at == Level::Project { Level::Global } else { Level::Default };
        let edit = |entry: &Entry, keys: Option<Vec<Key>>, moved: Vec<Key>| Edit {
            row: entry.row.id.to_string(),
            keys,
            moved,
        };
        // By what a level holds, not by what is in force: a row that goes without the key now could get it back.
        let losers: Vec<Edit> = self
            .entries
            .iter()
            .enumerate()
            .filter(|(index, other)| {
                *index != edited && other.row.kind == Kind::Changeable && same_place(other.row.place, entry.row.place)
            })
            .filter_map(|(index, other)| {
                let (held, from) = other.value(levels, at);
                if !held.iter().any(|key| keys.contains(key)) {
                    return None;
                }
                // A line at a higher level than the keys came from would take a key that the row goes without now.
                let mut left = if from < at { self.keys(other.row.id, levels, at).0 } else { held.to_vec() };
                left.retain(|key| !keys.contains(key));
                // Without its line the row stands lower, where another row may have one of its keys over it.
                let (under, level) = other.value(levels, below);
                let outdone = |key| self.winners(index, level, key, levels, at).any(|winner| winner.row.id != row);
                let line_goes = under == left && !left.iter().any(outdone);
                Some(edit(other, (!line_goes).then_some(left), keys.clone()))
            })
            .collect();
        let own = (entry.value(levels, below).0 != keys).then_some(keys);
        let mut edits = vec![edit(entry, own, Vec::new())];
        edits.extend(losers);
        edits
    }

    pub fn in_force(&self, levels: &Levels) -> InForce {
        let rows: Vec<(&Row, Vec<Key>)> =
            self.entries.iter().map(|entry| (&entry.row, self.keys(entry.row.id, levels, Level::Project).0)).collect();
        let binds = rows
            .iter()
            .filter(|(row, _)| row.kind == Kind::Changeable)
            .flat_map(|(row, keys)| keys.iter().map(|key| (row.id, key.clone())))
            .collect();
        let window_keys = rows.iter().filter(|(row, _)| row.place == Place::Window).flat_map(|(_, keys)| keys);
        let free = self.freed(&rows, window_keys, |_| true);
        InForce { binds, free }
    }

    /// What to bind beside `force`: the same rows on the keys that their physical keys report in `layout`.
    pub fn reported(&self, force: &InForce, layout: Layout) -> InForce {
        let mut rows: Vec<(&Row, Vec<Key>)> = self
            .entries
            .iter()
            .map(|entry| {
                let keys = match entry.row.kind {
                    Kind::Changeable => {
                        force.binds.iter().filter(|(row, _)| *row == entry.row.id).map(|(_, key)| key.clone()).collect()
                    }
                    _ => entry.keys.clone(),
                };
                (&entry.row, keys)
            })
            .collect();
        let mut binds = Vec::new();
        let mut window_keys = Vec::new();
        for (id, key) in &force.binds {
            let (Some(reported), Some(entry)) = (layout.report(key), self.entry(id)) else {
                continue;
            };
            let place = entry.row.place;
            if rows.iter().any(|(row, keys)| same_place(row.place, place) && keys.contains(&reported)) {
                continue;
            }
            if place == Place::Window {
                window_keys.push(reported.clone());
            }
            binds.push((*id, reported));
        }
        // A place's own row on a reported key keeps it from being freed there.
        for (row, keys) in &mut rows {
            keys.extend(binds.iter().filter(|(id, _)| *id == row.id).map(|(_, key)| key.clone()));
        }
        // A sign that reports another one cannot have been pressed, so no place keeps or handles it.
        let free = self.freed(&rows, &window_keys, |key| layout.report(key).is_none());
        InForce { binds, free }
    }

    /// The (place, key) pairs of `window_keys` that a place keeps or handles, where `counts`, and has no row of its own on.
    fn freed<'a>(
        &self,
        rows: &[(&Row, Vec<Key>)],
        window_keys: impl IntoIterator<Item = &'a Key> + Clone,
        counts: impl Fn(&Key) -> bool,
    ) -> Vec<(&'static str, Key)> {
        let mut free = Vec::new();
        for place in &self.places {
            let here = || rows.iter().filter(|(row, _)| row.place == Place::In(place.id));
            for key in window_keys.clone() {
                let kept = place.keeps.is_some_and(|keeps| keeps(key.as_str()).is_some());
                let handled = here().any(|(row, keys)| row.kind == Kind::Handler && keys.contains(key));
                let bound =
                    here().any(|(row, keys)| matches!(row.kind, Kind::Changeable | Kind::Bound) && keys.contains(key));
                if counts(key) && (kept || handled) && !bound {
                    free.push((place.id, key.clone()));
                }
            }
        }
        free
    }

    fn entry(&self, row: &str) -> Option<&Entry> {
        self.entries.iter().find(|entry| entry.row.id == row)
    }

    fn holder(&self, place: Place, key: &Key, kinds: &[Kind]) -> Option<&'static str> {
        self.entries
            .iter()
            .find(|entry| {
                kinds.contains(&entry.row.kind) && same_place(entry.row.place, place) && entry.keys.contains(key)
            })
            .map(|entry| entry.row.id)
    }
}
