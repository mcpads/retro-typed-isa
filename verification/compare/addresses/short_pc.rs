//! RGBDS gbz80(7) JR, NMOS 6502 conditional branches and W65C816 §3.5.20–21.
use super::{Case, Rows, placed, transfer};
use rp2a03::{self as fc, Mnemonic as F, Rp2A03};
use sm83::{Condition, Instruction as Gb, Sm83};
use typed_isa_core::{SourceSemanticsError, StaticSemantics, TypedIsa};
use w65c816::{
    self as sfc, AnalysisPoint as At, CodeLocation, CpuMode, Mnemonic as S, W65C816M8X8 as Sfc,
};

fn jr(c: Case, condition: Option<Condition>) {
    assert_eq!(c.word >> 8, c.field);
    let pc = u16::try_from(c.pc).unwrap();
    let displacement = c.offset.try_into().unwrap();
    let bytes = u16::try_from(c.word).unwrap().to_le_bytes();
    let op = match condition {
        Some(cond) => Gb::JumpRelativeIf(cond, displacement),
        None => Gb::JumpRelative(displacement),
    };
    let facts = placed::<Sm83>(&pc, &bytes, op);
    transfer(
        facts.control_flow,
        c.target.unwrap().try_into().unwrap(),
        condition.map(|_| pc.wrapping_add(2)),
        None,
        None,
    );
}

fn famicom(c: &Case, mnemonic: F) {
    assert_eq!(c.word >> 8, c.field);
    let pc = u16::try_from(c.pc).unwrap();
    let op = fc::Instruction::new(
        mnemonic,
        fc::AddressingMode::Relative,
        fc::Operand::Relative(c.offset.try_into().unwrap()),
    )
    .unwrap();
    let bytes = u16::try_from(c.word).unwrap().to_le_bytes();
    let facts = placed::<Rp2A03>(&pc, &bytes, op);
    // The shared 8-bit displacement also feeds a banked W65C816 case.
    transfer(
        facts.control_flow,
        c.target.unwrap() as u16,
        Some(pc.wrapping_add(2)),
        None,
        None,
    );
}

fn super_famicom(c: Case, mnemonic: S, bank: u8) {
    assert_eq!(c.word >> 8, c.field);
    let pc = u16::try_from(c.pc).unwrap();
    let long = mnemonic == S::Brl;
    let location = CodeLocation::new(bank, pc);
    let at = At::new(location, CpuMode::NATIVE_M8_X8);
    let (mode, operand) = if long {
        (
            sfc::AddressingMode::Relative16,
            sfc::Operand::Relative16(c.offset.try_into().unwrap()),
        )
    } else {
        (
            sfc::AddressingMode::Relative8,
            sfc::Operand::Relative8(c.offset.try_into().unwrap()),
        )
    };
    let op = sfc::Instruction::new(mnemonic, mode, operand);
    let raw = c.word.to_le_bytes();
    let len = if long { 3 } else { 2 };
    let bytes = &raw[..len];
    let Some(next) = pc.checked_add(len as u16) else {
        // Public W65C816 sequence semantics requires a bank-local next PC,
        // even when a taken branch itself can wrap within the bank.
        assert_eq!(
            Sfc::decode_one(bytes, &location).unwrap().instruction(),
            &op
        );
        assert_eq!(Sfc::encode_one(&op, &location).unwrap().as_slice(), bytes);
        assert_eq!(
            Sfc::decode_with_semantics(bytes, &at),
            Err(SourceSemanticsError::Semantics(
                sfc::SemanticError::CrossesProgramBank {
                    location,
                    byte_len: len,
                }
            ))
        );
        return;
    };
    let target = c.target.unwrap();
    assert_eq!(target >> 16, u32::from(bank));
    let point = |dst| At::new(CodeLocation::new(bank, dst), CpuMode::NATIVE_M8_X8);
    let facts = placed::<Sfc>(&at, bytes, op);
    transfer(
        facts.control_flow,
        point(target as u16),
        (!matches!(mnemonic, S::Brl | S::Bra)).then(|| point(next)),
        None,
        None,
    );
}

pub fn compare(rows: &mut Rows) {
    let conditions = [Condition::Nz, Condition::Z, Condition::Nc, Condition::C];
    let branches = [
        (F::Bpl, S::Bpl),
        (F::Bmi, S::Bmi),
        (F::Bvc, S::Bvc),
        (F::Bvs, S::Bvs),
        (F::Bcc, S::Bcc),
        (F::Bcs, S::Bcs),
        (F::Bne, S::Bne),
        (F::Beq, S::Beq),
    ];
    for pc in [0, 0x8000, 0xfffd, 0xfffe, 0xffff] {
        for i in 0..256 {
            jr(rows.read("jr", pc, i), None);
            for condition in conditions {
                jr(rows.read("jr", pc, i), Some(condition));
            }
            for (m, n) in branches {
                let c = rows.read("rel8", pc, i);
                famicom(&c, m);
                super_famicom(c, n, 0x91);
            }
            super_famicom(rows.read("rel8", pc, i), S::Bra, 0x91);
        }
    }
    for pc in [0, 0xfffc] {
        for i in 0..65536 {
            super_famicom(rows.read("brl", pc, i), S::Brl, 0x91);
        }
    }
    bank_edges(rows);
}

fn bank_edges(rows: &mut Rows) {
    // A fixed bank alone would miss a branch that always selected it.
    for bank in 0..=u8::MAX {
        let mut check = |pc, field, mnemonic| {
            let address = u32::from(bank) << 16 | pc;
            let c = rows.read("bank", address, field);
            let length = if mnemonic == S::Brl { 3 } else { 2 };
            assert_eq!(c.target.is_some(), pc + length < 0x1_0000);
            super_famicom(Case { pc, ..c }, mnemonic, bank);
        };
        for (pc, field) in [(0, 0xfd), (0xfffd, 1), (0xfffe, 0)] {
            check(pc, field, S::Bra);
            check(pc, field, S::Bne);
        }
        for (pc, field) in [(0, 0xfffc), (0xfffc, 1), (0xfffd, 0)] {
            check(pc, field, S::Brl);
        }
    }
}
