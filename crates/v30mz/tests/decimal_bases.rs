//! NEC V Series pp. 65, 67 specify D4 0A and D5 0A. For other
//! second bytes use the separately pinned V30 captures and V30MZ
//! documentation in reference/profiles/x86.md, "Decimal conversion".
//! The access contract covers registers, flags and exception entry.
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    ControlAction as A, ControlBoundary, ControlTarget, StaticSemantics, TypedIsa,
};
use v30::{
    AnalysisPoint, Boundary, CodeLocation, IndirectTarget, Instruction as Op, InstructionSemantics,
    InterruptState, Location, Register8, Register16, V30,
};
use v30mz::{Instruction, V30Mz};

fn verify(f: &InstructionSemantics, next: AnalysisPoint, trap: bool, d4: bool, lock: bool) -> bool {
    use v30::Flag::*;
    let has = |location, kind| {
        f.location_accesses
            .iter()
            .any(|a| a.location == location && a.kind == kind && a.occurrence == Always)
    };
    let ax = Location::Register16(Register16::AX);
    // All six arithmetic flags lose their previous definition, even
    // on the MZ exception path. WSCpuTest compares flags after IRET
    // for both initial flag patterns (testAamSingle, aamError).
    for flag in [Carry, Parity, AuxiliaryCarry, Zero, Sign, Overflow] {
        if !has(Location::Flag(flag), Write) {
            return false;
        }
    }
    let al = Location::Register8(Register8::AL);
    if !has(if d4 { al } else { ax.clone() }, Read) || has(Location::BusLock, Write) != lock {
        return false;
    }
    if trap {
        let action = A::Boundary(ControlBoundary::Trap {
            kind: Boundary::DivideError,
            target: Some(ControlTarget::Indirect(IndirectTarget::InterruptVector {
                vector: 0,
                table_offset: 0,
            })),
            resume: Some(next),
        });
        f.control_flow.action == action
            && f.control_flow.fallthrough.is_none()
            && !has(ax, Write)
            && has(Location::Register16(Register16::SP), Write)
            && f.static_references.len() == 1
            && f.location_accesses.iter().any(|a| {
                a.kind == Write && matches!(a.location,Location::Memory(m) if m.byte_len==6)
            })
    } else {
        f.control_flow.action == A::Continue
            && f.control_flow.fallthrough == Some(next)
            && has(ax, Write)
            && f.static_references.is_empty()
            && !f
                .location_accesses
                .iter()
                .any(|a| matches!(a.location, Location::Memory(_)))
    }
}

#[test]
fn radix_and_zero_exception_are_profile_specific_even_with_redundant_prefixes() {
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x1234,
            off: 0xfffe,
        },
        InterruptState::InhibitedAfterStackSegmentLoad,
    );
    let after =
        |off| AnalysisPoint::new(CodeLocation { seg: 0x1234, off }, InterruptState::Enabled);
    let mut failed = [0; 4];
    for base in 0..=255u8 {
        for (opcode, operand) in [(0xd4, Op::Aam { base }), (0xd5, Op::Aad { base })] {
            let d4 = opcode == 0xd4;
            let mz_exception = d4 && base == 0;
            for n in 0..=7 {
                let mut raw = vec![0xf0; n];
                raw.extend([opcode, base]);
                let lock = n != 0;
                let i = if lock {
                    Op::BusLock(Box::new(operand.clone()))
                } else {
                    operand.clone()
                };
                let j = Instruction::new(i.clone()).unwrap();
                let (v, a) = V30::decode_with_semantics(&raw, &at).unwrap();
                let (m, b) = V30Mz::decode_with_semantics(&raw, &at).unwrap();
                assert_eq!(v.source().as_slice(), raw);
                assert_eq!(m.source().as_slice(), raw);
                assert_eq!(v.instruction(), &i);
                assert_eq!(m.instruction(), &j);
                failed[0] += usize::from(!verify(&a, after(n as u16), false, d4, lock));
                failed[1] += usize::from(!verify(
                    &b,
                    after(n as u16),
                    mz_exception,
                    d4,
                    lock && mz_exception,
                ));
                if n <= 1 {
                    assert_eq!(V30::encode_one(&i, &at.location).unwrap().as_slice(), raw);
                    assert_eq!(V30Mz::encode_one(&j, &at.location).unwrap().as_slice(), raw);
                    failed[2] += usize::from(!verify(
                        &V30::semantics(&i, &at).unwrap(),
                        after(n as u16),
                        false,
                        d4,
                        lock,
                    ));
                    failed[3] += usize::from(!verify(
                        &V30Mz::semantics(&j, &at).unwrap(),
                        after(n as u16),
                        mz_exception,
                        d4,
                        lock && mz_exception,
                    ));
                }
            }
        }
    }
    assert_eq!(failed, [0; 4], "source V30, MZ, typed V30, MZ");
}
