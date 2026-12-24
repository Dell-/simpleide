//! The editor's model without GPUI: reading a file into a text with its format, the disk version of a read file and
//! the position rules. The functions block; the caller runs them on a background executor.

pub mod browsers;
pub mod compare;
pub mod disk;
pub mod file;
pub mod find;
pub mod highlight;
pub mod kept;
pub mod labels;
pub mod large;
mod os;
pub mod picture;
pub mod position;
pub mod reload;
pub mod save;
pub mod text;
pub mod unseen;
