//! PSPDEV prefix restrictions and VCMP predicates. Selectors in constant
//! positions and positions beyond the suffix do not address the input.
use super::*;
use crate::{VfpuCompareCondition, VfpuForm, codec::decode_source_prefix};

fn legal(word: u32, n: u32) -> bool {
    (0..n).all(|lane| word & (0x1000 << lane) != 0 || (word >> (2 * lane)) & 3 < n)
}

#[kani::proof]
#[kani::unwind(6)]
fn vcmp_both_prefixes() {
    let n = u32::from(kani::any::<u8>() & 3) + 1;
    let size = match n {
        1 => VectorSize::Single,
        2 => VectorSize::Pair,
        3 => VectorSize::Triple,
        _ => VectorSize::Quad,
    };
    let cc = kani::any::<u8>() & 15;
    let s = kani::any::<u32>() & 0xfffff;
    let t = kani::any::<u32>() & 0xfffff;
    let op = VfpuInstruction::new(
        VfpuForm::new(VfpuOperation::Compare, Some(size)).unwrap(),
        VfpuOperands::Compare {
            condition: VfpuCompareCondition::from_field(cc),
            left: VectorRegister::new(4).unwrap(),
            right: VectorRegister::new(8).unwrap(),
        },
    )
    .unwrap();
    let state = VfpuPrefixState {
        source: SourcePrefixState::Known(decode_source_prefix(s)),
        target: SourcePrefixState::Known(decode_source_prefix(t)),
        destination: DestinationPrefixState::Inactive,
    };
    let need_s = cc != 0 && cc != 4;
    let need_t = need_s && cc < 8;
    let expected = if need_s && !legal(s, n) {
        Some(VfpuControlRegister::SourcePrefix)
    } else if need_t && !legal(t, n) {
        Some(VfpuControlRegister::TargetPrefix)
    } else {
        None
    };
    let actual = match validate_prefixes(&op, state) {
        Ok(()) => None,
        Err(SemanticError::ProhibitedPrefix { control, .. }) => Some(control),
        Err(_) => panic!("unexpected prefix error"),
    };
    assert_eq!(actual, expected);
}
