use super::PsxPathError as Fail;
use super::{
    AccessKind, BTreeMap, BTreeSet, Cpu, FlowGraph, Gpr, I, PsxPathContract, PsxPaths, R,
    RegisterAnalysis,
};
use typed_isa_core::AccessOccurrence;

#[derive(Debug, PartialEq, Eq)]
pub(super) struct Node {
    owner: Option<u32>,
    // A function can be both a root and a callee. Such a return slot
    // has internal successors and can also return to the outside.
    pub(super) returns: bool,
    pub(super) next: Vec<u32>,
    predecessors: Vec<u32>,
    reads: u32,
    kills: u32,
}

impl Node {
    pub(super) fn checked(
        graph: &FlowGraph<Cpu>,
        i: usize,
        contract: &PsxPathContract<'_>,
    ) -> Result<Self, Fail> {
        let steps = graph.facts().instructions();
        let pc = steps[i].point;
        Self::from_facts(
            pc,
            graph.slot_owner(i).map(|j| steps[j].point),
            graph
                .successors(i)
                .unwrap()
                .iter()
                .map(|&j| steps[j].point)
                .collect(),
            &steps[i].semantics,
            |r| matches!(r, R::SP | R::RA) || contract.preserves.contains(&r),
        )
    }

    pub(super) fn from_facts(
        pc: u32,
        owner: Option<u32>,
        next: Vec<u32>,
        facts: &typed_isa_core::ProfileSemantics<Cpu>,
        protected: impl Fn(R) -> bool,
    ) -> Result<Self, Fail> {
        if !pc.is_multiple_of(4) {
            return Err(Fail::Target(pc));
        }
        let mut node = Self {
            owner,
            next,
            returns: false,
            predecessors: Vec::new(),
            reads: 0,
            kills: 0,
        };
        for access in &facts.location_accesses {
            let Gpr(register) = access.location else {
                continue;
            };
            let bit = 1 << register.index();
            match access.kind {
                AccessKind::Read => node.reads |= bit,
                AccessKind::Write => {
                    if protected(register) {
                        return Err(Fail::Clobber { pc, register });
                    }
                    if access.occurrence == AccessOccurrence::Always {
                        node.kills |= bit;
                    }
                }
            }
        }
        Ok(node)
    }

    fn demanded(&self, bit: u32, caller: bool, successor: bool) -> bool {
        needed(
            self.reads,
            self.kills,
            bit,
            successor || (self.returns && caller),
        )
    }

    pub(super) fn sort(&mut self) {
        self.next.sort_unstable();
        self.next.dedup();
    }
}

impl PsxPaths {
    pub(super) fn add_arm(
        &mut self,
        prefix_len: usize,
        code: &[(u32, I)],
        facts: &RegisterAnalysis<Cpu>,
        contract: &PsxPathContract<'_>,
    ) -> Result<(), Fail> {
        if let Some(pending) = facts.pending_reads().first() {
            return Err(Fail::Pending(code[pending.input].0));
        }
        let graph = facts.graph();
        let mut opaque = graph.opaque_exits().peekable();
        for (i, step) in graph.facts().instructions().iter().enumerate() {
            let pc = step.point;
            if graph.input_index(i).unwrap() < prefix_len {
                return Err(Fail::Reentry(pc));
            }
            if !graph.external_successors(i).unwrap().is_empty() {
                return Err(Fail::Exit(pc));
            }
            let mut node = Node::checked(graph, i, contract)?;
            if opaque.next_if_eq(&i).is_some() {
                node.returns = true;
                let owner = graph.slot_owner(i).and_then(|j| graph.input_index(j));
                if !node.next.is_empty()
                    || !owner.is_some_and(|j| matches!(code[j].1, I::Jr { rs: R::RA }))
                {
                    return Err(Fail::Exit(pc));
                }
                if facts.delayed_write(i).is_some() {
                    return Err(Fail::Pending(pc));
                }
                for &(register, expected) in contract.returns {
                    if facts.after(i, &Gpr(register)).and_then(|v| v.constant) != Some(expected) {
                        return Err(Fail::Result {
                            pc,
                            register,
                            expected,
                        });
                    }
                }
            } else if node.next.is_empty() {
                return Err(Fail::Exit(pc));
            }
            node.sort();
            // Check across independently rooted arm analyses too. An entry
            // into a slot may have had no competing owner in its own graph.
            use std::collections::btree_map::Entry;
            match self.nodes.entry(pc) {
                Entry::Occupied(prior) if *prior.get() != node => return Err(Fail::Slot(pc)),
                Entry::Occupied(_) => {}
                Entry::Vacant(entry) => {
                    entry.insert(node);
                }
            }
        }
        Ok(())
    }

    pub(super) fn finish(&mut self, code: &[(u32, I)], prefix_len: usize) -> Result<(), Fail> {
        let tails = &code[prefix_len..];
        for &(pc, _) in tails {
            if !self.nodes.contains_key(&pc) {
                return Err(Fail::Detached(pc));
            }
        }
        let mut incoming = BTreeMap::new();
        for (pc, op) in code {
            let delayed = crate::pending_load(op).map_or(0, |r| 1 << r.index());
            for &next in &self.nodes[pc].next {
                let (predecessors, pending) =
                    incoming.entry(next).or_insert((Vec::new(), u32::MAX));
                predecessors.push(*pc);
                *pending &= delayed;
            }
        }
        // All stale reads were rejected. At an instruction with a pending
        // load on *every* arrival, its prior register cannot survive to a
        // successor. A forwarded LWL/LWR reads the pending value itself.
        // A single ready arrival keeps the ordinary use and kill rule.
        for (pc, (predecessors, pending)) in incoming {
            let node = self.nodes.get_mut(&pc).ok_or(Fail::Target(pc))?;
            node.predecessors = predecessors;
            node.reads &= !pending;
            node.kills |= pending;
        }
        // With no register selected, only completed returns seed the
        // backwards walk and no write stops it.
        let returning = self.demand(0, true);
        // The prefix is straight through to the checked destinations.
        // Name an offending arm directly, even if its prefix cannot return.
        if let Some(pc) = tails
            .iter()
            .map(|&(pc, _)| pc)
            .filter(|pc| !returning.contains(pc))
            .min()
        {
            return Err(Fail::NoReturn(pc));
        }
        Ok(())
    }

    pub(super) fn demand(&self, bit: u32, live_out: bool) -> BTreeSet<u32> {
        let mut live = BTreeSet::new();
        let mut work = Vec::new();
        for (&pc, node) in &self.nodes {
            if node.demanded(bit, live_out, false) {
                live.insert(pc);
                work.push(pc);
            }
        }
        while let Some(pc) = work.pop() {
            for &p in &self.nodes[&pc].predecessors {
                let node = &self.nodes[&p];
                if node.demanded(bit, live_out, true) && live.insert(p) {
                    work.push(p);
                }
            }
        }
        live
    }
}

fn needed(reads: u32, kills: u32, bit: u32, live_after: bool) -> bool {
    reads & bit != 0 || (live_after && kills & bit == 0)
}

// Compare backwards propagation over the two possible post-guard paths
// with a forward search for a use before the first definite overwrite.
// Each mask describes arbitrary GPR effects at a point. The fallback
// bypasses the jump slot. The caller can read after the final slot.
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(5)]
fn two_slot_paths() {
    let reg = kani::any::<u8>() % 32;
    let bit = 1 << reg;
    let caller: bool = kani::any();
    let [guard, jump, arm, fallback]: [(u32, u32); 4] = kani::any();
    let through = |(reads, kills), out| needed(reads, kills, bit, out);
    let live = through(
        guard,
        through(fallback, caller) || through(jump, through(arm, caller)),
    );
    let observed = |steps: &[(u32, u32)]| {
        for &(reads, kills) in steps {
            if (reads >> reg) % 2 == 1 {
                return true;
            }
            if (kills >> reg) % 2 == 1 {
                return false;
            }
        }
        caller
    };
    assert_eq!(
        live,
        observed(&[guard, fallback]) || observed(&[guard, jump, arm])
    );
}

// A return slot may also be reached by dispatch directly. On the
// forward side, observe the selected GPR along each permitted route
// until it is read or replaced. The other side propagates demand from
// both continuations and the external caller through the actual nodes.
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(5)]
fn shared_return_paths() {
    let reg = kani::any::<u8>() % 32;
    let bit = 1u32 << reg;
    let root: bool = kani::any();
    let caller: bool = kani::any();
    let [entry, slot, first, second]: [(u32, u32); 4] = kani::any();
    let node = |(reads, kills), returns| Node {
        reads,
        kills,
        returns,
        owner: None,
        next: Vec::new(),
        predecessors: Vec::new(),
    };
    let through = |step| node(step, true).demanded(bit, caller, false);
    let returns = node(slot, root).demanded(bit, caller, through(first) || through(second));
    let live = node(entry, false).demanded(bit, caller, returns);
    let observe = |path: &[(u32, u32)]| {
        for &(reads, kills) in path {
            if reads >> reg & 1 != 0 {
                return true;
            }
            if kills >> reg & 1 != 0 {
                return false;
            }
        }
        caller
    };
    assert_eq!(
        live,
        (root && observe(&[entry, slot]))
            || observe(&[entry, slot, first])
            || observe(&[entry, slot, second])
    );
}
