//! Motorola M68000 PRM §4. The map is also used for the long sweeps.
use super::check;
#[path = "../mc68000.rs"]
mod map;
use m68000::{
    AddressRegister::*, AddressSize, CodeLocation, EffectiveAddress as Ea, Instruction as I,
    Mc68000, MoveMultipleDirection as Multiple, RegisterMask,
};
const A: [m68000::AddressRegister; 8] = [A0, A1, A2, A3, A4, A5, A6, A7];

fn instruction(word: u16, extensions: &[u16], insn: I) {
    let bytes: Vec<_> = std::iter::once(word)
        .chain(extensions.iter().copied())
        .flat_map(u16::to_be_bytes)
        .collect();
    check::<Mc68000>(CodeLocation::new(0x1000), &bytes, insn);
}

#[test]
fn all_documented_first_words() {
    map::verify(false);
}

#[test]
fn movem_mask_direction() {
    for (s, size) in [(0, AddressSize::Word), (0x40, AddressSize::Long)] {
        for (n, address_register) in (0..).zip(A) {
            // In predecrement mode bit 0 means A7. In every other
            // MOVEM mode bit 0 means D0.
            for i in 0..16 {
                let registers = RegisterMask::from_bits(1 << i);
                for (op, direction, effective_address, bit) in [
                    (
                        0x4890,
                        Multiple::RegistersToMemory,
                        Ea::AddressIndirect(address_register),
                        i,
                    ),
                    (
                        0x48a0,
                        Multiple::RegistersToMemory,
                        Ea::AddressPredecrement(address_register),
                        15 - i,
                    ),
                    (
                        0x4c90,
                        Multiple::MemoryToRegisters,
                        Ea::AddressIndirect(address_register),
                        i,
                    ),
                    (
                        0x4c98,
                        Multiple::MemoryToRegisters,
                        Ea::AddressPostincrement(address_register),
                        i,
                    ),
                ] {
                    instruction(
                        op | s | n,
                        &[1 << bit],
                        I::MoveMultiple {
                            size,
                            direction,
                            registers,
                            effective_address,
                        },
                    );
                }
            }
        }
    }
}

// MC68000UM §§6.1.2, 6.3.7, original part. The 68010's extra
// privilege requirement on MOVE from SR does not apply.
#[test]
fn first_word_selects_privilege_before_operand_evaluation() {
    use m68000::{AnalysisPoint, Boundary, PrivilegeMode::*, SemanticError};
    use typed_isa_core::{ControlAction, ControlBoundary, StaticSemantics};
    let mut seen = [0usize; 3];
    map::pairs(|word, _, expected| {
        let privileged = matches!(
            word,
            0x007c | 0x027c | 0x0a7c | 0x46c0..=0x46ff | 0x4e60..=0x4e70 | 0x4e72 | 0x4e73
        );
        for mode in [User, Supervisor, Unknown] {
            let at = AnalysisPoint::new(CodeLocation::new(0x1000), mode);
            let result = Mc68000::semantics(&expected, &at);
            if privileged && mode == Unknown {
                assert!(
                    matches!(result, Err(SemanticError::UnknownPrivilege)),
                    "{word:04x}"
                );
                seen[0] += 1;
            } else if let Err(SemanticError::UnalignedTarget { target }) = result {
                assert_eq!(word & 0xf001, 0x6001, "{word:04x}");
                assert_eq!(target, 0x1002u32.wrapping_add_signed(word as i8 as i32));
                seen[1] += 1;
            } else {
                let violation = matches!(
                    result.unwrap().control_flow.action,
                    ControlAction::Boundary(ControlBoundary::Trap {
                        kind: Boundary::PrivilegeViolation, resume: Some(point), ..
                    }) if point == at
                );
                assert_eq!(violation, privileged && mode == User, "{word:04x} {mode:?}");
                seen[2] += 1;
            }
        }
    });
    assert_eq!(seen[0], 3 + 53 + 16 + 3);
    assert_eq!(seen[1], 16 * 128 * 3);
    assert_eq!(seen.iter().sum::<usize>(), 45_816 * 3);
}
