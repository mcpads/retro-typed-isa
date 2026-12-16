//! Exact joint orderings of two independently loaded SuperH words.

use super::{Action, Invalid, Machine, Op, RouteError, Test, fields};
use std::cmp::Ordering;
use typed_isa_core::{AccessKind, PathStep};

/// One operand, identified by the load PC. The register comes from the
/// instruction. Supported forms address a register, displacement or R0 index.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ComparisonLoad {
    /// MOV.W, sign-extended to 32 bits before comparison.
    Signed16(u32),
    /// MOV.L, with all 32 bits retained.
    Word32(u32),
}

impl ComparisonLoad {
    fn pc(self) -> u32 {
        match self {
            Self::Signed16(pc) | Self::Word32(pc) => pc,
        }
    }

    fn register<S: Machine>(
        self,
        code: &[(u32, S::Instruction)],
    ) -> Result<S::Location, RouteError> {
        let pc = self.pc();
        let width = match self {
            Self::Signed16(_) => 2,
            Self::Word32(_) => 4,
        };
        if let Some((_, op)) = code.iter().find(|(at, _)| *at == pc)
            && let Op::Load(bytes, reg) = S::route_op(op)
            && bytes == width
            && reg != S::SP
        {
            Ok(reg)
        } else {
            Err(Invalid(pc, "expected a matching SuperH comparison load"))
        }
    }
}

/// First destinations for all orderings of two loaded SuperH values.
///
/// The earlier load starts the check. Both loads must execute in straight
/// line and their distinct registers must stay live. Forward decisions
/// may compare them in either order using EQ, GE, GT, HS or HI. The caller
/// checks memory addresses, alignment and object contents independently.
/// No assumption about the values in memory is required.
#[derive(Debug, Clone, Copy)]
pub struct ComparisonRoutes {
    /// Left operand of the declared ordering, regardless of load order.
    pub left: ComparisonLoad,
    /// Right operand of the declared ordering.
    pub right: ComparisonLoad,
    /// Use signed 32-bit ordering when true, unsigned otherwise.
    pub signed: bool,
    /// First destination for left less than right.
    pub less: u32,
    /// First destination for equal inputs.
    pub equal: u32,
    /// First destination for left greater than right.
    pub greater: u32,
}

#[derive(Clone, Copy)]
pub(super) struct Pair<L> {
    pub(super) claim: ComparisonRoutes,
    left: L,
    right: L,
}

impl<L: Copy + Eq> Pair<L> {
    pub(super) fn new<S: Machine<Location = L>>(
        claim: ComparisonRoutes,
        code: &[(u32, S::Instruction)],
    ) -> Result<Self, RouteError> {
        let left = claim.left.register::<S>(code)?;
        let right = claim.right.register::<S>(code)?;
        if left == right {
            return Err(Invalid(
                claim.left.pc(),
                "comparison needs two live registers",
            ));
        }
        Ok(Self { claim, left, right })
    }

    pub(super) fn first(self) -> u32 {
        self.claim.left.pc().min(self.claim.right.pc())
    }

    pub(super) fn last(self) -> u32 {
        self.claim.left.pc().max(self.claim.right.pc())
    }

    pub(super) fn action<S: Machine<Location = L>>(
        self,
        pc: u32,
        step: &PathStep<'_, S>,
        op: Op<L>,
        writes_memory: bool,
    ) -> Option<Action> {
        let sem = step.semantics;
        if writes_memory {
            return None;
        }
        for (site, reg) in [
            (self.claim.left.pc(), self.left),
            (self.claim.right.pc(), self.right),
        ] {
            if (pc > site && sem.may_write::<S>(&reg))
                || (pc == site && !fields::required(step, reg, AccessKind::Write))
            {
                return None;
            }
        }
        if pc <= self.last() || !sem.may_write::<S>(&S::TEST_FLAG?) {
            return Some(Action::Next);
        }
        let Op::Pair(relation, a, b) = op else {
            return None;
        };
        if !fields::test_only(step, self.left)
            || !fields::required(step, self.right, AccessKind::Read)
        {
            return None;
        }
        let reversed = (a, b) == (self.right, self.left);
        (reversed || (a, b) == (self.left, self.right)).then_some(Action::Compare(Test {
            relation,
            limit: None,
            reversed,
        }))
    }

    pub(super) fn verify(self, destination: impl Fn(u32, u32) -> u32) -> Result<(), RouteError> {
        // Equal sign bits give the same <, = or > under both orders.
        // Opposite signs give two further, reversed orderings. Each class
        // is nonempty for both widths and all supported tests are constant
        // within a class, even when a later comparison swaps operands.
        for (left, right) in [(0u32, 0u32), (0, 1), (1, 0), (u32::MAX, 0), (0, u32::MAX)] {
            let order = if self.claim.signed {
                (left as i32).cmp(&(right as i32))
            } else {
                left.cmp(&right)
            };
            let expected = match order {
                Ordering::Less => self.claim.less,
                Ordering::Equal => self.claim.equal,
                Ordering::Greater => self.claim.greater,
            };
            let actual = destination(left, right);
            if expected != actual {
                return Err(RouteError::PairMismatch {
                    left_load: self.claim.left.pc(),
                    right_load: self.claim.right.pc(),
                    left,
                    right,
                    expected,
                    actual,
                });
            }
        }
        Ok(())
    }
}
