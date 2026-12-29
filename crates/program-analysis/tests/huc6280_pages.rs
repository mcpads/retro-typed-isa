//! Hudson HuC6280 Hardware Manual §2.2, tables 2-2-1 and 2-2-2.
//! The reset example specifies FFFE/FFFF in physical page zero.
//! <https://www.scribd.com/document/813650886/HuC6280-CMOS-8-bit-Microprocessor-Hardware-Manual>
#![cfg(feature = "huc6280")]

use huc6280::{Mnemonic, SemanticError, decode_bytes};
use program_analysis::{
    ByteSpan,
    memory::{
        Policy, StorageError, StorageWindow,
        block::{Block, MappedViolation, Phase, Saved},
        huc6280::{PageError, PageMap},
    },
};

fn span(first: u32, width: u32) -> ByteSpan {
    ByteSpan::new(first, width).unwrap()
}

#[test]
fn reset_vector_uses_the_explicit_mpr7_and_preserves_bits_zero_through_twelve() {
    let mut mpr = [None; 8];
    let unknown = PageMap::new(mpr);
    assert_eq!(unknown.bus(0xfffe), Err(PageError::Unmapped(0xfffe)));
    mpr[7] = Some(0);
    let reset = PageMap::new(mpr);
    assert_eq!(reset.bus(0xfffe), Ok(0x001ffe));
    assert_eq!(reset.bus(0xffff), Ok(0x001fff));
    assert_eq!(reset.bus(0xdfff), Err(PageError::Unmapped(0xdfff)));
    let set = reset
        .after_tam(&decode_bytes(&[0x53, 0x80]).unwrap(), Some(0xff))
        .unwrap();
    assert_eq!(set.bus(0xffff), Ok(0x1fffff));
    assert_eq!(reset.bus(0xffff), Ok(0x001fff));
}

#[test]
fn partial_spans_keep_page_boundaries_mirrors_and_holes() {
    let mut mpr = [None; 8];
    mpr[0] = Some(0x80);
    mpr[1] = Some(0x80);
    mpr[2] = Some(0x81);
    mpr[7] = Some(0xff);
    let map = PageMap::new(mpr);
    let view = |logical, offset| StorageWindow {
        logical,
        offset,
        space: 7,
    };
    assert_eq!(
        map.project(span(0x1ffe, 0x2004), 7).unwrap(),
        [
            view(span(0x1ffe, 2), 0x101ffe),
            view(span(0x2000, 0x2000), 0x100000),
            view(span(0x4000, 2), 0x102000),
        ]
    );
    assert_eq!(
        map.windows(7),
        [
            view(span(0, 0x2000), 0x100000),
            view(span(0x2000, 0x2000), 0x100000),
            view(span(0x4000, 0x2000), 0x102000),
            view(span(0xe000, 0x2000), 0x1fe000),
        ]
    );
    assert_eq!(
        map.project(span(0, 65536), 7),
        Err(PageError::Unmapped(0x6000))
    );
    assert_eq!(
        map.project(span(0x6789, 2), 7),
        Err(PageError::Unmapped(0x6789))
    );
    for bad in [span(0xffff, 2), span(65536, 1), ByteSpan::ALL] {
        assert_eq!(map.project(bad, 7), Err(PageError::Range(bad)));
    }
    let all = PageMap::new([Some(0xff); 8]);
    assert_eq!(all.project(span(0, 65536), 7).unwrap().len(), 8);
}

// The HuC6280 TMA/TAM supplement documents TAM #$41 and the TMA #0
// latch. The ISA does not model the latch or unspecified combinations.
// https://github.com/pce-devel/huc/wiki/HuC6280-Instruction-Set
#[test]
fn tam_forgets_only_selected_banks_and_tma_requires_one_selector() {
    let tam = |mask| decode_bytes(&[0x53, mask]).unwrap();
    let tma = |mask| decode_bytes(&[0x43, mask]).unwrap();
    let map = PageMap::new([Some(5); 8]);
    assert_eq!(map.after_tam(&tam(0), None), Ok(map));
    let known = map.after_tam(&tam(0x41), Some(9)).unwrap();
    let mut registers = [Some(5); 8];
    registers[0] = Some(9);
    registers[6] = Some(9);
    assert_eq!(known.registers(), registers);
    assert_eq!(known.tma(&tma(0x40)), Ok(Some(9)));
    let partial = known.after_tam(&tam(0x81), None).unwrap();
    registers[0] = None;
    registers[7] = None;
    assert_eq!(partial.registers(), registers);
    assert_eq!(partial.tma(&tma(1)), Ok(None));
    for mask in [0, 0x41, 0xff] {
        assert_eq!(
            partial.tma(&tma(mask)),
            Err(PageError::Semantics(
                SemanticError::UnspecifiedMappingRead { mask }
            ))
        );
    }
    assert_eq!(
        map.after_tam(&tma(1), None),
        Err(PageError::Expected(Mnemonic::Tam))
    );
    assert_eq!(map.tma(&tam(1)), Err(PageError::Expected(Mnemonic::Tma)));
}

fn tii(bytes: [u8; 7]) -> Block {
    Block::huc6280(&decode_bytes(&bytes).unwrap(), 0).unwrap()
}

fn permit() -> Policy<'static> {
    Policy {
        readable: &[ByteSpan::ALL],
        writable: &[ByteSpan::ALL],
        protected: &[],
    }
}

#[test]
fn a_payload_write_can_alias_the_saved_x_byte_before_the_first_pull() {
    let mut mpr = [None; 8];
    mpr[1] = Some(0x23);
    mpr[2] = Some(0x23);
    mpr[3] = Some(0x44);
    let windows = PageMap::new(mpr).windows(11);
    // S=0 saves Y,A,X at $2100,$21ff,$21fe. TII $6002,$41fe,3
    // writes X's mirror first, followed by A's and an unrelated byte.
    let block = tii([0x73, 2, 0x60, 0xfe, 0x41, 3, 0]);
    assert!(block.first_dependency().is_none());
    block.verify_mapped_memory(&windows, &permit()).unwrap();
    let pair = block.first_mapped_dependency(&windows).unwrap().unwrap();
    assert_eq!((pair.space, pair.offset), (11, 0x461fe));
    assert_eq!(
        (pair.writer.phase, pair.reader.phase),
        (Phase::Payload(0), Phase::Restore(Saved::X))
    );
    let protect = Policy {
        protected: &[span(0x41fe, 1)],
        ..permit()
    };
    assert!(matches!(
        block.verify_mapped_memory(&windows, &protect),
        Err(MappedViolation::Alias { event, alias: 0x41fe, region: 0 })
            if event.phase == Phase::Save(Saved::X)
    ));
}

#[test]
fn every_read_and_late_write_needs_a_map_even_after_a_known_conflict() {
    let mut mpr = [None; 8];
    mpr[1] = Some(3);
    mpr[2] = Some(3);
    let map = PageMap::new(mpr);
    let block = tii([0x73, 0xff, 0x5f, 0, 0x40, 2, 0]);
    assert_eq!(
        block.verify_mapped_memory(&map.windows(1), &permit()),
        Err(MappedViolation::Storage(StorageError::Unmapped(0x6000)))
    );
    // Read the mirror of the saved X before reaching the missing MPR4.
    let block = tii([0x73, 0xfe, 0x41, 0xff, 0x7f, 2, 0]);
    mpr[3] = Some(4);
    assert_eq!(
        block.first_mapped_dependency(&PageMap::new(mpr).windows(1)),
        Err(StorageError::Unmapped(0x8000))
    );
}
