use program_analysis::{
    ByteSpan,
    calls::{
        Contract, Function, Permit,
        aliases::AliasError,
        storage::{StackPlacement, StackTarget},
        verify_psx_with_words,
    },
    memory::StorageWindow,
};
use psx_r3000a::decode_word;

fn main() {
    let body = [
        (0x100, decode_word(0x03e0_0008, 0x100).unwrap()), // JR ra
        (0x104, decode_word(0xac00_1700, 0x104).unwrap()), // SW zero,0x1700(zero)
    ];
    let proof = verify_psx_with_words(
        &[Function::new(0x100, &body, Contract::default())],
        8,
        &[],
        &[0x700],
        |_| Permit::Disjoint,
    )
    .unwrap()
    .graph;
    // The logical check relies on our physical disjointness promise.
    proof.verify_words_untouched(0x100, &[0x700]).unwrap();

    let check = |offset| {
        let windows = [
            StorageWindow {
                logical: ByteSpan::new(0, 0x1700).unwrap(),
                space: 0,
                offset: 0,
            },
            StorageWindow {
                logical: ByteSpan::new(0x1700, 4).unwrap(),
                space: 0,
                offset,
            },
        ];
        let placement = StackPlacement {
            sp: 0x2000,
            allocation: ByteSpan::ALL,
            windows: &windows,
            protected: &[],
        };
        proof.verify_words_untouched_mapped(0x100, &[0x700], 0, placement)
    };
    for offset in [0x700, 0x703] {
        assert!(matches!(
            check(offset),
            Err(AliasError::Alias {
                site: 0x104,
                target: StackTarget::Word(0x700),
                ..
            })
        ));
    }
    for offset in [0x704, 0x1700] {
        let checked = check(offset).unwrap();
        assert_eq!(checked.stores[0].bytes, ByteSpan::new(0x1700, 4).unwrap());
    }
}
