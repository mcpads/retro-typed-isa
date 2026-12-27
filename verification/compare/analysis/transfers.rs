//! See Proofs/Transfers.lean. Use encoded instructions as the input to
//! both base and derived profiles and require the same answer on each.
use super::{Rows, span_fields};
use arm7tdmi::{AnalysisPoint, ProcessorMode, Register, RegisterBank, RegisterLocation};
use program_analysis::{
    RegisterAnalysis,
    alignment::{Error, verify_arm_offset},
    memory::{Operand, arm7, arm946},
};
use typed_isa_core::{AccessKind, AccessOccurrence};

const PC: u32 = 0x0300_0000;
const IRQ_SP: RegisterLocation = RegisterLocation::Banked {
    register: Register::SP,
    bank: RegisterBank::Irq,
};

fn sh_result<L>(after: Option<u32>, operands: Vec<Operand<'_, L>>) -> Vec<u32> {
    let kind = operands[0].source.kind;
    let mut out = vec![after.unwrap(), u32::from(kind == AccessKind::Write)];
    for op in operands {
        assert_eq!(op.source.occurrence, AccessOccurrence::Always);
        assert_eq!(op.source.kind, kind);
        out.extend(span_fields(op.bytes));
    }
    out
}

fn superh(base: u32, word: u16) -> Vec<u32> {
    use sh2::{Location::Register as R, Register as S};
    use sh4::{
        BankedRegister as B, FloatBank, GeneralRegisterBank as Bank, GeneralRegisterLocation as G,
        Location::General, Register as T, Sh4Pr0Sz0,
    };
    let r = R(S::R2);
    let a = RegisterAnalysis::<sh2::Sh2>::analyze_with_inputs(
        &[(PC, sh2::decode_word(word).unwrap())],
        PC,
        &[r, R(S::R0)],
        &[(r, base), (R(S::R0), 5)],
    )
    .unwrap();
    let out = sh_result(
        a.after(0, &r).unwrap().constant,
        a.memory_operands(0).unwrap(),
    );
    let regs = [
        General(G::Primary(T::R2)),
        General(G::Primary(T::R0)),
        General(G::Banked(B::R2)),
        General(G::Banked(B::R0)),
    ];
    for (i, bank) in [(0, Bank::Primary), (2, Bank::Banked)] {
        let at = sh4::AnalysisPoint::for_profile::<Sh4Pr0Sz0>(PC, bank, FloatBank::Primary);
        let op = sh4::decode_word(word, at.fpscr.unwrap()).unwrap();
        let other = 2 - i;
        let a = RegisterAnalysis::<Sh4Pr0Sz0>::analyze_with_inputs(
            &[(PC, op)],
            at,
            &regs,
            &[
                (regs[i], base),
                (regs[i + 1], 5),
                (regs[other], 0x2340),
                (regs[other + 1], 8),
            ],
        )
        .unwrap();
        assert_eq!(a.after(0, &regs[other]).unwrap().constant, Some(0x2340));
        assert_eq!(
            sh_result(
                a.after(0, &regs[i]).unwrap().constant,
                a.memory_operands(0).unwrap()
            ),
            out,
            "bank {bank:?}, {word:04x}"
        );
    }
    out
}

fn arm(base: u32, word: u32, scalar: bool) -> Vec<u32> {
    let at = AnalysisPoint::arm(PC, ProcessorMode::Irq);
    let read = |r| (r == IRQ_SP).then_some(base);
    let a = arm7tdmi::decode_arm_bytes(&word.to_le_bytes()).unwrap();
    let b = arm946e_s::decode_arm_bytes(&word.to_le_bytes()).unwrap();
    let ops = arm7::arm_operands(&a, at, read).unwrap();
    assert_eq!(ops, arm946::arm_operands(&b, at, read).unwrap());
    let [op] = ops.as_slice() else {
        panic!("one memory effect expected")
    };
    // A value from the user bank cannot resolve the IRQ stack pointer.
    let wrong = |r| {
        (r == RegisterLocation::Banked {
            register: Register::SP,
            bank: RegisterBank::UserSystem,
        })
        .then_some(base)
    };
    assert_eq!(
        arm7::arm_operands(&a, at, wrong).unwrap()[0].transfer,
        Err(Error::Unresolved)
    );
    assert_eq!(
        arm946::arm_operands(&b, at, wrong).unwrap()[0].transfer,
        Err(Error::Unresolved)
    );
    if !scalar {
        return block(op);
    }
    let field = verify_arm_offset::<arm7tdmi::Arm7TdmiArm>(&a, at, 2, read);
    assert_eq!(
        field,
        verify_arm_offset::<arm946e_s::Arm946EsArm>(&b, at, 2, read)
    );
    let pred = op.source.occurrence == AccessOccurrence::Conditional;
    if pred {
        assert_eq!(field, Err(Error::Unsupported));
    }
    let mut out = vec![
        u32::from(op.source.kind == AccessKind::Read),
        u32::from(pred),
        u32::from(field.is_ok()),
    ];
    match op.transfer {
        Ok(t) => {
            if let Ok(access) = field {
                assert_eq!(access.bytes, t.bytes);
                assert_eq!(access.kind, op.source.kind);
            }
            out.extend([
                0,
                t.effective_address,
                t.bytes.first(),
                t.bytes.last(),
                t.rotate_right_bits.into(),
                u32::from(op.check_alignment(1).is_ok()),
            ]);
        }
        Err(Error::Overflow) => out.push(1),
        Err(e) => panic!("unexpected scalar error {e}"),
    }
    out
}

fn block(op: &arm7::Operand) -> Vec<u32> {
    assert_eq!(op.source.occurrence, AccessOccurrence::Always);
    let mut out = vec![u32::from(op.source.kind == AccessKind::Read)];
    out.extend(span_fields(op.transfer.map(|t| {
        assert_eq!(t.effective_address, t.bytes.first());
        assert_eq!(t.rotate_right_bits, 0);
        t.bytes
    })));
    out
}

fn thumb(base: u32, word: u16) -> Vec<u32> {
    let at = AnalysisPoint::thumb(PC, ProcessorMode::Irq);
    let read = |r| (r == IRQ_SP).then_some(base);
    let a = arm7tdmi::decode_thumb_bytes(&word.to_le_bytes()).unwrap();
    let b = arm946e_s::decode_thumb_bytes(&word.to_le_bytes()).unwrap();
    let ops = arm7::thumb_operands(&a, at, read).unwrap();
    assert_eq!(ops, arm946::thumb_operands(&b, at, read).unwrap());
    assert_eq!(ops.len(), 1);
    block(&ops[0])
}

pub(super) fn compare(rows: &mut Rows) {
    for base in [
        0, 1, 2, 3, 4, 7, 8, 64, 0x02000000, 0x02000003, 0xfffff000, 0xfffffff8, 0xfffffffc,
        0xfffffffd, 0xfffffffe, 0xffffffff,
    ] {
        for word in [0x2236, 0x6326, 0x022f, 0x422f, 0x032e] {
            rows.check("superh", &[base, word], superh(base, word as u16));
        }
        let at = AnalysisPoint::arm(PC, ProcessorMode::Irq);
        let read = |r| (r == IRQ_SP).then_some(base);
        let bytes = 0x159d_f000u32.to_le_bytes();
        let a = arm7tdmi::decode_arm_bytes(&bytes).unwrap();
        let b = arm946e_s::decode_arm_bytes(&bytes).unwrap();
        let pc_load = arm7::arm_operands(&a, at, read).unwrap();
        assert_eq!(pc_load, arm946::arm_operands(&b, at, read).unwrap());
        assert_eq!(pc_load.len(), 1);
        assert_eq!(pc_load[0].source.kind, AccessKind::Read);
        assert_eq!(pc_load[0].source.occurrence, AccessOccurrence::Conditional);
        rows.check(
            "load-pc",
            &[base],
            span_fields(pc_load[0].transfer.map(|t| {
                assert_eq!(t.rotate_right_bits, 0);
                t.bytes
            })),
        );
        for i in 0..8 {
            for load in 0..=1 {
                let word = if load == 1 {
                    0xe184_00d3u32
                } else {
                    0xe184_00f3
                };
                let op = arm946e_s::decode_arm_bytes(&word.to_le_bytes()).unwrap();
                let reg = |n| at.register_location(Register::new(n).unwrap());
                let pair = arm946::arm_operands(&op, at, |r| {
                    if r == reg(4) {
                        Some(base)
                    } else {
                        (r == reg(3)).then_some(i)
                    }
                })
                .unwrap();
                assert_eq!(pair.len(), 1);
                rows.check("doubleword", &[base, i, load], block(&pair[0]));
            }
        }
        for load in 0..=1 {
            for d in [0, 1, 4, 4095] {
                for add in 0..=1 {
                    for index in 0..3 {
                        for pred in 0..=1 {
                            let cond = if pred == 0 { 14 } else { 1 };
                            let pw = [0x0100_0000, 0x0120_0000, 0][index as usize];
                            let word = cond << 28 | 0x040d_0000 | pw | add << 23 | load << 20 | d;
                            rows.check(
                                "scalar",
                                &[base, d, index, add, load, pred],
                                arm(base, word, true),
                            );
                        }
                    }
                }
            }
            for mask in [1, 0x81, 0x10ff, 0x5fff] {
                for up in 0..=1 {
                    for before in 0..=1 {
                        let word = 0xe80d_0000 | before << 24 | up << 23 | load << 20 | mask;
                        rows.check(
                            "block",
                            &[base, mask, up, before, load],
                            arm(base, word, false),
                        );
                    }
                }
            }
            for mask in [1, 0x80, 0x101, 0x1ff] {
                let word = 0xb400 | load << 11 | mask;
                rows.check("thumb-stack", &[base, mask, load], thumb(base, word as u16));
            }
        }
    }
}
