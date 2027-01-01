//! Every dispatch root inherits the same A7 and incoming RTS record.
use super::{CodeLocation, Error, M68000DispatchContract, M68000Prefix, M68000Routine, Mc68000};
use crate::{
    ByteSpan,
    frames::{StackBounds, StackError, StackReservation},
    memory::ImageAddress,
};
use typed_isa_core::UnplacedEncode;

pub(super) fn bus(at: CodeLocation, width: u32) -> Option<ByteSpan> {
    at.instruction_bytes(width)?;
    ByteSpan::new(at.bus_address(), width)
}

pub(super) fn place(
    selector: &M68000Prefix,
    bounds: &StackBounds,
    roots: &[usize],
    routines: &[M68000Routine<'_>],
    contract: &M68000DispatchContract<'_>,
) -> Result<StackReservation, Error> {
    let (prefix, words) = (selector.code_bus(), selector.table_bus());
    let mut protected = contract.protected.to_vec();
    protected.extend([prefix, words]);

    // Peaks are nested intervals below the same incoming record. Validate
    // each distinct root's own alignment, then map the deepest one once.
    for &routine in roots {
        let alignment = routines[routine].contract.alignment;
        if !contract.sp.is_multiple_of(alignment) {
            return Err(Error::Stack {
                routine,
                source: StackError::Alignment {
                    sp: contract.sp,
                    alignment,
                },
            });
        }
    }
    let &routine = roots
        .iter()
        .max_by_key(|&&i| bounds.peak(i))
        .expect("nonempty table");
    let error = |source| Error::Stack { routine, source };
    let largest = bounds
        .verify_storage(
            routine,
            contract.sp,
            contract.area,
            &protected,
            contract.windows,
        )
        .map_err(error)?;

    // Protected bytes alone may overlap code and each other. Require the
    // selector and table to be distinct fixed bytes alongside every body,
    // including split views of a single instruction or longword.
    let mut fixed = Vec::new();
    for body in routines {
        for &(pc, ref op) in body.code {
            let width =
                Mc68000::with_unplaced(op, |b| b.len() as u32).expect("certified instruction");
            fixed.push(bus(pc, width).expect("certified instruction span"));
        }
    }
    fixed.extend([prefix, words]);
    largest
        .check_storage(contract.windows, &fixed, &[])
        .map_err(error)?;
    Ok(largest)
}

pub(super) fn reservation(largest: StackReservation, peak: u32) -> Option<StackReservation> {
    let first = largest.incoming?.first().checked_sub(peak)?;
    let private = ByteSpan::new(first, peak);
    if let Some(bytes) = private
        && !largest.private?.contains(bytes)
    {
        return None;
    }
    Some(StackReservation { private, ..largest })
}

#[cfg(kani)]
#[kani::proof]
fn common_record() {
    let sp = kani::any::<u32>() & 0x00ff_fffe;
    let depth: u32 = kani::any();
    let peak: u32 = kani::any();
    kani::assume(depth <= sp && sp <= 0x00ff_fffb);
    let largest = StackReservation {
        private: ByteSpan::new(sp - depth, depth),
        incoming: ByteSpan::new(sp, 4),
        returned_sp: sp + 4,
    };
    let selected = reservation(largest, peak);
    assert_eq!(selected.is_some(), peak <= depth);
    if let Some(actual) = selected {
        assert_eq!(actual.incoming, largest.incoming);
        assert_eq!(actual.returned_sp, sp + 4);
        let byte: u32 = kani::any();
        let used = actual
            .private
            .is_some_and(|s| s.first() <= byte && byte <= s.last());
        assert_eq!(used, byte < sp && sp - byte <= peak);
    }
}
