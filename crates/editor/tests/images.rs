//! Images by name and magic bytes.

mod common;

use common::{open, text_of, write};
use editor::file::{OpenReason, Opened};

const PNG: &[u8] = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR";
const JPEG: &[u8] = b"\xFF\xD8\xFF\xE0\0\x10JFIF\0";
const GIF: &[u8] = b"GIF89a\x01\0\x01\0\0\0";
const WEBP: &[u8] = b"RIFF\x1a\0\0\0WEBPVP8 ";
const BMP: &[u8] = b"BM\x1e\0\0\0\0\0\0\0\x1a\0\0\0";
const TIFF_LE: &[u8] = b"II*\0\x08\0\0\0\0\0";
const TIFF_BE: &[u8] = b"MM\0*\0\0\0\x08\0\0";
const ICO: &[u8] = b"\0\0\x01\0\x01\0\x10\x10\0\0";
const PBM: &[u8] = b"P4\n8 1\n\xAA";
const PGM: &[u8] = b"P5\n1 1\n255\n\x7F";
const PPM: &[u8] = b"P6\n1 1\n255\n\x01\x02\x03";

// Bug caught: an image refused as binary, or an extension missing from the family. Breaks it: dropping one
// extension or magic from the table (a bug).
#[test]
fn every_image_extension_with_its_magic_bytes_is_an_image() {
    let dir = tempfile::tempdir().unwrap();
    let cases: [(&str, &[u8]); 15] = [
        ("a.png", PNG),
        ("a.jpg", JPEG),
        ("a.jpeg", JPEG),
        ("a.gif", GIF),
        ("a.webp", WEBP),
        ("a.bmp", BMP),
        ("a.tif", TIFF_LE),
        ("a.tiff", TIFF_BE),
        ("a.ico", ICO),
        ("a.pbm", PBM),
        ("a.pgm", PGM),
        ("a.ppm", PPM),
        ("a.pnm", PPM),
        ("b.tiff", TIFF_LE),
        ("b.tif", TIFF_BE),
    ];
    for (name, bytes) in cases {
        let got = open(&write(dir.path(), name, bytes));
        assert_eq!(got, Ok(Opened::Image), "{name}");
    }
}

// Bug caught: text named `.png` opened as a picture. The message is the one of `NotImage`.
#[test]
fn an_image_extension_with_other_content_is_not_an_image() {
    let dir = tempfile::tempdir().unwrap();
    let path = write(dir.path(), "broken.png", b"this is just text\n");
    let err = open(&path).unwrap_err();
    assert_eq!((err.reason, err.path), (OpenReason::NotImage, path));
}

// Bug caught: the class decided by the magic bytes alone (a PNG named `.txt` shown as a picture).
#[test]
fn png_bytes_under_a_text_name_are_not_text() {
    let dir = tempfile::tempdir().unwrap();
    let err = open(&write(dir.path(), "x.txt", PNG)).unwrap_err();
    assert_eq!(err.reason, OpenReason::NotText);
}

// Bug caught: SVG opened as an image (it is text, edited as text).
#[test]
fn svg_is_text() {
    let dir = tempfile::tempdir().unwrap();
    let svg = "<svg xmlns=\"http://www.w3.org/2000/svg\"/>\n";
    let (text, _) = text_of(&write(dir.path(), "logo.svg", svg.as_bytes()));
    assert_eq!(text, svg);
}
