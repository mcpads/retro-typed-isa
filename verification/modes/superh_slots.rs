//! Slot instruction sets from SH-1/SH-2/SH-DSP p. 144 and SH-4 p. 130.
//! Use code fields directly. Reserved words are covered by the independent
//! SH word maps. User-mode privilege and FPU disable traps are separate.
use sh2::{Addressing, Location, MemoryLocation, Reference, Sh2};
use sh4::{AnalysisPoint, FloatBank, GeneralRegisterBank, Sh4Profile};
use typed_isa_core::{AccessKind, StaticSemantics};

fn forbidden(word: u16, sh4: bool) -> bool {
    let high = word >> 8;
    let reg = word & 0xf0ff;
    matches!(high, 0x89 | 0x8b | 0x8d | 0x8f | 0xa0..=0xbf | 0xc3)
        || matches!(reg, 0x0003 | 0x0023 | 0x400b | 0x402b)
        || matches!(word, 0x000b | 0x002b)
        || sh4
            && (matches!(high, 0x90..=0x9f | 0xd0..=0xdf | 0xc7) || matches!(reg, 0x4007 | 0x400e))
}

#[test]
fn sh2_slot_set() {
    let owner = sh2::decode_word(0xa010).unwrap();
    let mut count = 0;
    for word in 0..=u16::MAX {
        let denied = forbidden(word, false);
        let Ok(i) = sh2::decode_word(word) else {
            assert!(!denied, "{word:04x}");
            continue;
        };
        let mut facts = Sh2::semantics(&i, &0x1002).unwrap();
        let result = Sh2::refine_delay_slot(&owner, &i, &0x1002, &mut facts);
        assert_eq!(i.is_illegal_delay_slot(), denied, "{word:04x}");
        assert_eq!(result.is_err(), denied, "{word:04x}");
        count += usize::from(denied);
    }
    assert_eq!(count, 9538);
}

fn sh4_set<P>()
where
    P: Sh4Profile + StaticSemantics<AnalysisPoint = AnalysisPoint>,
{
    let owner = sh4::decode_word(0xa010, P::FPSCR).unwrap();
    let at =
        AnalysisPoint::for_profile::<P>(0x1002, GeneralRegisterBank::Primary, FloatBank::Primary);
    let mut count = 0;
    for word in 0..=u16::MAX {
        let denied = forbidden(word, true);
        let Ok(i) = sh4::decode_word(word, P::FPSCR) else {
            assert!(!denied, "{word:04x}");
            continue;
        };
        let mut facts = P::semantics(&i, &at).unwrap();
        let result = P::refine_delay_slot(&owner, &i, &at, &mut facts);
        assert_eq!(i.is_illegal_delay_slot(), denied, "{word:04x}");
        assert_eq!(result.is_err(), denied, "{word:04x}");
        count += usize::from(denied);
    }
    assert_eq!(count, 18018);
}

#[test]
fn sh4_slot_sets() {
    sh4_set::<sh4::Sh4Pr0Sz0>();
    sh4_set::<sh4::Sh4Pr0Sz1>();
    sh4_set::<sh4::Sh4Pr1Sz0>();
    sh4_set::<sh4::Sh4Pr1Sz1>();
}

// MOV / MOVA, SH-2 pp. 218 and 229. Work in mathematical integers
// until serialization. The address is a memory read only for the loads.
fn address(dest: i64, scale: i64, field: u16) -> u32 {
    let pc = dest + 2;
    let base = if scale == 4 { pc.div_euclid(4) * 4 } else { pc };
    (base + scale * i64::from(field)).rem_euclid(1 << 32) as u32
}

fn literal_pairs(pc: u32, word: u16, displacement: i64, conditional: bool) {
    let owner = sh2::decode_word(word).unwrap();
    let fall = i64::from(pc) + 4;
    let dest = fall + 2 * displacement;
    let at = pc.wrapping_add(2);
    for (base, scale, width) in [(0x9f00, 2, 2), (0xd100, 4, 4), (0xc700, 4, 0)] {
        for disp in 0..256 {
            let wanted = address(dest, scale, disp);
            let slot = sh2::decode_word(base | disp).unwrap();
            assert_eq!(slot.delay_slot_literal_address(dest as u32), Some(wanted));
            let mut facts = Sh2::semantics(&slot, &at).unwrap();
            let result = Sh2::refine_delay_slot(&owner, &slot, &at, &mut facts);
            if conditional && address(fall, scale, disp) != wanted {
                assert_eq!(
                    result,
                    Err(sh2::SemanticError::UnresolvedSlotAddress { location: at })
                );
                continue;
            }
            result.unwrap();
            let expected = if width == 0 {
                Reference::Address(wanted)
            } else {
                Reference::Memory {
                    address: wanted,
                    byte_len: width,
                }
            };
            assert_eq!(facts.control_flow.fallthrough, Some(fall as u32));
            assert_eq!(facts.static_references.len(), 1);
            assert_eq!(facts.static_references[0].target, expected);
            let mut memory = facts
                .location_accesses
                .iter()
                .filter_map(|a| match a.location {
                    Location::Memory(m) => Some((a.kind, m)),
                    _ => None,
                });
            assert_eq!(
                memory.next(),
                (width != 0).then_some((
                    AccessKind::Read,
                    MemoryLocation {
                        addressing: Addressing::PcRelative(wanted),
                        byte_len: width,
                    }
                ))
            );
            assert_eq!(memory.next(), None);
        }
    }
}

#[test]
fn sh2_direct_displacements_cross_the_literal_fields() {
    for pc in [0, 0xffff_fffe] {
        for disp in -2048..=2047 {
            for op in [0xa000, 0xb000] {
                literal_pairs(pc, op | (disp as u16 & 0xfff), disp, false);
            }
        }
        for disp in -128..=127 {
            for op in [0x8d00, 0x8f00] {
                literal_pairs(pc, op | (disp as u16 & 0xff), disp, true);
            }
        }
    }
}
