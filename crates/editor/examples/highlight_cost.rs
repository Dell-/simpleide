//! A probe: what the highlighter costs on a generated 49 MiB Rust-like file. Release mode:
//! `cargo run --release -p editor --example highlight_cost -- <scratch folder>` (the system temp folder without an argument).
//! The file is written there, read back and removed after the run. Prints a Markdown table: rows a-g, the median of
//! 5 runs and the spread; row e for every entry of `languages()`.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, Instant};

use editor::highlight::{CHECKPOINT_STEP, Checkpoints, Language, LineState, SCAN_BOUND, languages};

const SIZE: usize = 49 * 1024 * 1024;
const PAINTED: usize = 60;
const RUNS: usize = 5;

const SAMPLE: &[&str] = &[
    "use std::collections::HashMap;",
    "",
    "/// A documented item with a `code` span.",
    "pub struct Widget<'a> { name: &'a str, size: u32, ratio: f64 }",
    "impl<'a> Widget<'a> {",
    "    pub fn new(name: &'a str) -> Widget<'a> { Widget { name, size: 0x2A, ratio: 1.5e3 } }",
    "    fn describe(&self) -> String { format!(\"{}: {}\\n\", self.name, self.size) }",
    "    // a line comment with \u{e9} and \u{20ac} in it",
    "    fn run(&mut self, items: &[u8]) -> Option<usize> {",
    "        for (i, b) in items.iter().enumerate() { if *b == b'x' { return Some(i); } }",
    "        let raw = r#\"a \"quoted\" part\"#; let n = 42u64 + 7;",
    "        match self.size { 0 => None, _ => Some(n as usize) }",
    "    }",
    "}",
    "/* a block comment",
    "   over three lines",
    "   closed here */ const LIMIT: usize = 10_000;",
];

fn main() {
    let folder = std::env::args().nth(1).map_or_else(std::env::temp_dir, PathBuf::from);
    let path = folder.join("p2-49mib.rs");
    let mut generated = String::with_capacity(SIZE + 256);
    while generated.len() < SIZE {
        for line in SAMPLE {
            generated.push_str(line);
            generated.push('\n');
        }
    }
    fs::write(&path, &generated).expect("write the generated file");
    drop(generated);
    let source = fs::read_to_string(&path).expect("read the generated file");
    fs::remove_file(&path).expect("remove the generated file");
    let lines: Vec<&str> = source.lines().collect();
    let text = |i: usize| lines[i];

    let cpu = fs::read_to_string("/proc/cpuinfo")
        .ok()
        .and_then(|info| info.lines().find(|l| l.starts_with("model name")).map(str::to_string))
        .unwrap_or_default();
    println!("{cpu}; {} bytes, {} lines, median of {RUNS}\n", source.len(), lines.len());
    println!("| row | what | median | min..max |\n|---|---|---|---|");

    let rust = languages().into_iter().next().expect("Rust is the first language");
    rust.prepare().expect("Rust compiles");
    // The chain a scroll from the top leaves: pages of 60 lines, every checkpoint recorded.
    let scroll = |upto: usize| {
        let mut checkpoints = Checkpoints::new(rust.initial());
        let mut first = 0;
        while first < upto {
            let count = PAINTED.min(upto - first);
            checkpoints.paint(&rust, &text, first, count);
            first += count;
        }
        checkpoints
    };

    let base = 100_000;
    let last = ((base - 1) / CHECKPOINT_STEP) * CHECKPOINT_STEP;
    row("a", "warm paint: 64 above + 60 painted", || timed(|| scroll(base), |c| paint(c, &rust, &text, last + CHECKPOINT_STEP)));
    row("b", "cold paint: 2,000 above + 60 painted", || timed(|| scroll(base), |c| paint(c, &rust, &text, last + SCAN_BOUND)));
    row("c", "far jump: 200 above + 60 painted", || timed(|| Checkpoints::new(rust.initial()), |c| paint(c, &rust, &text, 700_000)));
    far_comment(&rust);
    for language in languages() {
        let name = language.name;
        row("e", &format!("compile at first use: {name}"), || {
            let fresh = languages().into_iter().find(|l| l.name == name).expect("listed");
            timed(|| fresh, |l| l.prepare().expect("compiles"))
        });
    }
    let full = scroll(lines.len());
    let kept = full.lines().len();
    println!("| f | checkpoints after a scroll top to end | {kept} kept | {} KiB of states |", kept * std::mem::size_of::<LineState>() / 1024);
    drop(full);
    row("g", "an edit at line 10 on a chain of 100,000 lines", || timed(|| scroll(base), |c| c.edit(10)));
}

fn paint<'t>(checkpoints: &mut Checkpoints, language: &Language, text: &dyn Fn(usize) -> &'t str, first: usize) {
    checkpoints.paint(language, text, first, PAINTED);
}

/// Row d: a jump into line 2,500 of a 3,000-line block comment: the scan starts 200 lines above, in the initial state,
/// so the comment is not seen (the accepted wrong colouring).
fn far_comment(language: &Language) {
    let mut block = vec!["/*".to_string()];
    block.extend((0..3_000).map(|i| format!("comment line {i}")));
    block.push("*/ fn after() {}".to_string());
    let text = |i: usize| block[i].as_str();
    let painted = Checkpoints::new(language.initial()).paint(language, &text, 2_500, PAINTED);
    let comment = painted.iter().filter(|spans| spans.iter().any(|s| s.class == "comment")).count();
    println!("| d | jump to line 2,500 of a 3,000-line block comment | {comment} of {PAINTED} lines coloured comment | not a time |");
}

/// Builds the subject outside the clock, then times `run` on it.
fn timed<T>(make: impl FnOnce() -> T, run: impl FnOnce(&mut T)) -> Duration {
    let mut subject = make();
    let started = Instant::now();
    run(&mut subject);
    started.elapsed()
}

fn row(id: &str, what: &str, run: impl Fn() -> Duration) {
    let mut times: Vec<Duration> = (0..RUNS).map(|_| run()).collect();
    times.sort();
    println!("| {id} | {what} | {:?} | {:?}..{:?} |", times[RUNS / 2], times[0], times[RUNS - 1]);
}
