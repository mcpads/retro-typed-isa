//! PRM Appendix A, one-byte ModR/M forms and groups 1–5.
use super::*;
use i386::{
    BinaryOperation as B, CoprocessorOperation, CoprocessorRegister, ShiftOperation as S,
    UnaryOperation as U,
};

pub(super) const ARITHMETIC: [B; 8] = [
    B::Add,
    B::Or,
    B::AddWithCarry,
    B::SubtractWithBorrow,
    B::And,
    B::Subtract,
    B::ExclusiveOr,
    B::Compare,
];

impl Form {
    pub(super) fn primary(&self) {
        let reg = |w| register(self.field, w);
        let rm = |w| self.operand(w);
        let w = self.width;
        let (v, tail) = Self::immediate(w);
        let sb = Arg::Immediate(Imm::SignExtendedByte(-75));
        self.pair(0x69, Op::MultiplySigned, vec![reg(w), rm(w), v], tail);
        self.pair(
            0x6b,
            Op::MultiplySigned,
            vec![reg(w), rm(w), sb.clone()],
            &[0xb5],
        );
        self.pair(
            0x83,
            Op::Binary(ARITHMETIC[self.field as usize]),
            vec![rm(w), sb],
            &[0xb5],
        );
        self.pair(
            0x63,
            Op::AdjustRequestedPrivilege,
            vec![rm(Width::Word), reg(Width::Word)],
            &[],
        );

        for (n, width) in [(0u16, Width::Byte), (1, w)] {
            let r = || reg(width);
            let m = || rm(width);
            let (imm, tail) = Self::immediate(width);
            for (offset, operation) in (0..)
                .zip(ARITHMETIC)
                .map(|(n, b)| (n * 8, Op::Binary(b)))
                .chain([(0x88, Op::Move)])
            {
                let base = offset + n;
                self.pair(base, operation, vec![m(), r()], &[]);
                self.pair(base + 2, operation, vec![r(), m()], &[]);
            }
            self.pair(
                0x80 + n,
                Op::Binary(ARITHMETIC[self.field as usize]),
                vec![m(), imm.clone()],
                tail,
            );
            self.pair(0x84 + n, Op::Binary(B::Test), vec![m(), r()], &[]);
            self.pair(0x86 + n, Op::Exchange, vec![m(), r()], &[]);
            if self.field == 0 {
                self.pair(0xc6 + n, Op::Move, vec![m(), imm.clone()], tail);
                self.pair(0xf6 + n, Op::Binary(B::Test), vec![m(), imm], tail);
            } else {
                self.reserved(0xc6 + n);
                if self.field == 1 {
                    self.reserved(0xf6 + n);
                } else {
                    let operation = [
                        U::Not,
                        U::Negate,
                        U::MultiplyUnsigned,
                        U::MultiplySigned,
                        U::DivideUnsigned,
                        U::DivideSigned,
                    ][self.field as usize - 2];
                    self.pair(0xf6 + n, Op::Unary(operation), vec![m()], &[]);
                }
            }
            if self.field == 6 {
                for op in [0xc0, 0xd0, 0xd2] {
                    self.reserved(op + n);
                }
            } else {
                let shift = Op::Shift(match self.field {
                    0 => S::RotateLeft,
                    1 => S::RotateRight,
                    2 => S::RotateThroughCarryLeft,
                    3 => S::RotateThroughCarryRight,
                    4 => S::ShiftLeft,
                    5 => S::ShiftRightLogical,
                    7 => S::ShiftRightArithmetic,
                    _ => unreachable!(),
                });
                self.pair(
                    0xc0 + n,
                    shift,
                    vec![m(), Arg::Immediate(Imm::Byte(0xa5))],
                    &[0xa5],
                );
                self.pair(
                    0xd0 + n,
                    shift,
                    vec![m(), Arg::Immediate(Imm::Byte(1))],
                    &[],
                );
                self.pair(0xd2 + n, shift, vec![m(), register(1, Width::Byte)], &[]);
            }
            if self.field < 2 {
                self.pair(
                    0xfe + n,
                    Op::Unary([U::Increment, U::Decrement][self.field as usize]),
                    vec![m()],
                    &[],
                );
            }
        }
        if self.field > 1 {
            self.reserved(0xfe);
            match self.field {
                2 => self.pair(0xff, Op::Call, vec![rm(w)], &[]),
                3 | 5 if self.memory.is_some() => self.pair(
                    0xff,
                    if self.field == 3 { Op::Call } else { Op::Jump },
                    vec![rm(self.far())],
                    &[],
                ),
                4 => self.pair(0xff, Op::Jump, vec![rm(w)], &[]),
                6 => self.pair(0xff, Op::Push, vec![rm(w)], &[]),
                _ => self.reserved(0xff),
            }
        }
        if self.field == 0 {
            self.pair(0x8f, Op::Pop, vec![rm(w)], &[]);
        } else {
            self.reserved(0x8f);
        }
        if let Some(&(_, s)) = SEGMENTS.get(self.field as usize) {
            self.pair(
                0x8c,
                Op::Move,
                vec![rm(Width::Word), Arg::SegmentRegister(s)],
                &[],
            );
            if s != Cs {
                self.pair(
                    0x8e,
                    Op::Move,
                    vec![Arg::SegmentRegister(s), rm(Width::Word)],
                    &[],
                );
            } else {
                self.reserved(0x8e);
            }
        } else {
            self.reserved(0x8c);
            self.reserved(0x8e);
        }
        let bounds = if w == Width::Word {
            Width::BoundPairWord
        } else {
            Width::BoundPairDoubleword
        };
        for (code, op, width) in [
            (0x62, Op::Bound, bounds),
            (0x8d, Op::LoadEffectiveAddress, Width::Address),
            (0xc4, Op::LoadPointer(Es), self.far()),
            (0xc5, Op::LoadPointer(Ds), self.far()),
        ] {
            if self.memory.is_some() {
                self.pair(code, op, vec![reg(w), rm(width)], &[]);
            } else {
                self.reserved(code);
            }
        }
        for n in 0..8 {
            let selector = CoprocessorOperation::new((n << 3) + self.field).unwrap();
            let operand = if self.memory.is_some() {
                rm(Width::Coprocessor)
            } else {
                Arg::CoprocessorRegister(CoprocessorRegister::new(self.rm).unwrap())
            };
            self.pair(
                0xd8 + u16::from(n),
                Op::CoprocessorEscape(selector),
                vec![operand],
                &[],
            );
        }
    }

    pub(super) fn far(&self) -> Width {
        if self.width == Width::Word {
            Width::FarPointerWord
        } else {
            Width::FarPointerDoubleword
        }
    }
}
