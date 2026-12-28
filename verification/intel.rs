//! Intel 80386 PRM, §17.2, individual instruction tables and Appendix A.
//! The expected tuple is supplied by the table even for a forbidden prefix.
//! The two predicates here concern different inputs: an exact byte sequence
//! and the spelling chosen when encoding a fresh typed instruction.
#[path = "intel/address.rs"]
pub(crate) mod address;
#[path = "intel/primary.rs"]
mod primary;
#[path = "intel/secondary.rs"]
mod secondary;

#[path = "intel/implicit.rs"]
mod implicit;

use address::{address, register};
use i386::{
    CodeMode::{self, Code16, Code32},
    DecodeError, EffectiveAddress, Immediate as Imm, Instruction, MemoryOperand,
    MemoryWidth as Width, Operand as Arg, Operation as Op, Prefix, PrefixSequence,
    SegmentRegister::{self, *},
};
use typed_isa_core::TypedIsa;

const SEGMENTS: [(u8, SegmentRegister); 6] = [
    (0x26, Es),
    (0x2e, Cs),
    (0x36, Ss),
    (0x3e, Ds),
    (0x64, Fs),
    (0x65, Gs),
];

struct Form {
    mode: CodeMode,
    prefixes: PrefixSequence,
    prefix_bytes: Vec<u8>,
    segment: Option<SegmentRegister>,
    width: Width,
    group: Option<Prefix>,
    field: u8,
    rm: u8,
    memory: Option<EffectiveAddress>,
    modrm: Vec<u8>,
    cells: std::cell::Cell<[u128; 4]>,
}
impl Form {
    // Independent rows must partition both maps exactly once per layout.
    fn cover(&self, code: u16) {
        assert!(code < 256 || code >> 8 == 0x0f);
        let mut seen = self.cells.get();
        let slot = (usize::from(code > 255) * 2) + usize::from(code & 128 != 0);
        let bit = 1 << (code & 127);
        assert_eq!(seen[slot] & bit, 0, "duplicate {code:04x}");
        seen[slot] |= bit;
        self.cells.set(seen);
    }

    fn operand(&self, width: Width) -> Arg {
        match self.memory {
            Some(ea) => Arg::Memory(MemoryOperand::new(width, self.segment, ea)),
            None => register(self.rm, width),
        }
    }

    fn immediate(width: Width) -> (Arg, &'static [u8]) {
        match width {
            Width::Byte => (Arg::Immediate(Imm::Byte(0xb5)), &[0xb5]),
            Width::Word => (Arg::Immediate(Imm::Word(0x87b5)), &[0xb5, 0x87]),
            Width::Doubleword => (
                Arg::Immediate(Imm::Doubleword(0xc469_87b5)),
                &[0xb5, 0x87, 0x69, 0xc4],
            ),
            _ => unreachable!(),
        }
    }

    fn bytes(&self, code: u16, tail: &[u8]) -> Vec<u8> {
        self.cover(code);
        let mut bytes = Vec::with_capacity(16);
        bytes.extend(&self.prefix_bytes);
        if code > 255 {
            bytes.push(0x0f);
        }
        bytes.push(code as u8);
        bytes.extend(&self.modrm);
        bytes.extend(tail);
        bytes
    }

    fn reserved(&self, code: u16) {
        let mut bytes = self.bytes(code, &[]);
        // A reserved group must not be rejected only because a hypothetical
        // displacement or immediate would be truncated.
        bytes.resize(16, 0);
        let reason = i386::decode_bytes(&bytes, self.mode);
        assert!(
            matches!(
                reason,
                Err(DecodeError::InvalidOperand | DecodeError::ReservedModRmSelector { .. })
            ),
            "{:?} {bytes:02x?}: {reason:?}",
            self.mode
        );
    }

    fn pair(&self, code: u16, op: Op, args: Vec<Arg>, tail: &[u8]) {
        let bytes = self.bytes(code, tail);
        // PRM LOCK table p.336 includes BT. See the profile note about §11.2.1.
        let arithmetic_store = code < 0x38 && code & 7 <= 1;
        let lockable = arithmetic_store
            || matches!(
                code,
                0x86 | 0x87 | 0x0fa3 | 0x0fab | 0x0fb3 | 0x0fbb | 0x0fba
            )
            || (matches!(code, 0x80 | 0x81 | 0x83) && self.field < 7)
            || (matches!(code, 0xf6 | 0xf7) && matches!(self.field, 2 | 3))
            || (matches!(code, 0xfe | 0xff) && self.field < 2);
        let prefix_ok = match self.group {
            None => true,
            Some(Prefix::Lock) => lockable && self.memory.is_some(),
            _ => false, // No string instruction has a ModR/M byte.
        };
        let Some(typed) = self.expect(bytes.as_slice(), prefix_ok, op, args) else {
            return;
        };
        self.check_modrm_spelling(code, bytes, &typed);
    }

    fn expect(&self, bytes: &[u8], prefix_ok: bool, op: Op, args: Vec<Arg>) -> Option<Instruction> {
        let decoded = i386::decode_bytes(bytes, self.mode);
        let built = Instruction::new(self.mode, self.prefixes.clone(), op, args.clone());
        if !prefix_ok || bytes.len() > 15 {
            let expected = if bytes.len() > 15 {
                DecodeError::InstructionLengthExceeded
            } else {
                DecodeError::InvalidPrefix
            };
            assert!(
                built.is_err() && decoded == Err(expected),
                "{:?} {bytes:02x?} {op:?} {args:?}: {decoded:?} {built:?}",
                self.mode
            );
            return None;
        }
        let got = decoded
            .unwrap_or_else(|e| panic!("{:?} {bytes:02x?} {op:?} {args:?}: {e:?}", self.mode));
        let typed =
            built.unwrap_or_else(|e| panic!("{:?} {bytes:02x?} {op:?} {args:?}: {e:?}", self.mode));
        assert_eq!(got.source_bytes(), bytes);
        for ins in [got.instruction(), &typed] {
            let (here, other) = match self.mode {
                Code16 => (i386::I386Code16::form(ins), i386::I386Code32::form(ins)),
                Code32 => (i386::I386Code32::form(ins), i386::I386Code16::form(ins)),
            };
            assert!(other.is_err(), "{bytes:02x?} {ins:?}");
            let form = here.unwrap();
            assert_eq!(form.operation(), op);
            assert_eq!(form.operands().len(), args.len());
            assert!(
                ins.code_mode() == self.mode
                    && ins.prefixes() == &self.prefixes
                    && ins.operation() == op
                    && ins.operands() == args,
                "{:?} {bytes:02x?} {op:?} {args:?}: {ins:?}",
                self.mode
            );
        }
        assert_eq!(i386::encode_bytes(got.instruction()).unwrap(), bytes);
        Some(typed)
    }

    fn check_modrm_spelling(&self, code: u16, bytes: Vec<u8>, typed: &Instruction) {
        let mut fresh = bytes;
        let mr = self.prefix_bytes.len() + if code > 255 { 2 } else { 1 };
        // Direction, unused reg in SETcc, and the no-index scale are aliases.
        let reverse = (code < 0x40 && matches!(code & 7, 2 | 3)) || matches!(code, 0x8a | 0x8b);
        if self.memory.is_none() && reverse {
            fresh[mr - 1] -= 2;
            fresh[mr] = 0xc0 | (self.rm << 3) | self.field;
        }
        if matches!(code, 0x0f90..=0x0f9f) {
            fresh[mr] &= 0xc7;
        }
        if matches!(
            self.memory,
            Some(EffectiveAddress::Bits32 {
                uses_sib: true,
                index: None,
                ..
            })
        ) {
            fresh[mr + 1] &= 0x3f;
        }
        assert_eq!(i386::encode_bytes(typed).unwrap(), fresh, "{typed:?}");
    }
}

pub(crate) fn verify(all_sib: bool) {
    let mut candidates = 0;
    let mut permutations = 0;
    for mode in [Code16, Code32] {
        for op in [false, true] {
            for addr in [false, true] {
                let wide = (mode == Code32) ^ addr;
                for segment in std::iter::once(None).chain(SEGMENTS.map(Some)) {
                    for group in [
                        None,
                        Some((0xf0, Prefix::Lock)),
                        Some((0xf2, Prefix::RepeatNotEqual)),
                        Some((0xf3, Prefix::Repeat)),
                    ] {
                        let mut pairs = Vec::new();
                        pairs.extend(group);
                        pairs.extend(segment.map(|(b, s)| (b, Prefix::Segment(s))));
                        if op {
                            pairs.push((0x66, Prefix::OperandSizeOverride));
                        }
                        if addr {
                            pairs.push((0x67, Prefix::AddressSizeOverride));
                        }
                        let mut f = Form {
                            mode,
                            prefixes: PrefixSequence::default(),
                            prefix_bytes: Vec::new(),
                            segment: segment.map(|s| s.1),
                            width: if (mode == Code32) ^ op {
                                Width::Doubleword
                            } else {
                                Width::Word
                            },
                            group: group.map(|g| g.1),
                            field: 0,
                            rm: 0,
                            memory: None,
                            modrm: Vec::new(),
                            cells: Default::default(),
                        };
                        // All byte orders for instructions without ModR/M.
                        // One fixed order for the ModR/M and SIB product.
                        permutations += f.orders(&mut pairs, 0, wide);
                        f.prefix(&pairs);
                        let occupied = f.cells.get();
                        for mr in 0..=255u8 {
                            f.rm = mr & 7;
                            f.field = (mr >> 3) & 7;
                            let md = mr >> 6;
                            let sibs = if all_sib && wide && f.rm == 4 && md != 3 {
                                0..=255u8
                            } else {
                                0xb5..=0xb5
                            };
                            for sib in sibs {
                                f.modrm.clear();
                                f.modrm.push(mr);
                                f.memory =
                                    (md != 3).then(|| address(wide, md, f.rm, sib, &mut f.modrm).0);
                                f.cells.set(occupied);
                                f.primary();
                                f.secondary();
                                assert_eq!(f.cells.get(), [u128::MAX; 4]);
                                candidates += 1;
                            }
                        }
                    }
                }
            }
        }
    }
    let per_size = if all_sib { 2 * 256 + 24 * 255 } else { 2 * 256 };
    assert_eq!(permutations, 2 * (1 + 11 + 37 * 2 + 45 * 6 + 18 * 24));
    assert_eq!(candidates, 2 * 2 * 7 * 4 * per_size);
}
