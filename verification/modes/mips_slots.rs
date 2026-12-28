//! Placement and execution are separate. Branch-likely annulment
//! cannot turn a branch opcode into an ordinary slot instruction.
//! EE Core User's Manual v6.0 p. 25, VR43xx pp. 369 and 434,
//! R3000 Software Reference p. A-5 and ALLEGREX Restrictions.
use typed_isa_core::{FlowError, FlowGraph, SequenceError, StaticSemantics};

const PC: u32 = 0x1000;
const ADDIU: u32 = 0x2403_1234;

// rs=1 and rt=2 keep the predicates unknown. All targets lie outside
// the supplied inventory. Keep the likely bit from the field source.
fn transfers() -> Vec<(u32, bool)> {
    let mut words = vec![
        (0x0800_0410, false),
        (0x0c00_0410, false),
        (0x0020_0008, false),
        (0x0020_f809, false),
    ];
    for likely in [false, true] {
        for base in [0x1022_0008, 0x1422_0008, 0x1820_0008, 0x1c20_0008] {
            words.push((base | u32::from(likely) << 30, likely));
        }
        for rt in [0, 1, 16, 17] {
            words.push((0x0420_0008 | rt << 16 | u32::from(likely) << 17, likely));
        }
    }
    words
}

fn with_coprocessors(cops: std::ops::RangeInclusive<u32>) -> Vec<(u32, bool)> {
    let mut words = transfers();
    for cp in cops {
        for kind in 0..4 {
            words.push((0x4100_0008 | cp << 26 | kind << 16, kind >= 2));
        }
    }
    words
}

#[track_caller]
fn ee_pair(owner: u32, slot: u32, prohibited: bool, annul: bool) {
    use r5900::{
        AnalysisPoint, Assembler, AssemblerError, R5900, SemanticError::IllegalDelaySlot,
        decode_word,
    };
    let a = decode_word(owner, PC).unwrap();
    let b = decode_word(slot, PC + 4).unwrap();
    let entry = AnalysisPoint::new(PC);
    let flow = R5900::semantics(&a, &entry).unwrap().control_flow;
    assert_eq!(flow.delay_slot.is_none(), annul, "{owner:08x}");
    R5900::semantics(&b, &AnalysisPoint::new(PC + 4)).unwrap();
    let error = IllegalDelaySlot {
        location: PC + 4,
        transfer: a.form(),
        slot: b.form(),
    };
    let assembled = Assembler::new()
        .emit(a.clone())
        .emit(b.clone())
        .assemble(PC);
    let rejected = match assembled {
        Ok(_) => false,
        Err(AssemblerError::Semantics(e)) if e == error => true,
        Err(e) => panic!("{owner:08x} {slot:08x} {e}"),
    };
    assert_eq!(rejected, prohibited, "placement {owner:08x} {slot:08x}");
    let code = [(PC + 4, b), (PC, a)];
    let denied = match FlowGraph::<R5900>::propagate_with_slots(&code, entry, |_, _| true) {
        Ok(g) => {
            assert_eq!(g.facts().instructions().len(), if annul { 1 } else { 2 });
            false
        }
        Err(FlowError::Semantics(SequenceError::Semantics { index: 0, source }))
            if source == error =>
        {
            true
        }
        Err(e) => panic!("{owner:08x} {slot:08x} {e}"),
    };
    assert_eq!(
        denied,
        prohibited && !annul,
        "execution {owner:08x} {slot:08x}"
    );
}

#[test]
fn ee_owner_categories_and_slot_fields() {
    // SYNC stype 0xxxx/1xxxx, all assigned CACHE operations, ERET,
    // nested jump/branch and BLTZALL zero in particular.
    let owners = with_coprocessors(0..=2);
    assert_eq!(owners.len(), 32);
    assert_eq!(owners.iter().filter(|x| x.1).count(), 14);
    let mut banned: Vec<_> = owners.iter().map(|x| x.0).collect();
    banned.extend([0x0412_0008, 0x5421_0008, 0x4200_0018]);
    banned.extend((0..32).map(|s| 0xf | s << 6));
    for op in [
        0, 1, 2, 4, 5, 6, 7, 10, 11, 12, 14, 16, 17, 18, 19, 20, 22, 24, 26, 28,
    ] {
        for base in [0, 1, 31] {
            for imm in [0, 0x7fff, 0x8000, 0xffff] {
                banned.push(0xbc00_0000 | op << 16 | base << 21 | imm);
            }
        }
    }
    let mut restricted = vec![0x4200_0001, 0x4200_0002, 0x4200_0006]; // TLBR, TLBWI, TLBWR
    for rs in 0..32 {
        restricted.push(rs << 21 | 0x29); // MTSA
        for base in [0x0418_0000, 0x0419_0000] {
            // MTSAB, MTSAH
            for imm in [0, 7, 8, 15, 0x8000, 0xffff] {
                restricted.push(rs << 21 | base | imm);
            }
        }
    }
    // Contrast BEQL and BNEL r1,r1, taken and annulled respectively.
    for (owner, likely) in owners
        .into_iter()
        .chain([(0x5021_0008, true), (0x5421_0008, true)])
    {
        let annul = owner == 0x5421_0008;
        for &slot in &banned {
            ee_pair(owner, slot, true, annul)
        }
        for &slot in &restricted {
            ee_pair(owner, slot, likely, annul)
        }
        for slot in [ADDIU, 0x4200_0008, 0x0000_1028] {
            // TLBP and MFSA
            ee_pair(owner, slot, false, annul)
        }
    }
}

#[test]
fn vr_slot_list_at_both_fr_values() {
    use vr4300::{
        AnalysisPoint, Assembler, AssemblerError, SemanticError::IllegalDelaySlot, StatusFr,
        Vr4300Fr0, Vr4300Fr1, decode_word,
    };
    let pc = u64::from(PC);
    let owners = with_coprocessors(0..=2);
    let mut slots: Vec<_> = owners.iter().map(|x| (x.0, true)).collect();
    slots.extend([
        (0x5421_0008, true),
        (0x0412_0008, true),
        (0x4200_0018, true),
        (ADDIU, false),
        (0x0000_000f, false),
        (0x4200_0001, false),
        (0xbc00_ffff, false),
    ]);
    let entry = AnalysisPoint::new(pc);
    for fr in [StatusFr::Zero, StatusFr::One] {
        for (owner, _) in owners.iter().copied().chain([(0x5421_0008, true)]) {
            let a = decode_word(owner, pc, fr).unwrap();
            for &(slot, banned) in &slots {
                let b = decode_word(slot, pc + 4, fr).unwrap();
                let error = IllegalDelaySlot {
                    location: pc + 4,
                    transfer: a.form(),
                    slot: b.form(),
                };
                let denied = match Assembler::new().emit(a).emit(b).assemble(pc, fr) {
                    Ok(_) => false,
                    Err(AssemblerError::Semantics(e)) if e == error => true,
                    Err(e) => panic!("{fr:?} {owner:08x} {slot:08x} {e}"),
                };
                assert_eq!(denied, banned, "{fr:?} {owner:08x} {slot:08x}");
                let code = [(pc + 4, b), (pc, a)];
                let check = match fr {
                    StatusFr::Zero => {
                        FlowGraph::<Vr4300Fr0>::propagate_with_slots(&code, entry, |_, _| true)
                            .map(|g| g.facts().instructions().len())
                    }
                    StatusFr::One => {
                        FlowGraph::<Vr4300Fr1>::propagate_with_slots(&code, entry, |_, _| true)
                            .map(|g| g.facts().instructions().len())
                    }
                };
                let annul = owner == 0x5421_0008;
                let denied = match check {
                    Ok(n) => {
                        assert_eq!(n, if annul { 1 } else { 2 });
                        false
                    }
                    Err(FlowError::Semantics(SequenceError::Semantics { index: 0, source }))
                        if source == error =>
                    {
                        true
                    }
                    Err(e) => panic!("{fr:?} {owner:08x} {slot:08x} {e}"),
                };
                assert_eq!(denied, banned && !annul, "{fr:?} {owner:08x} {slot:08x}");
            }
        }
    }
}

#[test]
fn r3000a_no_jump_in_a_branch_slot() {
    use psx_r3000a::{Assembler, AssemblerError, PsxR3000A, decode_word};
    let owners: Vec<_> = transfers()
        .into_iter()
        .filter_map(|(word, l)| (!l).then_some(word))
        .collect();
    assert_eq!(owners.len(), 12);
    for &owner in &owners {
        for slot in owners.iter().copied().chain([ADDIU]) {
            let a = decode_word(owner, PC).unwrap();
            let b = decode_word(slot, PC + 4).unwrap();
            let denied = match Assembler::new()
                .emit(a.clone())
                .emit(b.clone())
                .assemble(PC)
            {
                Ok(_) => false,
                Err(AssemblerError::ControlFlowInDelaySlot {
                    branch_address: PC,
                    slot_address,
                }) if slot_address == PC + 4 => true,
                Err(e) => panic!("{owner:08x} {slot:08x} {e}"),
            };
            assert_eq!(denied, slot != ADDIU);
            let code = [(PC + 4, b), (PC, a)];
            let denied = match FlowGraph::<PsxR3000A>::propagate_with_slots(&code, PC, |_, _| true)
            {
                Ok(_) => false,
                Err(FlowError::UnsafeSlot(0)) => true,
                Err(e) => panic!("{owner:08x} {slot:08x} {e}"),
            };
            assert_eq!(denied, slot != ADDIU);
        }
    }
}

#[test]
fn allegrex_jump_fpu_and_vfpu_branches() {
    use allegrex::SemanticError::TransferInDelaySlot;
    let mut words = with_coprocessors(1..=1);
    // VFPU_CC has six conditions. Their branch encodings include
    // both senses of the condition, with and without annulment.
    for field in 0..24 {
        words.push((0x4900_0008 | field << 16, field & 2 != 0));
    }
    assert_eq!(words.len(), 48);
    for &(owner, _) in &words {
        for &(slot, _) in &words {
            super::psp_slots::check(owner, slot, Some(TransferInDelaySlot));
        }
        super::psp_slots::check(owner, ADDIU, None);
    }
}
