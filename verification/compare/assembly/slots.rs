//! Local direct transfers with an observable instruction in the slot.
use super::Rows;
use sh4::{FpscrState, Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1, Sh4Profile};
use typed_isa_core::LocalControlFailure as Failure;

const FORMATS: [FpscrState; 4] = [
    Sh4Pr0Sz0::FPSCR,
    Sh4Pr0Sz1::FPSCR,
    Sh4Pr1Sz0::FPSCR,
    Sh4Pr1Sz1::FPSCR,
];

fn format(state: FpscrState) -> u32 {
    FORMATS.iter().position(|s| *s == state).unwrap() as u32
}

fn sh_edge(
    form: u32,
    src: FpscrState,
    slot: FpscrState,
    dest: FpscrState,
    op: sh4::Instruction,
) -> Vec<u32> {
    use sh4::{Assembler, AssemblerError, Instruction};
    let mut asm = Assembler::new();
    match form {
        0 => asm.bra("target"),
        1 => asm.bsr("target"),
        2 => asm.bts("target"),
        3 => asm.bfs("target"),
        4 => asm.bt("target"),
        _ => asm.bf("target"),
    };
    asm.assume_fpscr(slot)
        .label("slot")
        .emit(op)
        .assume_fpscr(dest)
        .label("target")
        .emit(Instruction::Nop);
    match asm.assemble(0x1000, src) {
        Ok(p) => {
            let placed = p.placed_instructions();
            assert_eq!(placed.len(), 3);
            assert_eq!(
                [placed[0].fpscr(), placed[1].fpscr(), placed[2].fpscr()],
                [src, slot, dest]
            );
            vec![0]
        }
        Err(AssemblerError::LocalControl(e)) => {
            assert_eq!(e.site.source, 0x1000);
            let at_slot = e.site.target == 0x1002;
            if !at_slot {
                assert_eq!(e.site.target, 0x1004);
            }
            assert_eq!(e.labels, [if at_slot { "slot" } else { "target" }]);
            match e.failure {
                Failure::StateMismatch { arrival, required } => vec![
                    if at_slot { 1 } else { 3 },
                    format(arrival),
                    format(required),
                ],
                Failure::UnavailableState if !at_slot => vec![2],
                _ => panic!("{e:?}"),
            }
        }
        Err(e) => panic!("{e:?}"),
    }
}

fn sh(rows: &mut Rows) {
    use sh4::{Instruction as Op, Register};
    let rm = Register::R0;
    let variants = [
        Op::Nop,
        Op::LdsFpscr { rm },
        Op::LdsLFpscr { rm },
        Op::Fschg,
        Op::Frchg,
    ];
    for form in 0..6 {
        for src in FORMATS {
            for slot in FORMATS {
                let valid = if format(slot) < 2 { 5 } else { 3 };
                for dest in FORMATS {
                    for (k, op) in variants[..valid].iter().enumerate() {
                        rows.check(
                            "sh-arrival",
                            &[form, format(src), format(slot), format(dest), k as u32],
                            sh_edge(form, src, slot, dest, *op),
                        );
                    }
                }
            }
        }
    }
}

fn vr(rows: &mut Rows) {
    use vr4300::{
        Assembler, AssemblerError, EqualityCondition, GeneralRegister as Reg, StatusFr, decode_word,
    };
    const PC: u64 = 0x8000_0000;
    for (bit, fr) in [StatusFr::Zero, StatusFr::One].into_iter().enumerate() {
        for form in 0..4 {
            for k in 0..10 {
                let mut asm = Assembler::new();
                asm.label("target");
                if form < 2 {
                    asm.equality_branch_to_label(
                        EqualityCondition::Equal,
                        form == 1,
                        Reg::T0,
                        Reg::T1,
                        "target",
                    );
                } else {
                    asm.jump_to_label(form == 3, "target");
                }
                match k {
                    7 => {}
                    8 => {
                        asm.data([0; 4]);
                    }
                    _ => {
                        // MFC0 / DMFC0 Status, MTC0 / DMTC0 Compare or Status, JR ra.
                        let word = match k {
                            0 => 0,
                            1 => 0x4008_6000,
                            2 => 0x4028_6000,
                            3 => 0x4088_5800,
                            4 => 0x40a8_5800,
                            5 => 0x4088_6000,
                            6 => 0x40a8_6000,
                            _ => 0x03e0_0008,
                        };
                        asm.emit(decode_word(word, PC + 4, fr).unwrap());
                    }
                }
                let result = asm.assemble(PC, fr);
                if let Err(e) = &result {
                    let AssemblerError::LocalControl(e) = e else {
                        panic!("{fr:?} {form} {k} {e:?}")
                    };
                    assert_eq!((e.site.source, e.site.target), (PC, PC));
                    assert_eq!(e.failure, Failure::UnavailableState);
                }
                rows.check(
                    "vr-arrival",
                    &[bit as u32, form, k],
                    [result.is_ok().into()],
                );
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    sh(rows);
    vr(rows);
}
