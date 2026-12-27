//! M68000PRM Bcc, BRA, BSR and DBcc. The branch base stays at the
//! extension-word address for word forms. MC68000UM §6.3.10 covers odd fetches.
use super::{Case, Rows, bit_cases, sequential, transfer};
use m68000::{
    AnalysisPoint as At, BranchDisplacement as D, BranchKind as Kind, CodeLocation as Pc,
    Condition as C, DataRegister, DecodeError, EncodeError, Instruction, Mc68000, PrivilegeMode,
    SemanticError,
};
use typed_isa_core::{SourceSemanticsError, StaticSemantics, TypedIsa};

const CONDITIONS: [C; 16] = [
    C::True,
    C::False,
    C::High,
    C::LowOrSame,
    C::CarryClear,
    C::CarrySet,
    C::NotEqual,
    C::Equal,
    C::OverflowClear,
    C::OverflowSet,
    C::Plus,
    C::Minus,
    C::GreaterOrEqual,
    C::LessThan,
    C::GreaterThan,
    C::LessOrEqual,
];

fn check(c: Case, op: Instruction, bytes: &[u8]) {
    let location = Pc::new(c.pc);
    let decoded = Mc68000::decode_one(bytes, &location).unwrap();
    assert_eq!(decoded.source().as_slice(), bytes);
    assert_eq!(*decoded.instruction(), op);
    assert_eq!(
        Mc68000::encode_one(&op, &location).unwrap().as_slice(),
        bytes
    );
    let (never, conditional, link) = match op {
        Instruction::Branch { kind, .. } => (
            false,
            matches!(kind, Kind::Conditional(_)),
            kind == Kind::Subroutine,
        ),
        Instruction::DecrementBranch { condition, .. } => (condition == C::True, true, false),
        _ => unreachable!(),
    };
    assert_eq!(c.target.is_none(), never);
    for mode in [
        PrivilegeMode::User,
        PrivilegeMode::Supervisor,
        PrivilegeMode::Unknown,
    ] {
        let point = |x| At::new(Pc::new(x), mode);
        let facts = Mc68000::decode_with_semantics(bytes, &point(c.pc));
        let next = point(c.pc.wrapping_add(bytes.len() as u32));
        match c.target {
            None => sequential(facts.unwrap().1.control_flow, next),
            Some(dest) if dest & 1 == 1 => {
                assert!(
                    matches!(facts,
                    Err(SourceSemanticsError::Semantics(SemanticError::UnalignedTarget {target}))
                    if target == dest),
                    "{c:?}"
                );
            }
            Some(dest) => {
                assert_eq!(point(dest).location.bus_address(), dest % (1 << 24));
                transfer(
                    facts.unwrap().1.control_flow,
                    point(dest),
                    conditional.then_some(next),
                    link.then_some(next),
                    None,
                );
            }
        }
    }
}

fn word(c: Case, opcode: u8, kind: Kind) {
    let [hi, lo] = u16::try_from(c.field).unwrap().to_be_bytes();
    let bytes = [opcode, 0, hi, lo];
    assert_eq!(c.word.to_be_bytes(), bytes);
    let op = Instruction::Branch {
        kind,
        displacement: D::Word(c.offset.try_into().unwrap()),
    };
    check(c, op, &bytes);
}

pub(super) fn compare(rows: &mut Rows) {
    for pc in [0, 0x00ff_fffc, 0x0100_0000, 0xffff_fffc, 0xffff_fffe] {
        for (cc, condition) in CONDITIONS.into_iter().enumerate() {
            let kind = match cc {
                0 => Kind::Always,
                1 => Kind::Subroutine,
                _ => Kind::Conditional(condition),
            };
            let opcode = 0x60 + cc as u8;
            let zero = Instruction::Branch {
                kind,
                displacement: D::Byte(0),
            };
            assert!(matches!(
                Mc68000::encode_one(&zero, &Pc::new(pc)),
                Err(EncodeError::ZeroByteBranchDisplacement)
            ));
            assert!(matches!(
                Mc68000::decode_one(&[opcode, 0], &Pc::new(pc)),
                Err(DecodeError::TruncatedInput {
                    needed: 4,
                    available: 2
                })
            ));
            for raw in 1..=u8::MAX {
                let c = rows.read("m68k_b", pc, raw.into());
                assert_eq!(c.word.to_be_bytes(), [0, 0, opcode, raw]);
                let op = Instruction::Branch {
                    kind,
                    displacement: D::Byte(c.offset.try_into().unwrap()),
                };
                check(c, op, &[opcode, raw]);
            }
            let dense = cc == 1 && pc == 0xffff_fffc;
            for raw in bit_cases(16) {
                if !dense {
                    word(rows.read("m68k_w", pc, raw), opcode, kind);
                }
                let c = rows.read("dbcc", pc, raw);
                let [hi, lo] = (raw as u16).to_be_bytes();
                let bytes = [0x50 + cc as u8, 0xc8, hi, lo];
                assert_eq!(c.word.to_be_bytes(), bytes);
                let op = Instruction::DecrementBranch {
                    condition,
                    register: DataRegister::D0,
                    displacement: c.offset.try_into().unwrap(),
                };
                check(c, op, &bytes);
            }
            if dense {
                for raw in 0..=0xffff {
                    word(rows.read("m68k_w", pc, raw), opcode, kind);
                }
            }
        }
    }
}
