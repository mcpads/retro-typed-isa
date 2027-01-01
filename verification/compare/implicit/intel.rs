use super::{Rows, project_roles, status_roles};
use i386::{
    AddressSize, AnalysisPoint, CodeLocation, Flag, GeneralRegister as G, I386Code16, I386Code32,
    ImplicitState, InterruptState, Location as L, Register8 as B, Register16 as W, Register32 as D,
    SegmentRegister as S,
};
use typed_isa_core::StaticSemantics;

pub(super) fn flags(l: &L) -> Option<u32> {
    use Flag::*;
    Some(match l {
        L::Flag(Carry) => 0,
        L::Flag(Parity) => 1,
        L::Flag(AuxiliaryCarry) => 2,
        L::Flag(Zero) => 3,
        L::Flag(Sign) => 4,
        L::Flag(Trap) => 5,
        L::Flag(InterruptEnable) => 6,
        L::Flag(Direction) => 7,
        L::Flag(Overflow) => 8,
        L::Flag(NestedTask) => 10,
        L::Flag(Resume) => 11,
        L::Flag(Virtual8086) => 12,
        L::IoPrivilegeLevel => 9,
        L::Flags => 13,
        _ => return None,
    })
}

fn operand(l: &L) -> Option<u32> {
    Some(match l {
        L::GeneralRegister(G::Byte(B::Al) | G::Word(W::Ax) | G::Doubleword(D::Eax)) => 14,
        L::GeneralRegister(G::Byte(B::Cl) | G::Word(W::Cx) | G::Doubleword(D::Ecx)) => 15,
        L::Memory(_) => 16,
        L::SegmentRegister(S::Ds) => 17,
        L::Implicit(ImplicitState::BusLock) => 18,
        L::GeneralRegister(G::Word(W::Bx) | G::Doubleword(D::Ebx)) => 19,
        L::GeneralRegister(G::Word(W::Si) | G::Doubleword(D::Esi)) => 20,
        _ => return flags(l),
    })
}

pub(super) fn observe(bits: u32, bytes: &[u8]) -> i386::InstructionSemantics {
    let at = AnalysisPoint::new(
        CodeLocation::new(4, 0x200),
        InterruptState::Enabled,
        if bits == 16 {
            AddressSize::Bits16
        } else {
            AddressSize::Bits32
        },
    );
    let (ins, f) = if bits == 16 {
        I386Code16::decode_with_semantics(bytes, &at)
    } else {
        I386Code32::decode_with_semantics(bytes, &at)
    }
    .unwrap();
    assert_eq!(ins.source().as_slice(), bytes);
    f
}

pub(super) fn compare(rows: &mut Rows) {
    for bits in [16, 32] {
        let mut test = |tag, bytes: &[u8], role: fn(&L) -> Option<u32>| {
            let mut key = vec![bits];
            key.extend(bytes.iter().copied().map(u32::from));
            rows.check(
                tag,
                &key,
                project_roles(&observe(bits, bytes).location_accesses, |l| {
                    status_roles(role(l), 13, 13)
                }),
            );
        };
        for op in [0x86, 0x87] {
            test("i386-rmw", &[op, 0xc8], operand);
            test("i386-rmw", &[op, 8], operand);
            test("i386-rmw", &[0xf0, op, 8], operand);
        }
        for pair in [[0x63, 0xc8], [0x63, 0xc9], [0x63, 8], [0xd2, 0x10]] {
            test("i386-rmw", &pair, operand);
        }
        for pre in [false, true] {
            for op in [0x9c, 0x9d, 0xcf] {
                let bytes = [0x66, op];
                test("i386-flags", &bytes[usize::from(!pre)..], flags);
            }
        }
        for bytes in [&[0xcc][..], &[0xce], &[0xd4, 0], &[0x9e], &[0x9f]] {
            test("i386-flags", bytes, flags);
        }
    }
}
