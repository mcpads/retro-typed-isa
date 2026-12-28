//! Intel 80386 PRM §17.2, 16-bit and 32-bit addressing forms.
use i386::{
    Address16Base as A, Displacement as Disp, EffectiveAddress as Ea, GeneralRegister as G,
    MemoryWidth as Width, Operand,
    Register8::*,
    Register16::*,
    Register32::*,
    Scale, ScaledIndex,
    SegmentRegister::{self, *},
};

const REGS: [i386::Register32; 8] = [Eax, Ecx, Edx, Ebx, Esp, Ebp, Esi, Edi];

pub(crate) fn register(field: u8, width: Width) -> Operand {
    let i = field as usize;
    Operand::GeneralRegister(match width {
        Width::Byte => G::Byte([Al, Cl, Dl, Bl, Ah, Ch, Dh, Bh][i]),
        Width::Word => G::Word([Ax, Cx, Dx, Bx, Sp, Bp, Si, Di][i]),
        Width::Doubleword => G::Doubleword(REGS[i]),
        _ => unreachable!(),
    })
}

// Return the effective address and its implicit segment. In particular,
// an index of EBP is not a stack base, and a missing base always uses DS.
pub(crate) fn address(
    wide: bool,
    md: u8,
    rm: u8,
    sib: u8,
    tail: &mut Vec<u8>,
) -> (Ea, SegmentRegister) {
    if !wide {
        let base = [
            A::BxSi,
            A::BxDi,
            A::BpSi,
            A::BpDi,
            A::Si,
            A::Di,
            A::Bp,
            A::Bx,
        ][rm as usize];
        let disp = match (md, rm) {
            (0, 6) => {
                tail.extend([0x23, 0x81]);
                return (
                    Ea::Bits16 {
                        base: A::Direct,
                        displacement: Disp::AbsoluteWord(0x8123),
                    },
                    Ds,
                );
            }
            (0, _) => Disp::None,
            (1, _) => {
                tail.push(0xd5);
                Disp::Byte(-43)
            }
            _ => {
                tail.extend([0x23, 0x81]);
                Disp::Word(0x8123u16 as i16)
            }
        };
        let seg = if matches!(rm, 2 | 3 | 6) { Ss } else { Ds };
        return (
            Ea::Bits16 {
                base,
                displacement: disp,
            },
            seg,
        );
    }
    let (b, index) = if rm == 4 {
        tail.push(sib);
        let i = (sib >> 3) & 7;
        let scale = [Scale::One, Scale::Two, Scale::Four, Scale::Eight][(sib >> 6) as usize];
        let ix = (i != 4).then(|| ScaledIndex::new(REGS[i as usize], scale).unwrap());
        (sib & 7, ix)
    } else {
        (rm, None)
    };
    let disp = match (md, b) {
        (0, 5) => {
            tail.extend([0x45, 0x23, 0x01, 0x89]);
            Disp::AbsoluteDoubleword(0x8901_2345)
        }
        (0, _) => Disp::None,
        (1, _) => {
            tail.push(0xd5);
            Disp::Byte(-43)
        }
        _ => {
            tail.extend([0x45, 0x23, 0x01, 0x89]);
            Disp::Doubleword(0x8901_2345u32 as i32)
        }
    };
    let base = (!(md == 0 && b == 5)).then_some(REGS[b as usize]);
    let seg = if b == 4 || (b == 5 && md != 0) {
        Ss
    } else {
        Ds
    };
    (
        Ea::Bits32 {
            base,
            index,
            displacement: disp,
            uses_sib: rm == 4,
        },
        seg,
    )
}
