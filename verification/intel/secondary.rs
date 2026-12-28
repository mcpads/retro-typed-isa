//! PRM Appendix A, two-byte ModR/M forms and groups 6–8.
use super::*;
use i386::{
    BitOperation as Bit, Condition::*, ControlRegister::*, DebugRegister::*,
    DescriptorOperation as D, ShiftOperation as Shift, TestRegister::*,
};

pub(super) const CONDITIONS: [i386::Condition; 16] = [
    Overflow,
    NotOverflow,
    Below,
    NotBelow,
    Equal,
    NotEqual,
    BelowOrEqual,
    Above,
    Sign,
    NotSign,
    Parity,
    NotParity,
    Less,
    GreaterOrEqual,
    LessOrEqual,
    Greater,
];

impl Form {
    pub(super) fn secondary(&self) {
        let w = self.width;
        let r = || register(self.field, w);
        let rm = |width| self.operand(width);
        let descriptors = [
            D::StoreLocalDescriptorTable,
            D::StoreTaskRegister,
            D::LoadLocalDescriptorTable,
            D::LoadTaskRegister,
            D::VerifyRead,
            D::VerifyWrite,
        ];
        if let Some(&op) = descriptors.get(self.field as usize) {
            self.pair(0x0f00, Op::Descriptor(op), vec![rm(Width::Word)], &[]);
        } else {
            self.reserved(0x0f00);
        }
        match self.field {
            0..=3 if self.memory.is_some() => {
                let op = [
                    D::StoreGlobalDescriptorTable,
                    D::StoreInterruptDescriptorTable,
                    D::LoadGlobalDescriptorTable,
                    D::LoadInterruptDescriptorTable,
                ][self.field as usize];
                self.pair(
                    0x0f01,
                    Op::Descriptor(op),
                    vec![rm(Width::PseudoDescriptor)],
                    &[],
                );
            }
            4 => self.pair(
                0x0f01,
                Op::StoreMachineStatusWord,
                vec![rm(Width::Word)],
                &[],
            ),
            6 => self.pair(
                0x0f01,
                Op::LoadMachineStatusWord,
                vec![rm(Width::Word)],
                &[],
            ),
            _ => self.reserved(0x0f01),
        }
        // LAR/LSL take a selector (Ew in Appendix A). The destination
        // width is given separately in the instruction descriptions.
        for (code, op) in [(0x0f02, D::LoadAccessRights), (0x0f03, D::LoadSegmentLimit)] {
            self.pair(code, Op::Descriptor(op), vec![r(), rm(Width::Word)], &[]);
        }
        for code in [0x0f20, 0x0f21, 0x0f24] {
            let special = match (code, self.field) {
                (0x0f20, 0) => Some(Arg::ControlRegister(Cr0)),
                (0x0f20, 2) => Some(Arg::ControlRegister(Cr2)),
                (0x0f20, 3) => Some(Arg::ControlRegister(Cr3)),
                (0x0f21, 0..=3) => Some(Arg::DebugRegister(
                    [Dr0, Dr1, Dr2, Dr3][self.field as usize],
                )),
                (0x0f21, 6) => Some(Arg::DebugRegister(Dr6)),
                (0x0f21, 7) => Some(Arg::DebugRegister(Dr7)),
                (0x0f24, 6) => Some(Arg::TestRegister(Tr6)),
                (0x0f24, 7) => Some(Arg::TestRegister(Tr7)),
                _ => None,
            };
            if let Some(arg) = special.filter(|_| self.memory.is_none()) {
                self.pair(
                    code,
                    Op::Move,
                    vec![rm(Width::Doubleword), arg.clone()],
                    &[],
                );
                self.pair(code + 2, Op::Move, vec![arg, rm(Width::Doubleword)], &[]);
            } else {
                self.reserved(code);
                self.reserved(code + 2);
            }
        }
        for (code, cond) in (0x0f90..).zip(CONDITIONS) {
            self.pair(code, Op::SetCondition(cond), vec![rm(Width::Byte)], &[]);
        }
        let bit = [
            Bit::Test,
            Bit::TestAndSet,
            Bit::TestAndReset,
            Bit::TestAndComplement,
        ];
        for (code, op) in [0x0fa3, 0x0fab, 0x0fb3, 0x0fbb].into_iter().zip(bit) {
            self.pair(code, Op::Bit(op), vec![rm(w), r()], &[]);
        }
        if self.field >= 4 {
            self.pair(
                0x0fba,
                Op::Bit(bit[self.field as usize - 4]),
                vec![rm(w), Arg::Immediate(Imm::Byte(0x83))],
                &[0x83],
            );
        } else {
            self.reserved(0x0fba);
        }
        for (code, op) in [(0x0fbc, Bit::ScanForward), (0x0fbd, Bit::ScanReverse)] {
            self.pair(code, Op::Bit(op), vec![r(), rm(w)], &[]);
        }
        for (code, dir) in [
            (0x0fa4, Shift::DoubleShiftLeft),
            (0x0fac, Shift::DoubleShiftRight),
        ] {
            self.pair(
                code,
                Op::Shift(dir),
                vec![rm(w), r(), Arg::Immediate(Imm::Byte(0xa5))],
                &[0xa5],
            );
            self.pair(
                code + 1,
                Op::Shift(dir),
                vec![rm(w), r(), register(1, Width::Byte)],
                &[],
            );
        }
        self.pair(0x0faf, Op::MultiplySigned, vec![r(), rm(w)], &[]);
        for (code, segment) in [(0x0fb2, Ss), (0x0fb4, Fs), (0x0fb5, Gs)] {
            if self.memory.is_some() {
                self.pair(
                    code,
                    Op::LoadPointer(segment),
                    vec![r(), rm(self.far())],
                    &[],
                );
            } else {
                self.reserved(code);
            }
        }
        for (code, op) in [(0x0fb6, Op::MoveZeroExtend), (0x0fbe, Op::MoveSignExtend)] {
            self.pair(code, op, vec![r(), rm(Width::Byte)], &[]);
            if w == Width::Doubleword {
                self.pair(code + 1, op, vec![r(), rm(Width::Word)], &[]);
            } else {
                self.reserved(code + 1);
            }
        }
    }
}
