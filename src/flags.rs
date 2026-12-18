//! Country flags: 48×36 PNG images of flagcdn in `assets/flags.bin`
//! (built by `tools/flags.py`; the layout is in that script). Embedded, read
//! only for the countries shown, each made into an `Image` once.

use std::collections::HashMap;
use std::sync::{Arc, LazyLock, Mutex};

use gpui_kit::{AnyElement, Image, ImageFormat, IntoElement, Styled, img, px};

use crate::geo::Country;

static TABLE: &[u8] = include_bytes!("../assets/flags.bin");
const MAGIC: &[u8; 8] = b"QZFLAG1\0";
const ENTRY: usize = 10;

static IMAGES: LazyLock<Mutex<HashMap<Country, Option<Arc<Image>>>>> =
    LazyLock::new(Default::default);

/// The PNG of a country's flag.
fn png(country: Country) -> Option<&'static [u8]> {
    if TABLE.get(..8)? != MAGIC {
        return None;
    }
    let count = u16::from_le_bytes([TABLE[8], TABLE[9]]) as usize;
    let entries = TABLE.get(10..10 + count * ENTRY)?;
    let data = &TABLE[10 + count * ENTRY..];
    let code = country.code().as_bytes();
    let (mut low, mut high) = (0, count);
    while low < high {
        let mid = (low + high) / 2;
        let entry = &entries[mid * ENTRY..(mid + 1) * ENTRY];
        match entry[..2].cmp(code) {
            std::cmp::Ordering::Less => low = mid + 1,
            std::cmp::Ordering::Greater => high = mid,
            std::cmp::Ordering::Equal => {
                let offset = u32::from_le_bytes(entry[2..6].try_into().ok()?) as usize;
                let len = u32::from_le_bytes(entry[6..10].try_into().ok()?) as usize;
                return data.get(offset..offset + len);
            }
        }
    }
    None
}

/// The flag of a country, as an image for `img`.
pub fn image(country: Country) -> Option<Arc<Image>> {
    let mut images = IMAGES.lock().unwrap_or_else(|e| e.into_inner());
    images
        .entry(country)
        .or_insert_with(|| {
            png(country).map(|bytes| Arc::new(Image::from_bytes(ImageFormat::Png, bytes.to_vec())))
        })
        .clone()
}

/// A flag sized to the text: 4:3, rounded a little, with a faint edge so
/// white flags show on a white card. Nothing when there is no flag.
pub fn flag(country: Country, height: f32) -> Option<AnyElement> {
    let image = image(country)?;
    let h = crate::theme::sc(height);
    Some(
        img(image)
            .flex_none()
            .h(h)
            .w(h * (4.0 / 3.0))
            .rounded(px(2.))
            .into_any_element(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_country_has_a_flag() {
        let all = crate::geo::all();
        assert!(all.len() > 200);
        for country in all {
            let png = png(country).unwrap_or_else(|| panic!("no flag for {}", country.code()));
            assert!(png.starts_with(b"\x89PNG"), "{}", country.code());
        }
        assert!(png(Country::parse("ZZ").unwrap()).is_none());
    }
}
