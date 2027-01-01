//! Toshiba CPU900H instruction pages, NEC PREPARE and WDC pushes/pulls.
use super::{Rows, fact};
use typed_isa_core::{AccessKind, AccessOccurrence, StaticSemantics};

fn tlcs(bytes: &[u8], bank: u8) -> Vec<u32> {
    use tlcs900h::{
        AnalysisPoint, CurrentBank, EffectiveAddress, ImplicitState, Location as L, MemoryAddress,
        OperandSize, RegisterLocation, Tlcs900H,
    };
    let at = AnalysisPoint::with_current_bank(0x18000, bank);
    let (decoded, sem) = Tlcs900H::decode_with_semantics(bytes, &at).unwrap();
    assert_eq!(decoded.source().as_slice(), bytes);
    assert!(sem.static_references.is_empty());
    let mut out = Vec::new();
    for a in &sem.location_accesses {
        let (role, width) = match a.location {
            L::Implicit(ImplicitState::StackPointer) => (0, 0),
            L::Register(RegisterLocation::Current {
                bank: CurrentBank::Known(b),
                register,
                size: OperandSize::Byte,
            }) => {
                assert_eq!(bank, b);
                assert_eq!(register.index(), 1); // A
                (2, 0)
            }
            L::Flags => (3, 0),
            L::ParityOverflowFlag => (24, 0),
            L::CarryFlag => (25, 0),
            L::ZeroFlag => (26, 0),
            L::SignFlag => (27, 0),
            L::Status => (4, 0),
            L::Register(RegisterLocation::Current {
                bank: b,
                register,
                size: OperandSize::Long,
            }) => {
                assert_eq!(b, CurrentBank::Known(bank));
                (8 + u32::from(register.index()), 4)
            }
            L::Memory(m) => (
                match m.address {
                    EffectiveAddress::Stack if a.kind == AccessKind::Read => 1,
                    EffectiveAddress::StackPush if a.kind == AccessKind::Write => 1,
                    EffectiveAddress::Operand(MemoryAddress::CurrentIndirect(r)) => {
                        16 + u32::from(r.index())
                    }
                    _ => panic!("{m:?}"),
                },
                m.byte_len,
            ),
            _ => panic!("{a:?}"),
        };
        out.push(fact(a, role, width));
    }
    out.sort_unstable();
    out
}

fn prepare(mz: bool, raw: u8, locals: u16) -> Vec<u32> {
    use v30::{
        AnalysisPoint, CodeLocation, EffectiveAddressBase, InterruptState, Location as L,
        OffsetAddress as O, Register16 as R, SegmentRegister::SS, SegmentSelection, V30,
    };
    use v30mz::V30Mz;
    let [lo, hi] = locals.to_le_bytes();
    let bytes = [0xc8, lo, hi, raw];
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x2000,
            off: 0x100,
        },
        InterruptState::Enabled,
    );
    let sem = if mz {
        V30Mz::decode_with_semantics(&bytes, &at).unwrap().1
    } else {
        V30::decode_with_semantics(&bytes, &at).unwrap().1
    };
    let mut reads = Vec::new();
    let mut writes = Vec::new();
    let mut regs = 0;
    assert!(sem.static_references.is_empty());
    for a in &sem.location_accesses {
        use AccessKind::{Read, Write};
        assert_eq!(a.occurrence, AccessOccurrence::Always);
        // Expand every reported segment into individual words at their
        // physical displacements, allowing any exact whole-word splitting.
        match (&a.location, a.kind) {
            (L::Register16(R::BP), Read) => regs |= 1,
            (L::Register16(R::BP), Write) => regs |= 2,
            (L::Register16(R::SP), Read) => regs |= 4,
            (L::Register16(R::SP), Write) => regs |= 8,
            (L::SegmentRegister(SS), Read) => regs |= 16,
            (L::Memory(m), kind) => {
                assert_eq!(m.segment, SegmentSelection::Register(SS));
                let len = i32::from(m.byte_len);
                let (words, start) = match (kind, m.offset) {
                    (
                        Read,
                        O::Effective {
                            base: EffectiveAddressBase::Bp,
                            displacement,
                        },
                    ) => (&mut reads, i32::from(displacement)),
                    (Write, O::StackRelative(d)) => (&mut writes, i32::from(d)),
                    _ => panic!("{m:?}"),
                };
                assert!(len > 0 && len % 2 == 0 && start % 2 == 0 && start + len <= 0);
                for d in (start..start + len).step_by(2) {
                    words.push((-d) as u32);
                }
            }
            _ => panic!("{a:?}"),
        }
    }
    assert_eq!(regs, 31);
    reads.sort_unstable();
    writes.sort_unstable();
    let mut fields = vec![reads.len() as u32];
    fields.extend(reads);
    fields.extend(writes);
    fields
}

fn wdc(profile: u32, opcode: u8) -> Vec<u32> {
    use w65c816::{
        AccumulatorView, AnalysisPoint, CodeLocation, CpuMode as C, Location as L,
        RegisterLocation as R, StackWrap, StatusLocation as S, W65C816M8X8, W65C816M8X16,
        W65C816M16X8, W65C816M16X16, Width,
    };
    let point = |mode| AnalysisPoint::new(CodeLocation::new(0x83, 0x8012), mode);
    let bytes = [opcode];
    let sem = match profile {
        0 => W65C816M16X16::decode_with_semantics(&bytes, &point(C::NATIVE_M16_X16)),
        1 => W65C816M8X16::decode_with_semantics(&bytes, &point(C::NATIVE_M8_X16)),
        2 => W65C816M16X8::decode_with_semantics(&bytes, &point(C::NATIVE_M16_X8)),
        3 => W65C816M8X8::decode_with_semantics(&bytes, &point(C::NATIVE_M8_X8)),
        _ => W65C816M8X8::decode_with_semantics(&bytes, &point(C::Emulation)),
    }
    .unwrap()
    .1;
    let width = |w| if w == Width::Eight { 1 } else { 2 };
    let mut out = Vec::new();
    assert!(sem.static_references.is_empty());
    for a in &sem.location_accesses {
        let (role, n) = match &a.location {
            L::Register(R::StackPointer) => (0, 0),
            L::Memory(m) => {
                let offset = if a.kind == AccessKind::Read {
                    1
                } else {
                    1 - i16::from(m.byte_len())
                };
                let wrap = if profile == 4 && offset != 0 {
                    StackWrap::PageOne
                } else {
                    StackWrap::BankZero
                };
                assert_eq!(m.stack_offset(), Some((offset, wrap)));
                (1, m.byte_len())
            }
            L::Register(R::Accumulator(AccumulatorView::Low)) => (2, 1),
            L::Register(R::Accumulator(AccumulatorView::Full)) => (2, 2),
            L::Register(R::X(w)) => (3, width(*w)),
            L::Register(R::Y(w)) => (4, width(*w)),
            L::Status(S::Negative) => (5, 0),
            L::Status(S::Zero) => (6, 0),
            _ => panic!("{a:?}"),
        };
        out.push(fact(a, role, n));
    }
    out.sort_unstable();
    out
}

pub(super) fn compare(rows: &mut Rows) {
    for op in [0x14, 0x15, 0x18, 0x19, 2, 3] {
        rows.check("tlcs-stack", &[op.into()], tlcs(&[op], 0));
    }
    for d in [0u16, 1, 32767, 32768, 65535] {
        let [lo, hi] = d.to_le_bytes();
        rows.check("tlcs-calr", &[d.into()], tlcs(&[0x1e, lo, hi], 0));
    }
    for c in 0u8..16 {
        rows.check("tlcs-guard", &[c.into(), 0], tlcs(&[0xb0, 0xf0 | c], 0));
        rows.check(
            "tlcs-guard",
            &[c.into(), 1],
            tlcs(&[0xf2, 0x56, 0x34, 0x12, 0xe0 | c], 0),
        );
    }
    for b in 0..4 {
        for r in 0..8 {
            let key = [b.into(), r.into()];
            rows.check("tlcs-link", &key, tlcs(&[0xe8 | r, 0x0c, 0xc0, 0xff], b));
            rows.check("tlcs-unlk", &key, tlcs(&[0xe8 | r, 0x0d], b));
            rows.check("tlcs-mula", &key, tlcs(&[0xd8 | r, 0x19], b));
        }
    }
    for mz in [false, true] {
        for level in 0..=255 {
            for size in [0, u16::MAX] {
                rows.check(
                    "prepare",
                    &[mz.into(), level.into(), size.into()],
                    prepare(mz, level, size),
                );
            }
        }
    }
    for profile in 0..5 {
        for op in [0x48, 0x68, 0xda, 0xfa, 0x5a, 0x7a] {
            rows.check("wdc-stack", &[profile, op.into()], wdc(profile, op));
        }
    }
}
