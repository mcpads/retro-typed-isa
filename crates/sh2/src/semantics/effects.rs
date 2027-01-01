//! SH-1/SH-2/SH-DSP pp. 218 and 229. A literal's PC in an executed
//! slot is two bytes past the next instruction to execute.
use super::*;

// §§6.1.51 and 6.1.69. Lay out two separate longword transfers and
// compare every pair of byte positions, including across address zero.
#[kani::proof]
#[kani::unwind(3)]
fn exception_frame() {
    let sp: u32 = kani::any();
    let i = kani::any::<u32>() & 7;
    let j = kani::any::<u32>() & 7;
    let push = MemoryLocation {
        addressing: Addressing::ExceptionFrame,
        byte_len: 8,
    };
    let pop = MemoryLocation {
        addressing: Addressing::ExceptionReturnFrame,
        byte_len: 8,
    };
    let sr = u64::from(sp) + (1u64 << 32) - 4;
    let pc = sr - 4;
    let a = push.exception_frame_start(sp).unwrap();
    let b = pop.exception_frame_start(sp).unwrap();
    assert_eq!(a, pc as u32);
    assert_eq!(a.wrapping_add(4), sr as u32);
    assert_eq!(b, sp);
    assert_ne!(a.wrapping_add(i), b.wrapping_add(j));
    assert_eq!(pop.exception_frame_start(pc as u32), Some(a));
    assert_eq!(
        storage_relation(&Location::Memory(push), &Location::Memory(pop)),
        StorageRelation::Disjoint
    );
}

#[kani::proof]
fn literal_pc() {
    let disp = kani::any::<u8>();
    let rn = Register::R0;
    let destination = kani::any::<u32>() & !1;
    let pc = u64::from(destination) + 2;
    let words = Instruction::MovWPcRel { disp, rn };
    let longs = Instruction::MovLPcRel { disp, rn };
    let mova = Instruction::Mova { disp };
    let word = (pc + 2 * u64::from(disp)) as u32;
    let long = (4 * (pc / 4 + u64::from(disp))) as u32;
    assert_eq!(words.delay_slot_literal_address(destination), Some(word));
    assert_eq!(longs.delay_slot_literal_address(destination), Some(long));
    assert_eq!(mova.delay_slot_literal_address(destination), Some(long));
    assert_eq!(
        Instruction::Nop.delay_slot_literal_address(destination),
        None
    );
}

// All conditional delayed displacements, both slot alignments and all
// literal fields. Equal *final* addresses permit a single shared fact.
#[kani::proof]
fn conditional_slot() {
    let at = kani::any::<u32>() & !1;
    let offset = kani::any::<i8>();
    let owner = if kani::any() {
        Instruction::Bfs { disp: offset }
    } else {
        Instruction::Bts { disp: offset }
    };
    let disp = kani::any::<u8>();
    let rn = Register::R0;
    let long: bool = kani::any();
    let slot = if long {
        Instruction::MovLPcRel { disp, rn }
    } else {
        Instruction::MovWPcRel { disp, rn }
    };
    let result = slot_address(&owner, &slot, at);

    // The first instruction on the sequential path starts at at+2.
    let sequential_pc = i64::from(at) + 4;
    let taken_pc = sequential_pc + 2 * i64::from(offset);
    let next = |pc: i64| {
        if long {
            (4 * (pc.div_euclid(4) + i64::from(disp))) as u32
        } else {
            (pc + 2 * i64::from(disp)) as u32
        }
    };
    if next(taken_pc) != next(sequential_pc) {
        assert_eq!(
            result,
            Err(SemanticError::UnresolvedSlotAddress { location: at })
        );
    } else {
        assert_eq!(result, Ok(Some(next(taken_pc))));
    }
}
