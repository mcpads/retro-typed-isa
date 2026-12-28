//! Sony ALLEGREX Instruction Manual pp. 13–18, 22–23, 31–32, 44–46.
//! The slot and owner each have a valid standalone encoding. The
//! constraints concern the pair, including possible conditional writes.
use allegrex::{Allegrex, AnalysisPoint, Assembler, VfpuPrefixState, decode_word, encode_word};
use typed_isa_core::{FlowGraph, StaticSemantics};

const PC: u32 = 0x0880_0000;

#[track_caller]
fn check(owner: u32, slot: u32, allowed: bool) {
    check_both(owner, slot, allowed, allowed);
}

#[track_caller]
fn check_both(owner: u32, slot: u32, placement: bool, executed: bool) {
    let at = |pc| AnalysisPoint::new(pc, VfpuPrefixState::inactive());
    let a = decode_word(owner, PC).unwrap();
    let b = decode_word(slot, PC + 4).unwrap();
    assert_eq!(encode_word(&a, PC), Ok(owner));
    assert_eq!(encode_word(&b, PC + 4), Ok(slot));
    Allegrex::semantics(&a, &at(PC)).unwrap();
    Allegrex::semantics(&b, &at(PC + 4)).unwrap();
    let assembled = Assembler::new()
        .emit(a.clone())
        .emit(b.clone())
        .assemble(PC);
    // The owner's discovery index is deliberately not its input index.
    let code = [(PC + 4, b), (PC, a)];
    let graph = FlowGraph::<Allegrex>::propagate_with_slots(&code, at(PC), |_, _| true);
    assert_eq!(
        (assembled.is_ok(), graph.is_ok()),
        (placement, executed),
        "{owner:08x} {slot:08x} assembly={:?} flow={:?}",
        assembled.err(),
        graph.err(),
    );
}

#[test]
fn call_slot_cannot_write_link_or_jalr_target() {
    const JAL: u32 = 0x0c00_0100;
    const JALR: u32 = 0x0320_f809; // jalr ra,t9
    const LINK: u32 = 0x241f_0001; // addiu ra,zero,1
    for owner in [
        JAL,
        JALR,
        0x0430_0004,
        0x0431_0004,
        0x0432_0004,
        0x0433_0004,
    ] {
        check(owner, LINK, false);
        check(owner, 0xafff_0004, true); // sw ra,4(ra) reads RA
        check(owner, 0x8fbf_0000, false); // lw ra,0(sp)
        check(owner, 0xe3bf_0000, false); // sc ra,0(sp) writes success
        check(owner, 0x0043_f80a, false); // movz ra,v0,v1 can write
        check(owner, 0x0040_f80b, true); // movn ra,v0,zero never writes
    }
    check(JALR, 0x2419_0001, false);
    check(0x0320_0009, 0x2419_0001, false); // JALR discards link
    check(0x0320_0009, 0x2400_0001, true); // writes to zero are discarded
    check(0x0320_0008, 0x2419_0001, true); // plain JR
    check_both(0x0412_0004, LINK, false, true); // BLTZALL zero, annulled
    check(0x0410_0004, LINK, false); // BLTZAL zero still has an executed slot
}

#[test]
fn bc1_slot_forbids_ctc1_and_allows_cfc1() {
    for owner in [0x4500_0004, 0x4501_0004, 0x4502_0004, 0x4503_0004] {
        check(owner, 0x44c1_f800, false);
        check(owner, 0x4441_f800, true);
        check(owner, 0x4481_f800, true);
    }
    check(0x1020_0004, 0x44c1_f800, true);
}

#[test]
fn folding_a_predicate_does_not_change_branch_placement() {
    check(0x1022_0004, 0x5421_0002, false); // BEQ + BNEL r1,r1
    check_both(0x5421_0004, 0x1022_0002, false, true);
    check_both(0x5421_0004, 0x4500_0002, false, true);
    check(0x5421_0004, 0x241f_0001, true);
}

#[test]
fn fragments_and_data_do_not_supply_an_instruction() {
    let branch = decode_word(0x0c00_0100, PC).unwrap();
    let assignment = decode_word(0x241f_0001, PC + 8).unwrap();
    Assembler::new().emit(branch.clone()).assemble(PC).unwrap();
    Assembler::new()
        .emit(branch.clone())
        .data(vec![0; 4])
        .emit(assignment.clone())
        .assemble(PC)
        .unwrap();
    let entry = AnalysisPoint::new(PC, VfpuPrefixState::inactive());
    let code = [(PC, branch), (PC + 8, assignment)];
    assert!(matches!(
        FlowGraph::<Allegrex>::propagate_with_slots(&code, entry, |_, _| true),
        Err(typed_isa_core::FlowError::MissingSlot(0))
    ));
}
