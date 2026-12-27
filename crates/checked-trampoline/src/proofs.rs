//! Architecture-specific building blocks of a checked route. Whole plans,
//! including their final bytes, are compared by verification/compare/hooks.
use super::*;
use psx_r3000a as p;
use sh2 as h;
use v30 as v;
use w65c816 as w;

#[kani::proof]
fn near_link() {
    use v::InterruptState::*;
    let point = || {
        let state = match kani::any::<u8>() {
            0 => Enabled,
            1 => Disabled,
            2 => EnableAfterNextInstruction,
            3 => InhibitedAfterStackSegmentLoad,
            _ => Unknown,
        };
        v::AnalysisPoint::new(
            v::CodeLocation {
                seg: kani::any(),
                off: kani::any(),
            },
            state,
        )
    };
    let p = point();
    let t = point();
    let disp = profiles::near_displacement(&p, &t);
    let return_ip = u32::from(p.location.off) + 3;
    let valid = matches!(
        (p.interrupt_state, t.interrupt_state),
        (Enabled, Enabled) | (Disabled, Disabled)
    );
    assert_eq!(
        disp.is_some(),
        valid && p.location.seg == t.location.seg && return_ip < 65536
    );
    if let Some(d) = disp {
        assert_eq!((return_ip as i32 + i32::from(d)) as u16, t.location.off);
    }
}

fn native(bank: u8, pc: u16) -> w::AnalysisPoint {
    w::AnalysisPoint::new(w::CodeLocation::new(bank, pc), w::CpuMode::NATIVE_M16_X16)
}

#[kani::proof]
fn long_link() {
    type Cpu = w::W65C816M16X16;
    let p = native(kani::any(), kani::any());
    let (bank, pc): (u8, u16) = kani::any();
    let t = native(bank, pc);
    let link = Cpu::link(&p, &t);
    assert!(link.is_some());
    let link = link.unwrap();
    assert_eq!(link.frame, 3);
    assert_eq!(link.ret.mnemonic, w::Mnemonic::Rtl);
    assert_eq!(link.call.mnemonic, w::Mnemonic::Jsl);
    let target = u32::from(bank) * 65536 + u32::from(pc);
    assert!(matches!(link.call.operand,w::Operand::Long(a) if a == target));
    let len: usize = kani::any();
    let advance = Cpu::advance(&t, len);
    let offset = u128::from(pc) + len as u128;
    assert_eq!(advance.is_some(), offset < 65536);
    if let Some(next) = advance {
        assert_eq!(next, native(bank, offset as u16));
    }
}

#[kani::proof]
#[kani::unwind(5)]
fn native_word_mapping() {
    let loc = || w::CodeLocation::new(kani::any(), kani::any());
    let bytes = [loc(), loc(), loc()];
    let len = kani::any::<usize>() & 3;
    let target = loc();
    let flat = |a: w::CodeLocation| u32::from(a.bank()) * 65536 + u32::from(a.program_counter());
    let address = flat(target);
    let reference = w::Reference::Data {
        address,
        byte_len: 2,
    };
    let ok = w::W65C816M16X16::mapping_matches(&reference, &bytes[..len], &[]);
    assert_eq!(
        ok,
        len == 2 && bytes[0] == target && flat(bytes[1]) == address + 1
    );
}

#[kani::proof]
fn sh2_restore() {
    use h::Instruction::{LdsPr, StsPr};
    let index = kani::any::<u8>() & 15;
    let pair = h::Sh2::save_link(&h::Location::Register(h::Register::new(index).unwrap()));
    assert_eq!(pair.is_some(), index != 15);
    if let Some((save, restore)) = pair {
        assert!(matches!(save,StsPr {rn} if rn.index()==index));
        assert!(matches!(restore,LdsPr {rm} if rm.index()==index));
    }
}

#[kani::proof]
fn psx_restore() {
    use p::Instruction::Addu;
    let index = kani::any::<u8>() & 31;
    let pair = p::PsxR3000A::save_link(&p::Location::Gpr(p::Register::new(index).unwrap()));
    assert_eq!(pair.is_some(), !matches!(index, 0 | 29 | 31));
    if let Some((save, restore)) = pair {
        assert!(matches!(save,Addu {rd,rs,rt} if
            rd.index()==index && rs.index()==31 && rt.index()==0));
        assert!(matches!(restore,Addu {rd,rs,rt} if
            rd.index()==31 && rs.index()==index && rt.index()==0));
    }
}

#[kani::proof]
fn sh2_relocation() {
    use h::Instruction::{MovLPcRel, MovWPcRel, Mova};
    let from = kani::any::<u32>() & !1;
    let to = kani::any::<u32>() & !1;
    let disp = kani::any();
    let rn = h::Register::new(kani::any::<u8>() & 15).unwrap();
    let (ins, scale) = match kani::any::<u8>() {
        0 => (MovWPcRel { disp, rn }, 2_u64),
        1 => (MovLPcRel { disp, rn }, 4),
        _ => (Mova { disp }, 4),
    };
    let base = |pc: u32| ((u64::from(pc) + 4) / scale * scale) % (1_u64 << 32);
    let target = (base(from) + scale * u64::from(disp)) % (1_u64 << 32);
    let distance = (target + (1_u64 << 32) - base(to)) % (1_u64 << 32);
    let moved = h::Sh2::rebase(&ins, &from, &to);
    assert_eq!(moved.is_some(), distance < 256 * scale);
    if let Some(moved) = moved {
        let d = (distance / scale) as u8;
        match ins {
            MovWPcRel { .. } => assert!(matches!(moved,MovWPcRel {disp,rn:r} if disp==d && r==rn)),
            MovLPcRel { .. } => assert!(matches!(moved,MovLPcRel {disp,rn:r} if disp==d && r==rn)),
            _ => assert!(matches!(moved,Mova {disp} if disp==d)),
        }
    }
}
