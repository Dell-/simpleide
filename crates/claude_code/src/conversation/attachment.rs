//! What is attached to a session: inline images (by span, never their bytes), files the user attached and files
//! Claude read or wrote.

use std::io;
use std::mem::size_of;

use crate::base64;
use crate::record::{image_data, Span};
use crate::transcript::Reader;

/// How a file came into the session.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum FileRole {
    /// The user attached it to a message.
    Attached,
    /// Claude read it (a file tool call).
    Read,
    /// Claude wrote or edited it: a made file.
    Wrote,
}

/// The lists the attachments are shown in: pictures, PDF and HTML apart from the other files.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    Picture,
    Pdf,
    Html,
    Other,
}

#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum Attachment {
    /// An inline image of a message. `span` is the line that holds it (its base64 stays in the file); `nth` the
    /// image's place among the image blocks of that line; `named` the path a reply named it by (the meta record
    /// `[Image: source: <path>]`).
    Image { media_type: String, named: Option<String>, nth: usize, span: Span },
    /// A file by its path as the session names it.
    File { path: String, role: FileRole },
}

impl Attachment {
    /// The list the attachment belongs to: an image is a picture; a file by its extension (`png jpg jpeg gif webp` are
    /// pictures, `pdf`, `html` / `htm`; case ignored).
    pub fn group(&self) -> Group {
        let Attachment::File { path, .. } = self else { return Group::Picture };
        let extension = path.rsplit_once('.').map(|(_, extension)| extension.to_ascii_lowercase());
        match extension.as_deref() {
            Some("png" | "jpg" | "jpeg" | "gif" | "webp") => Group::Picture,
            Some("pdf") => Group::Pdf,
            Some("html" | "htm") => Group::Html,
            _ => Group::Other,
        }
    }

    /// The memory the attachment keeps, in bytes: never an image's bytes.
    pub fn kept_bytes(&self) -> usize {
        size_of::<Self>()
            + match self {
                Attachment::Image { media_type, named, .. } => media_type.len() + named.as_ref().map_or(0, String::len),
                Attachment::File { path, .. } => path.len(),
            }
    }

    /// The decoded bytes of an image: reads its line through `reader` and decodes the base64 block. Blocking.
    /// A file attachment has no bytes: `ErrorKind::InvalidInput`.
    pub fn read_image(&self, reader: &Reader) -> io::Result<Vec<u8>> {
        let Attachment::Image { nth, span, .. } = self else {
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "a file attachment has no bytes"));
        };
        let invalid = |what| io::Error::new(io::ErrorKind::InvalidData, what);
        let data = image_data(&reader.read_span(*span)?, *nth).ok_or_else(|| invalid("no image block in the line"))?;
        base64::decode(&data).map_err(|_| invalid("the image is not valid base64"))
    }
}
