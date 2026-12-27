//! NEC V Series BR and CALL, V30MZ relative addressing. CS remains
//! independent of IP, including when the source crosses the IP wrap.
use super::{Case, Rows, bit_cases, placed, transfer};
use v30::{
    AnalysisPoint as At, CallTarget, CodeLocation, Condition, Instruction as Op, InterruptState,
    JmpTarget, V30,
};
use v30mz::V30Mz;

fn check(c: Case, opcode: u8) {
    let op = match opcode {
        0x75 => Op::Jcc {
            cond: Condition::Ne,
            target: c.offset.try_into().unwrap(),
        },
        0xeb => Op::Jmp {
            target: JmpTarget::Rel8(c.offset.try_into().unwrap()),
        },
        0xe9 => Op::Jmp {
            target: JmpTarget::Rel16(c.offset.try_into().unwrap()),
        },
        0xe8 => Op::Call {
            target: CallTarget::Rel16(c.offset.try_into().unwrap()),
        },
        _ => unreachable!(),
    };
    let len = if matches!(opcode, 0x75 | 0xeb) { 2 } else { 3 };
    assert_eq!(c.word, c.field << 8 | u32::from(opcode));
    let loc = |x: u32| CodeLocation {
        seg: (x >> 16) as u16,
        off: x as u16,
    };
    let at = At::new(loc(c.pc), InterruptState::EnableAfterNextInstruction);
    let dest = At::new(loc(c.target.unwrap()), InterruptState::Enabled);
    assert_eq!(dest.location.seg, at.location.seg);
    let next = At::new(
        CodeLocation {
            off: at.location.off.wrapping_add(len as u16),
            ..at.location
        },
        InterruptState::Enabled,
    );
    let word = c.word.to_le_bytes();
    let bytes = &word[..len];
    let native = placed::<V30>(&at, bytes, op.clone());
    let mz = placed::<V30Mz>(&at, bytes, v30mz::Instruction::new(op).unwrap());
    for flow in [native.control_flow, mz.control_flow] {
        transfer(
            flow,
            dest,
            (opcode == 0x75).then_some(next),
            (opcode == 0xe8).then_some(next),
            None,
        );
    }
}

pub(super) fn compare(rows: &mut Rows) {
    for pc in [0, 0x1234_7fff, 0xfffe_fffd, 0xffff_fffe, 0x0091_ffff] {
        for raw in 0..256 {
            check(rows.read("vseries", pc, raw), 0x75);
            check(rows.read("vseries", pc, raw), 0xeb);
        }
        for raw in bit_cases(16) {
            check(rows.read("vseries", pc, raw), 0xe9);
            if pc != 0xfffe_fffd {
                check(rows.read("vseries", pc, raw), 0xe8);
            }
        }
        if pc == 0xfffe_fffd {
            for raw in 0..=0xffff {
                check(rows.read("vseries", pc, raw), 0xe8);
            }
        }
    }
}
