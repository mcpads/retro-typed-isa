//! ARM DDI 0100I A2.7–8, A4.1.5, A5.2 and A7 Thumb instruction formats.
//! Check the raw encoding separately from placement. In particular the PC
//! bias may exceed the address space before a negative displacement is added.
mod invalid;

use super::{Case, Rows, placed, reference, sequential, transfer};
use arm7tdmi::{
    AddressOffset, AddressingMode2, AnalysisPoint as At, Arm7TdmiArm as Arm,
    Arm7TdmiThumb as Thumb, ArmInstruction as A, Condition, DecodeError, EncodeError, IndexMode,
    LowRegister, ProcessorMode, Reference, Register, SemanticError, ThumbInstruction as T,
    TransferWidth, decode_arm_bytes, decode_thumb_bytes, encode_arm_bytes, encode_thumb_bytes,
};
use typed_isa_core::{ReferenceKind, StaticSemantics};

const MODE: ProcessorMode = ProcessorMode::Irq;

fn rejected<P>(at: At, bytes: &[u8], op: P::Instruction, value: u32)
where
    P: StaticSemantics<
            CodeLocation = u32,
            AnalysisPoint = At,
            DecodeError = DecodeError,
            EncodeError = EncodeError,
            SemanticError = SemanticError,
        >,
{
    assert_eq!(
        P::decode_one(bytes, &at.location),
        Err(DecodeError::UnpredictableEncoding {
            width: (bytes.len() * 8) as u8,
            value,
        }),
        "{at:?} {op:?}"
    );
    assert!(
        matches!(
            P::encode_one(&op, &at.location),
            Err(EncodeError::InvalidOperand { .. })
        ),
        "{at:?} {op:?}"
    );
    assert!(
        matches!(
            P::semantics(&op, &at),
            Err(SemanticError::Encode(EncodeError::InvalidOperand { .. }))
        ),
        "{at:?} {op:?}"
    );
}

fn branch(case: Case, opcode: u32) {
    let Case {
        pc,
        field,
        word,
        offset,
        target,
    } = case;
    let at = At::arm(pc, MODE);
    let conditional = opcode == 0x1a;
    let link = opcode == 0xeb;
    let op = A::Branch {
        condition: if conditional {
            Condition::NotEqual
        } else {
            Condition::Always
        },
        link,
        displacement: offset,
    };
    let bytes = word.to_le_bytes();
    assert_eq!(word, opcode << 24 | field);
    assert_eq!(decode_arm_bytes(&bytes), Ok(op));
    assert_eq!(encode_arm_bytes(&op), Ok(bytes));
    let dest = target.map(|x| At::arm(x, MODE));
    assert_eq!(at.relative_branch_target(offset, at.state), dest);
    if let Some(dest) = dest.filter(|_| !conditional || pc.checked_add(4).is_some()) {
        let facts = placed::<Arm>(&at, &bytes, op);
        let next = At::arm(pc.wrapping_add(4), MODE);
        transfer(
            facts.control_flow,
            dest,
            conditional.then_some(next),
            link.then_some(next),
            None,
        );
    } else {
        rejected::<Arm>(at, &bytes, op, word);
    }
}

fn load(case: Case, add: bool) {
    let Case {
        pc,
        field,
        word,
        offset,
        target,
    } = case;
    let at = At::arm(pc, MODE);
    let bytes = word.to_le_bytes();
    let op = A::SingleTransfer {
        condition: Condition::Always,
        load: true,
        width: TransferWidth::Word,
        register: Register::new(3).unwrap(),
        address: AddressingMode2 {
            base: Register::PC,
            add,
            index: IndexMode::Offset,
            offset: AddressOffset::Immediate(field.try_into().unwrap()),
        },
    };
    assert_eq!(decode_arm_bytes(&bytes), Ok(op));
    assert_eq!(encode_arm_bytes(&op), Ok(bytes));
    let effective = target.unwrap();
    assert_eq!(effective, pc.wrapping_add(8).wrapping_add_signed(offset));
    assert_eq!(op.pc_relative_address(pc), target);
    if pc.checked_add(4).is_none() {
        return rejected::<Arm>(at, &bytes, op, word);
    }
    let facts = placed::<Arm>(&at, &bytes, op);
    sequential(facts.control_flow, At::arm(pc + 4, MODE));
    reference(
        &facts.static_references,
        Reference::Memory {
            address: effective & !3,
            byte_len: 4,
        },
        ReferenceKind::Read,
    );
}

fn thumb(case: Case, op: T) {
    let Case {
        pc,
        word,
        offset,
        target,
        ..
    } = case;
    let at = At::thumb(pc, MODE);
    let pair = matches!(op, T::BranchLink { .. });
    let conditional = matches!(op, T::ConditionalBranch { .. });
    let length = if pair { 4 } else { 2 };
    assert!(pair || u16::try_from(word).is_ok(), "oversized Thumb word");
    let field = if pair {
        ((word & 0x7ff) << 11) | ((word >> 16) & 0x7ff)
    } else if matches!(op, T::UnconditionalBranch { .. }) {
        word & 0x7ff
    } else {
        word & 0xff
    };
    assert_eq!(case.field, field);
    let raw = word.to_le_bytes();
    let bytes = &raw[..length];
    assert_eq!(decode_thumb_bytes(bytes), Ok(op));
    assert_eq!(encode_thumb_bytes(&op).unwrap(), bytes);
    let next = At::thumb(pc.wrapping_add(length as u32), MODE);
    if matches!(op, T::PcRelativeLoad { .. }) {
        if pc.checked_add(2).is_none() {
            return rejected::<Thumb>(at, bytes, op, word);
        }
        let facts = placed::<Thumb>(&at, bytes, op);
        sequential(facts.control_flow, next);
        return reference(
            &facts.static_references,
            Reference::Memory {
                address: target.unwrap(),
                byte_len: 4,
            },
            ReferenceKind::Read,
        );
    }
    let dest = target.map(|x| At::thumb(x, MODE));
    assert_eq!(at.relative_branch_target(offset, at.state), dest);
    // A conditional fallthrough and the second half of BL both need PC+2.
    if let Some(dest) = dest.filter(|_| !(pair || conditional) || pc.checked_add(2).is_some()) {
        let facts = placed::<Thumb>(&at, bytes, op);
        transfer(
            facts.control_flow,
            dest,
            conditional.then_some(next),
            pair.then_some(next),
            None,
        );
    } else {
        rejected::<Thumb>(at, bytes, op, word);
    }
}

pub fn compare(rows: &mut Rows) {
    invalid::compare();
    for pc in [0, 0x0300_0000, 0xffff_fff8, 0xffff_fffc] {
        let bits = (0..24).flat_map(|n| [1 << n, 0xff_ffff ^ (1 << n)]);
        for field in [0, 0xff_ffff].into_iter().chain(bits) {
            for op in [0xea, 0xeb, 0x1a] {
                branch(rows.read("arm24", pc, field), op);
            }
        }
        for i in 0..4096 {
            for add in [false, true] {
                load(rows.read("ldr", pc, i), add);
            }
        }
    }
    for pc in [0, 0x0300_0002, 0xffff_fffc, 0xffff_fffe] {
        for i in 0..256 {
            let c = rows.read("thumb8", pc, i);
            let displacement = c.offset.try_into().unwrap();
            thumb(
                c,
                T::ConditionalBranch {
                    condition: Condition::NotEqual,
                    displacement,
                },
            );
            let c = rows.read("pool", pc, i);
            let offset = c.offset.try_into().unwrap();
            thumb(
                c,
                T::PcRelativeLoad {
                    destination: LowRegister::new(3).unwrap(),
                    offset,
                },
            );
        }
        for i in 0..2048 {
            let c = rows.read("thumb11", pc, i);
            let displacement = c.offset.try_into().unwrap();
            thumb(c, T::UnconditionalBranch { displacement });
            let mut pair = |field| {
                let c = rows.read("thumb22", pc, field);
                let displacement = c.offset;
                thumb(c, T::BranchLink { displacement });
            };
            pair(i << 11);
            pair(i << 11 | 2047);
            if i != 0 && i != 2047 {
                pair(0x1f_f800 | i);
                pair(0x20_0000 | i);
            }
        }
    }
}
