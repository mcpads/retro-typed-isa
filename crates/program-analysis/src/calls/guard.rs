//! A proof about the loaded register, independent of whether the contents
//! of the word are known. Keep only the most recent tracked load.

use super::Machine;
use typed_isa_core::{ControlAction, ControlTarget, LocatedPoint, PathStep};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Phase {
    Loaded,
    Tested,
    Branch { source: u32, fallthrough: u32 },
    Nonzero,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(super) struct Guard<L> {
    pub(super) word: u32,
    reg: L,
    phase: Phase,
}

impl<L: Copy + Eq> Guard<L> {
    pub(super) fn load(word: u32, reg: L) -> Self {
        Self {
            word,
            reg,
            phase: Phase::Loaded,
        }
    }

    pub(super) fn proves(self, reg: L, word: u32) -> bool {
        self.reg == reg && self.word == word && self.phase == Phase::Nonzero
    }

    pub(super) fn edge(&mut self, src: u32, dst: u32) {
        if let Phase::Branch {
            source,
            fallthrough,
        } = self.phase
            && source == src
        {
            self.phase = if dst == fallthrough {
                Phase::Nonzero
            } else {
                Phase::Loaded
            };
        }
    }

    pub(super) fn after<S: Machine<Location = L>>(
        mut self,
        step: &PathStep<'_, S>,
    ) -> Option<Self> {
        if step.semantics.may_write::<S>(&self.reg)
            || S::delayed(step.instruction) == Some(self.reg)
        {
            return None;
        }
        if matches!(self.phase, Phase::Branch { .. }) {
            return step.slot_owner.is_some().then_some(self);
        }
        let flow = &step.semantics.control_flow;
        if S::branches_on_zero(step.instruction, self.reg, self.phase == Phase::Tested)
            && let ControlAction::Transfer {
                target: ControlTarget::Direct(skip),
            } = flow.action
            && let Some(pc) = flow.fallthrough
            && skip != pc
        {
            self.phase = Phase::Branch {
                source: flow
                    .delay_slot
                    .as_ref()
                    .map_or(*step.point, |slot| slot.point)
                    .code_location(),
                fallthrough: pc.code_location(),
            };
        } else if S::tests_zero(step.instruction, self.reg) {
            self.phase = Phase::Tested;
        } else if self.phase == Phase::Tested {
            self.phase = Phase::Loaded;
        }
        Some(self)
    }
}
