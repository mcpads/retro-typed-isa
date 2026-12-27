//! Word and byte entry points can use separate implementations.
//! Assert both directions against independently supplied words and operands.
use super::placement::placed;
use powerpc_gekko_750cl::{
    AnalysisPoint, Instruction, InstructionSemantics, PowerPc750Cl, PowerPcGekko,
    decode_750cl_word, decode_gekko_word, encode_750cl_word, encode_gekko_word,
};

#[track_caller]
pub(crate) fn check(
    pc: u32,
    word: u32,
    op: Instruction,
) -> [(&'static str, InstructionSemantics); 2] {
    assert_eq!(
        decode_gekko_word(word, pc).unwrap(),
        op,
        "Gekko decode word {word:#x} at {pc:#x}"
    );
    assert_eq!(
        decode_750cl_word(word, pc).unwrap(),
        op,
        "750CL decode word {word:#x} at {pc:#x}"
    );
    assert_eq!(
        encode_gekko_word(&op, pc).unwrap(),
        word,
        "Gekko encode word at {pc:#x}"
    );
    assert_eq!(
        encode_750cl_word(&op, pc).unwrap(),
        word,
        "750CL encode word at {pc:#x}"
    );

    let at = AnalysisPoint::new(pc);
    let bytes = word.to_be_bytes();
    [
        ("Gekko", placed::<PowerPcGekko>(&at, &bytes, op.clone())),
        ("750CL", placed::<PowerPc750Cl>(&at, &bytes, op)),
    ]
}
