//! Provenance at a primary-bank SH-4 call boundary.

use super::{
    Error, Function, Proof, Store, fields, ordinary,
    superh4::{fr, reg},
    verify_observed,
};
use crate::{
    RegisterValue, RegisterValues,
    writes::{self, RequiredWrites},
};
use sh4::{
    FpscrState, FpuPrecision, FpuTransferSize, GeneralRegisterLocation as G, Instruction as I,
    InstructionSemantics, Location as L, Register as R, Sh4Pr0Sz0 as Cpu,
};
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
    fmt,
};
use typed_isa_core::{AccessKind, AccessOccurrence, ControlAction, PathStep};

/// An integer input to a straight-line call setup.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sh4Input {
    /// Register value on entry to the enclosing function.
    Entry(R),
    /// Sign-extended byte from MOV.B @Rm,Rn at this PC.
    Signed8(u32),
    /// Sign-extended halfword from MOV.W @Rm,Rn at this PC.
    Signed16(u32),
    /// Full word from MOV.L @Rm,Rn at this PC.
    Word32(u32),
}

/// A loaded or incoming integer with an optional constant adjustment.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Sh4Integer {
    /// Identity before adjustment.
    pub input: Sh4Input,
    /// Sum of integer additions modulo 2^32, before any conversion.
    pub addend: i32,
}

impl From<Sh4Input> for Sh4Integer {
    fn from(input: Sh4Input) -> Self {
        Self { input, addend: 0 }
    }
}

impl fmt::Display for Sh4Integer {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.input {
            Sh4Input::Entry(r) => write!(f, "entry R{}", r.index()),
            Sh4Input::Signed8(pc) => write!(f, "MOV.B at {pc:#010x}"),
            Sh4Input::Signed16(pc) => write!(f, "MOV.W at {pc:#010x}"),
            Sh4Input::Word32(pc) => write!(f, "MOV.L at {pc:#010x}"),
        }?;
        if self.addend != 0 {
            write!(f, " {:+}", self.addend)?;
        }
        Ok(())
    }
}

/// Data that a single SH-4 call must receive after its delay slot.
#[derive(Debug, Clone, Copy)]
pub struct Sh4CallSetup<'a> {
    /// First instruction, including all claimed loads and stores.
    pub first: u32,
    /// JSR or BSR owner, whose target is checked by the call verifier.
    pub call: u32,
    /// Distinct general registers and their required values at handoff.
    pub arguments: &'a [(R, Sh4Integer)],
    /// Every converted store in the interval. Each key is an entry register and an
    /// aligned byte offset. Each value must pass through LDS to FPUL and
    /// FLOAT to a single lane before being written by FMOV exactly once.
    pub float_fields: &'a [((R, i32), Sh4Integer)],
}

/// A call setup with additional constant field writes in the same interval.
/// At least one argument or field must be specified for each call.
#[derive(Debug, Clone, Copy)]
pub struct Sh4InitializedCall<'a> {
    /// Includes the first instruction, linked call PC and any conversions.
    pub setup: Sh4CallSetup<'a>,
    /// Each key is an entry register and a four-byte aligned offset.
    /// Require one MOV.L or single-lane FMOV of the exact bits at that key.
    /// A key cannot also appear in the converted fields.
    pub constant_fields: &'a [((R, i32), u32)],
}

/// Failure of a claimed setup on the verified call graph.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum SetupError {
    /// A setup requires at least one claim and single-lane processing.
    #[error("SH-4 call setups require PR=SZ=0 and at least one setup")]
    Configuration,
    /// Invalid interval, control flow or unproved source.
    #[error("SH-4 setup at {0:#010x}: {1}")]
    Invalid(u32, &'static str),
    /// An argument has a different origin, or none is proved.
    #[error("SH-4 call at {0:#010x}: R{reg} expected {2}, found {actual}",
        reg = .1.index(), actual = .3.map_or_else(|| "unknown".to_owned(), |value| value.to_string()))]
    Argument(u32, R, Sh4Integer, Option<Sh4Integer>),
    /// Missing, duplicate, unexpected or incorrect field store.
    #[error("SH-4 setup at {0:#010x}: {reason}", reason = field_failure(.1, |v| format!("FLOAT({v})")))]
    Field(u32, writes::Error<(R, i32), Sh4Integer>),
    /// Missing, duplicate or incorrect constant field store.
    #[error("SH-4 setup at {0:#010x}: {reason}", reason = field_failure(.1, |v| format!("{v:#010x}")))]
    Constant(u32, writes::Error<(R, i32), u32>),
}

use SetupError::Invalid;

fn field_failure<V: Copy>(
    error: &writes::Error<(R, i32), V>,
    display: impl Fn(V) -> String,
) -> String {
    use writes::Error::*;
    let field = |(base, offset): (R, i32)| {
        let sign = if offset < 0 { '-' } else { '+' };
        format!("entry R{}{sign}{:#x}", base.index(), offset.unsigned_abs())
    };
    match *error {
        Duplicate(key) => format!("duplicate field {}", field(key)),
        Unexpected(key) => format!("unexpected write to {}", field(key)),
        Repeated(key) => format!("repeated write to {}", field(key)),
        Missing(key) => format!("missing write to {}", field(key)),
        Value(key, want, got) => {
            format!(
                "{} expected {}, found {}",
                field(key),
                display(want),
                display(got)
            )
        }
    }
}

/// Check [super::verify_sh4_with_literals] and the declared call setups
/// in the same proof. Require PR=SZ=0. Each interval is straight-line
/// from its first instruction through the call slot with no side entry.
/// A register copy preserves an origin. An unproved write discards it.
///
/// The caller establishes the addresses and validity of loaded data, the
/// disjointness of objects, stack and code, and ordinary completion.
/// This checks the conversion instruction, not the rounded float value.
///
#[doc = concat!("```rust\n", include_str!("../../examples/checked_sh4_setup.rs"), "\n```")]
pub fn verify_sh4_call_setups(
    functions: &[Function<'_, I, L>],
    fpscr: FpscrState,
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    setups: &[Sh4CallSetup<'_>],
    allow: impl Fn(Store<'_, L>) -> bool,
) -> Result<Proof, Error<sh4::SemanticError, L>> {
    let claims: Vec<_> = setups
        .iter()
        .map(|&setup| Sh4InitializedCall {
            setup,
            constant_fields: &[],
        })
        .collect();
    verify_sh4_initialized_calls(functions, fpscr, alignment, literals, &claims, allow)
}

/// Check [verify_sh4_call_setups] plus exact constant words written before
/// handoff. Start the interval before all required stores. The same store
/// policy and primary-bank PR=SZ=0 assumptions apply. Values established
/// before this interval must survive all calls and incoming paths.
///
/// Constants are raw bits, including the single-precision values from FLDI0
/// and FLDI1. The caller establishes object alignment and physical disjointness.
///
#[doc = concat!("```rust\n", include_str!("../../examples/checked_sh4_initializers.rs"), "\n```")]
pub fn verify_sh4_initialized_calls(
    functions: &[Function<'_, I, L>],
    fpscr: FpscrState,
    alignment: u32,
    literals: &[(u32, [u8; 4])],
    setups: &[Sh4InitializedCall<'_>],
    allow: impl Fn(Store<'_, L>) -> bool,
) -> Result<Proof, Error<sh4::SemanticError, L>> {
    if fpscr != FpscrState::new(FpuPrecision::Single, FpuTransferSize::Single) || setups.is_empty()
    {
        return Err(SetupError::Configuration.into());
    }
    for (i, claim) in setups.iter().enumerate() {
        claim.setup.validate(&setups[..i], claim.constant_fields)?;
    }
    let observations = RefCell::new(Observations::default());
    let proof = verify_observed::<Cpu>(
        functions,
        alignment,
        literals,
        None,
        |s| ordinary(allow(s)),
        |entry, code, step, before| {
            observations
                .borrow_mut()
                .record(setups, entry, code, step, before);
        },
    )?;
    let facts = observations.into_inner();
    for claim in setups {
        claim
            .setup
            .check(&facts, &proof.graph, claim.constant_fields)?;
    }
    Ok(proof.graph)
}

#[derive(Default)]
struct Observations {
    nodes: BTreeMap<u32, Node>,
    // Function entries and any arrivals from a non-adjacent predecessor.
    entries: BTreeSet<u32>,
}

struct Node {
    function: u32,
    op: I,
    facts: InstructionSemantics,
    before: RegisterValues<L>,
    owner: Option<u32>,
}

impl Observations {
    fn record(
        &mut self,
        setups: &[Sh4InitializedCall<'_>],
        entry: u32,
        code: &[(u32, I)],
        step: &PathStep<'_, Cpu>,
        before: &RegisterValues<L>,
    ) {
        let pc = step.point.location;
        self.entries.insert(entry);
        for &index in step.successors {
            let next = code[index].0;
            if pc.checked_add(2) != Some(next) {
                self.entries.insert(next);
            }
        }
        if setups
            .iter()
            .any(|s| (s.setup.first..=s.setup.call + 2).contains(&pc))
        {
            // The last visit includes any weakening at joins. No observation
            // is fed into the fixed point or used to prune successors.
            self.nodes.insert(
                pc,
                Node {
                    function: entry,
                    op: *step.instruction,
                    facts: step.semantics.clone(),
                    before: before.clone(),
                    owner: step.slot_owner.map(|i| code[i].0),
                },
            );
        }
    }
}

impl Sh4CallSetup<'_> {
    fn validate(
        &self,
        prior: &[Sh4InitializedCall<'_>],
        constants: &[((R, i32), u32)],
    ) -> Result<(), SetupError> {
        if self.first > self.call
            || !self.first.is_multiple_of(2)
            || !self.call.is_multiple_of(2)
            || self.call.checked_add(2).is_none()
            || prior
                .iter()
                .any(|p| self.first <= p.setup.call + 2 && p.setup.first <= self.call + 2)
            || (self.arguments.is_empty() && self.float_fields.is_empty() && constants.is_empty())
            || self.arguments.iter().enumerate().any(|(i, (r, _))| {
                *r == R::R15 || self.arguments[..i].iter().any(|(prev, _)| prev == r)
            })
            || self
                .float_fields
                .iter()
                .any(|((base, d), _)| *base == R::R15 || d % 4 != 0)
            || constants.iter().any(|(key, _)| {
                key.0 == R::R15
                    || key.1 % 4 != 0
                    || self.float_fields.iter().any(|(dest, _)| dest == key)
            })
        {
            return Err(Invalid(self.call, "invalid call setup declaration"));
        }
        Ok(())
    }

    fn check(
        &self,
        facts: &Observations,
        proof: &Proof,
        required: &[((R, i32), u32)],
    ) -> Result<(), SetupError> {
        let slot = self.call + 2;
        let mut outputs =
            RequiredWrites::new(self.float_fields).map_err(|e| SetupError::Field(self.first, e))?;
        let mut constants =
            RequiredWrites::new(required).map_err(|e| SetupError::Constant(self.first, e))?;
        let mut tags = Tags::default();
        for pc in (self.first..=slot).step_by(2) {
            let node = facts
                .nodes
                .get(&pc)
                .ok_or(Invalid(pc, "missing setup instruction"))?;
            if pc == self.first {
                tags.seed(&node.before);
            } else if facts.entries.contains(&pc) {
                return Err(Invalid(pc, "side entry into call setup"));
            }
            if node.owner != (pc == slot).then_some(self.call) {
                return Err(Invalid(pc, "unexpected delay slot"));
            }
            if pc == self.call {
                if !proof
                    .calls(node.function)
                    .is_some_and(|calls| calls.iter().any(|c| c.site == pc))
                {
                    return Err(Invalid(pc, "expected a checked call"));
                }
            } else if !matches!(node.facts.control_flow.action, ControlAction::Continue) {
                return Err(Invalid(pc, "control transfer in call setup"));
            }
            tags.apply(pc, node, &mut outputs, &mut constants)?;
        }
        constants
            .complete()
            .map_err(|e| SetupError::Constant(self.call, e))?;
        outputs
            .complete()
            .map_err(|e| SetupError::Field(self.call, e))?;
        for &(r, want) in self.arguments {
            let actual = tags.get(reg(r));
            if actual != Some(want) {
                return Err(SetupError::Argument(self.call, r, want, actual));
            }
        }
        Ok(())
    }
}

// A GPR or FPUL tag denotes integer bits. A float lane tag denotes
// FLOAT applied to the tagged integer. No other route creates a lane tag.
#[derive(Default)]
struct Tags(Vec<(L, Sh4Integer)>);

impl Tags {
    fn seed(&mut self, values: &RegisterValues<L>) {
        for &(loc, value) in &values.entries {
            if let (
                L::General(G::Primary(r)),
                RegisterValue::EntryOffset {
                    base: L::General(G::Primary(base)),
                    offset,
                },
            ) = (loc, value)
                && r != R::R15
                && base != R::R15
            {
                self.0.push((
                    loc,
                    Sh4Integer {
                        input: Sh4Input::Entry(base),
                        addend: offset,
                    },
                ));
            }
        }
    }

    fn get(&self, loc: L) -> Option<Sh4Integer> {
        self.0.iter().find_map(|&(l, v)| (l == loc).then_some(v))
    }

    fn assignment(&self, pc: u32, node: &Node) -> Option<(L, Sh4Integer)> {
        let add = |src, delta| {
            let mut v = self.get(reg(src))?;
            v.addend = v.addend.wrapping_add(delta);
            Some(v)
        };
        let constant = |r| node.before.get(&reg(r)).constant().map(|n| n as i32);
        Some(match node.op {
            I::MovBLoad { rn, .. } => (reg(rn), Sh4Input::Signed8(pc).into()),
            I::MovWLoad { rn, .. } => (reg(rn), Sh4Input::Signed16(pc).into()),
            I::MovLLoad { rn, .. } => (reg(rn), Sh4Input::Word32(pc).into()),
            I::MovReg { rm, rn } => (reg(rn), self.get(reg(rm))?),
            I::AddImm { rn, imm } => (reg(rn), add(rn, i32::from(imm))?),
            I::Add { rm, rn } => (
                reg(rn),
                constant(rn)
                    .and_then(|n| add(rm, n))
                    .or_else(|| add(rn, constant(rm)?))?,
            ),
            I::LdsFpul { rm } => (L::Fpul, self.get(reg(rm))?),
            I::Float { frn } => (fr(frn), self.get(L::Fpul)?),
            I::Fmov { frm, frn } => (fr(frn), self.get(fr(frm))?),
            _ => return None,
        })
    }

    fn apply(
        &mut self,
        pc: u32,
        node: &Node,
        outputs: &mut RequiredWrites<'_, (R, i32), Sh4Integer>,
        constants: &mut RequiredWrites<'_, (R, i32), u32>,
    ) -> Result<(), SetupError> {
        for access in &node.facts.location_accesses {
            let (AccessKind::Write, L::Memory(m)) = (access.kind, access.location) else {
                continue;
            };
            let err = Invalid(
                pc,
                "expected an unconditional word store to an entry-relative field",
            );
            if m.byte_len != 4 || access.occurrence != AccessOccurrence::Always {
                return Err(err);
            }
            let terms = crate::superh::sh4(m, G::Primary(R::R0)).ok_or(err.clone())?;
            let Some(RegisterValue::EntryOffset {
                base: L::General(G::Primary(base)),
                offset,
            }) = fields::address(terms, &node.before)
            else {
                return Err(err);
            };
            let key = (base, offset);
            if constants.contains(key) {
                let source = match node.op {
                    I::MovLStore { rm, .. }
                    | I::MovLDispStore { rm, .. }
                    | I::MovLR0StoreIndexed { rm, .. } => reg(rm),
                    I::FmovStore { frm, .. } | I::FmovStoreIndexed { frm, .. } => fr(frm),
                    _ => return Err(err),
                };
                let value = node
                    .before
                    .get(&source)
                    .constant()
                    .ok_or(Invalid(pc, "unproved constant field source"))?;
                constants
                    .record(key, value)
                    .map_err(|e| SetupError::Constant(pc, e))?;
                continue;
            }
            let (I::FmovStore { frm, .. } | I::FmovStoreIndexed { frm, .. }) = node.op else {
                return Err(err);
            };
            let value = self
                .get(fr(frm))
                .ok_or(Invalid(pc, "unproved floating-point source"))?;
            outputs
                .record(key, value)
                .map_err(|e| SetupError::Field(pc, e))?;
        }
        // Read operands before invalidating any overlapping writes.
        let assignment = self.assignment(pc, node);
        self.0.retain(|(l, _)| !node.facts.may_write::<Cpu>(l));
        if let Some((loc, value)) = assignment {
            if !node.facts.location_accesses.iter().any(|a| {
                a.kind == AccessKind::Write
                    && a.occurrence == AccessOccurrence::Always
                    && a.location == loc
            }) {
                return Err(Invalid(pc, "missing required register definition"));
            }
            self.0.push((loc, value));
        }
        Ok(())
    }
}
