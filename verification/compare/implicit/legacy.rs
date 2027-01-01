use super::{Rows, project};
use typed_isa_core::StaticSemantics;

pub(super) fn zilog(rows: &mut Rows) {
    use z80::{ByteRegister as R, Flag as F, Location as L, MemoryAddress as M, Z80};
    let controls = [
        0u16, 0xfb, 0xf3, 0xed47, 0xed57, 0xed5f, 0xed45, 0xed4d, 0x27, 0x37, 0x3f, 0x07, 0x17,
        0xed4f,
    ];
    let calls = (0..8).flat_map(|cc| [0xc0 + cc * 8, 0xc4 + cc * 8]);
    for code in controls.into_iter().chain(calls) {
        let [hi, lo] = code.to_be_bytes();
        let bytes = if hi == 0 {
            [lo, 0x40, 0x7e]
        } else {
            [hi, lo, 0]
        };
        let (_, f) = Z80::decode_with_semantics(&bytes, &0x2000).unwrap();
        let facts = project(&f.location_accesses, |l| {
            Some(match l {
                L::Refresh => 0,
                L::InterruptVector => 1,
                L::Iff1 => 2,
                L::Iff2 => 3,
                L::PendingInterruptEnable => 4,
                L::ByteRegister(R::A) => 5,
                L::Flag(F::Sign) => 6,
                L::Flag(F::Zero) => 7,
                L::Flag(F::HalfCarry) => 8,
                L::Flag(F::ParityOverflow) => 9,
                L::Flag(F::Subtract) => 10,
                L::Flag(F::Carry) => 11,
                L::StackPointer => 12,
                L::Memory {
                    address: M::Sp,
                    byte_len: 2,
                } => 13,
                L::Memory {
                    address: M::SpMinusTwo,
                    byte_len: 2,
                } => 14,
                _ => panic!("{code:04x} unexpected {l:?}"),
            })
        });
        rows.check("zilog-state", &[code.into()], facts);
    }
}

pub(super) fn hitachi(rows: &mut Rows) {
    use sh2::{Addressing as A, Location as L, Register as R, Sh2, SrField as S};
    let mac = [0x411fu16, 0x011f, 0x412f, 0x012f].map(|w| ("sh2-mac", w));
    let others = [0x0019, 0x2127, 0x3124, 0x411b, 0xc3ff, 0x002b].map(|w| ("sh2-state", w));
    for (tag, word) in mac.into_iter().chain(others) {
        let (_, f) = Sh2::decode_with_semantics(&word.to_be_bytes(), &0x4000).unwrap();
        let size = if word >> 12 == 4 { 2 } else { 4 };
        let facts = project(&f.location_accesses, |l| {
            Some(match *l {
                L::Register(r) => u32::from(r.index()),
                L::SrField(S::S) => 16,
                L::SrField(S::T) => 17,
                L::SrField(S::Q) => 18,
                L::SrField(S::M) => 19,
                L::Mach => 20,
                L::Macl => 21,
                L::Sr => 25,
                L::Vbr => 26,
                L::Memory(m) => match (m.addressing, m.byte_len) {
                    (A::PostIncrement(R::R1), n) if n == size => 22,
                    (A::PostIncrement(R::R2), n) if n == size && word & 0xf0 == 0x20 => 23,
                    (
                        A::Displacement {
                            base: R::R1,
                            displacement,
                        },
                        n,
                    ) if n == size && displacement == u16::from(n) && word & 0xf0 == 0x10 => 23,
                    (A::Register(R::R1), 1) => 24,
                    (A::ExceptionFrame, 8) => 27,
                    (A::ExceptionReturnFrame, 8) => 28,
                    (A::TrapVector(255), 4) => 29,
                    _ => panic!("{word:04x} unexpected {m:?}"),
                },
                _ => panic!("{word:04x} unexpected {l:?}"),
            })
        });
        rows.check(tag, &[word.into()], facts);
    }
}

pub(super) fn playstation(rows: &mut Rows) {
    use psx_r3000a::{
        Cop0Register as C, Cop0StatusField as S, Location as L, PsxR3000A, Register as R,
    };
    for word in [
        0x0cu32,
        0x0d,
        0x03ff_ffcc,
        0x03ff_ffcd,
        0x4200_0010,
        0x4084_6800,
        0x0480_0001,
        0x0481_0001,
        0x0490_0001,
        0x0491_0001,
    ] {
        let (_, f) = PsxR3000A::decode_with_semantics(&word.to_le_bytes(), &0x8000_4000).unwrap();
        let facts = project(&f.location_accesses, |l| {
            Some(match *l {
                L::Cop0Status(S::BootExceptionVector) => 0,
                L::Cop0Status(S::ModeStack) => 1,
                L::Cop0(C::CAUSE) => 2,
                L::Cop0(C::EPC) => 3,
                L::Cop0(C::TAR) => 4,
                L::Gpr(R::A0) => 5,
                L::Gpr(R::RA) => 6,
                _ => panic!("{word:08x} unexpected {l:?}"),
            })
        });
        rows.check("psx-state", &[word], facts);
    }
}
