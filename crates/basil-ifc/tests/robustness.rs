//! An architect's file can be truncated, corrupted or not IFC at all. Reading it returns an error
//! or a list, and never panics: in the browser a panic takes the whole viewer down.

#![cfg(not(target_arch = "wasm32"))]

use proptest::prelude::*;

const IFC4: &[u8] = include_bytes!("data/Building-Architecture-IFC4.ifc");

proptest! {
    #![proptest_config(ProptestConfig::with_cases(1000))]

    #[test]
    fn arbitrary_bytes_never_panic(bytes in proptest::collection::vec(any::<u8>(), 0..4096)) {
        let _ = basil_ifc::products(&bytes);
        let _ = basil_ifc::product_properties(&bytes);
    }

    #[test]
    fn a_truncated_file_never_panics(len in 0..IFC4.len()) {
        let _ = basil_ifc::products(&IFC4[..len]);
        let _ = basil_ifc::product_properties(&IFC4[..len]);
    }

    #[test]
    fn a_corrupted_file_never_panics(
        edits in proptest::collection::vec((0..IFC4.len(), any::<u8>()), 1..16)
    ) {
        let mut bytes = IFC4.to_vec();
        for (at, byte) in edits {
            bytes[at] = byte;
        }
        let _ = basil_ifc::products(&bytes);
        let _ = basil_ifc::product_properties(&bytes);
    }
}
