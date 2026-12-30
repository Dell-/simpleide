/// A tab's title as the kept layout and the terminals' hand-over write it, and as a question may show it.
pub fn label_of(text: &str) -> String {
    text.chars().filter(|c| !c.is_control()).take(256).collect()
}
