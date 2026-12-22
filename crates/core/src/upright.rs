//! Pictures the way up they were taken. A camera keeps a photo as its sensor saw it, with a note of how
//! to turn it to show it (EXIF's orientation, 1 to 8); a decoder gives the pixels as they are kept.
//! Android's decoder leaves them so for every kind of file (its apps ask the platform for the note and
//! turn them with [`picture_upright`]), as this app's own does ([`read_upright`], the desktop's). The
//! iPad's turns them itself, and never comes here.

use std::io::Cursor;

use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder as _, ImageReader, ImageResult};

use crate::ThumbnailImage;

/// The picture file `bytes` holds, turned upright as it says.
pub fn read_upright(bytes: &[u8]) -> ImageResult<DynamicImage> {
    let mut decoder = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?.into_decoder()?;
    let turn = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder)?;
    picture.apply_orientation(turn);
    Ok(picture)
}

/// The picture file at `path`, turned upright as it says.
pub fn open_upright(path: &std::path::Path) -> ImageResult<DynamicImage> {
    read_upright(&std::fs::read(path)?)
}

/// `image`, its pixels as its file keeps them, turned upright: `orientation` is what the file says
/// (EXIF's, 1 to 8). As it is for 1, or anything that isn't one of them.
#[uniffi::export]
pub fn picture_upright(image: ThumbnailImage, orientation: u8) -> ThumbnailImage {
    let turn = Orientation::from_exif(orientation).unwrap_or(Orientation::NoTransforms);
    let whole = u64::from(image.width) * u64::from(image.height) * 4 == image.rgba.len() as u64;
    if turn == Orientation::NoTransforms || !whole {
        return image;
    }
    let ThumbnailImage { width, height, rgba } = image;
    let Some(pixels) = image::RgbaImage::from_raw(width, height, rgba) else {
        return ThumbnailImage { width: 0, height: 0, rgba: Vec::new() };
    };
    let mut picture = DynamicImage::ImageRgba8(pixels);
    picture.apply_orientation(turn);
    ThumbnailImage { width: picture.width(), height: picture.height(), rgba: picture.into_rgba8().into_raw() }
}

/// Whether a picture kept as `orientation` says stands on its side: upright, its width is the height kept.
#[uniffi::export]
pub fn picture_on_its_side(orientation: u8) -> bool {
    (5..=8).contains(&orientation)
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORNERS: [[u8; 3]; 4] = [[230, 30, 30], [30, 200, 30], [30, 30, 230], [220, 220, 40]];

    /// The colour nearest `at` of [`CORNERS`].
    fn corner_like(at: [u8; 4]) -> usize {
        let far = |c: &[u8; 3]| c.iter().zip(at).map(|(a, b)| i32::from(a.abs_diff(b)).pow(2)).sum::<i32>();
        (0..4).min_by_key(|&i| far(&CORNERS[i])).unwrap()
    }

    /// Where a picture's corners (top left, top right, bottom left, bottom right) came to.
    fn corners(width: u32, height: u32, rgba: &[u8]) -> [usize; 4] {
        let at = |x: u32, y: u32| corner_like(rgba.as_chunks::<4>().0[(y * width + x) as usize]);
        [at(4, 4), at(width - 5, 4), at(4, height - 5), at(width - 5, height - 5)]
    }

    /// The upright picture (48 by 32, a colour in each quarter) as a camera noting `orientation` keeps it:
    /// each kept pixel from where EXIF's table says it shows.
    fn kept(orientation: u8) -> image::RgbImage {
        let (w, h) = (48u32, 32u32);
        let (kw, kh) = if picture_on_its_side(orientation) { (h, w) } else { (w, h) };
        image::RgbImage::from_fn(kw, kh, |c, r| {
            // the kept row and column's place in the picture as it shows
            let (x, y) = match orientation {
                2 => (w - 1 - c, r),
                3 => (w - 1 - c, h - 1 - r),
                4 => (c, h - 1 - r),
                5 => (r, c),
                6 => (w - 1 - r, c),
                7 => (w - 1 - r, h - 1 - c),
                8 => (r, h - 1 - c),
                _ => (c, r),
            };
            image::Rgb(CORNERS[(usize::from(y >= h / 2)) * 2 + usize::from(x >= w / 2)])
        })
    }

    /// `picture` as a JPEG with EXIF's orientation `orientation` in it.
    fn jpeg(picture: &image::RgbImage, orientation: u8) -> Vec<u8> {
        let mut bytes = Vec::new();
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 95).encode_image(picture).unwrap();
        let mut exif = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0".to_vec();
        exif.extend([orientation, 0, 0, 0, 0, 0, 0]);
        let mut with = bytes[..2].to_vec();
        with.extend([0xff, 0xe1]);
        with.extend(((exif.len() + 2) as u16).to_be_bytes());
        with.extend(exif);
        with.extend(&bytes[2..]);
        with
    }

    /// A camera's photo reads upright whichever of the eight ways it was kept, by the desktop's reader
    /// and by the turn the Android apps make of their decoder's pixels.
    #[test]
    fn a_photo_shows_upright_whichever_way_the_camera_kept_it() {
        for orientation in 1..=8u8 {
            let picture = kept(orientation);
            let read = read_upright(&jpeg(&picture, orientation)).unwrap().into_rgba8();
            assert_eq!(read.dimensions(), (48, 32), "{orientation}");
            assert_eq!(corners(48, 32, read.as_raw()), [0, 1, 2, 3], "{orientation}");

            let rgba = DynamicImage::ImageRgb8(picture.clone()).into_rgba8().into_raw();
            let image = ThumbnailImage { width: picture.width(), height: picture.height(), rgba };
            let up = picture_upright(image, orientation);
            assert_eq!((up.width, up.height), (48, 32), "{orientation}");
            assert_eq!(corners(48, 32, &up.rgba), [0, 1, 2, 3], "{orientation}");
        }
    }

    /// One that says nothing, or no way there is, stays as it is; so do pixels that aren't its size.
    #[test]
    fn a_picture_with_no_way_up_told_stays_as_it_is() {
        let image = |rgba| ThumbnailImage { width: 2, height: 1, rgba };
        for (orientation, len) in [(0, 8), (1, 8), (9, 8), (6, 7)] {
            let was = image((0..len).collect::<Vec<u8>>());
            assert_eq!(picture_upright(was.clone(), orientation), was, "{orientation}");
        }
        let mut png = Vec::new();
        let plain = image::RgbaImage::from_fn(3, 2, |x, y| image::Rgba([x as u8, y as u8, 7, 90]));
        plain.write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png).unwrap();
        assert_eq!(read_upright(&png).unwrap().into_rgba8(), plain);
    }
}
