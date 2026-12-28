//! Toshiba CPU900H JR/JRL, CALR, absolute JP and CALL, and LDAR.
use super::{Case, Rows, bit_cases, placed, reference, sequential, transfer};
use tlcs900h::{
    AnalysisPoint as At, Condition as C, CurrentRegister, DestinationMemoryInstruction as Load,
    DestinationMemoryOperation, Instruction, MainInstruction as M, MemoryAddress, Reference,
    Tlcs900H,
};
use typed_isa_core::ReferenceKind;

const CONDITIONS: [C; 16] = [
    C::False,
    C::LessThan,
    C::LessOrEqual,
    C::UnsignedLessOrEqual,
    C::ParityEvenOrOverflow,
    C::Minus,
    C::Zero,
    C::Carry,
    C::True,
    C::GreaterOrEqual,
    C::GreaterThan,
    C::UnsignedGreaterThan,
    C::ParityOddOrNoOverflow,
    C::Plus,
    C::NotZero,
    C::NotCarry,
];

fn point(pc: u32) -> At {
    At::with_current_bank(pc, 3)
}

fn jump(c: Case, condition: C, opcode: u8, long: bool) {
    let op = if long {
        M::JumpRelativeLong {
            condition,
            displacement: c.offset.try_into().unwrap(),
        }
    } else {
        M::JumpRelative {
            condition,
            displacement: c.offset.try_into().unwrap(),
        }
    };
    assert_eq!(c.word, c.field << 8 | u32::from(opcode));
    let len = if long { 3 } else { 2 };
    let bytes = c.word.to_le_bytes();
    let facts = placed::<Tlcs900H>(&point(c.pc), &bytes[..len], Instruction::Main(op));
    let next = point((c.pc + len as u32) & 0xff_ffff);
    if condition == C::False {
        assert!(c.target.is_none());
        sequential(facts.control_flow, next);
    } else {
        transfer(
            facts.control_flow,
            point(c.target.unwrap()),
            (condition != C::True).then_some(next),
            None,
            None,
        );
    }
}

fn calr(c: Case) {
    assert_eq!(c.word, c.field << 8 | 0x1e);
    let op = Instruction::Main(M::CallRelative(c.offset.try_into().unwrap()));
    let facts = placed::<Tlcs900H>(&At::new(c.pc), &c.word.to_le_bytes()[..3], op);
    transfer(
        facts.control_flow,
        At::new(c.target.unwrap()),
        None,
        Some(At::new((c.pc + 3) & 0xff_ffff)),
        None,
    );
}

fn ldar(c: Case<u64>, size: u8, index: u8) {
    assert_eq!(
        c.word,
        u64::from(size + index) << 32 | u64::from(c.field) << 16 | 0x13f3
    );
    let register = CurrentRegister::new(index).unwrap();
    let op = Instruction::DestinationMemory(DestinationMemoryOperation {
        destination: MemoryAddress::PcRelative(c.offset.try_into().unwrap()),
        instruction: if size == 0x20 {
            Load::LoadAddressWord(register)
        } else {
            Load::LoadAddressLong(register)
        },
    });
    let pc = c.pc.try_into().unwrap();
    let facts = placed::<Tlcs900H>(&point(pc), &c.word.to_le_bytes()[..5], op);
    sequential(facts.control_flow, point((pc + 5) & 0xff_ffff));
    reference(
        &facts.static_references,
        Reference::Address(c.target.unwrap().try_into().unwrap()),
        ReferenceKind::Address,
    );
}

pub(super) fn compare(rows: &mut Rows) {
    for pc in [0, 0x10000, 0xfffffb, 0xfffffd, 0xffffff] {
        for (cc, cond) in CONDITIONS.into_iter().enumerate() {
            for raw in 0..256 {
                jump(rows.read("jr900", pc, raw), cond, 0x60 + cc as u8, false);
            }
            for raw in bit_cases(16) {
                jump(rows.read("jrl900", pc, raw), cond, 0x70 + cc as u8, true);
            }
        }
        for raw in bit_cases(16) {
            if pc != 0xfffffd {
                calr(rows.read("calr", pc, raw));
            }
            for size in [0x20, 0x30] {
                for index in 0..8 {
                    ldar(rows.read_as("ldar", u64::from(pc), raw), size, index);
                }
            }
        }
        if pc == 0xfffffd {
            for raw in 0..=0xffff {
                calr(rows.read("calr", pc, raw));
            }
        }
        let absolute = |raw| {
            let dst = u16::try_from(raw).unwrap();
            for (op, instruction) in [(0x1a, M::JumpDirect16(dst)), (0x1c, M::CallDirect16(dst))] {
                let c = rows.read("abs900", pc, raw);
                assert_eq!(c.word, (raw << 8) | op);
                assert_eq!(c.offset, 0);
                let f = placed::<Tlcs900H>(
                    &point(pc),
                    &c.word.to_le_bytes()[..3],
                    Instruction::Main(instruction),
                );
                transfer(
                    f.control_flow,
                    point(c.target.unwrap()),
                    None,
                    (op == 0x1c).then_some(point((pc + 3) & 0xff_ffff)),
                    None,
                );
            }
        };
        if pc == 0xffffff {
            (0..=0xffff).for_each(absolute);
        } else {
            bit_cases(16).for_each(absolute);
        }
    }
}
