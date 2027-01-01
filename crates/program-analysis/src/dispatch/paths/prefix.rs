use super::PsxPathError as Fail;
use super::{
    AccessKind, ByteSpan, Cpu, Gpr, I, MappedImage, Node, PsxPathContract, PsxPaths, PsxTable, R,
    alignment,
    lookup::{self, Checked},
};

type Route = (u32, Vec<(psx_r3000a::Location, u32)>);

pub(super) struct Prefix<'a> {
    table: PsxTable<'a>,
    pub(super) fixed: [ByteSpan; 2],
    entry: [Option<u32>; 32],
    selector: R,
    flag: R,
    destinations: Vec<Option<R>>,
}

impl<'a> Prefix<'a> {
    pub(super) fn new(
        table: PsxTable<'a>,
        checked: Checked,
        mapped: &MappedImage<'_, Cpu>,
        words: &[(u32, [u8; 4])],
        contract: &PsxPathContract<'_>,
    ) -> Result<(Self, PsxPaths), Fail> {
        let Checked {
            dispatch,
            graph,
            flag,
            writes,
            fixed,
        } = checked;
        let code = table.code;
        let selector = dispatch.selector();
        let mut paths = PsxPaths {
            dispatch,
            nodes: Default::default(),
        };
        let mut entry = [None; 32];
        entry[0] = Some(0);
        for &(r, v) in contract.entry {
            if r == selector || entry[r.index() as usize].replace(v).is_some() {
                return Err(Fail::Input(r));
            }
        }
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
        }
        Ok((
            Self {
                table,
                fixed,
                entry,
                selector,
                flag,
                destinations: writes,
            },
            paths,
        ))
    }

    // Preserve selector order and duplicate destinations. The guard's
    // taken edge executes only the branch slot and leaves the ID unknown.
    pub(super) fn routes(&self) -> impl Iterator<Item = Result<Route, Fail>> + '_ {
        self.table
            .expected
            .iter()
            .enumerate()
            .map(|(i, &target)| (Some(i), target))
            .chain([(None, self.table.fallback)])
            .map(|(row, target)| self.route(row, target))
    }

    fn route(&self, row: Option<usize>, target: u32) -> Result<Route, Fail> {
        let code = self.table.code;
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
        let inputs = state
            .regs
            .into_iter()
            .enumerate()
            .skip(1)
            .filter_map(|(i, n)| n.map(|v| (Gpr(R::new(i as u8).unwrap()), v)))
            .collect();
        Ok((target, inputs))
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
                lookup::assign(&mut self.regs, pc, op, r);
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
