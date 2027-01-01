use super::{Rows, intel, project, project_roles, status_roles};
use typed_isa_core::StaticSemantics;
use v30::{
    AnalysisPoint, CodeLocation, Flag as F, InterruptState, Location as L, OffsetAddress as O,
    Register8 as B, Register16 as W, SegmentRegister as S, SegmentSelection, V30,
};
use v30mz::V30Mz;

fn observe(cpu: u32, bytes: &[u8]) -> v30::InstructionSemantics {
    let at = AnalysisPoint::new(
        CodeLocation {
            seg: 0x1200,
            off: 0x100,
        },
        InterruptState::Enabled,
    );
    if cpu == 0 {
        let (d, f) = V30::decode_with_semantics(bytes, &at).unwrap();
        assert_eq!(d.source().as_slice(), bytes);
        assert_eq!(V30::semantics(d.instruction(), &at).unwrap(), f);
        f
    } else {
        let (d, f) = V30Mz::decode_with_semantics(bytes, &at).unwrap();
        assert_eq!(d.source().as_slice(), bytes);
        assert_eq!(V30Mz::semantics(d.instruction(), &at).unwrap(), f);
        f
    }
}

fn psw(l: &L) -> Option<u32> {
    Some(match l {
        L::Flag(F::Carry) => 0,
        L::Flag(F::Parity) => 1,
        L::Flag(F::AuxiliaryCarry) => 2,
        L::Flag(F::Zero) => 3,
        L::Flag(F::Sign) => 4,
        L::Flag(F::Trap) => 5,
        L::Flag(F::InterruptEnable) => 6,
        L::Flag(F::Direction) => 7,
        L::Flag(F::Overflow) => 8,
        L::Flag(F::Mode) => 9,
        L::Flags => 24,
        L::ModeWriteEnable => 10,
        L::Register16(W::SP) => 21,
        L::Memory(m) if matches!(m.offset, O::Stack | O::StackRelative(_)) => 22,
        L::Memory(m) if m.segment == SegmentSelection::Zero => 23,
        _ => return None,
    })
}

fn vrole(l: &L) -> Option<u32> {
    Some(match l {
        L::Register8(B::AL) | L::Register16(W::AX) => 11,
        L::Register8(B::CL) => 12,
        L::SegmentRegister(S::DS) => 14,
        L::Register16(W::SI) => 15,
        L::SegmentRegister(S::ES) => 16,
        L::Register16(W::DI) => 17,
        L::Register16(W::CX) => 20,
        L::Memory(m) => match m.offset {
            O::Register(W::SI) => 18,
            O::Register(W::DI) => 19,
            _ => 13,
        },
        _ => return psw(l),
    })
}

fn irole(l: &i386::Location) -> Option<u32> {
    use i386::{
        GeneralRegister as G, Location as I, OffsetAddress as Off, Register8, Register16 as H,
        Register32 as D, SegmentRegister as Seg,
    };
    Some(match l {
        I::GeneralRegister(G::Byte(Register8::Al) | G::Word(H::Ax) | G::Doubleword(D::Eax)) => 11,
        I::SegmentRegister(Seg::Ds) => 14,
        I::SegmentRegister(Seg::Es) => 16,
        I::GeneralRegister(G::Word(H::Si) | G::Doubleword(D::Esi)) => 15,
        I::GeneralRegister(G::Word(H::Di) | G::Doubleword(D::Edi)) => 17,
        I::GeneralRegister(G::Word(H::Cx) | G::Doubleword(D::Ecx)) => 20,
        I::Memory(m) => match m.offset {
            Off::StringSource(_) => 18,
            Off::StringDestination(_) => 19,
            _ => 13,
        },
        I::Flags | I::Flag(i386::Flag::Virtual8086) => 24,
        _ => return intel::flags(l),
    })
}

pub(super) fn compare(rows: &mut Rows) {
    for cpu in [0, 1, 16, 32] {
        for pre in [0xf2, 0xf3, 0x64, 0x65] {
            if cpu != 0 && pre < 0xf0 {
                continue;
            }
            for op in [0xa6, 0xa7, 0xae, 0xaf] {
                let bytes = [pre, op];
                let seen = if cpu < 16 {
                    project(&observe(cpu, &bytes).location_accesses, vrole)
                } else {
                    project(&intel::observe(cpu, &bytes).location_accesses, irole)
                };
                rows.check("repeat", &[cpu, u32::from(pre), u32::from(op)], seen);
            }
        }
    }
    for cpu in [0, 1] {
        let mut shift = |bytes: &[u8]| {
            let mut key = vec![cpu];
            key.extend(bytes.iter().copied().map(u32::from));
            rows.check(
                "v-shift",
                &key,
                project(&observe(cpu, bytes).location_accesses, vrole),
            );
        };
        for op in [0xc0, 0xc1] {
            for rm in [0xd0, 0x10, 0xe0, 0x20] {
                for count in [0, 1, 32, 33] {
                    shift(&[op, rm, count]);
                }
                shift(&[op + 0x12, rm]);
            }
        }
    }
    for cpu in [0, 1] {
        let mut status = |bytes: &[u8]| {
            let mut key = vec![cpu];
            key.extend(bytes.iter().copied().map(u32::from));
            rows.check(
                "v-psw",
                &key,
                project_roles(&observe(cpu, bytes).location_accesses, |l| {
                    status_roles(psw(l), 24, if cpu == 0 { 10 } else { 9 })
                }),
            );
        };
        for bytes in [&[0x9c][..], &[0x9d], &[0xcf], &[0xcd, 0], &[0xce]] {
            status(bytes);
        }
        if cpu == 0 {
            status(&[0x0f, 0xff, 0]);
        }
        for op in [0xf6, 0xf7] {
            status(&[op, 0xf3]);
            status(&[op, 0xfb]);
        }
        status(&[0xd4, 0]);
    }
}
