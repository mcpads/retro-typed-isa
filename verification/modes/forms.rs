//! The public checked form query has no PC. It must reject impossible
//! operand fields and profile mismatches while leaving reachability to
//! encode_one. Supply the expected domain before calling either API.
use typed_isa_core::{StaticSemantics, TypedIsa};

#[derive(Default, Debug)]
struct Mismatches {
    form: usize,
    wire: usize,
    facts: usize,
}
impl Mismatches {
    fn probe<P: TypedIsa>(&mut self, pc: P::CodeLocation, i: &P::Instruction, ok: bool) {
        self.form += usize::from(P::form(i).is_ok() != ok);
        self.wire += usize::from(P::encode_one(i, &pc).is_ok() != ok);
    }

    fn simple<P: StaticSemantics<AnalysisPoint = u32> + TypedIsa<CodeLocation = u32>>(
        &mut self,
        i: P::Instruction,
        ok: bool,
    ) {
        self.probe::<P>(0x4000, &i, ok);
        self.facts += usize::from(P::semantics(&i, &0x4000).is_ok() != ok);
    }
    #[track_caller]
    fn finish(self) {
        assert!(
            self.form == 0 && self.wire == 0 && self.facts == 0,
            "{self:?}"
        );
    }
}

// SH-2 Software Manual, MOV displacement forms and BRA/BSR. disp is
// the field in units of the transfer size or branch halfwords.
#[test]
fn sh2_displacement_widths() {
    use sh2::{Instruction::*, Register, Sh2};
    let mut m = Mismatches::default();
    for disp in i16::MIN..=i16::MAX {
        for i in [Bra { disp }, Bsr { disp }] {
            m.simple::<Sh2>(i, (-2048..2048).contains(&disp));
        }
    }
    for n in 0..16 {
        let rm = Register::new(15 - n).unwrap();
        let rn = Register::new(n).unwrap();
        for disp in 0..=255 {
            for i in [
                MovBDispLoad { rm, disp },
                MovWDispLoad { rm, disp },
                MovLDispLoad { rm, rn, disp },
                MovBDispStore { rn, disp },
                MovWDispStore { rn, disp },
                MovLDispStore { rm, rn, disp },
            ] {
                m.simple::<Sh2>(i, disp < 16);
            }
        }
    }
    m.finish();
}

// UM008011. Only four conditions have JR encodings. r cannot name
// (HL) when the other operand is already indexed memory or a port.
#[test]
fn z80_operand_classes() {
    use z80::{ByteOperand::*, Condition as Cc, IndexRegister::*, Instruction::*, Z80};
    let mut m = Mismatches::default();
    let mut test = |i, ok| {
        m.probe::<Z80>(0x4000, &i, ok);
        m.facts += usize::from(Z80::semantics(&i, &0x4000).is_ok() != ok);
    };
    for r in [A, B, C, D, E, H, L, IndirectHl] {
        for i in [InRC(r), OutCR(r)] {
            test(i, r != IndirectHl);
        }
    }
    test(LdRR(IndirectHl, IndirectHl), false);
    for b in 0..=255 {
        test(Rst(b), b <= 0x38 && b % 8 == 0);
        for r in [A, B, C, D, E, H, L, IndirectHl] {
            for i in [Bit(b, r), Set(b, r), Res(b, r)] {
                test(i, b < 8);
            }
        }
        for c in [Cc::Po, Cc::Pe, Cc::P, Cc::M] {
            test(JrCond(c, b as i8), false);
        }
        for index in [Ix, Iy] {
            test(LdRIxDisp(IndirectHl, index, b as i8), false);
            test(LdIxDispR(index, b as i8, IndirectHl), false);
            for d in i8::MIN..=i8::MAX {
                for i in [
                    BitIxDisp(b, index, d),
                    SetIxDisp(b, index, d),
                    ResIxDisp(b, index, d),
                ] {
                    test(i, b < 8);
                }
            }
        }
    }
    m.finish();
}

// U10082 §5.1. A never branch is represented by NOP. Format III
// and format IV offsets are signed byte counts with bit zero fixed.
#[test]
fn v810_short_and_long_immediates() {
    use v810::{
        Condition, ImmediateOperation as O, Instruction::*, Register, ShiftOperation as S, V810,
    };
    let mut m = Mismatches::default();
    for b in 0..=255 {
        m.simple::<V810>(Trap(b), b < 32);
        for r in 0..32 {
            let destination = Register::new(r).unwrap();
            let immediate = b as i8;
            for operation in [O::Add, O::Move, O::Compare] {
                m.simple::<V810>(
                    Immediate {
                        operation,
                        immediate,
                        destination,
                    },
                    (-16..16).contains(&immediate),
                );
            }
            for operation in [S::Left, S::Right, S::RightArithmetic] {
                m.simple::<V810>(
                    ShiftImmediate {
                        operation,
                        amount: b,
                        destination,
                    },
                    b < 32,
                );
            }
        }
    }
    for displacement in i16::MIN..=i16::MAX {
        let valid = (-256..256).contains(&displacement) && displacement % 2 == 0;
        m.simple::<V810>(
            Branch {
                condition: Condition::Always,
                displacement,
            },
            valid,
        );
        m.simple::<V810>(
            Branch {
                condition: Condition::Never,
                displacement,
            },
            false,
        );
    }
    for d in [
        i32::MIN,
        -33_554_434,
        -33_554_432,
        -1,
        0,
        1,
        33_554_430,
        33_554_432,
        i32::MAX,
    ] {
        for i in [JumpRelative(d), JumpAndLink(d)] {
            m.simple::<V810>(i, (-33_554_432..33_554_432).contains(&d) && d % 2 == 0);
        }
    }
    m.finish();
}

// Intel PRM §17. An operand-size override belongs to the starting
// code-segment mode. Moving the typed instruction to the other profile
// does not silently invert either default.
#[test]
fn intel_code_mode() {
    use i386::{
        CodeLocation, CodeMode::*, GeneralRegister, I386Code16, I386Code32, Immediate, Instruction,
        Operand, Operation, Prefix, PrefixSequence, Register16,
    };
    let mut m = Mismatches::default();
    let pc = CodeLocation::new(0x2000, 0x1000);
    for mode in [Code16, Code32] {
        let prefixes = if mode == Code16 {
            PrefixSequence::default()
        } else {
            PrefixSequence::new(vec![Prefix::OperandSizeOverride]).unwrap()
        };
        let i = Instruction::new(
            mode,
            prefixes,
            Operation::Move,
            vec![
                Operand::GeneralRegister(GeneralRegister::Word(Register16::Ax)),
                Operand::Immediate(Immediate::Word(0x1234)),
            ],
        )
        .unwrap();
        m.probe::<I386Code16>(pc, &i, mode == Code16);
        m.probe::<I386Code32>(pc, &i, mode == Code32);
    }
    m.finish();
}
