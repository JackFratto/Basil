//! An architect's file can be truncated, corrupted or not IFC at all. Reading it returns an error
//! or a list, and never panics: in the browser a panic takes the whole viewer down.

#![cfg(not(target_arch = "wasm32"))]

use proptest::prelude::*;

/// The second has openings to cut.
const FILES: [&[u8]; 2] = [
    include_bytes!("data/Building-Architecture-IFC4.ifc"),
    include_bytes!("data/TurnedStudio.ifc"),
];

fn read(bytes: &[u8]) {
    let _ = basil_ifc::products(bytes);
    let _ = basil_ifc::product_properties(bytes);
    let _ = basil_ifc::import(bytes, basil_core::Timestamp(0));
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        read(&bytes);
    }

    #[test]
    fn a_truncated_file_never_panics(file in 0..FILES.len(), end in any::<prop::sample::Index>()) {
        let bytes = FILES[file];
        read(&bytes[..end.index(bytes.len())]);
    }

    #[test]
    fn a_corrupted_file_never_panics(
        file in 0..FILES.len(),
        edits in proptest::collection::vec((any::<prop::sample::Index>(), any::<u8>()), 1..16)
    ) {
        let mut bytes = FILES[file].to_vec();
        for (at, byte) in edits {
            let at = at.index(bytes.len());
            bytes[at] = byte;
        }
        read(&bytes);
    }
}
