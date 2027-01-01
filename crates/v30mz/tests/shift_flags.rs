//! NEC A13761EJ1V0UM00 pp. 15 and 27–29, V Series U11301E ROL
//! through RORC, and the WonderSwan supplement WSCpuTest 0.7.6,
//! README "ROL" through "SAR / SHRA" (33e0d3b). The general MZ
//! PSW description includes rotates under Z and S. The instruction
//! tables and the WonderSwan flag comparisons preserve both.
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::{Always, Conditional},
    StaticSemantics,
};
use v30mz::{
    AnalysisPoint, CodeLocation, Flag, Instruction, InterruptState, Location, Operand, Register8,
    ShiftCount, V30Mz, VSeriesInstruction,
};

const CY: u16 = 1;
const V: u16 = 0x800;
const SHIFT: u16 = V | 0xd4; // S, Z, AC and P, even at count zero.

// Each pair is [read, written] in the bit positions of the PSW.
fn check(bytes: &[u8], always: [u16; 2], conditional: [u16; 2]) -> Instruction {
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 1,
            off: 0xfffe,
        },
        InterruptState::Enabled,
    );
    let (op, facts) = V30Mz::decode_with_semantics(bytes, &at).unwrap();
    assert_eq!(op.source().as_slice(), bytes);
    assert_eq!(facts, V30Mz::semantics(op.instruction(), &at).unwrap());
    let mut masks = [[0u16; 2]; 2];
    for a in facts.location_accesses {
        let bit = match a.location {
            Location::Flag(Flag::Carry) => CY,
            Location::Flag(Flag::Parity) => 4,
            Location::Flag(Flag::AuxiliaryCarry) => 0x10,
            Location::Flag(Flag::Zero) => 0x40,
            Location::Flag(Flag::Sign) => 0x80,
            Location::Flag(Flag::Overflow) => V,
            Location::Flag(_) | Location::Flags => panic!("{bytes:02x?}: unexpected {a:?}"),
            _ => continue,
        };
        let mask = match a.occurrence {
            Always => &mut masks[0],
            Conditional => &mut masks[1],
        };
        let slot = match a.kind {
            Read => &mut mask[0],
            Write => &mut mask[1],
        };
        assert_eq!(*slot & bit, 0, "{bytes:02x?}: duplicate {a:?}");
        *slot |= bit;
    }
    assert_eq!(masks, [always, conditional], "{bytes:02x?}");
    op.into_instruction()
}

// These are the exact typed inputs used in the two Kani harnesses.
#[test]
fn shl_uses_the_old_carry_for_v_only_at_a_masked_zero() {
    for n in 0..=u8::MAX {
        let expected = VSeriesInstruction::Shl {
            dest: Operand::Reg8(Register8::AL),
            count: ShiftCount::Imm8(n),
        };
        let flags = if n % 32 == 0 {
            [CY, SHIFT]
        } else {
            [0, SHIFT | CY]
        };
        let decoded = check(&[0xc0, 0xe0, n], flags, [0; 2]);
        assert_eq!(decoded.as_v_series(), &expected);
        assert_eq!(Instruction::new(expected).unwrap(), decoded);
    }
}

#[test]
fn rcl_cl_always_consumes_carry_and_replaces_v() {
    let expected = VSeriesInstruction::Rcl {
        dest: Operand::Reg8(Register8::AL),
        count: ShiftCount::Cl,
    };
    let decoded = check(&[0xd2, 0xd0], [CY, V], [0, CY]);
    assert_eq!(decoded.as_v_series(), &expected);
    assert_eq!(Instruction::new(expected).unwrap(), decoded);
}

#[test]
fn one_bit_register_rotates_preserve_auxiliary_parity_sign_and_zero() {
    // V Series, pp. 134–143. /2 and /3 take a bit from CY.
    for m in 0xc0..=0xdf {
        let input = if m >= 0xd0 { CY } else { 0 };
        check(&[0xd0, m], [input, V | CY], [0; 2]);
    }
}

#[test]
fn count_classes_cover_both_widths_and_memory_destinations() {
    // At rest the left V equation compares the sign with incoming CY.
    // Once a bit moves, only the two through-carry rings consume CY.
    // Count CL admits both rows. Intersection is unconditional and
    // symmetric difference is conditional.
    for (ext, stopped, moving) in [
        (0, [CY, V], [0, V | CY]),         // ROL
        (1, [0, V], [0, V | CY]),          // ROR
        (2, [CY, V], [CY, V | CY]),        // ROLC
        (3, [0, V], [CY, V | CY]),         // RORC
        (4, [CY, SHIFT], [0, SHIFT | CY]), // SHL
        (5, [0, SHIFT], [0, SHIFT | CY]),  // SHR
        (7, [0, SHIFT], [0, SHIFT | CY]),  // SHRA
    ] {
        let both = std::array::from_fn(|i| stopped[i] & moving[i]);
        let either = std::array::from_fn(|i| stopped[i] ^ moving[i]);
        for width in [0, 1] {
            // CL/CX aliases the count register. Mod 00 r/m 0 is [BX+SI].
            for operand in [0xc1, 0x00] {
                let m = operand | (ext << 3);
                for n in [0, 32, 224] {
                    check(&[0xc0 | width, m, n], stopped, [0; 2]);
                }
                for n in [1, 8, 9, 16, 17, 31, 33, 255] {
                    check(&[0xc0 | width, m, n], moving, [0; 2]);
                }
                check(&[0xd0 | width, m], moving, [0; 2]);
                check(&[0xd2 | width, m], both, either);
            }
        }
    }
}
