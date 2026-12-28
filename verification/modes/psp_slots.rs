//! Sony ALLEGREX pp. 13–18, 22–23, 31–32, 44–46. Each code tuple
//! is independently encodable. Check admission as an adjacent pair.
use allegrex::{
    Allegrex, AnalysisPoint, Assembler, AssemblerError, SemanticError, VfpuPrefixState, decode_word,
};
use typed_isa_core::{FlowError, FlowGraph, SequenceError};

const PC: u32 = 0x0880_0000;

#[track_caller]
pub(super) fn check(transfer: u32, slot: u32, expected: Option<SemanticError>) {
    check_placement_and_flow(transfer, slot, expected.clone(), expected);
}

#[track_caller]
fn check_placement_and_flow(
    transfer: u32,
    slot: u32,
    placement: Option<SemanticError>,
    executed: Option<SemanticError>,
) {
    let owner = decode_word(transfer, PC).unwrap();
    let delay = decode_word(slot, PC + 4).unwrap();
    let assembly = Assembler::new()
        .emit(owner.clone())
        .emit(delay.clone())
        .assemble(PC);
    let actual = match assembly {
        Ok(_) => None,
        Err(AssemblerError::Semantics(e)) => Some(e),
        Err(e) => panic!("{transfer:08x} {slot:08x} {e}"),
    };
    assert_eq!(actual, placement, "assembly {transfer:08x} {slot:08x}");
    let entry = AnalysisPoint::new(PC, VfpuPrefixState::inactive());
    let code = [(PC + 4, delay), (PC, owner)];
    let actual = match FlowGraph::<Allegrex>::propagate_with_slots(&code, entry, |_, _| true) {
        Ok(_) => None,
        Err(FlowError::Semantics(SequenceError::Semantics { index: 0, source })) => Some(source),
        Err(e) => panic!("{transfer:08x} {slot:08x} {e}"),
    };
    assert_eq!(actual, executed, "flow {transfer:08x} {slot:08x}");
}

fn write_to(index: u32, changed: bool) -> Option<SemanticError> {
    (index != 0 && changed).then(|| SemanticError::DelaySlotWrite {
        register: allegrex::GeneralRegister::new(index as u8).unwrap(),
    })
}

#[test]
fn jalr_link_source_and_possible_slot_destination() {
    for rs in 0..32 {
        for rd in 0..32 {
            if rs == rd {
                continue; // The owner alone already violates §JALR.
            }
            let owner = rs << 21 | rd << 11 | 9;
            for d in 0..32 {
                let conflict = write_to(d, d == rd || d == rs);
                for slot in [
                    0x2400_003f | d << 16, // addiu
                    0x0043_000a | d << 11, // movz, unknown predicate
                    0x0000_0010 | d << 11, // mfhi
                    0xe3a0_0000 | d << 16, // sc
                    0x4000_6000 | d << 16, // mfc0
                    0x4400_f800 | d << 16, // mfc1
                    0x4860_0000 | d << 16, // mfv
                    0x4860_0080 | d << 16, // mfvc
                ] {
                    check(owner, slot, conflict.clone());
                }
                check(owner, 0x0040_000b | d << 11, None); // MOVN ...,$zero
                check(owner, 0xafa0_0000 | d << 16, None); // SW only reads rt
            }
        }
    }
}

#[test]
fn regimm_links_distinguish_placement_from_execution() {
    for kind in 0..4 {
        for rs in 0..31 {
            for d in 0..32 {
                let link = 0x0410_0004 | kind << 16 | rs << 21;
                let executes = rs != 0 || kind != 2;
                let slot = 0x2400_ffff | d << 16;
                check_placement_and_flow(
                    link,
                    slot,
                    write_to(d, d == 31),
                    write_to(d, executes && d == 31),
                );
                check(link - 0x0010_0000, slot, None);
            }
        }
    }
}

#[test]
fn floating_branch_control_direction() {
    for kind in 0..4 {
        for rt in 0..32 {
            let owner = 0x4500_0004 | kind << 16;
            check(
                owner,
                0x44c0_f800 | rt << 16,
                Some(SemanticError::FloatingControlInBranchSlot),
            );
            for base in [0x4440_f800, 0x4480_f800, 0x4400_f800] {
                check(owner, base | rt << 16, None);
            }
        }
    }
}
