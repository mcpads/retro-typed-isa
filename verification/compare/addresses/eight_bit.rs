//! Zilog UM0080 JR/DJNZ and Hudson HuC6280 relative branches.
use super::{Rows, placed, reference, transfer};
use huc6280::{
    AddressPattern, AddressingMode, AnalysisPoint as At, HuC6280, Instruction, Mnemonic as M,
    Operand, Reference, TState,
};
use typed_isa_core::ReferenceKind;
use z80::{Condition as Z, Instruction as ZOp, Z80};

pub(super) fn compare(rows: &mut Rows) {
    for pc in [0u16, 0x8000, 0xfffd, 0xfffe, 0xffff] {
        for raw in 0..=u8::MAX {
            let read = |rows: &mut Rows, key| rows.read(key, pc.into(), raw.into());
            for opcode in [0x10, 0x18, 0x20, 0x28, 0x30, 0x38] {
                let c = read(rows, "z80");
                let d = c.offset.try_into().unwrap();
                let op = match opcode {
                    0x10 => ZOp::Djnz(d),
                    0x18 => ZOp::Jr(d),
                    0x20 => ZOp::JrCond(Z::Nz, d),
                    0x28 => ZOp::JrCond(Z::Z, d),
                    0x30 => ZOp::JrCond(Z::Nc, d),
                    0x38 => ZOp::JrCond(Z::C, d),
                    _ => unreachable!(),
                };
                assert_eq!(c.word.to_le_bytes(), [opcode, raw, 0, 0]);
                let facts = placed::<Z80>(&pc, &[opcode, raw], op);
                transfer(
                    facts.control_flow,
                    c.target.unwrap().try_into().unwrap(),
                    (opcode != 0x18).then_some(pc.wrapping_add(2)),
                    None,
                    None,
                );
            }

            for (opcode, m) in [
                (0x10, M::Bpl),
                (0x30, M::Bmi),
                (0x50, M::Bvc),
                (0x70, M::Bvs),
                (0x90, M::Bcc),
                (0xb0, M::Bcs),
                (0xd0, M::Bne),
                (0xf0, M::Beq),
                (0x80, M::Bra),
                (0x44, M::Bsr),
            ] {
                let c = read(rows, "huc");
                assert_eq!(c.word.to_le_bytes(), [opcode, raw, 0, 0]);
                let op = Instruction::new(
                    m,
                    AddressingMode::Relative,
                    Operand::Relative(c.offset.try_into().unwrap()),
                )
                .unwrap();
                huc(
                    pc,
                    &[opcode, raw],
                    op,
                    c.target.unwrap().try_into().unwrap(),
                );
            }
            for group in 0..16 {
                let bit = group % 8;
                let m = if group < 8 {
                    M::Bbr { bit }
                } else {
                    M::Bbs { bit }
                };
                let c = read(rows, "huc_bit");
                let bytes = [0x0f + 16 * group, 0x5a, raw];
                assert_eq!(c.word.to_le_bytes(), [bytes[0], bytes[1], raw, 0]);
                let op = Instruction::new(
                    m,
                    AddressingMode::ZeroPageRelative,
                    Operand::ZeroPageRelative {
                        address: 0x5a,
                        displacement: c.offset.try_into().unwrap(),
                    },
                )
                .unwrap();
                huc(pc, &bytes, op, c.target.unwrap().try_into().unwrap());
            }
        }
    }
}

fn huc(pc: u16, bytes: &[u8], op: Instruction, dest: u16) {
    let clear = |s| At::new(s, TState::Clear);
    let next = clear(pc.wrapping_add(bytes.len() as u16));
    let m = op.mnemonic();
    for t in [TState::Clear, TState::Set, TState::Unknown] {
        let facts = placed::<HuC6280>(&At::new(pc, t), bytes, op);
        transfer(
            facts.control_flow,
            clear(dest),
            (!matches!(m, M::Bra | M::Bsr)).then_some(next),
            (m == M::Bsr).then_some(next),
            None,
        );
        if matches!(m, M::Bbr { .. } | M::Bbs { .. }) {
            reference(
                &facts.static_references,
                Reference::Memory {
                    address: 0x205a,
                    byte_len: 1,
                    pattern: AddressPattern::ZeroPageIncrement,
                },
                ReferenceKind::Read,
            );
        }
    }
}
