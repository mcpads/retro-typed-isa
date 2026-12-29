use super::PsxPathError as Fail;
use super::{
    AccessKind, ByteSpan, Cpu, FlowGraph, Gpr, I, MappedImage, Node, PsxPathContract, PsxPaths,
    PsxTable, R, RegisterProfile, alignment,
};

pub(super) struct Prefix {
    entry: [Option<u32>; 32],
    selector: R,
    flag: R,
    destinations: Vec<Option<R>>,
}

impl Prefix {
    pub(super) fn new(
        table: &PsxTable<'_>,
        mapped: &MappedImage<'_, Cpu>,
        words: &[(u32, [u8; 4])],
        contract: &PsxPathContract<'_>,
        paths: &mut PsxPaths,
    ) -> Result<Self, Fail> {
        let code = table.code;
        let I::Sltiu {
            rs: selector,
            rt: flag,
            ..
        } = code[0].1
        else {
            return Err(super::Error::Guard.into());
        };
        let mut entry = [None; 32];
        entry[0] = Some(0);
        for &(r, v) in contract.entry {
            if r == selector || entry[r.index() as usize].replace(v).is_some() {
                return Err(Fail::Input(r));
            }
        }
        let graph = FlowGraph::<Cpu>::propagate_with_slots(code, code[0].0, Cpu::slot)
            .map_err(|_| super::Error::Guard)?;
        let mut destinations = vec![None; code.len()];
        for (i, step) in graph.facts().instructions().iter().enumerate() {
            let input = graph.input_index(i).unwrap();
            let pc = step.point;
            let mut node = Node::checked(&graph, i, contract)?;
            // Only these two exits were established by verify_psx. Branch
            // and jump decisions precede the instructions in their slots.
            if input == 2 {
                node.next.push(table.fallback);
            } else if input == code.len() - 1 {
                node.next.extend_from_slice(paths.dispatch.cases());
            }
            node.sort();
            paths.nodes.insert(pc, node);
            let denied = |reason| Fail::Access { pc, reason };
            match code[input].1 {
                I::Sw { .. } => {
                    let access =
                        alignment::verify_psx(&code[input].1, pc, |r| entry[r.index() as usize])
                            .map_err(|err| denied(err.into()))?;
                    contract.memory.check(access).map_err(denied)?;
                    mapped.check_dispatch_store(input, access.bytes)?;
                }
                I::Lw { .. } => {
                    // Each proved selector reads exactly one of these words.
                    // Adjacent grants cannot be joined for a single LW.
                    for &(address, _) in words {
                        contract
                            .memory
                            .check(alignment::Access {
                                kind: AccessKind::Read,
                                bytes: ByteSpan::new(address, 4).unwrap(),
                            })
                            .map_err(denied)?;
                    }
                }
                _ => {}
            }
            // Each admitted prefix operation has at most one GPR write.
            for a in &step.semantics.location_accesses {
                if let (AccessKind::Write, Gpr(r)) = (a.kind, a.location)
                    && destinations[input].replace(r).is_some()
                {
                    return Err(super::Error::Instruction(pc).into());
                }
            }
        }
        Ok(Self {
            entry,
            selector,
            flag,
            destinations,
        })
    }

    pub(super) fn registers(
        &self,
        code: &[(u32, I)],
        row: Option<usize>,
        target: u32,
    ) -> Result<[Option<u32>; 32], Fail> {
        let mut regs = self.entry;
        regs[self.selector.index() as usize] = row.map(|i| i as u32);
        regs[self.flag.index() as usize] = Some(u32::from(row.is_some()));
        let stop = if row.is_some() { code.len() } else { 3 };
        let mut state = Values {
            regs,
            pending: None,
        };
        for (i, (pc, op)) in code.iter().enumerate().take(stop).skip(2) {
            state.advance(*pc, op, self.destinations[i], target)?;
        }
        Ok(state.regs)
    }
}

struct Values {
    regs: [Option<u32>; 32],
    pending: Option<R>,
}

impl Values {
    // The local dispatch proof establishes exactly one LW on each table
    // route. Only its checked word may supply a delayed value here.
    fn advance(&mut self, pc: u32, op: &I, dst: Option<R>, target: u32) -> Result<(), Fail> {
        let read = |r: R| self.regs[r.index() as usize];
        if let I::Jr { rs } = *op
            && read(rs) != Some(target)
        {
            return Err(super::Error::Instruction(pc).into());
        }
        let earlier = self.pending.take();
        if let Some(r) = dst {
            if matches!(op, I::Lw { .. }) {
                self.pending = Some(r);
            } else {
                self.regs[r.index() as usize] = Cpu::constant(op, &pc, &Gpr(r), |l| match *l {
                    Gpr(src) => read(src),
                    _ => None,
                });
            }
        }
        // The local proof already excludes hazards in this gap.
        if let Some(dst) = earlier {
            self.regs[dst.index() as usize] = Some(target);
        }
        Ok(())
    }
}

// IDT R30xx Appendix A. An LW leaves its destination unchanged until
// after the next instruction reads. JR samples the loaded target. Its
// slot can then update that same register with a signed ADDIU.
#[cfg(kani)]
#[kani::proof]
fn selected_jump_slot() {
    let (target, old, delta): (u32, u32, i16) = kani::any();
    let mut state = Values {
        regs: [None; 32],
        pending: None,
    };
    state.regs[9] = Some(old);
    let load = I::Lw {
        rt: R::T1,
        base: R::T0,
        offset: 256,
    };
    state.advance(12, &load, Some(R::T1), target).unwrap();
    assert_eq!(state.regs[9], Some(old));
    state.advance(16, &I::nop(), None, target).unwrap();
    let jump = I::Jr { rs: R::T1 };
    assert_eq!(state.regs[9], Some(target));
    state.advance(20, &jump, None, target).unwrap();
    let slot = I::Addiu {
        rt: R::T1,
        rs: R::T1,
        immediate: delta,
    };
    state.advance(24, &slot, Some(R::T1), target).unwrap();
    let expected = (i64::from(target) + i64::from(delta)) as u32;
    assert_eq!(state.regs[9], Some(expected));
    assert!(state.pending.is_none());
}
