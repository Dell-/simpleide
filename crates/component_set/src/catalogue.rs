//! The catalogue: each included component's id, name, requires, replaces and the hosts its contributions go to.

use std::fmt;

/// One included component as the set sees it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Part {
    pub id: String,
    pub name: String,
    /// Ids this part cannot run without.
    pub requires: Vec<String>,
    /// Ids this part replaces: it and they form one one-of group.
    pub replaces: Vec<String>,
    /// One entry per contribution: the id of the component that hosts the point it contributes to.
    pub contributes_to: Vec<String>,
}

impl Part {
    pub fn new(id: &str, name: &str) -> Part {
        Part { id: id.into(), name: name.into(), requires: Vec::new(), replaces: Vec::new(), contributes_to: Vec::new() }
    }

    pub fn requires(mut self, ids: &[&str]) -> Part {
        self.requires = ids.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn replaces(mut self, ids: &[&str]) -> Part {
        self.replaces = ids.iter().map(|s| s.to_string()).collect();
        self
    }

    pub fn contributes_to(mut self, hosts: &[&str]) -> Part {
        self.contributes_to = hosts.iter().map(|s| s.to_string()).collect();
        self
    }
}

/// What the catalogue checks answer (duplicate id, unknown required or replaced id, a cycle).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CatalogueError {
    /// The message names both components.
    Invalid(String),
}

impl fmt::Display for CatalogueError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            CatalogueError::Invalid(m) => write!(f, "{m}"),
        }
    }
}

impl std::error::Error for CatalogueError {}

/// The parts of the build in the order given; read once.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Catalogue {
    parts: Vec<Part>,
}

impl Catalogue {
    /// Holds the parts as given; `check` says whether they are a valid catalogue.
    pub fn new(parts: Vec<Part>) -> Catalogue {
        Catalogue { parts }
    }

    pub fn parts(&self) -> &[Part] {
        &self.parts
    }

    /// The ids in the order to ask their launch checks: each after every part that can answer one of its requirements,
    /// a replacement included. Where replacements close a loop, the first id left goes first.
    pub fn launch_order(&self) -> Vec<&str> {
        let answers = |provider: &Part, part: &Part| {
            part.requires.iter().any(|id| *id == provider.id || provider.replaces.contains(id))
        };
        let mut left: Vec<&Part> = self.parts.iter().collect();
        left.sort_by_key(|part| &part.id);
        let mut order = Vec::new();
        while !left.is_empty() {
            let waits = |part: &Part| left.iter().any(|other| other.id != part.id && answers(other, part));
            let next = left.iter().position(|part| !waits(part)).unwrap_or(0);
            order.push(left.remove(next).id.as_str());
        }
        order
    }

    pub(crate) fn index(&self, id: &str) -> Option<usize> {
        self.parts.iter().position(|p| p.id == id)
    }

    /// For each part (by index), the indices of its one-of group: itself and everything joined to it by `replaces`.
    pub(crate) fn groups(&self) -> Vec<Vec<usize>> {
        let n = self.parts.len();
        let mut label: Vec<usize> = (0..n).collect();
        // Relabel to the smallest index of each connected component until nothing changes.
        let mut changed = true;
        while changed {
            changed = false;
            for (i, p) in self.parts.iter().enumerate() {
                for j in p.replaces.iter().filter_map(|r| self.index(r)) {
                    let low = label[i].min(label[j]);
                    if label[i] != low || label[j] != low {
                        label[i] = low;
                        label[j] = low;
                        changed = true;
                    }
                }
            }
        }
        (0..n).map(|i| (0..n).filter(|&j| label[j] == label[i]).collect()).collect()
    }

    /// The catalogue checks: a duplicate id, a required or replaced id no part has, a cycle in requires or replaces.
    /// The message of each names both components (the part and the other id).
    pub fn check(&self) -> Result<(), CatalogueError> {
        for (i, p) in self.parts.iter().enumerate() {
            if let Some(first) = self.parts[..i].iter().find(|q| q.id == p.id) {
                return invalid(format!("duplicate id `{}`: components `{}` and `{}`", p.id, first.name, p.name));
            }
        }
        for p in &self.parts {
            for (verb, ids) in [("requires", &p.requires), ("replaces", &p.replaces)] {
                if let Some(other) = ids.iter().find(|id| self.index(id).is_none()) {
                    return invalid(format!("`{}` ({}) {verb} unknown id `{other}`", p.id, p.name));
                }
            }
        }
        for (verb, edges) in [("requires", Edges::Requires), ("replaces", Edges::Replaces)] {
            if let Some((from, to)) = self.cycle(&edges) {
                return invalid(format!(
                    "cycle in {verb}: `{}` ({}) and `{}` ({}) lead to each other",
                    from.id, from.name, to.id, to.name
                ));
            }
        }
        Ok(())
    }

    /// An edge `from -> to` that lies on a cycle: `to` can reach `from` again.
    fn cycle(&self, edges: &Edges) -> Option<(&Part, &Part)> {
        for from in &self.parts {
            for to in edges.of(from).iter().filter_map(|id| self.index(id)) {
                if self.reaches(edges, to, &from.id) {
                    return Some((from, &self.parts[to]));
                }
            }
        }
        None
    }

    fn reaches(&self, edges: &Edges, start: usize, target: &str) -> bool {
        let mut seen = vec![false; self.parts.len()];
        let mut todo = vec![start];
        while let Some(i) = todo.pop() {
            if self.parts[i].id == target {
                return true;
            }
            if std::mem::replace(&mut seen[i], true) {
                continue;
            }
            todo.extend(edges.of(&self.parts[i]).iter().filter_map(|id| self.index(id)));
        }
        false
    }
}

enum Edges {
    Requires,
    Replaces,
}

impl Edges {
    fn of<'a>(&self, part: &'a Part) -> &'a [String] {
        match self {
            Edges::Requires => &part.requires,
            Edges::Replaces => &part.replaces,
        }
    }
}

fn invalid(message: String) -> Result<(), CatalogueError> {
    Err(CatalogueError::Invalid(message))
}
