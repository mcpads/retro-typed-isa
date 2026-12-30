//! Bind one exact indexed longword per selector and then the slot inputs.
use super::{Arm, ArmContract, SuperhCalls, SuperhError, SuperhTable};
use crate::{
    ByteSpan, RegisterAnalysis,
    alignment::Access,
    calls::arms::{Machine, close},
    memory::{Image, MemoryProfile, Policy},
};
use typed_isa_core::{AccessKind, AccessOccurrence, StorageRelation};

pub(super) struct Pattern<L> {
    pub(super) selector: L,
    pub(super) base: L,
    pub(super) pointer: L,
    pub(super) output: Option<L>,
    pub(super) read: fn([u8; 4]) -> u32,
}

fn table_span(base: u32, bytes: usize, count: usize) -> Option<ByteSpan> {
    if !base.is_multiple_of(4) || bytes != count.checked_mul(4)? {
        return None;
    }
    let last = u32::try_from(count).ok()?.checked_sub(1)?;
    ByteSpan::indexed(base, 0..=last, 4, 4)
}

// Every admitted selector denotes one complete aligned longword. Use
// untruncated lengths and an exclusive end independent of ByteSpan.
#[cfg(kani)]
#[kani::proof]
fn table_extent() {
    let (base, bytes, count): (u32, usize, usize) = kani::any();
    let length = 4 * count as u128;
    let end = u128::from(base) + length;
    let expected = base & 3 == 0 && length > 0 && length == bytes as u128 && end <= 1 << 32;
    let table = table_span(base, bytes, count);
    assert_eq!(table.is_some(), expected);
    if let Some(span) = table {
        assert_eq!(span.first(), base);
        assert_eq!(u128::from(span.last()) + 1, end);
        let selector: usize = kani::any();
        if selector < count {
            // This narrowing and arithmetic are used by the row loop.
            let at = base + 4 * selector as u32;
            assert_eq!(u128::from(at), u128::from(base) + 4 * selector as u128);
            assert!(span.first() <= at && at + 3 <= span.last());
        }
    }
}

type Checked<L, F> = Result<SuperhCalls<L>, SuperhError<F, L>>;

pub(super) fn verify<S: Machine + MemoryProfile>(
    prefix: &[(u32, S::Instruction)],
    table: SuperhTable<'_, impl Copy>,
    pattern: Pattern<S::Location>,
    arms: &[Arm<'_, S::Instruction, S::Location>],
    contract: &ArmContract<'_, S::Location>,
) -> Checked<S::Location, S::SemanticError> {
    use SuperhError::{Destination, Instruction, Placement, Preserve, Read};
    // The typed pattern contains exactly four two-byte instructions.
    let start = prefix[0].0;
    let text = ByteSpan::new(start, 8).ok_or(Placement)?;
    let data =
        table_span(table.base, table.bytes.len(), table.destinations.len()).ok_or(Placement)?;
    if !start.is_multiple_of(2)
        || text.overlaps(data)
        || prefix
            .iter()
            .enumerate()
            .any(|(i, (pc, _))| *pc != start + 2 * i as u32)
    {
        return Err(Placement);
    }
    let regs = [pattern.selector, pattern.base, pattern.pointer];
    let facts = RegisterAnalysis::<S>::analyze(prefix, S::point(start), &regs)
        .map_err(|_| Instruction(start))?;
    let graph = facts.graph();
    if graph.slot_owner(3) != Some(2)
        || prefix.iter().enumerate().any(|(i, &(pc, _))| {
            graph.input_index(i) != Some(i) || graph.facts().instructions()[i].point != S::point(pc)
        })
    {
        return Err(Instruction(prefix[2].0));
    }

    // Group reads before writes at each instruction. Only an earlier
    // unconditional replacement of the entire location kills an input.
    let mut inputs = Vec::new();
    let mut writes = Vec::new();
    let mut replaced = Vec::new();
    for step in graph.facts().instructions() {
        let accesses = &step.semantics.location_accesses;
        for a in accesses.iter().filter(|a| a.kind == AccessKind::Read) {
            if !replaced
                .iter()
                .any(|r| S::storage_relation(r, &a.location) == StorageRelation::Same)
            {
                inputs.push(a.location);
            }
        }
        for a in accesses.iter().filter(|a| a.kind == AccessKind::Write) {
            writes.push(a.location);
            if a.occurrence == AccessOccurrence::Always {
                replaced.push(a.location);
            }
        }
    }
    for &r in contract.preserves {
        if graph.facts().may_write::<S>(&r) {
            return Err(Preserve(r));
        }
    }
    let mut words = Vec::with_capacity(table.destinations.len());
    let mut routes = Vec::with_capacity(table.destinations.len());
    for (i, &bytes) in table.bytes.as_chunks::<4>().0.iter().enumerate() {
        let selector = i as u32;
        let address = table.base + 4 * selector;
        let actual = (pattern.read)(bytes);
        if !actual.is_multiple_of(2) || actual != table.destinations[i] {
            return Err(Destination { selector, actual });
        }
        let offset = S::constant(&prefix[0].1, &S::point(start), &pattern.selector, |r| {
            (*r == pattern.selector).then_some(selector)
        })
        .ok_or(Read(selector))?;
        let mut values = vec![(pattern.selector, offset), (pattern.base, table.base)];
        if !reads_row(&facts, &values, address, &contract.memory) {
            return Err(Read(selector));
        }
        // JMP captures this value even when its slot reuses the register.
        values.push((pattern.pointer, actual));
        if let Some(output) = pattern.output {
            let (pc, op) = &prefix[3];
            let result = S::constant(op, &S::point(*pc), &output, |r| {
                if *r == S::SP {
                    Some(contract.placement.sp)
                } else {
                    known(&values, r)
                }
            });
            values.retain(|(r, _)| *r != output);
            if let Some(v) = result {
                values.push((output, v));
            }
        }
        words.push((address, bytes));
        routes.push((actual, values));
    }
    // Project the prefix, every literal and every instruction in every
    // definition together. A mirror into a callee's slot matters too.
    let code = prefix
        .iter()
        .chain(arms.iter().flat_map(|a| a.code))
        .cloned()
        .collect::<Vec<_>>();
    let image = Image::<S>::new(&code)
        .with_literals(&words)
        .prepare()
        .map_err(|_| Placement)?;
    image.map_storage(contract.placement.windows, &contract.memory)?;
    let arms = close::<S>(arms, contract, &routes, &[text, data])?;
    Ok(SuperhCalls {
        jump: prefix[2].0,
        routes,
        inputs,
        writes,
        relation: S::storage_relation,
        arms,
    })
}

fn known<L: Eq>(values: &[(L, u32)], location: &L) -> Option<u32> {
    values
        .iter()
        .find_map(|(l, v)| (l == location).then_some(*v))
}

fn reads_row<S: MemoryProfile>(
    facts: &RegisterAnalysis<S>,
    values: &[(S::Location, u32)],
    address: u32,
    policy: &Policy<'_>,
) -> bool {
    let Some(accesses) = S::operands_with(facts, 1, |r| known(values, r)) else {
        return false;
    };
    let [op] = accesses.as_slice() else {
        return false;
    };
    let Ok(bytes) = op.bytes else { return false };
    op.source.kind == AccessKind::Read
        && op.source.occurrence == AccessOccurrence::Always
        && Some(bytes) == ByteSpan::new(address, 4)
        && policy
            .check(Access {
                kind: AccessKind::Read,
                bytes,
            })
            .is_ok()
}
