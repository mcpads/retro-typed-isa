//! Track which original register values can still reach each instruction.
//! All inputs are demanded at a call, so looking past it cannot add any.
use super::{M68000Routine, Mc68000, Register, RegisterMask};
use m68000::{AddressRegister, AnalysisPoint, DataRegister, InstructionSemantics, Location};
use typed_isa_core::{AccessKind, AccessOccurrence, ControlAction, ControlTarget, FlowGraph};

#[derive(Clone, Copy, Debug, Default)]
pub(super) struct Demand {
    reads: u16,
    surviving: u16,
}

impl Demand {
    pub(super) fn live_in(self, after: RegisterMask) -> RegisterMask {
        RegisterMask::from_bits(self.reads | (self.surviving & after.bits()))
    }
}

#[derive(Clone, Copy)]
struct Effect {
    reads: u16,
    kills: u16,
}

pub(super) fn whole(at: AnalysisPoint, r: Register) -> Location {
    match r {
        Register::Data(register) => Location::DataRegister {
            register,
            byte_len: 4,
        },
        Register::Address(a) => Location::AddressRegister(at.address_register(a)),
    }
}

impl Effect {
    fn from(facts: &InstructionSemantics, at: AnalysisPoint) -> Self {
        let mut reads = RegisterMask::EMPTY;
        let mut kills = RegisterMask::EMPTY;
        let data = DataRegister::ALL.into_iter().map(Register::Data);
        let address = AddressRegister::ALL.into_iter().map(Register::Address);
        for r in data.chain(address) {
            let whole = whole(at, r);
            if facts.may_read::<Mc68000>(&whole) {
                reads.insert(r);
            }
            if facts.location_accesses.iter().any(|a| {
                a.kind == AccessKind::Write
                    && a.occurrence == AccessOccurrence::Always
                    && a.location == whole
            }) {
                kills.insert(r);
            }
        }
        Self {
            reads: reads.bits(),
            kills: kills.bits(),
        }
    }

    fn step(self, incoming: u16, reads: &mut u16) -> u16 {
        *reads |= self.reads & incoming;
        incoming & !self.kills
    }
}

pub(super) fn selector(selector: &FlowGraph<Mc68000>) -> Demand {
    let mut demand = Demand::default();
    let mut incoming = u16::MAX;
    // The four exact selector instructions form a single linear path.
    for item in selector.facts().instructions() {
        incoming = Effect::from(&item.semantics, item.point).step(incoming, &mut demand.reads);
    }
    demand.surviving = incoming;
    demand
}

pub(super) fn entry(selector: Demand, root: &M68000Routine<'_>) -> Option<Demand> {
    let mut demand = Demand {
        reads: selector.reads,
        surviving: 0,
    };
    let graph = FlowGraph::<Mc68000>::propagate(root.code, root.entry).ok()?;
    let instructions = graph.facts().instructions();
    let effects = instructions
        .iter()
        .map(|item| Effect::from(&item.semantics, item.point))
        .collect::<Vec<_>>();
    let mut reaching = vec![0; instructions.len()];
    reaching[0] = selector.surviving;
    let mut work = vec![0];
    while let Some(i) = work.pop() {
        let after = effects[i].step(reaching[i], &mut demand.reads);
        match instructions[i].semantics.control_flow.action {
            ControlAction::LinkedTransfer {
                target: ControlTarget::Direct(_),
                ..
            } => demand.reads |= reaching[i],
            ControlAction::Return { .. } => demand.surviving |= after,
            ControlAction::Continue
            | ControlAction::Transfer {
                target: ControlTarget::Direct(_),
            } => {
                if !graph.external_successors(i)?.is_empty() {
                    return None;
                }
                for &next in graph.successors(i)? {
                    if after & !reaching[next] != 0 {
                        reaching[next] |= after;
                        work.push(next);
                    }
                }
            }
            _ => return None,
        }
    }
    Some(demand)
}

#[cfg(kani)]
#[kani::proof]
#[kani::unwind(4)]
fn use_before_write() {
    let bit = 1u16 << (kani::any::<u8>() % 16);
    let mut demand = Demand::default();
    let mut reaches = u16::MAX;
    let mut overwritten = false;
    let mut needed = false;
    let [first, second]: [(u16, u16); 2] = kani::any();
    let step = |(reads, kills)| Effect { reads, kills };
    reaches = step(first).step(reaches, &mut demand.reads);
    demand.surviving = step(second).step(reaches, &mut demand.reads);
    let after = kani::any::<u16>();
    for (read, write) in [first, second] {
        needed |= !overwritten && read & bit != 0;
        overwritten |= write & bit != 0;
    }
    needed |= !overwritten && after & bit != 0;
    assert_eq!(
        demand.live_in(RegisterMask::from_bits(after)).bits() & bit != 0,
        needed
    );
}
