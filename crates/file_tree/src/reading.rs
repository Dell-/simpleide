//! The loading bar's state while the open folder's first listing runs. No clock and no UI: the caller says
//! when the delay has passed and how many entries were counted.

/// A fast folder never shows the bar; a slow one shows it after the delay, and its count once one arrives.
#[derive(Debug)]
pub struct Reading {
    running: bool,
    bar: bool,
    count: Option<usize>,
}

impl Reading {
    /// The listing starts: nothing shows yet.
    pub fn start() -> Self {
        Self { running: true, bar: false, count: None }
    }

    /// The listing is still running.
    pub fn running(&self) -> bool {
        self.running
    }

    /// The delay passed: the bar shows if the listing still runs.
    pub fn delay_passed(&mut self) {
        self.bar = self.running;
    }

    /// `count` entries were read so far; heard only while the bar shows.
    pub fn counted(&mut self, count: usize) {
        if self.bar {
            self.count = Some(count);
        }
    }

    /// The listing ended: the bar and the count go.
    pub fn finish(&mut self) {
        *self = Self { running: false, bar: false, count: None };
    }

    /// The bar shows.
    pub fn bar(&self) -> bool {
        self.bar
    }

    /// The entries counted so far; none until the first count arrives.
    pub fn count(&self) -> Option<usize> {
        self.count
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nothing_shows_before_the_delay() {
        let mut reading = Reading::start();
        assert!(reading.running());
        assert!(!reading.bar());
        reading.counted(10);
        assert!(!reading.bar());
        assert_eq!(reading.count(), None, "a count before the bar shows is dropped");
    }

    #[test]
    fn a_listing_done_before_the_delay_never_shows_the_bar() {
        let mut reading = Reading::start();
        reading.finish();
        reading.delay_passed();
        assert!(!reading.running());
        assert!(!reading.bar(), "the late timer must not bring the bar back");
    }

    #[test]
    fn after_the_delay_the_bar_shows_without_a_count_until_the_first_one_arrives() {
        let mut reading = Reading::start();
        reading.delay_passed();
        assert!(reading.bar());
        assert_eq!(reading.count(), None);
        reading.counted(250);
        assert_eq!(reading.count(), Some(250));
        reading.counted(900);
        assert_eq!(reading.count(), Some(900), "the latest count");
    }

    #[test]
    fn finishing_takes_the_bar_and_the_count_away_and_a_late_count_changes_nothing() {
        let mut reading = Reading::start();
        reading.delay_passed();
        reading.counted(5);
        reading.finish();
        assert!(!reading.running());
        assert!(!reading.bar());
        assert_eq!(reading.count(), None);
        reading.counted(6);
        assert_eq!(reading.count(), None);
    }
}
