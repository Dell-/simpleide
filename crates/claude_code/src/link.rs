//! The link of a Claude Code process to the terminal it runs in: the shell among its parents.

/// The most processes looked at: the pid and 63 parents.
const STEPS: usize = 64;

/// The key of the shell that is `pid` or one of its parents (at most 64 steps, the search ends at pid 1); `None`:
/// outside every terminal of this window. `parent_of` answers `None` for an unknown process.
pub fn terminal_of<K: Copy>(pid: u32, shells: &[(u32, K)], parent_of: &dyn Fn(u32) -> Option<u32>) -> Option<K> {
    let mut current = pid;
    for _ in 0..STEPS {
        if let Some((_, key)) = shells.iter().find(|(shell, _)| *shell == current) {
            return Some(*key);
        }
        if current <= 1 {
            return None;
        }
        current = parent_of(current)?;
    }
    None
}
