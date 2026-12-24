use super::*;
use crate::file::Encoding;
use crate::highlight::{Checkpoints, Language, Span, languages};
use crate::large::test_support::{MemSource, Model, format, scanned_index};

fn rust() -> &'static Language {
    static LANGUAGES: std::sync::LazyLock<Vec<Language>> = std::sync::LazyLock::new(languages);
    LANGUAGES.iter().find(|language| language.files.extensions.contains(&"rs")).expect("a Rust language")
}

/// The spans a text shown whole would have, for each line.
fn whole(lines: &[String]) -> Vec<Vec<Span>> {
    Checkpoints::new(rust().initial()).paint(rust(), &|line| lines[line].as_str(), 0, lines.len())
}

struct Setup {
    model: Model,
    index: LineIndex,
    reader: Reader<MemSource>,
    painter: Painter,
}

fn setup(lines: &[String]) -> Setup {
    let model = Model::plain(Encoding::Utf8, &lines.iter().map(String::as_str).collect::<Vec<_>>());
    let index = scanned_index(&model, 512, 64);
    let reader = Reader::new(MemSource::new(model.bytes.clone()), format(model.encoding), 512, 1 << 22);
    Setup { model, index, reader, painter: Painter::new(Box::new(rust())) }
}

impl Setup {
    /// Paints the `count` rows from row `from`.
    fn paint(&mut self, from: usize, count: usize) -> Painted {
        let all = self.model.rows();
        let rows = &all[from..from + count];
        let top = Place { byte: rows[0].bytes.start, continuation: rows[0].continuation };
        let line = all[..=from].iter().rev().find_map(|row| row.line);
        self.painter.paint(&mut self.reader, &self.index, top, line, rows).unwrap()
    }
}

/// A block comment opened every 50 lines and closed 3 lines on, so that a line's colour depends on lines above.
fn source(count: usize) -> Vec<String> {
    (0..count)
        .map(|n| match n % 50 {
            0 => "/* begins".to_string(),
            3 => "ends */ let a = 1;".to_string(),
            _ => format!("fn item_{n}() -> u32 {{ \"s\"; {n} }}"),
        })
        .collect()
}

// Breaks (bug): colours that differ from the same lines shown whole, a whole large file highlighted.
#[test]
fn the_rows_shown_are_coloured_as_in_the_whole_text_from_a_bounded_number_of_lines() {
    let lines = source(6_000);
    let expected = whole(&lines);
    let mut setup = setup(&lines);
    for from in [0usize, 51, 700, 5_001, 5_900, 101] {
        let painted = setup.paint(from, 30);
        assert_eq!(painted.spans, expected[from..from + 30], "from {from}");
        assert!(painted.lines_given <= 30 + 2_000, "from {from}: {}", painted.lines_given);
    }
    assert!(!expected[51].is_empty() && expected[51] != expected[60]);
}

// Breaks (bug): a continuation row coloured, or the first row of a cut line left plain.
#[test]
fn a_line_cut_into_rows_is_coloured_on_its_first_row_only() {
    let long = "let x = 1; ".repeat(909);
    let lines = vec!["fn a() {}".to_string(), long, "fn b() {}".to_string()];
    let mut setup = setup(&lines);
    let painted = setup.paint(0, 5);
    let plain: Vec<bool> = painted.spans.iter().map(Vec::is_empty).collect();
    assert_eq!(plain, [false, false, true, true, false]);
    assert_eq!(setup.paint(2, 3).spans.iter().map(Vec::is_empty).collect::<Vec<_>>(), [true, true, false]);
}

// Breaks (bug): rows past the scan left plain, though the file's language is known.
#[test]
fn rows_past_the_scan_are_coloured_from_the_lines_above_them() {
    let lines = source(1_000);
    let mut setup = setup(&lines);
    setup.index = LineIndex::new(format(Encoding::Utf8), 512, 64, setup.model.stamp(1));
    let all = setup.model.rows();
    let rows: Vec<Row> = all[560..570].iter().map(|row| Row { line: None, ..row.clone() }).collect();
    let top = Place { byte: rows[0].bytes.start, continuation: false };
    let painted = setup.painter.paint(&mut setup.reader, &setup.index, top, None, &rows).unwrap();
    assert_eq!(painted.spans, whole(&lines)[560..570]);
}

// Breaks (bug): a string that opens in the first row of a very long line and closes past it colours the file from
// there on, where a text tab carries the state past such a line unchanged.
#[test]
fn a_line_too_long_to_colour_whole_passes_the_state_on_unchanged() {
    let long = format!("let s = \"{}\";", "x".repeat(12_000));
    let lines = vec!["fn a() {}".to_string(), long, "// after".to_string(), "fn b() {}".to_string()];
    let mut setup = setup(&lines);
    let painted = setup.paint(0, 6);
    assert!(!painted.spans[1].is_empty(), "its first row is coloured");
    assert_eq!(painted.spans[4..], whole(&lines)[2..]);
}

fn json() -> &'static Language {
    static LANGUAGES: std::sync::LazyLock<Vec<Language>> = std::sync::LazyLock::new(languages);
    LANGUAGES.iter().find(|language| language.files.extensions.contains(&"json")).expect("a JSON language")
}

// Breaks (bug): a file of one line read to its end to colour its first row, before anything is shown.
#[test]
fn a_one_line_file_is_coloured_without_being_read_to_its_end() {
    let line = format!("[{}1]", "1,".repeat(1_000_000));
    let model = Model::plain(Encoding::Utf8, &[&line]);
    let index = LineIndex::new(format(Encoding::Utf8), 4_096, 64, model.stamp(1));
    let source = MemSource::new(model.bytes.clone());
    let counters = source.counters.clone();
    let mut reader = Reader::new(source, format(Encoding::Utf8), 4_096, 1 << 22);
    let rows = reader.rows_from_byte(&index, 0, 3).unwrap();
    let top = Place { byte: 0, continuation: false };
    let painted = Painter::new(Box::new(json())).paint(&mut reader, &index, top, None, &rows).unwrap();
    assert!(!painted.spans[0].is_empty(), "its first row is coloured");
    assert!(counters.bytes_read() < 64 * 1024, "{}", counters.bytes_read());
}

// Breaks (bug): a far view that reads hundreds of megabytes of long lines above it to colour one row.
#[test]
fn long_lines_above_a_far_view_are_not_all_read() {
    let line = "let a = 1; ".repeat(3_700);
    let model = Model::plain(Encoding::Utf8, &vec![line.as_str(); 300]);
    let index = scanned_index(&model, 64 * 1024, 64);
    let source = MemSource::new(model.bytes.clone());
    let counters = source.counters.clone();
    let mut reader = Reader::new(source, format(Encoding::Utf8), 64 * 1024, 8 << 20);
    let rows = reader.rows_from_line(&index, 250, 3).unwrap();
    counters.clear();
    let top = Place { byte: rows[0].bytes.start, continuation: false };
    let painted = Painter::new(Box::new(rust())).paint(&mut reader, &index, top, Some(250), &rows).unwrap();
    assert!(!painted.spans[0].is_empty(), "the row shown is coloured");
    assert!(counters.bytes_read() < 6 << 20, "{}", counters.bytes_read());
}
