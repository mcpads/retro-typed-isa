//! ARM DDI 0100I A7.1.49–50, A5.4. Byte spans here depend on the
//! raw P/U/load fields, register count and the physical SP bank.
use super::*;
use arm7tdmi::{Arm7TdmiThumb as T4, BlockAddressing::*};
use arm946e_s::Arm946EsThumb as T5;
use typed_isa_core::{
    AccessOccurrence::Always as Unconditional,
    StorageRelation::{Disjoint, Overlapping, Same},
};

const MODES: [ProcessorMode; 8] = [
    User, System, Fiq, Irq, Supervisor, Abort, Undefined, Unknown,
];

#[test]
fn each_thumb_stack_list_matches_its_arm_equivalent() {
    let mut wrong = [0; 2];
    for mode in MODES {
        let sp = location(mode, 13);
        for pop in [false, true] {
            for list in 1u16..512 {
                let raw = (if pop { 0xbc00 } else { 0xb400 } | list).to_le_bytes();
                // R = bit 8. Select PC on load, LR on store.
                let mut mask = u32::from(list & 255);
                if list & 256 != 0 {
                    mask |= if pop { 0x8000 } else { 0x4000 };
                }
                let full = (if pop { 0xe8bd0000 } else { 0xe92d0000 } | mask).to_le_bytes();
                let a = AnalysisPoint::arm(PC, mode);
                let t = AnalysisPoint::thumb(PC, mode);
                let expected = Location::Memory(MemoryLocation {
                    address: MemoryAddress::ArmBlock {
                        base: sp,
                        addressing: if pop { IncrementAfter } else { DecrementBefore },
                    },
                    width: MemoryWidth::Known(4 * list.count_ones() as u8),
                });
                for (j, (arm, thumb)) in [
                    (
                        V4::decode_with_semantics(&full, &a).unwrap().1,
                        T4::decode_with_semantics(&raw, &t).unwrap().1,
                    ),
                    (
                        V5::decode_with_semantics(&full, &a).unwrap().1,
                        T5::decode_with_semantics(&raw, &t).unwrap().1,
                    ),
                ]
                .into_iter()
                .enumerate()
                {
                    for (f, is_thumb) in [(arm, false), (thumb, true)] {
                        let mut seen = 0u32;
                        let mut inputs = Vec::new();
                        let mut memory = Vec::new();
                        for access in f.location_accesses {
                            assert_eq!(access.occurrence, Unconditional);
                            match access.location {
                                Location::Memory(_) => memory.push((access.kind, access.location)),
                                Location::Register(r) if r == sp => inputs.push(access.kind),
                                Location::Register(r) => {
                                    let n = (0..16).find(|&n| location(mode, n) == r).unwrap();
                                    assert_eq!(access.kind, if pop { Write } else { Read });
                                    seen |= 1 << n;
                                }
                                _ => {}
                            }
                        }
                        assert_eq!(seen, mask, "{full:02x?} {is_thumb}");
                        assert_eq!(inputs, [Read, Write]);
                        let correct = memory == [(if pop { Read } else { Write }, expected)];
                        if !is_thumb {
                            assert!(correct, "{full:02x?} {memory:?}");
                        }
                        wrong[j] += usize::from(!correct);
                    }
                }
            }
        }
    }
    assert_eq!(wrong, [0, 0]);
}

#[test]
fn all_four_block_modes_compare_relative_to_the_selected_bank() {
    let mut intervals = Vec::new();
    for mode in MODES {
        let at = AnalysisPoint::arm(PC, mode);
        for n in 1..=16i32 {
            for (bits, start) in [(0, 4 - n * 4), (1, 0), (2, -n * 4), (3, 4)] {
                // STM with no base update or User override.
                let word = 0xe80d0000u32 | bits << 23 | ((1u32 << n) - 1);
                let f = V4::decode_with_semantics(&word.to_le_bytes(), &at)
                    .unwrap()
                    .1;
                let memory = f
                    .location_accesses
                    .iter()
                    .find(|a| matches!(a.location, Location::Memory(_)))
                    .unwrap();
                intervals.push((location(mode, 13), start..start + 4 * n, memory.location));
            }
        }
    }
    assert_eq!(intervals.len(), 512);
    let mut wrong = [0; 4];
    for (reg, a, left) in &intervals {
        for (other, b, right) in &intervals {
            let (i, expected) = if reg != other {
                (0, typed_isa_core::StorageRelation::Unknown)
            } else if a == b {
                (1, Same)
            } else if a.end <= b.start || b.end <= a.start {
                (2, Disjoint)
            } else {
                (3, Overlapping)
            };
            let got = V4::storage_relation(left, right);
            assert_eq!(got, V5::storage_relation(left, right));
            wrong[i] += usize::from(got != expected);
        }
    }
    assert_eq!(wrong, [0; 4]);
}
