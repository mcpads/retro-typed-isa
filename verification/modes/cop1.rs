//! PSP FPU instruction manual pp. 46, 47 and 64. EE Core Instruction
//! Set Manual 6.0 ch. 5 and §7.4. Both use little-endian words and
//! admit CFC1 from FCR0 and FCR31, but CTC1 can only write FCR31.
//! EE SQRT.S reads ft, whereas PSP SQRT.S reads fs.
use super::{check, reject, unencodable};
use allegrex::{Allegrex, Instruction as P};
use r5900::{Instruction as E, InstructionForm as Form, Operands as O, R5900};

const PC: u32 = 0x0400_0000;

struct Fields {
    fmt: u8,
    t: u8,
    s: u8,
    d: u8,
    function: u8,
}

impl Fields {
    fn new(word: u32) -> Self {
        Self {
            fmt: (word >> 21) as u8 & 31,
            t: (word >> 16) as u8 & 31,
            s: (word >> 11) as u8 & 31,
            d: (word >> 6) as u8 & 31,
            function: word as u8 & 63,
        }
    }
    fn zero_tail(&self) -> bool {
        self.d == 0 && self.function == 0
    }
    fn target(&self) -> u32 {
        let offset = i16::from_be_bytes([self.s << 3 | self.d >> 2, self.d << 6 | self.function]);
        (PC + 4).checked_add_signed(i32::from(offset) * 4).unwrap()
    }

    fn psp(&self) -> Option<P> {
        use allegrex::{
            FloatingBinaryOperation as B, FloatingBranchCondition as C,
            FloatingComparePredicate::*, FloatingControlRegister as Control, FloatingRegister as F,
            FloatingRoundingOperation as R, FloatingUnaryOperation as U, GeneralRegister as G,
        };
        let Self {
            fmt,
            t,
            s,
            d,
            function: f,
        } = *self;
        let general = G::new(t).unwrap();
        let source = F::new(s).unwrap();
        let destination = F::new(d).unwrap();
        let right = F::new(t).unwrap();
        Some(match fmt {
            0 | 4 if self.zero_tail() => P::FloatingTransfer {
                general,
                floating: source,
                to_floating: fmt == 4,
            },
            2 | 6 if self.zero_tail() => P::FloatingControlTransfer {
                general,
                to_control: fmt == 6,
                control: match s {
                    0 if fmt == 2 => Control::ImplementationRevision,
                    31 => Control::ControlStatus,
                    _ => return None,
                },
            },
            8 if t < 4 => P::FloatingBranch {
                condition: if t & 1 == 0 { C::False } else { C::True },
                likely: t >= 2,
                target: self.target(),
            },
            20 if f == 32 && t == 0 => P::ConvertWordToSingle {
                destination,
                source,
            },
            16 => match f {
                0..=3 => P::FloatingBinary {
                    operation: [B::Add, B::Subtract, B::Multiply, B::Divide][f as usize],
                    destination,
                    left: source,
                    right,
                },
                4..=7 if t == 0 => P::FloatingUnary {
                    operation: [U::SquareRoot, U::AbsoluteValue, U::Move, U::Negate]
                        [f as usize - 4],
                    destination,
                    source,
                },
                12..=15 if t == 0 => P::FloatingRoundToWord {
                    operation: [R::Round, R::Truncate, R::Ceiling, R::Floor][f as usize - 12],
                    destination,
                    source,
                },
                36 if t == 0 => P::ConvertSingleToWord {
                    destination,
                    source,
                },
                48..=63 if d == 0 => P::FloatingCompare {
                    predicate: [
                        False,
                        Unordered,
                        Equal,
                        UnorderedOrEqual,
                        OrderedLessThan,
                        UnorderedOrLessThan,
                        OrderedLessThanOrEqual,
                        UnorderedOrLessThanOrEqual,
                        SignalingFalse,
                        NotGreaterLessOrEqual,
                        SignalingEqual,
                        NotGreaterOrLess,
                        LessThan,
                        NotGreaterThanOrEqual,
                        LessThanOrEqual,
                        NotGreaterThan,
                    ][f as usize - 48],
                    left: source,
                    right,
                },
                _ => return None,
            },
            _ => return None,
        })
    }

    fn ee(&self) -> Option<(Form, O)> {
        use r5900::{
            FloatingControlRegister as Control, FloatingRegister as F, GeneralRegister as G,
            InstructionForm::*,
        };
        let Self {
            fmt,
            t,
            s,
            d,
            function: f,
        } = *self;
        let general = G::new(t).unwrap();
        let left = F::new(s).unwrap();
        let right = F::new(t).unwrap();
        let destination = F::new(d).unwrap();
        let unary = |op, source| {
            (
                op,
                O::FloatingTwo {
                    destination,
                    source,
                },
            )
        };
        Some(match fmt {
            0 | 4 if self.zero_tail() => (
                if fmt == 0 { Mfc1 } else { Mtc1 },
                O::FloatingTransfer {
                    general,
                    floating: left,
                },
            ),
            2 | 6 if self.zero_tail() => (
                if fmt == 2 { Cfc1 } else { Ctc1 },
                O::FloatingControl {
                    general,
                    control: match s {
                        0 if fmt == 2 => Control::ImplementationRevision,
                        31 => Control::ControlStatus,
                        _ => return None,
                    },
                },
            ),
            8 if t < 4 => (
                [Bc1f, Bc1t, Bc1fl, Bc1tl][t as usize],
                O::Branch {
                    target: self.target(),
                },
            ),
            20 if f == 32 && t == 0 => unary(CvtSW, left),
            16 => match f {
                0..=3 | 22 | 28 | 29 | 40 | 41 => {
                    let form = match f {
                        0 => AddS,
                        1 => SubS,
                        2 => MulS,
                        3 => DivS,
                        22 => RsqrtS,
                        28 => MaddS,
                        29 => MsubS,
                        40 => MaxS,
                        _ => MinS,
                    };
                    (
                        form,
                        O::FloatingThree {
                            destination,
                            left,
                            right,
                        },
                    )
                }
                4 if s == 0 => unary(SqrtS, right),
                5..=7 if t == 0 => unary([AbsS, MovS, NegS][f as usize - 5], left),
                24..=26 | 30 | 31 if d == 0 => {
                    let form = match f {
                        24 => AddaS,
                        25 => SubaS,
                        26 => MulaS,
                        30 => MaddaS,
                        _ => MsubaS,
                    };
                    (form, O::FloatingAccumulatorPair { left, right })
                }
                36 if t == 0 => unary(CvtWS, left),
                48 | 50 | 52 | 54 if d == 0 => (
                    [CFS, CEqS, CLtS, CLeS][(f as usize - 48) / 2],
                    O::FloatingCompare { left, right },
                ),
                _ => return None,
            },
            _ => return None,
        })
    }
}

#[test]
fn allegrex_cop1() {
    let mut accepted = 0;
    for word in 0x4400_0000u32..0x4800_0000 {
        let fields = Fields::new(word);
        let bytes = word.to_le_bytes();
        if let Some(i) = fields.psp() {
            accepted += 1;
            check::<Allegrex>(PC, &bytes, i);
        } else {
            reject::<Allegrex>(PC, &bytes);
        }
    }
    assert_eq!(
        accepted,
        2 * 32 * 32 + 3 * 32 + 4 * 65536 + 4 * 32768 + 26 * 1024
    );
}

#[test]
fn ee_cop1() {
    let mut accepted = 0;
    for word in 0x4400_0000u32..0x4800_0000 {
        let fields = Fields::new(word);
        let bytes = word.to_le_bytes();
        if let Some((form, operands)) = fields.ee() {
            accepted += 1;
            let i = E::new(form, operands.clone()).unwrap();
            assert_eq!(i.form(), form);
            assert_eq!(i.operands(), &operands);
            check::<R5900>(PC, &bytes, i);
        } else {
            reject::<R5900>(PC, &bytes);
        }
    }
    assert_eq!(
        accepted,
        2 * 32 * 32 + 3 * 32 + 4 * 65536 + 9 * 32768 + 15 * 1024
    );
}

#[test]
fn read_only_implementation_register() {
    for n in 0..32 {
        unencodable::<Allegrex>(
            PC,
            P::FloatingControlTransfer {
                general: allegrex::GeneralRegister::new(n).unwrap(),
                to_control: true,
                control: allegrex::FloatingControlRegister::ImplementationRevision,
            },
        );
        assert!(
            E::new(
                Form::Ctc1,
                O::FloatingControl {
                    general: r5900::GeneralRegister::new(n).unwrap(),
                    control: r5900::FloatingControlRegister::ImplementationRevision,
                }
            )
            .is_err()
        );
    }
}
