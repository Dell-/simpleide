//! Tests of a write over a file that holds, or need hold, nothing new: not known here, or refused.

use super::fixtures_tests::*;
use super::{Baseline, Found, Seal, SideError, Standing, Written, write_sealed};
use std::cell::RefCell;
use std::fs;

struct Unknown;

impl Seal for Unknown {
    fn standing(&self, _found: Found) -> Standing {
        Standing::Unknown
    }

    fn sign(&self, _bytes: &[u8]) -> Result<(), SideError> {
        panic!("nothing is signed");
    }
}

// Bugs: a question about a file over which the window has nothing to save; the file written or signed.
#[test]
fn a_write_equal_to_the_baseline_leaves_an_unsigned_file_untouched() {
    let project = project();
    let pulled = file_bytes(&["panel = theirs"]);
    put(project.path(), &pulled);
    let baseline = Baseline(file_bytes(&["panel = mine"]));
    let held = doc(&[("panel", "mine")]);
    let written = write_sealed(project.path(), CONCERN, &held, Some(&baseline), &Unknown);
    assert_eq!(written, Ok(Written::Unchanged));
    assert_eq!(disk(project.path()), pulled);
}

struct Refusing(RefCell<Vec<Vec<u8>>>);

impl Seal for Refusing {
    fn standing(&self, _found: Found) -> Standing {
        Standing::Refused
    }

    fn sign(&self, bytes: &[u8]) -> Result<(), SideError> {
        self.0.borrow_mut().push(bytes.to_vec());
        Ok(())
    }
}

// Bug: a window that holds just what the refused file holds leaves it refused, and the next opening drops it.
#[test]
fn a_write_equal_to_a_refused_file_signs_it_and_leaves_it_as_it_is() {
    let project = project();
    let own = file_bytes(&["panel = mine"]);
    put(project.path(), &own);
    let file = project.path().join(".side").join(CONCERN);
    let modified = fs::metadata(&file).unwrap().modified().unwrap();
    let seal = Refusing(RefCell::default());

    let written = write_sealed(project.path(), CONCERN, &doc(&[("panel", "mine")]), None, &seal);

    assert_eq!(written, Ok(Written::Unchanged));
    assert_eq!(*seal.0.borrow(), std::slice::from_ref(&own));
    assert_eq!(disk(project.path()), own);
    assert_eq!(fs::metadata(&file).unwrap().modified().unwrap(), modified);
}
