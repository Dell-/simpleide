//! The set of components the user's choices leave on, without GPUI: the catalogue of what the build includes, the
//! user's own choices, the settings file, the resolution, the cascade and the row states.

mod catalogue;
mod choices;
mod resolve;
pub mod settings;

pub use catalogue::{Catalogue, CatalogueError, Part};
pub use choices::Choices;
pub use resolve::{CannotRun, Contribution, Dependent, Failures, Resolution, RowState, State, goes_off_with, resolve, row_state, switch_on};
