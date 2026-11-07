//! Images on canvases, stored apart from the document, which names them by id.

/// The image types a canvas keeps, told by their first bytes, never by name.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ImageType {
    Png,
    Jpeg,
    Gif,
    Webp,
}

impl ImageType {
    pub fn sniff(bytes: &[u8]) -> Option<Self> {
        if bytes.starts_with(b"\x89PNG\r\n\x1a\n") {
            Some(Self::Png)
        } else if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) {
            Some(Self::Jpeg)
        } else if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") {
            Some(Self::Gif)
        } else if bytes.len() >= 12 && bytes.starts_with(b"RIFF") && &bytes[8..12] == b"WEBP" {
            Some(Self::Webp)
        } else {
            None
        }
    }

    pub fn mime(self) -> &'static str {
        match self {
            Self::Png => "image/png",
            Self::Jpeg => "image/jpeg",
            Self::Gif => "image/gif",
            Self::Webp => "image/webp",
        }
    }

    pub fn from_mime(mime: &str) -> Option<Self> {
        [Self::Png, Self::Jpeg, Self::Gif, Self::Webp]
            .into_iter()
            .find(|kind| kind.mime() == mime)
    }
}

pub const MAX_IMAGE_BYTES: usize = 16 * 1024 * 1024;
pub const MAX_PREVIEW_BYTES: usize = 4 * 1024 * 1024;
pub const IMAGE_ID_LEN: usize = 32;

/// An image id: the start of its bytes' SHA-256, in lowercase hex.
pub fn is_image_id(id: &str) -> bool {
    id.len() == IMAGE_ID_LEN && id.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ImageBytes {
    pub kind: ImageType,
    pub bytes: Vec<u8>,
}

impl ImageBytes {
    /// Bytes of a known type within `max`.
    pub fn read(bytes: Vec<u8>, max: usize) -> Option<Self> {
        if bytes.len() > max {
            return None;
        }
        ImageType::sniff(&bytes).map(|kind| Self { kind, bytes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn types_are_told_by_their_first_bytes() {
        assert_eq!(
            ImageType::sniff(b"\x89PNG\r\n\x1a\nrest"),
            Some(ImageType::Png)
        );
        assert_eq!(
            ImageType::sniff(&[0xFF, 0xD8, 0xFF, 0xE0]),
            Some(ImageType::Jpeg)
        );
        assert_eq!(ImageType::sniff(b"GIF89a..."), Some(ImageType::Gif));
        assert_eq!(ImageType::sniff(b"GIF87a..."), Some(ImageType::Gif));
        assert_eq!(
            ImageType::sniff(b"RIFF\0\0\0\0WEBPVP8 "),
            Some(ImageType::Webp)
        );
    }

    #[test]
    fn anything_else_is_refused() {
        for bytes in [
            &b"<svg xmlns='http://www.w3.org/2000/svg'/>"[..],
            b"<!doctype html>",
            b"RIFF\0\0\0\0WAVE",
            b"RIFF",
            b"\x89PN",
            b"",
        ] {
            assert_eq!(ImageType::sniff(bytes), None, "{bytes:?}");
        }
    }

    #[test]
    fn a_type_round_trips_through_its_mime() {
        for kind in [
            ImageType::Png,
            ImageType::Jpeg,
            ImageType::Gif,
            ImageType::Webp,
        ] {
            assert_eq!(ImageType::from_mime(kind.mime()), Some(kind));
        }
        assert_eq!(ImageType::from_mime("image/svg+xml"), None);
    }

    #[test]
    fn ids_are_32_lowercase_hex_digits() {
        assert!(is_image_id("0123456789abcdef0123456789abcdef"));
        assert!(!is_image_id("0123456789ABCDEF0123456789abcdef"));
        assert!(!is_image_id("0123456789abcdef0123456789abcde"));
        assert!(!is_image_id("../../../etc/passwd/aaaaaaaaaaaaaa"));
        assert!(!is_image_id(""));
    }

    #[test]
    fn bytes_are_read_only_when_known_and_small_enough() {
        let png = b"\x89PNG\r\n\x1a\n0123".to_vec();
        assert_eq!(
            ImageBytes::read(png.clone(), 12).map(|i| i.kind),
            Some(ImageType::Png)
        );
        assert_eq!(ImageBytes::read(png, 11), None);
        assert_eq!(ImageBytes::read(b"<svg/>".to_vec(), 100), None);
    }
}
