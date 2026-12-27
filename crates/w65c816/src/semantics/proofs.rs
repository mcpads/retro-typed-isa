//! W65C816 status branches after establishing the two-byte extent.
//! The byte comparison checks instruction lengths for all M and X widths.
use super::*;

#[kani::proof]
#[kani::unwind(4)]
fn status_branch() {
    use Mnemonic::*;
    use StatusLocation::{Carry, Negative, Overflow, Zero};
    let bank = kani::any();
    let pc: u16 = kani::any();
    let d: i8 = kani::any();
    let mode = if kani::any() {
        CpuMode::Emulation
    } else {
        CpuMode::NATIVE_M8_X8
    };
    let point = |offset| AnalysisPoint::new(CodeLocation::new(bank, offset), mode);
    let at = point(pc);
    let base = i32::from(pc) + 2;
    let next = successor(at, 2);
    if base > i32::from(u16::MAX) {
        assert!(matches!(
            next, Err(SemanticError::CrossesProgramBank { location, byte_len: 2 })
            if location == at.location
        ));
        return;
    }
    let next = next.unwrap();
    assert_eq!(next, point(base as u16));
    let dest = point((base + i32::from(d)) as u16);
    // The same symbolic operands cover all eight concrete encodings.
    let check = |mnemonic, expected| {
        let op = Instruction::new(mnemonic, AddressingMode::Relative8, Operand::Relative8(d));
        let flow = control_flow(&op, at, next, mode);
        assert_eq!(
            flow.action,
            ControlAction::Transfer {
                target: ControlTarget::Direct(dest)
            }
        );
        assert_eq!(flow.fallthrough, Some(next));
        assert!(flow.delay_slot.is_none());

        let mut reads = Vec::with_capacity(1);
        add_instruction_accesses::<crate::W65C816M8X8>(
            &op,
            mode,
            next,
            &mut reads,
            &mut Vec::new(),
        );
        assert!(!reads.is_empty());
        for a in &reads {
            assert_eq!(a.location, Location::Status(expected));
            assert_eq!(a.kind, AccessKind::Read);
            assert_eq!(a.occurrence, AccessOccurrence::Always);
        }
    };
    check(Bpl, Negative);
    check(Bmi, Negative);
    check(Bvc, Overflow);
    check(Bvs, Overflow);
    check(Bcc, Carry);
    check(Bcs, Carry);
    check(Bne, Zero);
    check(Beq, Zero);
}
