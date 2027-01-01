//! Prove the local lookup once. Closing paths needs this same graph,
//! the same two extents and the exact bytes read on each route.

use super::super::unsigned_guard;
use super::{
    AccessKind, ByteSpan, Cpu, Dispatch, Error, FlowGraph, Gpr, I, PsxTable, R, RegisterProfile,
};
use crate::{bounds::Table, verify_ready_paths};
use typed_isa_core::PathAction;

pub(super) struct Checked {
    pub(super) dispatch: Dispatch,
    pub(super) graph: FlowGraph<Cpu>,
    pub(super) flag: R,
    pub(super) writes: Vec<Option<R>>,
    pub(super) fixed: [ByteSpan; 2],
}

pub(super) fn check(
    PsxTable {
        code,
        base,
        bytes,
        expected,
        fallback,
    }: PsxTable<'_>,
    mut literal: impl FnMut((u32, [u8; 4])),
) -> Result<Checked, Error> {
    let [
        (start, I::Sltiu { rs, rt, immediate }),
        (
            branch,
            I::Beq {
                rs: a,
                rt: b,
                target,
            },
        ),
        path @ ..,
    ] = code
    else {
        return Err(Error::Guard);
    };
    let (selector, flag) = (*rs, *rt);
    if !unsigned_guard(selector, flag, *immediate, *a, *b) || *target != fallback {
        return Err(Error::Guard);
    }
    let count = *immediate as u32;
    let text = u32::try_from(code.len())
        .ok()
        .and_then(|n| n.checked_mul(4))
        .and_then(|len| ByteSpan::new(*start, len))
        .ok_or(Error::Placement)?;
    let layout = Table::new(base, count, 4).map_err(|_| Error::Placement)?;
    let rows = layout.records::<4>(bytes).map_err(|_| Error::Placement)?;
    let data = layout.bytes();
    let destination = |p: u32| {
        p.is_multiple_of(4)
            && !(text.first()..=text.last()).contains(&p)
            && !(data.first()..=data.last()).contains(&p)
    };
    if !base.is_multiple_of(4)
        || !start.is_multiple_of(4)
        || text.overlaps(data)
        || !destination(fallback)
        || expected.len() != count as usize
        || code
            .windows(2)
            .any(|w| w[0].0.checked_add(4) != Some(w[1].0))
    {
        return Err(Error::Placement);
    }
    for (pc, op) in code {
        psx_r3000a::encode_word(op, *pc).map_err(|_| Error::Instruction(*pc))?;
    }
    // The guard has a mandatory slot and exactly one outside arm.
    let graph = FlowGraph::<Cpu>::propagate_with_slots(code, *start, Cpu::slot)
        .map_err(|_| Error::Instruction(*branch))?;
    if graph.slot_owner(2) != Some(1)
        || graph.external_successors(2) != Some(&[fallback][..])
        || graph.successors(2) != Some(&[3][..])
        || graph.input_index(3) != Some(3)
    {
        return Err(Error::Guard);
    }
    let Lookup {
        jump,
        pointer,
        read,
        address,
        offset,
    } = inspect_lookup(path, *branch)?;
    // Control flow and load readiness depend only on instructions.
    // Check the fallthrough from the guard slot once, including the JR slot.
    let ready = verify_ready_paths::<Cpu, _, _>(path, path[0].0, (), |step, _| {
        if step.index > read && *step.point < jump && step.semantics.may_write::<Cpu>(&Gpr(pointer))
        {
            return Err(());
        }
        Ok(if step.slot_owner.is_some() {
            PathAction::Exit
        } else {
            PathAction::Continue
        })
    })
    .is_ok();
    let mut writes = vec![None; code.len()];
    for (i, step) in graph.facts().instructions().iter().enumerate() {
        let input = graph.input_index(i).ok_or(Error::Instruction(step.point))?;
        // Each admitted operation has at most one GPR destination.
        for a in &step.semantics.location_accesses {
            if let (AccessKind::Write, Gpr(r)) = (a.kind, a.location)
                && writes[input].replace(r).is_some()
            {
                return Err(Error::Instruction(step.point));
            }
        }
    }
    let mut cases = Vec::with_capacity(rows.len());
    for (i, (row_address, &word)) in rows.enumerate() {
        let index = i as u32;
        let target = u32::from_le_bytes(word);
        if target != expected[i] || !destination(target) {
            return Err(Error::Destination { index, target });
        }
        // SLTIU produced one on fallthrough. Execute the guard slot and
        // address calculation with no other incoming constants except $zero.
        let mut regs = [None; 32];
        regs[0] = Some(0);
        regs[selector.index() as usize] = Some(index);
        regs[flag.index() as usize] = Some(1);
        for ((pc, op), &dst) in path[..read].iter().zip(&writes[2..]) {
            if let Some(dst) = dst {
                assign(&mut regs, *pc, op, dst);
            }
        }
        let actual =
            regs[address.index() as usize].map(|n| n.wrapping_add_signed(i32::from(offset)));
        if !ready || actual != Some(row_address) {
            return Err(Error::Path(index));
        }
        literal((row_address, word));
        cases.push(target);
    }
    Ok(Checked {
        dispatch: Dispatch {
            selector,
            jump,
            cases,
            fallback,
        },
        flag,
        graph,
        writes,
        fixed: [text, data],
    })
}

// Only ordinary GPR arithmetic reaches here. Delayed loads are handled
// separately, after the next instruction reads its inputs.
pub(super) fn assign(regs: &mut [Option<u32>; 32], pc: u32, op: &I, dst: R) {
    regs[dst.index() as usize] = Cpu::constant(op, &pc, &Gpr(dst), |l| match *l {
        Gpr(src) => regs[src.index() as usize],
        _ => None,
    });
}

struct Lookup {
    jump: u32,
    pointer: R,
    read: usize,
    address: R,
    offset: i16,
}

// Only the branch slot can store. A single load feeds the final JR.
fn inspect_lookup(path: &[(u32, I)], branch: u32) -> Result<Lookup, Error> {
    let [.., (jump, I::Jr { rs: pointer }), _] = path else {
        return Err(Error::Instruction(branch));
    };
    if matches!(*pointer, R::ZERO | R::RA) || path.len() < 5 {
        return Err(Error::Instruction(*jump));
    }
    let mut load = None;
    for (i, (pc, op)) in path.iter().enumerate() {
        match *op {
            I::Lw { rt, base, offset } if i != 0 && rt == *pointer && load.is_none() => {
                load = Some((i, base, offset));
            }
            I::Sw {
                base: R::SP,
                offset,
                ..
            } if i == 0 && offset % 4 == 0 => {}
            I::Lui { .. } | I::Addu { .. } | I::Addiu { .. } | I::Ori { .. } | I::Sll { .. } => {}
            I::Jr { .. } if *pc == *jump => {}
            _ => return Err(Error::Instruction(*pc)),
        }
    }
    let (read, address, offset) = load.ok_or(Error::Instruction(*jump))?;
    if read + 3 >= path.len() {
        return Err(Error::Instruction(path[read].0));
    }
    Ok(Lookup {
        jump: *jump,
        pointer: *pointer,
        read,
        address,
        offset,
    })
}
