//! Compare two equally sized saves against a caller's declared return.
use arm7tdmi::{AnalysisPoint, ExecutionState, ProcessorMode, Register, decode_arm_bytes};
use program_analysis::{
    ByteSpan,
    frames::{Contract, Error, Violation, arm::verify_arm7},
    memory::arm7::arm_block,
};
use typed_isa_core::{AccessKind::Write, PathError};

fn main() {
    let at = AnalysisPoint::arm(0x0300_0000, ProcessorMode::Irq);
    let sp = at.register_location(Register::SP);
    let lr = at.register_location(Register::LINK);
    let incoming = |reg| (reg == sp).then_some(0x0300_7f00);
    let decode = |bits: u32| decode_arm_bytes(&bits.to_le_bytes()).unwrap();
    let save = decode(0xe92d_4010); // STMDB sp!,{r4,lr}
    let other = decode(0xe92d_0030); // STMDB sp!,{r4,r5}
    let pop = decode(0xe8bd_8010); // LDMIA sp!,{r4,pc}
    let a = arm_block(&save, at, incoming).unwrap().unwrap();
    let b = arm_block(&other, at, incoming).unwrap().unwrap();
    assert_eq!(a.operand, b.operand);
    assert_eq!(a.operand.source.kind, Write);
    assert_eq!(a.words[1].register, lr);
    assert_ne!(b.words[1].register, lr);
    assert_eq!(
        a.words[1].bytes.unwrap(),
        ByteSpan::new(0x0300_7efc, 4).unwrap()
    );
    assert_eq!(a.write_back, Some(Ok(0x0300_7ef8)));

    // The caller guarantees a private stack and an incoming ARM link.
    let contract = Contract {
        alignment: 8,
        preserves: &[Register::new(4).unwrap()],
        returns: ExecutionState::Arm,
        calls: &[],
    };
    let check = |first| {
        verify_arm7(
            &[(at.location, first), (at.location + 4, pop)],
            at,
            &contract,
        )
    };
    assert_eq!(check(save).unwrap().peak, 8);
    assert!(matches!(
        check(other),
        Err(Error::Path(PathError::Rejected(1, Violation::Return)))
    ));
    println!("Only the first save supplies the original IRQ link to PC.");
}
