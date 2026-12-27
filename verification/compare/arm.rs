use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, ArmInstruction, Condition, DataOperation, ExecutionState, Location,
    Operand2, ProcessorMode, Register, RotatedImmediate, decode_arm_bytes, encode_arm_bytes,
};
use program_analysis::{
    RegisterAnalysis,
    frames::{Contract, Error, Violation, arm::verify_arm7},
};
use typed_isa_core::PathError;

const PC: u32 = 0x1000;
const ENTRY: AnalysisPoint = AnalysisPoint::arm(PC, ProcessorMode::Irq);

pub fn immediate(field: u32, word: u32, mask: u32, expected: Option<&[u32]>) {
    let bytes = word.to_le_bytes();
    let op = decode_arm_bytes(&bytes).unwrap();
    let r2 = Register::new(2).unwrap();
    let imm = RotatedImmediate::new(field as u8, (field >> 8) as u8 * 2).unwrap();
    assert_eq!(imm.resolved_value(), mask);
    assert_eq!(
        op,
        ArmInstruction::DataProcessing {
            condition: Condition::Always,
            operation: DataOperation::And,
            set_flags: false,
            destination: r2,
            first: r2,
            second: Operand2::Immediate(imm),
        }
    );
    assert_eq!(encode_arm_bytes(&op), Ok(bytes));
    let r = Location::Register(ENTRY.register_location(r2));
    let a = RegisterAnalysis::<Arm7TdmiArm>::analyze(&[(PC, op)], ENTRY, &[r]).unwrap();
    assert_eq!(a.values_after(0, &r), expected, "ARM {field:#x}");
}

pub fn frame(words: u32, save: u32, write: u32, source: u32, load: u32, restored: bool) {
    let depth = 4 * words;
    let body = [
        0xe24d_d000 | depth,                      // SUB sp,sp,#depth
        0xe58d_e000 | (4 * save),                 // STR lr,[sp,#save]
        0x1a00_0000,                              // BNE to MOV
        0xe58d_0000 | source << 12 | (4 * write), // STR r0 or lr,[sp,#write]
        0xe3a0_e000,                              // MOV lr,#0
        0xe59d_e000 | (4 * load),                 // LDR lr,[sp,#load]
        0xe28d_d000 | depth,                      // ADD sp,sp,#depth
        0xe12f_ff1e,                              // BX lr
    ];
    let code: Vec<_> = body
        .iter()
        .enumerate()
        .map(|(i, w)| {
            (
                PC + 4 * i as u32,
                decode_arm_bytes(&w.to_le_bytes()).unwrap(),
            )
        })
        .collect();
    let contract = Contract {
        alignment: 8,
        returns: ExecutionState::Arm,
        preserves: &[],
        calls: &[],
    };
    let result = verify_arm7(&code, ENTRY, &contract);
    match result {
        Ok(proof) if restored => {
            assert_eq!(proof.exits, [7]);
            assert_eq!(proof.peak, depth);
        }
        Err(Error::Path(PathError::Rejected(7, Violation::Return))) if !restored => {}
        other => panic!(
            "frame {words} {save} {write} {source} {load} expected restoration {restored}, got {other:?}"
        ),
    }
}
