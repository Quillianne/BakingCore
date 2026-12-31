//! The picture of a plugin in the list of the catalogue. It is in the folder of
//! the catalogue, so that a reviewer sees it and that it can change without a new
//! version of the plugin.

use base64::{Engine, prelude::BASE64_STANDARD};
use imagesize::ImageType;

/// The list shows many of them at once.
pub const MAX_SIZE: usize = 300 * 1024;
const MIN_WIDTH: usize = 640;
const MAX_WIDTH: usize = 1920;

/// A file that can be shown as a cover.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Cover<'a> {
    bytes: &'a [u8],
    kind: Kind,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Png,
    Jpeg,
    Webp,
}

impl<'a> Cover<'a> {
    /// Its content decides its type, and not its name.
    pub fn read(bytes: &'a [u8]) -> Result<Self, &'static str> {
        if bytes.len() > MAX_SIZE {
            return Err("the file is larger than 300 KiB");
        }
        let kind = match imagesize::image_type(bytes) {
            Ok(ImageType::Png) => Kind::Png,
            Ok(ImageType::Jpeg) => Kind::Jpeg,
            Ok(ImageType::Webp) => Kind::Webp,
            _ => return Err("only PNG, JPEG and WebP are shown"),
        };
        let size = imagesize::blob_size(bytes).map_err(|_| "the file is damaged")?;
        if !(MIN_WIDTH..=MAX_WIDTH).contains(&size.width) || size.width * 9 != size.height * 16 {
            return Err("its size must be in 16:9, from 640 × 360 to 1920 × 1080 pixels");
        }
        Ok(Self { bytes, kind })
    }

    /// The end of the name of its file.
    pub fn extension(&self) -> &'static str {
        match self.kind {
            Kind::Png => "png",
            Kind::Jpeg => "jpg",
            Kind::Webp => "webp",
        }
    }

    /// The whole picture, as a `data:` address.
    pub fn address(&self) -> String {
        let kind = match self.kind {
            Kind::Png => "png",
            Kind::Jpeg => "jpeg",
            Kind::Webp => "webp",
        };
        format!(
            "data:image/{kind};base64,{}",
            BASE64_STANDARD.encode(self.bytes)
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The beginning of a PNG file, which is enough to recognise it.
    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut bytes = b"\x89PNG\r\n\x1a\n\0\0\0\rIHDR".to_vec();
        bytes.extend(width.to_be_bytes());
        bytes.extend(height.to_be_bytes());
        bytes.extend(b"\x08\x06\0\0\0\0\0\0\0");
        bytes
    }

    #[test]
    fn takes_only_pictures_of_the_right_shape() {
        let bytes = png(960, 540);
        let cover = Cover::read(&bytes).unwrap();
        assert_eq!(cover.extension(), "png");
        assert!(cover.address().starts_with("data:image/png;base64,iVBOR"));
        for (width, height) in [(320, 180), (960, 541), (3840, 2160), (0, 0)] {
            assert!(Cover::read(&png(width, height)).is_err(), "{width}");
        }
        assert!(Cover::read(b"<svg xmlns='http://www.w3.org/2000/svg'/>").is_err());
        let mut heavy = png(960, 540);
        heavy.resize(MAX_SIZE + 1, 0);
        assert!(Cover::read(&heavy).is_err());
    }
}
