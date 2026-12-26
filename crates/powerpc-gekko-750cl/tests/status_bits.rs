// IBM Gekko and 750CL instruction descriptions for MCRFS, MTFSB0/1,
// MTFSF(I), FMR., PS_MR. and RFI. PowerPC Programming Environments
// Manual table 2-4 numbers the most significant bit of the FPSCR as zero.
use powerpc_gekko_750cl::{
    AnalysisPoint, ConditionRegisterField, ImplicitState, InstructionSemantics, Location as L,
    PowerPc750Cl, PowerPcGekko,
};
use typed_isa_core::{
    AccessKind::{self, Read, Write},
    AccessOccurrence::{self, Always},
    StaticSemantics, StorageRelation as S,
};

fn both(w: u32) -> [InstructionSemantics; 2] {
    let bytes = w.to_be_bytes();
    let pc = AnalysisPoint::new(0);
    [
        PowerPcGekko::decode_with_semantics(&bytes, &pc).unwrap().1,
        PowerPc750Cl::decode_with_semantics(&bytes, &pc).unwrap().1,
    ]
}

fn touches(f: &InstructionSemantics, kind: AccessKind, occ: AccessOccurrence, location: L) -> bool {
    f.location_accesses.iter().any(|x| {
        x.kind == kind
            && x.occurrence == occ
            && matches!(
                PowerPcGekko::storage_relation(&location, &x.location),
                S::Same | S::Overlapping
            )
    })
}

#[test]
fn moving_a_field_reads_it_before_clearing_only_exception_flags() {
    for field in 0..8 {
        for f in both(0xfd80_0080 | field << 18) {
            // mcrfs cr3,crS
            assert!(touches(
                &f,
                Read,
                Always,
                L::FloatingStatusField(field as u8)
            ));
            assert!(touches(
                &f,
                Write,
                Always,
                L::ConditionField(ConditionRegisterField::new(3).unwrap())
            ));
            assert_eq!(
                touches(&f, Write, Always, L::FloatingStatusControl),
                matches!(field, 0..=3 | 5)
            );
        }
    }
}

#[test]
fn summary_and_reserved_bits_are_not_direct_destinations() {
    for bit in [1, 2, 20] {
        for op in [0xfc00_008c, 0xfc00_004c] {
            for f in both(op | bit << 21) {
                assert!(!touches(&f, Write, Always, L::FloatingStatusControl));
            }
        }
    }
}

#[test]
fn recording_a_move_copies_the_summary_nibble_to_cr1() {
    for w in [0xfc00_0091, 0x1000_0091] {
        for f in both(w) {
            assert!(touches(
                &f,
                Write,
                Always,
                L::ConditionField(ConditionRegisterField::new(1).unwrap())
            ));
            for i in 0..8 {
                assert_eq!(touches(&f, Read, Always, L::FloatingStatusField(i)), i == 0);
            }
        }
    }
}

#[test]
fn rfi_preserves_msr_bits_outside_the_restore_mask() {
    for f in both(0x4c00_0064) {
        for kind in [Read, Write] {
            assert!(touches(
                &f,
                kind,
                Always,
                L::Implicit(ImplicitState::MachineState)
            ));
        }
    }
}

fn written(f: &InstructionSemantics, occ: AccessOccurrence) -> u32 {
    (0..32)
        .filter(|&i| {
            touches(
                f,
                Write,
                occ,
                L::FloatingStatusBit(powerpc_gekko_750cl::BitIndex::new(i).unwrap()),
            )
        })
        .fold(0, |bits, i| bits | (0x8000_0000 >> i))
}

#[test]
fn direct_masks_exclude_derived_summaries_and_reserved_bit_20() {
    // MCRFS, "Other registers altered" and table 2-4. The flags in
    // fields 3 and 5 share their nibble with non-exception bits.
    let clear = [
        0x9000_0000,
        0x0f00_0000,
        0x00f0_0000,
        0x0008_0000,
        0,
        0x700,
        0,
        0,
    ];
    for (i, expected) in clear.into_iter().enumerate() {
        for f in both(0xfc00_0080 | (i as u32) << 18) {
            assert_eq!(written(&f, Always), expected);
        }
        for f in both(0xfc00_f10c | (i as u32) << 23) {
            assert_eq!(written(&f, Always), 0x9fff_f7ff & (0xf000_0000 >> (i * 4)));
        }
    }
    for mask in 0..256u32 {
        let expanded = (0..8)
            .filter(|i| mask & (1 << i) != 0)
            .fold(0, |m, i| m | 0xf << (i * 4));
        for f in both(0xfc00_058e | mask << 17) {
            assert_eq!(written(&f, Always), expanded & 0x9fff_f7ff);
        }
    }
}

#[test]
fn single_bit_transfers_expose_only_the_relevant_summary_changes() {
    use AccessOccurrence::Conditional;
    for n in 0..32 {
        let mask = 0x8000_0000u32 >> n;
        for op in [0xfc00_008c, 0xfc00_004c] {
            let fx = op == 0xfc00_004c && mask & 0x1ff8_0700 != 0;
            let fex = mask & 0x1ff8_07f8 != 0;
            let vx = mask & 0x01f8_0700 != 0;
            for f in both(op | n << 21) {
                assert_eq!(written(&f, Always), mask & 0x9fff_f7ff);
                assert_eq!(
                    written(&f, Conditional),
                    u32::from(fx) << 31 | u32::from(fex) << 30 | u32::from(vx) << 29
                );
                assert_eq!(touches(&f, Read, Always, L::FloatingStatusControl), fx);
            }
        }
    }
}
