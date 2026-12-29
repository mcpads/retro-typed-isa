//! ARM DDI 0100I A3.2, A4 and A5.1. Abstract over complete NZCV
//! assignments so that signed predicates can survive a join even when
//! neither N nor V agrees. No register or graph edge is refined here.
use super::{MemoryProfile, Policy, Violation};
use crate::{RegisterAnalysis, profiles::arm::shifted_operand};
use arm7tdmi::{
    AnalysisPoint, Arm7TdmiArm, ArmInstruction, Condition, DataOperation, Flag, ImmediateShift,
    Location, Operand2, Register,
};
use std::collections::VecDeque;

// Bit i represents the assignment i = 8*N + 4*Z + 2*C + V.
const N: u16 = 0xff00;
const Z: u16 = 0xf0f0;
const C: u16 = 0xcccc;
const V: u16 = 0xaaaa;

fn passing(cc: Condition) -> u16 {
    use Condition::*;
    match cc {
        Equal => Z,
        NotEqual => !Z,
        CarrySet => C,
        CarryClear => !C,
        Negative => N,
        PositiveOrZero => !N,
        Overflow => V,
        NoOverflow => !V,
        UnsignedHigher => C & !Z,
        UnsignedLowerOrSame => !C | Z,
        SignedGreaterOrEqual => !(N ^ V),
        SignedLessThan => N ^ V,
        SignedGreaterThan => !(Z | (N ^ V)),
        SignedLessOrEqual => Z | (N ^ V),
        Always => u16::MAX,
    }
}

fn decide(states: u16, cc: Condition) -> Option<bool> {
    let yes = states & passing(cc);
    match (yes != 0, yes != states) {
        (true, false) => Some(true),
        (false, true) => Some(false),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug)]
enum Change {
    Keep,
    Unknown,
    Set(bool),
}

impl Change {
    // Both assignments of the selected flag have identical other bits.
    // Project onto the clear half, then place it in every possible half.
    fn apply(self, states: u16, plane: u16, distance: u32) -> u16 {
        let clear = (states & !plane) | ((states & plane) >> distance);
        match self {
            Self::Keep => states,
            Self::Unknown => clear | (clear << distance),
            Self::Set(false) => clear,
            Self::Set(true) => clear << distance,
        }
    }
}

#[derive(Debug)]
struct Effect {
    n: Change,
    z: Change,
    c: Change,
    v: Change,
}

impl Effect {
    fn apply(&self, states: u16) -> u16 {
        let states = self.n.apply(states, N, 8);
        let states = self.z.apply(states, Z, 4);
        let states = self.c.apply(states, C, 2);
        self.v.apply(states, V, 1)
    }

    fn arithmetic(a: u32, b: u32, add: bool) -> Self {
        let (word, carry, overflow) = if add {
            let (word, carry) = a.overflowing_add(b);
            (word, carry, (a as i32).overflowing_add(b as i32).1)
        } else {
            let (word, borrow) = a.overflowing_sub(b);
            (word, !borrow, (a as i32).overflowing_sub(b as i32).1)
        };
        Self {
            n: Change::Set((word as i32) < 0),
            z: Change::Set(word == 0),
            c: Change::Set(carry),
            v: Change::Set(overflow),
        }
    }

    // Preserve the incoming carry for an unrotated immediate or plain Rm.
    // Other register shifts may supply a new carry independently of N,Z.
    fn logical(word: u32, second: Operand2) -> Self {
        let c = match second {
            Operand2::Immediate(i) if i.rotate_right() != 0 => {
                Change::Set((i.resolved_value() as i32) < 0)
            }
            Operand2::Immediate(_)
            | Operand2::Register {
                shift: ImmediateShift::LogicalLeft(0),
                ..
            } => Change::Keep,
            _ => Change::Unknown,
        };
        Self {
            n: Change::Set((word as i32) < 0),
            z: Change::Set(word == 0),
            c,
            v: Change::Keep,
        }
    }

    fn data(i: ArmInstruction, read: impl Fn(Register) -> Option<u32>) -> Option<Self> {
        use DataOperation::*;
        let ArmInstruction::DataProcessing {
            operation,
            set_flags,
            destination,
            first,
            second,
            ..
        } = i
        else {
            return None;
        };
        // S and Rd=PC can restore the SPSR. The PC as a source depends
        // on the instruction and shift form.
        if !operation.is_test() && (!set_flags || destination == Register::PC) {
            return None;
        }
        let reg = |r| if r == Register::PC { None } else { read(r) };
        let b = shifted_operand(second, |r| reg(r).into()).constant()?;
        let a = if operation.ignores_first_register() {
            0
        } else {
            reg(first)?
        };
        let logical = |word| Self::logical(word, second);
        Some(match operation {
            Compare | Subtract => Self::arithmetic(a, b, false),
            ReverseSubtract => Self::arithmetic(b, a, false),
            CompareNegative | Add => Self::arithmetic(a, b, true),
            And | Test => logical(a & b),
            ExclusiveOr | TestEquivalence => logical(a ^ b),
            Or => logical(a | b),
            Move => logical(b),
            BitClear => logical(a & !b),
            MoveNot => logical(!b),
            AddWithCarry | SubtractWithCarry | ReverseSubtractWithCarry => return None,
        })
    }

    // Include aliases such as writes to the whole CPSR. Profile-specific
    // effects determine which flags to discard on unsupported producers.
    fn fallback(writes: impl Fn(Flag) -> bool) -> Self {
        let change = |flag| {
            if writes(flag) {
                Change::Unknown
            } else {
                Change::Keep
            }
        };
        Self {
            n: change(Flag::Negative),
            z: change(Flag::Zero),
            c: change(Flag::Carry),
            v: change(Flag::Overflow),
        }
    }
}

#[derive(Debug)]
struct Step {
    cc: Condition,
    before: u16,
    effect: Effect,
}

impl Step {
    fn new(
        cc: Condition,
        shared: Option<ArmInstruction>,
        read: impl Fn(Register) -> Option<u32>,
        writes: impl Fn(Flag) -> bool,
    ) -> Self {
        let effect = shared
            .and_then(|op| Effect::data(op, read))
            .unwrap_or_else(|| Effect::fallback(writes));
        Self {
            cc,
            before: 0,
            effect,
        }
    }

    fn after(&self) -> u16 {
        let gate = passing(self.cc);
        (self.before & !gate) | self.effect.apply(self.before & gate)
    }

    fn executes(&self) -> Option<bool> {
        decide(self.before, self.cc)
    }

    fn requires_check(&self) -> bool {
        self.executes() != Some(false)
    }
}

/// Opt-in ARM-state predicate facts for one [RegisterAnalysis]. Each
/// independent entry admits all 16 combinations of NZCV. The original
/// graph and its complete memory inventory remain available unchanged.
#[derive(Debug)]
pub struct ArmPredicates<'a, S: MemoryProfile> {
    analysis: &'a RegisterAnalysis<S>,
    steps: Vec<Step>,
}

impl<'a, S> ArmPredicates<'a, S>
where
    S: MemoryProfile<AnalysisPoint = AnalysisPoint, Location = Location, CodeLocation = u32>,
{
    fn analyze(
        analysis: &'a RegisterAnalysis<S>,
        classify: impl Fn(&S::Instruction) -> (Condition, Option<ArmInstruction>),
    ) -> Self {
        let graph = analysis.graph();
        let mut steps: Vec<_> = graph
            .facts()
            .instructions()
            .iter()
            .enumerate()
            .map(|(i, item)| {
                let instruction = analysis.retained_instruction(i).expect("ARM instruction");
                let (cc, op) = classify(instruction);
                let read = |r| {
                    let location = Location::Register(item.point.register_location(r));
                    analysis.before(i, &location)?.constant
                };
                Step::new(cc, op, read, |f| {
                    item.semantics.may_write::<S>(&Location::Flag(f))
                })
            })
            .collect();

        // Union arrivals even at entry. All successors receive the same
        // over-approximation. Opaque exits have no implicit return edge.
        steps[0].before = u16::MAX;
        let mut work = VecDeque::from([0]);
        let mut queued = vec![false; steps.len()];
        while let Some(i) = work.pop_front() {
            queued[i] = false;
            let outgoing = steps[i].after();
            for &next in graph.successors(i).expect("graph instruction") {
                let incoming = &mut steps[next].before;
                if outgoing & !*incoming != 0 {
                    *incoming |= outgoing;
                    if !queued[next] {
                        queued[next] = true;
                        work.push_back(next);
                    }
                }
            }
        }
        Self { analysis, steps }
    }

    /// Query an ARM condition before a graph index. Returns a decision
    /// only if all represented NZCV assignments agree. An absent index
    /// or competing decisions return None.
    pub fn condition_before(&self, index: usize, condition: Condition) -> Option<bool> {
        decide(self.steps.get(index)?.before, condition)
    }

    /// Query this instruction's own condition, including unconditional
    /// ARMv5 extensions. None leaves execution possible.
    pub fn executes(&self, index: usize) -> Option<bool> {
        self.steps.get(index)?.executes()
    }

    /// Apply [RegisterAnalysis::verify_memory] to every instruction whose
    /// predicate can pass. Only a proven false condition skips a check.
    /// All address alternatives, alignment and protection rules still
    /// apply. Analyze any opaque call resume as a separate entry.
    pub fn verify_memory(&self, policy: &Policy<'_>) -> Result<(), Violation> {
        for (index, step) in self.steps.iter().enumerate() {
            if step.requires_check() {
                self.analysis
                    .verify_memory_at(index, policy, |_, _, _| Ok(()))?;
            }
        }
        Ok(())
    }
}

impl RegisterAnalysis<Arm7TdmiArm> {
    /// Compute [ArmPredicates] from the tracked physical registers and
    /// reachable ARM instructions, without pruning control flow.
    pub fn arm_predicates(&self) -> ArmPredicates<'_, Arm7TdmiArm> {
        ArmPredicates::analyze(self, |op| (op.condition(), Some(*op)))
    }
}

#[cfg(feature = "arm946e-s")]
impl RegisterAnalysis<arm946e_s::Arm946EsArm> {
    /// Compute [ArmPredicates] for the ARM946E-S ARM state, including
    /// conditional doubleword transfers and the unconditional extensions.
    pub fn arm_predicates(&self) -> ArmPredicates<'_, arm946e_s::Arm946EsArm> {
        ArmPredicates::analyze(self, |op| {
            let shared = match op {
                arm946e_s::ArmInstruction::Armv4T(i) => Some(*i),
                _ => None,
            };
            (op.condition(), shared)
        })
    }
}

#[cfg(kani)]
mod proofs;
