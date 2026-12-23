use objc2::MainThreadMarker;
use objc2_app_kit::{NSFontManager, NSFontTraitMask};
use serde::Serialize;

#[derive(Debug, Serialize)]
pub struct Font {
    family: String,
    name: String,
    /// Has the characters that written Cantonese needs and many Chinese fonts lack.
    cantonese: bool,
}

pub fn installed(mtm: MainThreadMarker) -> Vec<Font> {
    let manager = NSFontManager::sharedFontManager(mtm);
    manager
        .availableFontFamilies()
        .iter()
        .filter_map(|family| {
            let font =
                manager.fontWithFamily_traits_weight_size(&family, NSFontTraitMask(0), 5, 12.0)?;
            let covered = font.coveredCharacterSet();
            Some(Font {
                name: manager
                    .localizedNameForFamily_face(&family, None)
                    .to_string(),
                family: family.to_string(),
                cantonese: "嘅咗喺哋冇嚟啲"
                    .chars()
                    .all(|c| covered.longCharacterIsMember(c as u32)),
            })
        })
        .collect()
}
