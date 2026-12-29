//! Observe the branch predicate without changing control-flow coverage.
//! Run with `cargo run -p program-analysis --example checked_compare_flags`.

use program_analysis::RegisterAnalysis;

fn delayed_branch() {
    use sh2::{Instruction::*, Location, Register, Sh2, SrField};
    let r = Register::R0;
    let t = Location::SrField(SrField::T);
    let code = [
        (0, MovImm { rn: r, imm: -1 }),
        (2, CmpEqImm { imm: -1 }),
        (4, Bts { disp: 1 }),
        (6, ClrT),
        (8, Nop),
        (10, Nop),
    ];
    let q = RegisterAnalysis::<Sh2>::analyze(&code, 0, &[Location::Register(r), t]).unwrap();
    assert_eq!(q.branch_taken(2), Some(true));
    assert_eq!(q.after(3, &t).unwrap().constant, Some(0));
    assert_eq!(q.graph().successors(3), Some(&[4, 5][..]));
}

fn unsigned_compare() {
    use rp2a03::{Location, RegisterLocation, Rp2A03, StatusLocation, decode_bytes};
    let code = [
        (0, decode_bytes(&[0xa9, 0]).unwrap()),    // LDA #0
        (2, decode_bytes(&[0xc9, 0xff]).unwrap()), // CMP #$ff
        (4, decode_bytes(&[0x90, 4]).unwrap()),    // BCC
    ];
    let a = Location::Register(RegisterLocation::Accumulator);
    let c = Location::Status(StatusLocation::Carry);
    let known = RegisterAnalysis::<Rp2A03>::analyze(&code, 0, &[a, c]).unwrap();
    assert_eq!(known.branch_taken(2), Some(true));
    // An independent entry at CMP supplies no initial accumulator value.
    let unknown = RegisterAnalysis::<Rp2A03>::analyze(&code[1..], 2, &[a, c]).unwrap();
    assert_eq!(unknown.branch_taken(1), None);
}

fn main() {
    delayed_branch();
    unsigned_compare();
}
