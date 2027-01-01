//! NEC A13761EJ1V0UM00 p. 15 and WSCpuTest 0.7.6, SHL and RCL/ROLC.
use super::*;
use crate::{CodeLocation, Instruction, Register8, V30Mz};

#[kani::proof]
fn prepare_level() {
    let raw: u8 = kani::any();
    let normalized = normalized_level(raw);
    assert_eq!(normalized.is_some(), raw >= 32);
    assert_eq!(normalized.unwrap_or(raw), raw % 32);
}

// Change just the incoming CY. SHL discards that bit as soon as one
// bit moves. With none shifted, the same bit feeds the overflow XOR.
#[kani::proof]
#[kani::unwind(6)]
fn shl_carry_input() {
    let raw: u8 = kani::any();
    let al: u8 = kani::any();
    let shifted = u64::from(al) << (raw % 32);
    let overflow = |cy| {
        let out = if raw % 32 == 0 {
            cy
        } else {
            shifted & 256 != 0
        };
        out != (shifted & 128 != 0)
    };
    // Check the MZ rules per location. The public byte tests exercise
    // the V30 input set and the final collection for every immediate.
    let count = ShiftCount::Imm8(raw);
    let op = VSeriesInstruction::Shl {
        dest: Operand::Reg8(Register8::AL),
        count,
    };
    let shift = Shift::new(&op, count);
    let reads = overflow(true) != overflow(false);
    assert_eq!(shift.carry_input, reads.then_some(Always));
    let writes = (raw % 32 != 0).then_some(Always);
    assert_eq!(shift.write(&Location::Flag(Flag::Carry)), writes);
    assert_eq!(shift.write(&Location::Register8(Register8::AL)), writes);
    for bit in [
        Flag::AuxiliaryCarry,
        Flag::Overflow,
        Flag::Parity,
        Flag::Sign,
        Flag::Zero,
    ] {
        assert_eq!(shift.write(&Location::Flag(bit)), Some(Always));
    }
}

// Rotate the nine-bit (AL,CY) ring. Even a complete revolution leaves
// a visible CY input in V when AL does not distinguish the two inputs.
#[kani::proof]
#[kani::unwind(7)]
fn rcl_cl_carry_input() {
    let al: u8 = kani::any();
    let cl: u8 = kani::any();
    let distance = (cl % 32) % 9;
    let observe = |cy: u32| {
        let ring = 2 * u32::from(al) + cy;
        let result = ((ring << distance) | (ring >> (9 - distance))) & 511;
        (result >> 1, (result & 1 != 0) != (result & 256 != 0))
    };
    // tests/shift_flags.rs validates the D2 D0 constructor and decode.
    let at = AnalysisPoint::new(CodeLocation { seg: 1, off: 0 }, InterruptState::Enabled);
    let op = Instruction(VSeriesInstruction::Rcl {
        dest: Operand::Reg8(Register8::AL),
        count: ShiftCount::Cl,
    });
    let f = V30Mz::semantics(&op, &at).unwrap();
    let mut input = false;
    let mut carry = false;
    let mut v = false;
    let mut other = false;
    for a in &f.location_accesses {
        match (&a.location, a.kind) {
            (Location::Flag(Flag::Carry), Read) => input = a.occurrence == Always,
            (Location::Flag(Flag::Carry), Write) => carry = a.occurrence == Conditional,
            (Location::Flag(Flag::Overflow), Write) => v = a.occurrence == Always,
            (Location::Flag(_) | Location::Flags, _) => other = true,
            _ => {}
        }
    }
    let distinct = observe(0) != observe(1);
    assert!(distinct);
    assert_eq!(input, distinct);
    assert!(carry);
    assert!(v);
    assert!(!other);
}
