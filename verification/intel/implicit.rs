//! PRM one- and two-byte cells without ModR/M, including aliases.
//! Also account for the map cells used by prefixes, escapes and holes.
use super::*;
use i386::{
    Address16Base, BinaryOperation, Displacement, FarPointer, LoopCondition as L,
    OperandSize as Size, RelativeDisplacement as Rel, StringOperation as Str,
};

impl Form {
    pub(super) fn prefix(&mut self, pairs: &[(u8, Prefix)]) {
        let (bytes, typed) = pairs.iter().copied().unzip();
        self.prefix_bytes = bytes;
        self.prefixes = PrefixSequence::new(typed).unwrap();
    }

    pub(super) fn orders(&mut self, pairs: &mut [(u8, Prefix)], start: usize, wide: bool) -> usize {
        if start == pairs.len() {
            self.prefix(pairs);
            self.cells.set([0; 4]);
            self.implicit(wide);
            self.holes();
            let [a, b, c, d] = self.cells.get();
            // 168 ordinary primary instructions, eleven prefixes, one
            // escape, three holes. 21 secondary instructions, 190 holes.
            assert_eq!(
                (
                    a.count_ones() + b.count_ones(),
                    c.count_ones() + d.count_ones()
                ),
                (183, 211)
            );
            return 1;
        }
        let mut count = 0;
        for i in start..pairs.len() {
            pairs.swap(i, start);
            count += self.orders(pairs, start + 1, wide);
            pairs.swap(i, start);
        }
        count
    }

    fn holes(&self) {
        for x in [
            0x0f, 0x26, 0x2e, 0x36, 0x3e, 0x64, 0x65, 0x66, 0x67, 0xf0, 0xf2, 0xf3,
        ] {
            self.cover(x);
        }
        for opcode in [0x82, 0xd6, 0xf1] {
            let mut raw = self.bytes(u16::from(opcode), &[]);
            raw.resize(16, 0);
            assert_eq!(
                i386::decode_bytes(&raw, self.mode),
                Err(DecodeError::UndefinedPrimaryOpcode { opcode })
            );
        }
        // The 80386 predates the 80486 additions to the 0F map.
        for opcode in 0..=255u8 {
            if matches!(opcode,
                0..=3 | 6 | 0x20..=0x24 | 0x26 | 0x80..=0x9f
                | 0xa0 | 0xa1 | 0xa3..=0xa5 | 0xa8 | 0xa9 | 0xab..=0xad | 0xaf
                | 0xb2..=0xb7 | 0xba..=0xbf
            ) {
                continue;
            }
            let mut raw = self.bytes(0x0f00 + u16::from(opcode), &[]);
            raw.resize(16, 0);
            assert_eq!(
                i386::decode_bytes(&raw, self.mode),
                Err(DecodeError::UndefinedSecondaryOpcode { opcode })
            );
        }
    }

    fn plain(&self, code: u16, op: Op, operands: Vec<Arg>, tail: &[u8], fresh: &[u8]) {
        let raw = self.bytes(code, tail);
        let prefix_ok = match self.group {
            None => true,
            Some(Prefix::Repeat) => matches!(code, 0x6c..=0x6f | 0xa4..=0xa7 | 0xaa..=0xaf),
            Some(Prefix::RepeatNotEqual) => matches!(code, 0xa6 | 0xa7 | 0xae | 0xaf),
            _ => false,
        };
        if let Some(typed) = self.expect(&raw, prefix_ok, op, operands) {
            let expected = if fresh.is_empty() {
                raw
            } else {
                [&self.prefix_bytes[..], fresh, tail].concat()
            };
            assert_eq!(i386::encode_bytes(&typed).unwrap(), expected, "{typed:?}");
        }
    }

    fn implicit(&self, wide: bool) {
        use Op::*;
        for (code, op) in [
            (0x27, DecimalAdjustAfterAddition),
            (0x2f, DecimalAdjustAfterSubtraction),
            (0x37, AsciiAdjustAfterAddition),
            (0x3f, AsciiAdjustAfterSubtraction),
            (0x60, PushAll),
            (0x61, PopAll),
            (0x90, NoOperation),
            (0x98, ConvertByteToWordOrDoubleword),
            (0x99, ConvertWordOrDoubleword),
            (0x9b, Wait),
            (0x9c, PushFlags),
            (0x9d, PopFlags),
            (0x9e, StoreAhIntoFlags),
            (0x9f, LoadFlagsIntoAh),
            (0xc3, ReturnNear),
            (0xc9, Leave),
            (0xcb, ReturnFar),
            (0xce, InterruptOnOverflow),
            (0xcf, InterruptReturn),
            (0xd7, Translate),
            (0xf4, Halt),
            (0xf5, ComplementCarry),
            (0xf8, ClearCarry),
            (0xf9, SetCarry),
            (0xfa, ClearInterrupt),
            (0xfb, SetInterrupt),
            (0xfc, ClearDirection),
            (0xfd, SetDirection),
            (0x0f06, ClearTaskSwitched),
        ] {
            self.plain(code, op, vec![], &[], &[]);
        }
        for (code, seg) in [
            (0x06, Es),
            (0x0e, Cs),
            (0x16, Ss),
            (0x1e, Ds),
            (0x0fa0, Fs),
            (0x0fa8, Gs),
        ] {
            self.plain(code, Push, vec![Arg::SegmentRegister(seg)], &[], &[]);
            if seg != Cs {
                self.plain(code + 1, Pop, vec![Arg::SegmentRegister(seg)], &[], &[]);
            }
        }
        let w = self.width;
        let (long, tail) = Self::immediate(w);
        self.plain(0x68, Push, vec![long], tail, &[]);
        self.plain(
            0x6a,
            Push,
            vec![Arg::Immediate(Imm::SignExtendedByte(-75))],
            &[0xb5],
            &[],
        );
        for i in 0..8u8 {
            for (code, op, opcode, mr) in [
                (0x40, Unary(i386::UnaryOperation::Increment), 0xff, 0xc0),
                (0x48, Unary(i386::UnaryOperation::Decrement), 0xff, 0xc8),
                (0x50, Push, 0xff, 0xf0),
                (0x58, Pop, 0x8f, 0xc0),
            ] {
                self.plain(
                    code + u16::from(i),
                    op,
                    vec![register(i, w)],
                    &[],
                    &[opcode, mr + i],
                );
            }
            if i != 0 {
                self.plain(
                    0x90 + u16::from(i),
                    Exchange,
                    vec![register(0, w), register(i, w)],
                    &[],
                    &[0x87, 0xc0 | (i << 3)],
                );
            }
        }
        for code in [0xc2, 0xca] {
            self.plain(
                code,
                if code == 0xc2 { ReturnNear } else { ReturnFar },
                vec![Arg::Immediate(Imm::Word(0xf849))],
                &[0x49, 0xf8],
                &[],
            );
        }
        self.plain(
            0xc8,
            Enter,
            vec![
                Arg::Immediate(Imm::Word(0xf849)),
                Arg::Immediate(Imm::Byte(0x9f)),
            ],
            &[0x49, 0xf8, 0x9f],
            &[],
        );
        self.plain(
            0xcc,
            Interrupt,
            vec![Arg::Immediate(Imm::Byte(3))],
            &[],
            &[0xcd, 3],
        );
        self.plain(
            0xcd,
            Interrupt,
            vec![Arg::Immediate(Imm::Byte(0x53))],
            &[0x53],
            &[],
        );
        for (code, op) in [
            (0xd4, AsciiAdjustAfterMultiply),
            (0xd5, AsciiAdjustBeforeDivision),
        ] {
            self.plain(code, op, vec![Arg::Immediate(Imm::Byte(10))], &[10], &[]);
        }
        self.control();
        self.accumulators(wide);
    }

    fn control(&self) {
        let short = || vec![Arg::Relative(Rel::Byte(-75))];
        let (rel, tail, ptr, far) = if self.width == Width::Word {
            (
                Rel::Word(-10835),
                &[0xad, 0xd5][..],
                FarPointer::Word {
                    offset: 0xd5ad,
                    segment: 0x8123,
                },
                &[0xad, 0xd5, 0x23, 0x81][..],
            )
        } else {
            (
                Rel::Doubleword(0x9234_d5adu32 as i32),
                &[0xad, 0xd5, 0x34, 0x92][..],
                FarPointer::Doubleword {
                    offset: 0x9234_d5ad,
                    segment: 0x8123,
                },
                &[0xad, 0xd5, 0x34, 0x92, 0x23, 0x81][..],
            )
        };
        for (i, cc) in (0..).zip(secondary::CONDITIONS) {
            self.plain(0x70 + i, Op::ConditionalJump(cc), short(), &[0xb5], &[]);
            self.plain(
                0x0f80 + i,
                Op::ConditionalJump(cc),
                vec![Arg::Relative(rel)],
                tail,
                &[],
            );
        }
        for (code, op) in [
            (0xe0, Op::Loop(L::NotEqual)),
            (0xe1, Op::Loop(L::Equal)),
            (0xe2, Op::Loop(L::Always)),
            (0xe3, Op::JumpCounterZero),
            (0xeb, Op::Jump),
        ] {
            self.plain(code, op, short(), &[0xb5], &[]);
        }
        for (near, absolute, op) in [(0xe8, 0x9a, Op::Call), (0xe9, 0xea, Op::Jump)] {
            self.plain(near, op, vec![Arg::Relative(rel)], tail, &[]);
            self.plain(absolute, op, vec![Arg::FarPointer(ptr)], far, &[]);
        }
    }

    fn accumulators(&self, wide: bool) {
        let (ea, offset, mr) = if wide {
            (
                EffectiveAddress::Bits32 {
                    base: None,
                    index: None,
                    displacement: Displacement::AbsoluteDoubleword(0x8acf_2397),
                    uses_sib: false,
                },
                &[0x97, 0x23, 0xcf, 0x8a][..],
                5,
            )
        } else {
            (
                EffectiveAddress::Bits16 {
                    base: Address16Base::Direct,
                    displacement: Displacement::AbsoluteWord(0x2397),
                },
                &[0x97, 0x23][..],
                6,
            )
        };
        for (n, width) in [(0u8, Width::Byte), (1, self.width)] {
            let acc = || register(0, width);
            let mem = || Arg::Memory(MemoryOperand::new(width, self.segment, ea));
            let bit = u16::from(n);
            let (imm, tail) = Self::immediate(width);
            for (selector, op) in (0u8..).zip(primary::ARITHMETIC) {
                self.plain(
                    u16::from(4 + (selector << 3) + n),
                    Op::Binary(op),
                    vec![acc(), imm.clone()],
                    tail,
                    &[0x80 + n, 0xc0 | (selector << 3)],
                );
            }
            self.plain(
                0xa8 + bit,
                Op::Binary(BinaryOperation::Test),
                vec![acc(), imm.clone()],
                tail,
                &[0xf6 + n, 0xc0],
            );
            for i in 0..8u8 {
                self.plain(
                    u16::from(0xb0 + (n << 3) + i),
                    Op::Move,
                    vec![register(i, width), imm.clone()],
                    tail,
                    &[0xc6 + n, 0xc0 + i],
                );
            }
            self.plain(
                0xa0 + bit,
                Op::Move,
                vec![acc(), mem()],
                offset,
                &[0x8a + n, mr],
            );
            self.plain(
                0xa2 + bit,
                Op::Move,
                vec![mem(), acc()],
                offset,
                &[0x88 + n, mr],
            );
            let dx = || register(2, Width::Word);
            let port = || Arg::Immediate(Imm::Byte(0x91));
            self.plain(0xe4 + bit, Op::Input, vec![acc(), port()], &[0x91], &[]);
            self.plain(0xe6 + bit, Op::Output, vec![port(), acc()], &[0x91], &[]);
            self.plain(0xec + bit, Op::Input, vec![acc(), dx()], &[], &[]);
            self.plain(0xee + bit, Op::Output, vec![dx(), acc()], &[], &[]);
            for (code, operation) in [
                (0x6c, Str::Input),
                (0x6e, Str::Output),
                (0xa4, Str::Move),
                (0xa6, Str::Compare),
                (0xaa, Str::Store),
                (0xac, Str::Load),
                (0xae, Str::Scan),
            ] {
                let width = match width {
                    Width::Byte => Size::Byte,
                    Width::Word => Size::Word,
                    Width::Doubleword => Size::Doubleword,
                    _ => unreachable!(),
                };
                self.plain(
                    code + bit,
                    Op::String { operation, width },
                    vec![],
                    &[],
                    &[],
                );
            }
        }
    }
}
