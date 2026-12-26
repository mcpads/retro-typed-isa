// DDI 0100I A4.1.19/32/36/96, A5.5. These are the generic
// coprocessor field roles and ARM-side effects. No device is assumed.
use arm7tdmi::{
    AnalysisPoint as P, Arm7TdmiArm as V4, Flag, InstructionSemantics, Location as L,
    MemoryAddress, ProcessorMode::Irq, Register,
};
use arm946e_s::Arm946EsArm as V5;
use typed_isa_core::{
    AccessKind::{Read, Write},
    AccessOccurrence::Always,
    StaticSemantics,
};

fn facts(w: u32) -> Vec<InstructionSemantics> {
    let b = w.to_le_bytes();
    let pc = P::arm(0x1000, Irq);
    let mut out = vec![V5::decode_with_semantics(&b, &pc).unwrap().1];
    if w >> 28 != 15 {
        out.push(V4::decode_with_semantics(&b, &pc).unwrap().1);
    }
    out
}

#[test]
fn mcr_cannot_read_pc_but_mrc_to_pc_sets_nzcv() {
    assert!(arm7tdmi::decode_arm_bytes(&0xee03_f514u32.to_le_bytes()).is_err());
    for c in [0xe0000000, 0xf0000000] {
        assert!(arm946e_s::decode_arm_bytes(&(c | 0x0e03_f514u32).to_le_bytes()).is_err());
        for f in facts(c | 0x0e13_f514) {
            for flag in [Flag::Negative, Flag::Zero, Flag::Carry, Flag::Overflow] {
                assert!(f.may_write::<V5>(&L::Flag(flag)));
            }
        }
    }
}

#[test]
fn mcr_targets_crn_and_mrc_reads_it() {
    for c in [0xe0000000, 0xf0000000] {
        for l in [0, 1 << 20] {
            for f in facts(c | 0x0ea3_05f4 | l) {
                let main=f.location_accesses.iter().find(|x|matches!(x.location,L::CoprocessorRegister {register,coprocessor} if register.value()==3 && coprocessor.value()==5)).unwrap();
                assert_eq!(main.kind, if l == 0 { Write } else { Read });
                assert_eq!(main.occurrence, Always);
                assert!(f.location_accesses.iter().any(|x|x.kind==Write && matches!(x.location,L::CoprocessorCommand {opcode,info:7,coprocessor} if opcode.value()==5 && coprocessor.value()==5)));
            }
        }
    }
}

#[test]
fn an_unindexed_option_is_not_an_address_offset() {
    let base = P::arm(0x1000, Irq).register_location(Register::new(2).unwrap());
    for c in [0xe0000000, 0xf0000000] {
        for option in 0..256 {
            let w = c | 0x0c92_3500 | option;
            for f in facts(w) {
                assert!(f.may_read::<V5>(&L::Register(base)));
                assert!(!f.may_write::<V5>(&L::Register(base)));
                assert!(f.location_accesses.iter().any(|x|matches!(x.location,L::Memory(m) if matches!(m.address,MemoryAddress::Coprocessor{offset:0,..}))));
            }
            let b = w.to_le_bytes();
            let i = arm946e_s::decode_arm_bytes(&b).unwrap();
            assert_eq!(arm946e_s::encode_arm_bytes(&i).unwrap(), b);
        }
    }
}

#[test]
fn coprocessor_writeback_cannot_target_pc() {
    for op in [0x0c2f_3501u32, 0x0daf_3501, 0x0c3f_3501, 0x0dbf_3501] {
        assert!(arm7tdmi::decode_arm_bytes(&(0xe0000000 | op).to_le_bytes()).is_err());
        for c in [0xe0000000, 0xf0000000] {
            assert!(arm946e_s::decode_arm_bytes(&(c | op).to_le_bytes()).is_err());
        }
    }
}

#[test]
fn unindexed_requires_u_and_preserves_the_option() {
    let b = 0xec92_35fau32.to_le_bytes();
    let mut i = arm7tdmi::decode_arm_bytes(&b).unwrap();
    let arm7tdmi::ArmInstruction::CoprocessorDataTransfer {
        index,
        offset_words,
        ref mut add,
        ..
    } = i
    else {
        panic!()
    };
    assert_eq!(index, arm7tdmi::IndexMode::CoprocessorUnindexed);
    assert_eq!(offset_words, 250);
    *add = false;
    assert!(arm7tdmi::encode_arm_bytes(&i).is_err());
    assert!(arm946e_s::encode_arm_bytes(&arm946e_s::ArmInstruction::Armv4T(i)).is_err());
}
