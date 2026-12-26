//! 80386 Programmer's Reference Manual, 1986. Appendix B (pp. 417–418)
//! distinguishes undefined results from unaffected flags. Both undefined
//! and specified outputs supersede a previous definition.

use i386::{
    AddressSize, AnalysisPoint, CodeLocation, Flag, GeneralRegister as G, I386Code16, I386Code32,
    InstructionSemantics, InterruptState, Location as L, Register16, Register32,
};
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

fn facts(code16: bool, bytes: &[u8]) -> InstructionSemantics {
    let at = AnalysisPoint::new(
        CodeLocation::new(4, 0x100),
        InterruptState::Enabled,
        if code16 {
            AddressSize::Bits16
        } else {
            AddressSize::Bits32
        },
    );
    let (d, f) = if code16 {
        I386Code16::decode_with_semantics(bytes, &at).unwrap()
    } else {
        I386Code32::decode_with_semantics(bytes, &at).unwrap()
    };
    assert_eq!(d.source().as_slice(), bytes);
    f
}

fn arithmetic_flags(f: &InstructionSemantics, replaced: bool, bytes: &[u8]) {
    let mut effects: Vec<_> = f
        .location_accesses
        .iter()
        .filter(|a| matches!(a.location, L::Flag(_) | L::Flags))
        .map(|a| (a.location, a.kind, a.occurrence))
        .collect();
    if replaced {
        for flag in [
            Flag::Overflow,
            Flag::Sign,
            Flag::Zero,
            Flag::AuxiliaryCarry,
            Flag::Parity,
            Flag::Carry,
        ] {
            let expected = (L::Flag(flag), Write, Always);
            let Some(i) = effects.iter().position(|e| *e == expected) else {
                panic!(
                    "{bytes:02X?} missing {flag:?}, got {:?}",
                    f.location_accesses
                );
            };
            effects.swap_remove(i);
        }
    }
    assert!(effects.is_empty(), "{bytes:02X?} unexpected {effects:?}");
}

#[test]
fn bit_tests_and_scans_invalidate_the_other_five_flags() {
    // PRM Appendix C, p. 420. The only defined result is ZF for scans
    // or CF for tests. The five dashes in each row indicate undefined bits.
    for code16 in [false, true] {
        for rm in [0xc1, 0x03] {
            // register or register-indirect
            for op in [0xbc, 0xbd, 0xa3, 0xab, 0xb3, 0xbb] {
                let bytes = [0x0f, op, rm];
                arithmetic_flags(&facts(code16, &bytes), true, &bytes);
            }
            for group in 4..=7 {
                let bytes = [0x0f, 0xba, rm | group << 3, 3];
                arithmetic_flags(&facts(code16, &bytes), true, &bytes);
            }
        }
    }
}

#[test]
fn a_zero_scan_source_cannot_preserve_the_destination() {
    // BSF / BSR, pp. 265–266. The operation assigns either the index
    // or an undefined value, even when the source register contains zero.
    for (code16, dest) in [
        (true, G::Word(Register16::Ax)),
        (false, G::Doubleword(Register32::Eax)),
    ] {
        for op in [0xbc, 0xbd] {
            for modrm in [0xc0, 0xc1, 0x03] {
                let f = facts(code16, &[0x0f, op, modrm]);
                let writes = f
                    .location_accesses
                    .iter()
                    .filter(|a| a.kind == Write && matches!(a.location, L::GeneralRegister(_)))
                    .map(|a| (a.location, a.occurrence))
                    .collect::<Vec<_>>();
                assert_eq!(writes, [(L::GeneralRegister(dest), Always)]);
            }
        }
    }
}

#[test]
fn special_register_moves_invalidate_flags_in_both_directions() {
    // MOV to/from special registers, p. 347. Only the listed CR/DR/TR
    // selectors are in this instruction table. Ordinary MOV preserves flags.
    for code16 in [false, true] {
        for (load, selectors) in [
            (0x20, &[0, 2, 3][..]),
            (0x21, &[0, 1, 2, 3, 6, 7][..]),
            (0x24, &[6, 7][..]),
        ] {
            for &special in selectors {
                for general in 0..8 {
                    for op in [load, load + 2] {
                        let bytes = [0x0f, op, 0xc0 | special << 3 | general];
                        let f = facts(code16, &bytes);
                        arithmetic_flags(&f, true, &bytes);
                        let reg = G::Doubleword(Register32::from_index(general).unwrap());
                        let direction = if op == load { Write } else { Read };
                        assert!(f.location_accesses.iter().any(|a| {
                            a.location == L::GeneralRegister(reg)
                                && a.kind == direction
                                && a.occurrence == Always
                        }));
                    }
                }
            }
        }
        for b in [
            &[0x8b, 0xc1][..],
            &[0x89, 0x03],
            &[0x0f, 0xbe, 0xc1],
            &[0x0f, 0xb6, 0xc1],
        ] {
            arithmetic_flags(&facts(code16, b), false, b);
        }
    }
}
