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

const VR_PC: u64 = 0x8000_0000;

fn vr_edge(form: u32) -> vr4300::Assembler {
    use vr4300::{Assembler, EqualityCondition, GeneralRegister as Reg};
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
    asm
}

// Check the diagnostic as well as the verdict. In particular an
// undefined transfer cannot be accepted as a valid write with unknown FR.
fn vr_result(asm: vr4300::Assembler, fr: vr4300::StatusFr) -> Vec<u32> {
    use vr4300::{AssemblerError, SemanticError};
    match asm.assemble(VR_PC, fr) {
        Ok(_) => vec![0],
        Err(AssemblerError::LocalControl(e)) => {
            assert_eq!((e.site.source, e.site.target), (VR_PC, VR_PC));
            assert_eq!(e.failure, Failure::UnavailableState);
            vec![1]
        }
        Err(AssemblerError::Semantics(SemanticError::IllegalDelaySlot { location, .. })) => {
            vec![4, u32::try_from(location).unwrap()]
        }
        Err(AssemblerError::Semantics(SemanticError::UndefinedCp0Doubleword { register })) => {
            vec![3, u32::from(register.index())]
        }
        Err(other) => panic!("{fr:?} {other:?}"),
    }
}

fn vr(rows: &mut Rows) {
    use vr4300::{DecodeError, StatusFr, decode_word};
    for (bit, fr) in [StatusFr::Zero, StatusFr::One].into_iter().enumerate() {
        for form in 0..4 {
            // JR, a statically false BNEL and ERET violate placement.
            // BREAK and unavailable bytes instead prevent a normal FR arrival.
            for (k, word) in [0, 0, 0, 0x03e0_0008, 0x5421_0008, 0x4200_0018, 0x0f, 0x0d]
                .into_iter()
                .enumerate()
            {
                let mut asm = vr_edge(form);
                match k {
                    1 => {}
                    2 => {
                        asm.data([0; 4]);
                    }
                    _ => {
                        asm.emit(decode_word(word, VR_PC + 4, fr).unwrap());
                    }
                }
                rows.check(
                    "vr-arrival",
                    &[bit as u32, form, k as u32, word],
                    vr_result(asm, fr),
                );
            }
            for (selector, write, wide) in [(0, 0, 0), (1, 0, 1), (4, 1, 0), (5, 1, 1)] {
                for rt in 0..32 {
                    for rd in 0..32 {
                        let args = [bit as u32, form, write, wide, rt, rd];
                        let word = 0x4000_0000 | selector << 21 | rt << 16 | rd << 11;
                        let result = match decode_word(word, VR_PC + 4, fr) {
                            Err(DecodeError::ReservedWord { word: bad }) if bad == word => vec![2],
                            Err(other) => panic!("{args:?} {other:?}"),
                            Ok(i) => {
                                let mut asm = vr_edge(form);
                                asm.emit(i);
                                vr_result(asm, fr)
                            }
                        };
                        rows.check("vr-cp0-slot", &args, std::iter::once(word).chain(result));
                    }
                }
            }
        }
    }
}

pub(super) fn compare(rows: &mut Rows) {
    sh(rows);
    vr(rows);
}
