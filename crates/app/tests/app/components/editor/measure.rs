//! What the equal-length compare costs on two 49 MiB texts in memory, equal and
//! differing in the last byte only. No file is read or written and no time is asserted. Build in release mode
//! (`cargo test --release -p simple-ide --test app --no-run`), then run the binary with
//! `--ignored --nocapture editor::measure`.

use std::hint::black_box;
use std::time::Instant;

use editor_component::test_support::differs;
use gpui_kit::component::input::Rope;

const SIZE: usize = 49 * 1024 * 1024;
const RUNS: usize = 5;

#[test]
#[ignore = "run by hand in release mode; no time is asserted"]
fn the_compare_of_two_49_mib_texts() {
    let line = format!("{}\n", "a".repeat(99));
    let mut saved = line.repeat(SIZE / line.len() + 1);
    saved.truncate(SIZE);
    let equal = Rope::from(saved.as_str());
    let mut other = saved.clone();
    other.replace_range(SIZE - 1.., "b");
    let last_byte = Rope::from(other.as_str());
    for (name, text, expected) in [("equal", &equal, false), ("last byte differs", &last_byte, true)] {
        let mut times: Vec<f64> = (0..RUNS)
            .map(|_| {
                let started = Instant::now();
                let answer = differs(black_box(text), black_box(&saved));
                let took = started.elapsed().as_secs_f64() * 1000.;
                assert_eq!(answer, expected);
                took
            })
            .collect();
        times.sort_by(f64::total_cmp);
        println!("{name}: median {:.2} ms, {:.2}..{:.2}", times[RUNS / 2], times[0], times[RUNS - 1]);
    }
}
