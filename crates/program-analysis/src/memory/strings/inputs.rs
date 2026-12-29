//! Prefix, addressing and iteration checks for the local and graph APIs.
use super::{Operand, Operation, Repeat, Role, Stop};
use crate::{alignment::Error, profiles::v30::word};
use ::v30::{
    AnalysisPoint, CodeLocation, Flag, Instruction as I, Location as L, Register16 as W,
    SegmentRegister as S,
};
use typed_isa_core::AccessKind::{self, Read, Write};

pub(super) fn is_repeat(mut ins: &I) -> bool {
    while let I::BusLock(inner)
    | I::SegmentOverride {
        instruction: inner, ..
    } = ins
    {
        ins = inner;
    }
    matches!(ins, I::Rep(_) | I::Repne(_) | I::Repc(_) | I::Repnc(_))
}

type Invalid = (usize, AccessKind, Error);

// Both callers supply a profile-validated instruction. Only source-bearing
// forms accept a segment override, which must precede the REP wrapper in
// the typed representation. Reject port strings before consulting CX.
pub(super) fn plan(
    ins: &I,
    at: &AnalysisPoint,
    native_v30: bool,
    read: impl Fn(&L) -> Option<u32> + Copy,
) -> Result<Repeat, Invalid> {
    use Operation::*;
    use Role::*;
    let unsupported = (0, Read, Error::Unsupported);
    let (source, prefix) = match ins {
        I::SegmentOverride {
            segment,
            instruction,
        } => (*segment, instruction.as_ref()),
        _ => (S::DS, ins),
    };
    let (body, condition) = match prefix {
        I::Rep(inner) => (inner.as_ref(), Stop::Unequal),
        I::Repne(inner) => (inner.as_ref(), Stop::Equal),
        I::Repc(inner) if native_v30 => (inner.as_ref(), Stop::NoBorrow),
        I::Repnc(inner) if native_v30 => (inner.as_ref(), Stop::Borrow),
        _ => return Err(unsupported),
    };
    let (operation, width) = match body {
        I::Movsb => (Move, 1),
        I::Movsw => (Move, 2),
        I::Lodsb => (Load, 1),
        I::Lodsw => (Load, 2),
        I::Stosb => (Store, 1),
        I::Stosw => (Store, 2),
        I::Cmpsb => (Compare, 1),
        I::Cmpsw => (Compare, 2),
        I::Scasb => (Scan, 1),
        I::Scasw => (Scan, 2),
        _ => return Err(unsupported),
    };
    // NEC V30MZ Hardware §1.3 p. 15, and SingleStepTests/v30 2ba1d259
    // A6/A7 for original V30. Bus order does not reverse the subtraction.
    let roles: &[(Role, AccessKind)] = match operation {
        Move => &[(Source, Read), (Destination, Write)],
        Load => &[(Source, Read)],
        Store => &[(Destination, Write)],
        Compare if native_v30 => &[(Destination, Read), (Source, Read)],
        Compare => &[(Source, Read), (Destination, Read)],
        Scan => &[(Destination, Read)],
    };
    let missing = (0, roles[0].1, Error::Unresolved);
    let cx = word(W::CX, read).ok_or(missing)?;
    let mut result = Repeat {
        operation,
        width,
        stop: matches!(operation, Compare | Scan).then_some(condition),
        cx,
        si: word(W::SI, read),
        di: word(W::DI, read),
        backward: false,
        operands: [None, None],
    };
    if cx == 0 {
        return Ok(result);
    }
    result.backward = match read(&L::Flag(Flag::Direction)) {
        Some(0) => false,
        Some(1) => true,
        _ => return Err(missing),
    };
    for (slot, &(role, kind)) in roles.iter().enumerate() {
        let (segment, off) = match role {
            Source => (source, result.si),
            Destination => (S::ES, result.di),
        };
        let seg = match segment {
            S::CS => Some(at.location.seg),
            _ => read(&L::SegmentRegister(segment)).and_then(|n| u16::try_from(n).ok()),
        };
        let Some((seg, off)) = seg.zip(off) else {
            return Err(result.failure_before(0, slot, kind, Error::Unresolved));
        };
        if width == 2 && off == u16::MAX {
            return Err(result.failure_before(0, slot, kind, Error::Unsupported));
        }
        result.operands[slot] = Some(Operand {
            role,
            kind,
            start: CodeLocation { seg, off },
        });
    }
    // A later iteration may be conditional, including the last one. Check
    // the first unsupported word across *both* streams before returning.
    if width == 2 {
        let first = result
            .operands
            .iter()
            .enumerate()
            .filter_map(|(slot, op)| {
                let op = op.as_ref()?;
                let i = first_straddle(op.start.off, result.backward)?;
                (i < cx).then_some((i, slot))
            })
            .min();
        if let Some((iteration, slot)) = first {
            return Err(result.failure_before(iteration, slot, roles[slot].1, Error::Unsupported));
        }
    }
    Ok(result)
}

// A two-byte stride preserves parity. FFFFh is reachable exactly from an
// odd starting index. The directed distance is even and under one period.
pub(super) fn first_straddle(start: u16, backward: bool) -> Option<u16> {
    if start & 1 == 0 {
        return None;
    }
    let distance = if backward {
        start.wrapping_sub(u16::MAX)
    } else {
        u16::MAX - start
    };
    Some(distance / 2)
}

impl Repeat {
    // Enumerate only the known-valid prefix on a failed plan. Preserve
    // graph operand ordinals even when a prior word spans the bus end.
    fn failure_before(
        mut self,
        iteration: u16,
        slot: usize,
        kind: AccessKind,
        err: Error,
    ) -> Invalid {
        self.cx = iteration;
        let previous = self.events().count();
        let here = self.operands[..slot]
            .iter()
            .flatten()
            .map(|&op| self.pieces(iteration, op).count())
            .sum::<usize>();
        (previous + here, kind, err)
    }
}
