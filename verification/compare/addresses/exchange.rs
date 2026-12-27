//! DDI 0100I A4.1.8 and A7.1.17. A branch changes state at its
//! destination, while the return site retains the original state.
use super::{Rows, bit_cases, placed, split_fields, transfer};
use arm946e_s::{
    AnalysisPoint as At, Arm946EsArm, Arm946EsThumb, ArmInstruction as Arm, DecodeError,
    EncodeError, ProcessorMode, SemanticError, ThumbInstruction as Thumb, decode_arm_bytes,
    decode_thumb_bytes, encode_arm_bytes, encode_thumb_bytes,
};
use typed_isa_core::StaticSemantics;

const MODE: ProcessorMode = ProcessorMode::Supervisor;

fn rejected<P>(at: &At, bytes: &[u8; 4], op: P::Instruction)
where
    P: StaticSemantics<
            AnalysisPoint = At,
            CodeLocation = u32,
            DecodeError = DecodeError,
            EncodeError = EncodeError,
            SemanticError = SemanticError,
        >,
{
    assert!(matches!(
        P::decode_one(bytes, &at.location),
        Err(DecodeError::UnpredictableEncoding { width: 32, value })
            if value == u32::from_le_bytes(*bytes)
    ));
    assert!(matches!(
        P::encode_one(&op, &at.location),
        Err(EncodeError::InvalidOperand { .. })
    ));
    assert!(matches!(
        P::semantics(&op, at),
        Err(SemanticError::Encode(EncodeError::InvalidOperand { .. }))
    ));
}

pub fn compare(rows: &mut Rows) {
    for pc in [0, 0x0200_0000, 0xffff_fff8, 0xffff_fffc] {
        let at = At::arm(pc, MODE);
        for field in bit_cases(25) {
            let c = rows.read("blx_arm", pc, field);
            assert_eq!(c.word, 0xfa00_0000 | ((field & 1) << 24) | field >> 1);
            let op = Arm::BranchLinkExchangeImmediate {
                displacement: c.offset,
            };
            let bytes = c.word.to_le_bytes();
            assert_eq!(decode_arm_bytes(&bytes).unwrap(), op);
            assert_eq!(encode_arm_bytes(&op).unwrap(), bytes);
            if let Some(dest) = c.target {
                let facts = placed::<Arm946EsArm>(&at, &bytes, op);
                transfer(
                    facts.control_flow,
                    At::thumb(dest, MODE),
                    None,
                    Some(At::arm(pc.wrapping_add(4), MODE)),
                    None,
                );
            } else {
                rejected::<Arm946EsArm>(&at, &bytes, op);
            }
        }
    }
    for pc in [0, 2, 0x0200_0002, 0xffff_fffc, 0xffff_fffe] {
        let at = At::thumb(pc, MODE);
        for field in split_fields(11, 10) {
            let c = rows.read("blx_thumb", pc, field);
            assert_eq!(c.word, 0xe800_f000 | ((field & 0x3ff) << 17) | field >> 10);
            let op = Thumb::BranchLinkExchangeImmediate {
                displacement: c.offset,
            };
            let bytes = c.word.to_le_bytes();
            assert_eq!(decode_thumb_bytes(&bytes).unwrap(), op);
            assert_eq!(encode_thumb_bytes(&op).unwrap(), bytes);
            if let Some(dest) = c.target.filter(|_| pc.checked_add(2).is_some()) {
                let facts = placed::<Arm946EsThumb>(&at, &bytes, op);
                transfer(
                    facts.control_flow,
                    At::arm(dest, MODE),
                    None,
                    Some(At::thumb(pc.wrapping_add(4), MODE)),
                    None,
                );
            } else {
                rejected::<Arm946EsThumb>(&at, &bytes, op);
            }
        }
    }
    // An ARMv5 Thumb BLX suffix with bit zero set is not an admitted pair.
    for prefix in [0xf000u16, 0xf7ff] {
        for low in (1..2048u16).step_by(2) {
            let [a, b] = prefix.to_le_bytes();
            let [c, d] = (0xe800 | low).to_le_bytes();
            assert!(decode_thumb_bytes(&[a, b, c, d]).is_err());
        }
    }
    for d in [-(1 << 25) - 2, -1, 1, 1 << 25] {
        assert!(encode_arm_bytes(&Arm::BranchLinkExchangeImmediate { displacement: d }).is_err());
    }
    for d in [-(1 << 22) - 4, -2, 2, 1 << 22] {
        assert!(
            encode_thumb_bytes(&Thumb::BranchLinkExchangeImmediate { displacement: d }).is_err()
        );
    }
}
