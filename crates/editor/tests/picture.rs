//! Decoding, the size words and the fit. The pictures are made here by `image`'s own encoders.

mod common;

use std::io::Cursor;

use editor::picture::{self, Picture, PictureError, Zoom};
use editor::text;
use image::{DynamicImage, ImageFormat, Rgba, RgbaImage};

const CORNERS: [[u8; 4]; 4] = [[255, 0, 0, 255], [0, 255, 0, 255], [0, 0, 255, 255], [255, 255, 255, 255]];

/// 16 x 8, each quarter in its own colour.
fn quarters() -> RgbaImage {
    RgbaImage::from_fn(16, 8, |x, y| Rgba(CORNERS[usize::from(x >= 8) + 2 * usize::from(y >= 4)]))
}

fn encoded(image: DynamicImage, format: ImageFormat) -> Vec<u8> {
    let mut out = Cursor::new(Vec::new());
    image.write_to(&mut out, format).unwrap();
    out.into_inner()
}

fn corners(picture: &Picture) -> [[u8; 4]; 4] {
    let (w, h) = picture.pixels;
    [(0, 0), (w - 1, 0), (0, h - 1), (w - 1, h - 1)].map(|(x, y)| {
        let at = ((y * w + x) * 4) as usize;
        picture.rgba[at..at + 4].try_into().unwrap()
    })
}

// Breaks (bug): a format left out (the app would open only some of the formats) or the channels in the wrong order.
#[test]
fn each_format_decodes_to_rgba_with_its_size_and_colours() {
    let rgba = DynamicImage::ImageRgba8(quarters());
    let rgb = DynamicImage::ImageRgb8(rgba.to_rgb8());
    let mut cases = vec![
        ("png", encoded(rgba.clone(), ImageFormat::Png), 0),
        ("jpeg", encoded(rgb.clone(), ImageFormat::Jpeg), 40),
        ("gif", encoded(rgba.clone(), ImageFormat::Gif), 0),
        ("webp", encoded(rgba.clone(), ImageFormat::WebP), 0),
        ("bmp", encoded(rgb.clone(), ImageFormat::Bmp), 0),
        ("tiff", encoded(rgb.clone(), ImageFormat::Tiff), 0),
        ("ico", encoded(rgba.clone(), ImageFormat::Ico), 0),
        ("ppm", encoded(rgb, ImageFormat::Pnm), 0),
    ];
    for (name, bytes, tolerance) in cases.drain(..) {
        let picture = picture::decode(&bytes).unwrap_or_else(|error| panic!("{name}: {error:?}"));
        assert_eq!((picture.width, picture.height, picture.pixels), (16, 8, (16, 8)), "{name}");
        for (got, want) in corners(&picture).iter().zip(CORNERS) {
            let close = got.iter().zip(want).all(|(a, b)| a.abs_diff(b) <= tolerance);
            assert!(close, "{name}: {got:?} for {want:?}");
        }
    }
    let pbm = picture::decode(b"P4\n8 1\n\xAA").unwrap();
    assert_eq!((pbm.width, pbm.height), (8, 1));
    let pgm = picture::decode(b"P5\n1 1\n255\n\x7F").unwrap();
    assert_eq!(pgm.rgba, [127, 127, 127, 255]);
}

/// A JPEG whose EXIF block says it is to be turned (orientation 6).
fn turned_jpeg() -> Vec<u8> {
    let jpeg = encoded(DynamicImage::ImageRgb8(DynamicImage::ImageRgba8(quarters()).to_rgb8()), ImageFormat::Jpeg);
    let exif: &[u8] = b"Exif\0\0II*\0\x08\0\0\0\x01\0\x12\x01\x03\0\x01\0\0\0\x06\0\0\0\0\0\0\0";
    let mut out = jpeg[..2].to_vec();
    out.extend([0xFF, 0xE1]);
    out.extend((exif.len() as u16 + 2).to_be_bytes());
    out.extend(exif);
    out.extend(&jpeg[2..]);
    out
}

// Breaks (bug): a rotated photo shown sideways; transparent edges premultiplied into a dark halo.
#[test]
fn the_exif_turn_is_applied_and_alpha_stays_straight() {
    let turned = picture::decode(&turned_jpeg()).unwrap();
    assert_eq!((turned.width, turned.height), (8, 16));

    let half = RgbaImage::from_pixel(2, 2, Rgba([200, 100, 50, 128]));
    let picture = picture::decode(&encoded(DynamicImage::ImageRgba8(half), ImageFormat::Png)).unwrap();
    assert_eq!(picture.rgba[..4], [200, 100, 50, 128]);
}

// Breaks (bug): every frame of an animation decoded and kept, or another frame than the first shown.
#[test]
fn a_gif_gives_its_first_frame_only() {
    let mut bytes = Vec::new();
    let mut encoder = image::codecs::gif::GifEncoder::new(&mut bytes);
    for colour in [CORNERS[0], CORNERS[1], CORNERS[2]] {
        encoder.encode_frame(image::Frame::new(RgbaImage::from_pixel(4, 4, Rgba(colour)))).unwrap();
    }
    drop(encoder);
    let picture = picture::decode(&bytes).unwrap();
    assert_eq!(picture.rgba.len(), 4 * 4 * 4);
    assert_eq!(picture.rgba[..4], CORNERS[0]);
}

// Breaks (bug): a panic on a damaged file, or gigabytes asked for because a header says so.
#[test]
fn a_damaged_or_lying_file_is_refused() {
    let png = encoded(DynamicImage::ImageRgba8(quarters()), ImageFormat::Png);
    let mut body = png.clone();
    let middle = body.len() / 2;
    body[middle..].fill(0x5A);
    for bytes in [&b""[..], b"just text", &png[..png.len() / 2], &body] {
        assert_eq!(picture::decode(bytes).unwrap_err(), PictureError::Damaged, "{} bytes", bytes.len());
    }
    let mut bmp = encoded(DynamicImage::ImageRgb8(image::RgbImage::new(2, 2)), ImageFormat::Bmp);
    bmp[18..22].copy_from_slice(&30_000u32.to_le_bytes());
    bmp[22..26].copy_from_slice(&30_000u32.to_le_bytes());
    assert_eq!(picture::decode(&bmp).unwrap_err(), PictureError::TooLarge);
}

// Breaks (bug): a picture wider than a GPU texture shows as nothing; a huge file is read whole into memory.
#[test]
fn a_very_wide_picture_is_scaled_and_a_huge_file_is_not_read() {
    let dir = tempfile::tempdir().unwrap();
    let wide = DynamicImage::ImageRgb8(image::RgbImage::new(10_000, 20));
    let bytes = encoded(wide, ImageFormat::Png);
    let (picture, size) = picture::load(&common::write(dir.path(), "wide.png", &bytes)).unwrap();
    assert_eq!((picture.width, picture.height, size), (10_000, 20, bytes.len() as u64));
    assert_eq!(picture.pixels, (picture::MAX_SIDE, 16));
    assert_eq!(picture.rgba.len(), (picture::MAX_SIDE * 16 * 4) as usize);

    let huge = common::write(dir.path(), "huge.png", &bytes);
    std::fs::File::options().write(true).open(&huge).unwrap().set_len(picture::MAX_BYTES + 1).unwrap();
    assert_eq!(picture::load(&huge).unwrap_err(), PictureError::TooLarge);
    assert_eq!(picture::load(&dir.path().join("gone.png")).unwrap_err(), PictureError::Unreadable);
}

// Breaks (bug): "1024 KB", "0.0 GB".
#[test]
fn a_size_is_worded_in_the_unit_it_rounds_into() {
    let cases = [
        (0, "0 B"),
        (1_023, "1023 B"),
        (1_024, "1 KB"),
        (1_536, "2 KB"),
        (24_576, "24 KB"),
        (1_048_575, "1 MB"),
        (52_428_800, "50 MB"),
        (1_073_741_823, "1.0 GB"),
        (4_080_218_931, "3.8 GB"),
    ];
    for (bytes, words) in cases {
        assert_eq!(text::size(bytes), words, "{bytes}");
    }
}

// Breaks (bug): a small icon blown up, a large photo cropped or stretched, a picture off centre.
#[test]
fn a_picture_is_centred_and_scaled_down_only() {
    assert_eq!(picture::fit((100, 50), (500., 250.)), (200., 100., 100., 50.));
    assert_eq!(picture::fit((4000, 3000), (800., 800.)), (0., 100., 800., 600.));
    assert_eq!(picture::fit((300, 600), (800., 300.)), (325., 0., 150., 300.));
}

// Breaks (bug): the place under the pointer runs away while zooming, a drag shows empty room beside the picture or is
// remembered past the edge, or the zoom goes on without an end.
#[test]
fn a_zoom_keeps_the_place_under_the_pointer_and_a_drag_stops_at_the_edge() {
    let (picture, area) = ((400, 200), (400., 400.));
    let fitted = Zoom::default();
    assert_eq!((fitted.place(picture, area), fitted.scale(picture, area)), ((0., 100., 400., 200.), 1.));
    let twice = fitted.to(2., (100., 200.), picture, area);
    assert_eq!(twice.place(picture, area), (-100., 0., 800., 400.));
    let edge = twice.moved((5000., 50.), picture, area);
    assert_eq!(edge.place(picture, area), (0., 0., 800., 400.));
    let back = edge.moved((-10., 0.), picture, area).place(picture, area);
    assert!((back.0 + 10.).abs() < 0.01, "the drag starts at the edge: {back:?}");
    assert_eq!(twice.to(1., (0., 0.), picture, area).place(picture, area), (0., 100., 400., 200.));
    assert_eq!(twice.to(1000., (0., 0.), picture, area).scale(picture, area), 32.);
    assert_eq!(twice.to(0., (0., 0.), picture, area).scale(picture, area), 0.1);
    assert_eq!(fitted.moved((9., 9.), picture, area), fitted);
    assert_eq!(fitted.to(2., (0., 0.), picture, (0., 0.)), fitted, "an area not laid out yet");
}
