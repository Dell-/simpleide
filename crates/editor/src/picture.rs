//! Decoding a picture file: the first frame, turned as its EXIF block says, as RGBA. `image`'s types stay
//! inside (AR-3).

use std::io::{Cursor, Read};
use std::path::Path;
use std::time::SystemTime;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageError, ImageReader};

use crate::disk::{self, Seen, Stamp};
use crate::os;

/// The most a file, and its decoded pixels, may take: `image`'s own default allocation limit.
pub const MAX_BYTES: u64 = 512 * 1024 * 1024;
/// The longest side handed on: a GPU refuses a larger texture and would draw nothing.
pub const MAX_SIDE: u32 = 8192;

/// A decoded picture. `width` and `height` are the file's; `rgba` holds `pixels.0 x pixels.1` straight-alpha pixels.
#[derive(Debug)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub pixels: (u32, u32),
    pub rgba: Vec<u8>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum PictureError {
    Unreadable,
    Damaged,
    TooLarge,
}

pub fn decode(bytes: &[u8]) -> Result<Picture, PictureError> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| PictureError::Damaged)?;
    let mut decoder = reader.into_decoder().map_err(refused)?;
    let (width, height) = decoder.dimensions();
    // The decoder's own limit does not count the buffer it fills, nor the RGBA made from a smaller one.
    let rgba_bytes = u64::from(width) * u64::from(height) * 4;
    if rgba_bytes.max(decoder.total_bytes()) > MAX_BYTES {
        return Err(PictureError::TooLarge);
    }
    let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut image = DynamicImage::from_decoder(decoder).map_err(refused)?;
    image.apply_orientation(orientation);
    let (width, height) = (image.width(), image.height());
    if width.max(height) > MAX_SIDE {
        // Not `resize`: it works in a buffer of 16 bytes a pixel, over 1 GB for a large photo.
        image = image.thumbnail(MAX_SIDE, MAX_SIDE);
    }
    let image = image.into_rgba8();
    Ok(Picture { width, height, pixels: image.dimensions(), rgba: image.into_raw() })
}

fn refused(error: ImageError) -> PictureError {
    match error {
        ImageError::Limits(_) => PictureError::TooLarge,
        _ => PictureError::Damaged,
    }
}

/// The picture of the file at `path` and the file's size. Blocking.
pub fn load(path: &Path) -> Result<(Picture, u64), PictureError> {
    let (bytes, seen) = read(path)?;
    Ok((decode(&bytes)?, seen.stamp.len))
}

/// The bytes of the file at `path` and the version of it they are. Blocking.
pub fn read(path: &Path) -> Result<(Vec<u8>, Seen), PictureError> {
    let unreadable = |_| PictureError::Unreadable;
    let file = os::open_regular(path).map_err(unreadable)?;
    let stamp = file.metadata().and_then(|meta| Stamp::of(&meta)).map_err(unreadable)?;
    if stamp.len > MAX_BYTES {
        return Err(PictureError::TooLarge);
    }
    let read_at = SystemTime::now();
    let mut bytes = Vec::with_capacity(stamp.len as usize);
    file.take(MAX_BYTES).read_to_end(&mut bytes).map_err(unreadable)?;
    let seen = Seen { stamp, read_at, hash: disk::hash(&bytes) };
    Ok((bytes, seen))
}

/// Where a `picture` of that size is drawn in an `area`: `(x, y, width, height)` from the area's corner, centred,
/// scaled down to fit and never up.
pub fn fit(picture: (u32, u32), area: (f32, f32)) -> (f32, f32, f32, f32) {
    let (width, height) = (picture.0 as f32, picture.1 as f32);
    let scale = (area.0 / width).min(area.1 / height).min(1.);
    let (width, height) = (width * scale, height * scale);
    ((area.0 - width) / 2., (area.1 - height) / 2., width, height)
}

const LEAST_SCALE: f32 = 0.1;
const MOST_SCALE: f32 = 32.;

/// How a picture is looked at: fitted, or at a scale with a place of it in the middle of the area. The place is a part of
/// the picture's sides, so it holds for a picture of another size too.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Zoom(Option<(f32, (f32, f32))>);

impl Zoom {
    /// As `fit`. A side longer than the area leaves no empty room in it, a shorter one is centred.
    pub fn place(&self, picture: (u32, u32), area: (f32, f32)) -> (f32, f32, f32, f32) {
        let Some((scale, middle)) = self.0 else { return fit(picture, area) };
        let (width, height) = (picture.0 as f32 * scale, picture.1 as f32 * scale);
        let start = |middle, side, room| held(room / 2. - middle * side, side, room);
        (start(middle.0, width, area.0), start(middle.1, height, area.1), width, height)
    }

    /// Screen pixels for one of the picture.
    pub fn scale(&self, picture: (u32, u32), area: (f32, f32)) -> f32 {
        self.0.map_or_else(|| fit(picture, area).2 / picture.0 as f32, |(scale, _)| scale)
    }

    /// To `scale`, with what is under `at` staying there.
    pub fn to(&self, scale: f32, at: (f32, f32), picture: (u32, u32), area: (f32, f32)) -> Self {
        let (x, y, width, height) = self.place(picture, area);
        if width <= 0. || height <= 0. {
            return *self;
        }
        let scale = scale.clamp(LEAST_SCALE.min(fit(picture, area).2 / picture.0 as f32), MOST_SCALE);
        let start = |at: f32, start: f32, side: f32, new: f32| at - ((at - start) / side).clamp(0., 1.) * new;
        let (new_width, new_height) = (picture.0 as f32 * scale, picture.1 as f32 * scale);
        Self::at(scale, (start(at.0, x, width, new_width), start(at.1, y, height, new_height)), picture, area)
    }

    /// Dragged by so much.
    pub fn moved(&self, by: (f32, f32), picture: (u32, u32), area: (f32, f32)) -> Self {
        let Some((scale, _)) = self.0 else { return *self };
        let (x, y, ..) = self.place(picture, area);
        Self::at(scale, (x + by.0, y + by.1), picture, area)
    }

    fn at(scale: f32, start: (f32, f32), picture: (u32, u32), area: (f32, f32)) -> Self {
        let middle = |start, side, room| (room / 2. - held(start, side, room)) / side;
        let (width, height) = (picture.0 as f32 * scale, picture.1 as f32 * scale);
        Self(Some((scale, (middle(start.0, width, area.0), middle(start.1, height, area.1)))))
    }
}

fn held(start: f32, side: f32, room: f32) -> f32 {
    if side <= room { (room - side) / 2. } else { start.clamp(room - side, 0.) }
}
