//! Forward register analysis over a caller-declared typed inventory.
//! Only synchronous, normally completing execution is covered. Supply an
//! independent entry with no pending results. The optional `calls` and
//! `frames` policies can recover values from declared private stack saves.
//!
//! Use [RegisterAnalysis] for reaching writes, [verify_value_paths] to
//! enforce a condition along paths, [alignment] for effective addresses,
//! [bounds] for object layout and [memory::Policy] for permitted reads
//! and writes at reachable instructions. CPU features are additive.
//! Select `arm7tdmi` with defaults disabled for ARM and Thumb on ARM7TDMI.
//! For `allegrex`, `m68000`, `psx-r3000a`, `sh2`, `sh4`, `sm83` and `z80`,
//! append `-core` to keep the profile analyses without their optional
//! routine policies. For example, `sh2-core` includes call and frame checks.
//! Add `field-routines` for word updates and SuperH route declarations.
//! The optional profiles are `huc6280`, `i386`, `powerpc-gekko-750cl`,
//! `r5900`, `tlcs900h`, `v30mz`, `v810` and `vr4300`.
#![cfg_attr(
    feature = "psx-r3000a-core",
    doc = "\nSee [pending_load] for a load across a PSX branch slot."
)]
#![cfg_attr(
    feature = "sm83",
    doc = "\nFor SM83 buffers see [calls::sm83::Proof::verify_word_packing]."
)]
#![cfg_attr(
    all(
        feature = "field-routines",
        any(feature = "sh2-core", feature = "sh4-core")
    ),
    doc = "\nFor SuperH decisions see [calls::Function::with_field_routes] and [calls::Function::with_comparison_routes]."
)]
#![cfg_attr(
    feature = "sh2",
    doc = "\nFor local SH-2 fragments see [dispatch::Sh2LongwordChoice] and [writes::Sh2WordStore]."
)]
#![deny(missing_docs)]
pub mod alignment;
pub mod bounds;
mod choices;
pub use choices::MAX_ALTERNATIVES;
use choices::Tracked;
#[cfg(any(
    feature = "allegrex-core",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core"
))]
pub mod calls;
#[cfg(all(
    any(feature = "sm83-core", feature = "vr4300", feature = "r5900"),
    not(any(
        feature = "allegrex-core",
        feature = "psx-r3000a-core",
        feature = "sh2-core",
        feature = "sh4-core"
    ))
))]
/// Profile-specific call and return checks.
pub mod calls {
    #[cfg(any(feature = "vr4300", feature = "r5900"))]
    mod dependencies;
    mod installation;
    #[cfg(feature = "sm83-core")]
    pub mod sm83;
    #[cfg(any(feature = "vr4300", feature = "r5900"))]
    pub mod wide;
}
#[cfg(any(
    feature = "m68000",
    feature = "psx-r3000a",
    feature = "sh2",
    feature = "sh4",
    feature = "z80"
))]
pub mod dispatch;
#[cfg(any(
    feature = "arm7tdmi",
    feature = "m68000-core",
    feature = "w65c816",
    feature = "z80-core"
))]
pub mod frames;
#[cfg(any(
    feature = "powerpc-gekko-750cl",
    feature = "vr4300",
    feature = "r5900",
    feature = "i386",
    feature = "v30",
    feature = "v810",
    feature = "tlcs900h",
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "w65c816",
    feature = "z80-core",
    feature = "sm83-core",
    feature = "m68000-core"
))]
pub mod guarded;
pub mod memory;
mod paths;
mod profiles;
#[cfg(kani)]
mod proofs;
/// Optional instruction-sequence contracts built on public analysis results.
#[cfg(feature = "sm83")]
pub mod routines {
    pub mod sm83;
}
#[cfg(any(feature = "sh2-core", feature = "sh4-core"))]
mod superh;
mod values;
pub mod writes;
pub use paths::{PendingRead, ReadyError, ReadyPathError, verify_ready_paths};
#[cfg(feature = "psx-r3000a-core")]
pub use profiles::pending_load;
pub use values::{
    ByteSpan, KnownBits, RegisterValue, RegisterValues, ValuePathError, verify_value_paths,
    verify_value_paths_with_inputs, verify_value_paths_with_policy,
};

use std::{
    collections::{BTreeMap, BTreeSet, VecDeque},
    hash::Hash,
    sync::Arc,
};
use typed_isa_core::{
    AccessKind, AccessOccurrence, FlowError, FlowGraph, LocatedPoint, ProfileSemantics,
    StaticSemantics, StorageRelation,
};

/// Consumer rules for a supported register domain. All other effects come
/// from the underlying profile. Unsupported constant expressions yield None.
pub trait RegisterProfile: StaticSemantics {
    /// Retain the original instructions when a graph query needs details
    /// that are absent from storage facts, such as a literal's low bits.
    const RETAIN_INSTRUCTIONS: bool = false;

    /// Highest logical byte usable for instructions, immutable words
    /// and direct exits in a prepared image. Some architectures share
    /// the same Rust address type but have different bus widths.
    const MAX_IMAGE_BYTE: u32 = u32::MAX;

    /// Check placement and lend the exact instruction bytes to an analysis.
    ///
    /// Match [typed_isa_core::TypedIsa::encode_one], calling `inspect` once
    /// on success and never on error. The default supports profiles with
    /// only an owned encoder. Profiles that implement
    /// [typed_isa_core::InlineEncode] can delegate to its `with_encoded`.
    fn with_instruction_bytes<R>(
        instruction: &Self::Instruction,
        at: &Self::CodeLocation,
        inspect: impl FnOnce(&[u8]) -> R,
    ) -> Result<R, Self::EncodeError> {
        let bytes = Self::encode_one(instruction, at)?;
        Ok(inspect(bytes.as_slice()))
    }

    /// Whether this location is a supported integer register or flag.
    fn tracks(location: &Self::Location) -> bool;
    /// Fixed architectural value on entry, such as the MIPS zero register.
    fn initial(_location: &Self::Location) -> Option<u32> {
        None
    }
    /// Whether an executed slot can use its ordinary static facts here.
    fn slot(_ins: &Self::Instruction, _point: &Self::AnalysisPoint) -> bool {
        false
    }
    /// A register whose new value is not visible to the following instruction.
    fn delayed(_ins: &Self::Instruction) -> Option<Self::Location> {
        None
    }
    /// Whether this instruction pair forwards the producer's delayed
    /// result directly to the consumer. Every access to that location in
    /// the consumer must be safe, including address calculation.
    fn forwards(_producer: &Self::Instruction, _consumer: &Self::Instruction) -> bool {
        false
    }
    /// Fold an exact, unconditional write using only known register inputs.
    fn constant(
        ins: &Self::Instruction,
        at: &Self::AnalysisPoint,
        location: &Self::Location,
        read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<u32>;
    /// Optional upper bound on the bits of an exact unconditional result.
    /// Every bit outside the returned mask must be zero for all remaining
    /// unknown inputs. Used by [RegisterAnalysis] for nonconstant results.
    fn result_mask(
        _ins: &Self::Instruction,
        _at: &Self::AnalysisPoint,
        _location: &Self::Location,
        _read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<u32> {
        None
    }
    /// Fold a single unconditional write to a known overlapping view.
    /// Return a value only when every bit of `location` is established,
    /// including any bits retained from before the write. Earlier
    /// definitions remain possible. Unknown aliases never reach this hook.
    fn overlapping_constant(
        _ins: &Self::Instruction,
        _at: &Self::AnalysisPoint,
        _location: &Self::Location,
        _written: &Self::Location,
        _read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<u32> {
        None
    }
    /// Fold multiple unconditional writes to overlapping views of one
    /// location. The profile must account for every bit using the state
    /// before the instruction, e.g. for an exchange of two halves. No
    /// conditional, exact or unresolved alias participates in this case.
    fn combined_constant(
        _ins: &Self::Instruction,
        _at: &Self::AnalysisPoint,
        _location: &Self::Location,
        _read: impl Fn(&Self::Location) -> Option<u32>,
    ) -> Option<u32> {
        None
    }
    /// A direct load from an explicitly supplied immutable literal pool.
    /// The byte order and any extension are specific to the profile. Return
    /// None for an unsupported load or an absent word.
    fn literal(
        _ins: &Self::Instruction,
        _at: &Self::AnalysisPoint,
        _facts: &ProfileSemantics<Self>,
        _pool: &BTreeMap<u32, [u8; 4]>,
    ) -> Option<(Self::Location, u32)> {
        None
    }
    /// Whether this location can name a 32-bit base at routine entry.
    fn entry_base(_location: &Self::Location) -> bool {
        false
    }
    /// Whether a caller can bind this exact constant at this entry point.
    /// Narrow address registers can admit constants without becoming
    /// symbolic 32-bit bases.
    fn accepts_input(_entry: &Self::AnalysisPoint, location: &Self::Location, _value: u32) -> bool {
        Self::entry_base(location)
    }
    /// Refine an exact, unconditional write for [verify_value_paths].
    /// The default retains only constants in the profile's own width.
    fn value(
        ins: &Self::Instruction,
        at: &Self::AnalysisPoint,
        location: &Self::Location,
        read: impl Fn(&Self::Location) -> RegisterValue<Self::Location>,
    ) -> RegisterValue<Self::Location> {
        Self::constant(ins, at, location, |l| read(l).constant()).into()
    }
}

fn invalid_register<S: RegisterProfile>(locations: &[S::Location]) -> Option<usize> {
    locations
        .iter()
        .enumerate()
        .position(|(i, l)| !S::tracks(l) || locations[..i].contains(l))
}

#[derive(Default)]
struct Writes {
    exact: bool,
    possible: bool,
    overlap: Option<Overlap>,
}

#[derive(Clone, Copy)]
enum Overlap {
    One(usize),
    Several,
}

impl Overlap {
    fn constant<S: RegisterProfile>(
        self,
        ins: &S::Instruction,
        point: &S::AnalysisPoint,
        location: &S::Location,
        facts: &ProfileSemantics<S>,
        read: impl Fn(&S::Location) -> Option<u32>,
    ) -> Option<u32> {
        match self {
            Self::One(k) => S::overlapping_constant(
                ins,
                point,
                location,
                &facts.location_accesses[k].location,
                read,
            ),
            Self::Several => S::combined_constant(ins, point, location, read),
        }
    }
}

// Transfer a possibly written location from one incoming assignment.
// The caller keeps disjoint locations unchanged and owns conditional execution.
#[cfg(any(
    feature = "powerpc-gekko-750cl",
    feature = "vr4300",
    feature = "r5900",
    feature = "i386",
    feature = "v810",
    feature = "tlcs900h",
    feature = "allegrex-core",
    feature = "arm7tdmi",
    feature = "psx-r3000a-core",
    feature = "sh2-core",
    feature = "sh4-core",
    feature = "huc6280",
    feature = "rp2a03",
    feature = "w65c816",
    feature = "z80-core",
    feature = "sm83-core",
    feature = "m68000-core",
    feature = "v30"
))]
fn written_constant<S: RegisterProfile>(
    ins: &S::Instruction,
    point: &S::AnalysisPoint,
    facts: &ProfileSemantics<S>,
    location: &S::Location,
    read: impl Fn(&S::Location) -> Option<u32>,
) -> Option<u32> {
    let changes = writes::<S>(facts, location);
    if let Some(overlap) = changes.overlap {
        overlap.constant::<S>(ins, point, location, facts, read)
    } else if changes.exact && !changes.possible {
        S::constant(ins, point, location, read)
    } else {
        None
    }
}

fn writes<S: RegisterProfile>(facts: &ProfileSemantics<S>, l: &S::Location) -> Writes {
    let mut result = Writes::default();
    for (i, access) in facts.location_accesses.iter().enumerate() {
        if access.kind != AccessKind::Write {
            continue;
        }
        match S::storage_relation(&access.location, l) {
            StorageRelation::Disjoint => (),
            StorageRelation::Same if access.occurrence == AccessOccurrence::Always => {
                result.exact = true;
                result.overlap = None;
            }
            StorageRelation::Overlapping if access.occurrence == AccessOccurrence::Always => {
                result.overlap = match result.overlap {
                    Some(_) => Some(Overlap::Several),
                    None if !result.possible && !result.exact => Some(Overlap::One(i)),
                    None => None, // A conflicting write already invalidated this view.
                };
                result.possible = true;
            }
            _ => {
                result.possible = true;
                result.overlap = None;
            }
        }
    }
    result
}

/// Possible origin of a register value, indexed in graph discovery order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Definition {
    /// Value on entry to the inventory.
    Entry,
    /// Register written by this instruction.
    Write(usize),
}

/// Possible definitions and the one value common to every incoming path,
/// when known. A partial or conditional write retains earlier definitions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Value {
    /// Origins that can contribute bits to the register.
    pub definitions: BTreeSet<Definition>,
    /// None when unknown or conflicting.
    pub constant: Option<u32>,
}

impl Value {
    fn join(&mut self, other: &Self) -> bool {
        let old = self.definitions.len();
        self.definitions.extend(other.definitions.iter().copied());
        let changed = self.constant.is_some() && self.constant != other.constant;
        if changed {
            self.constant = None
        }
        changed || old != self.definitions.len()
    }
}

/// Validation failure. Invalid input locations use original inventory indices.
#[derive(Debug, thiserror::Error)]
pub enum AnalysisError<E: std::error::Error + 'static> {
    /// Control flow cannot be composed.
    #[error(transparent)]
    Flow(#[from] FlowError<E>),
    /// A reachable input does not encode at its given address.
    #[error("invalid encoding at input {0}")]
    Encoding(usize),
    /// Unaligned, duplicate, or code-overlapping literal pool word.
    #[error("invalid literal at {0:#x}")]
    Literal(u32),
    /// Duplicate or unsupported register query.
    #[error("invalid register at query index {0}")]
    Register(usize),
    /// The input is repeated, untracked, or not a bindable entry register.
    #[error("invalid entry constant at input index {0}")]
    Input(usize),
    /// The next instruction writes a still-pending register without an
    /// established bypass. Write cancellation is outside this policy.
    #[error("write to pending register at input {0}")]
    PendingWrite(usize),
}

// A write replaces one cell. Unchanged cells, including their reaching
// definitions, can be shared by all snapshots along a path.
type Snapshot = Vec<Arc<Tracked>>;

// Like any dataflow join, merge must be idempotent.
fn join_cell<T: Clone>(
    dest: &mut Arc<T>,
    source: &Arc<T>,
    merge: impl FnOnce(&mut T, &T) -> bool,
) -> bool {
    // A self-join adds no facts. Detach any other shared destination
    // before updating it so predecessors still describe their own exits.
    !Arc::ptr_eq(dest, source) && merge(Arc::make_mut(dest), source)
}

// The next instruction reads visible. Its writes are applied to settled,
// which includes the previous load, even if only one incoming edge had one.
#[derive(Debug, Clone)]
struct State {
    visible: Snapshot,
    settled: Snapshot,
}
impl State {
    fn join(&mut self, other: &Self) -> bool {
        let mut changed = false;
        for (a, b) in self
            .visible
            .iter_mut()
            .chain(&mut self.settled)
            .zip(other.visible.iter().chain(&other.settled))
        {
            changed |= join_cell(a, b, Tracked::join);
        }
        changed
    }
}

/// Facts indexed by discovery order. Use [FlowGraph::input_index] to
/// map back to the caller's inventory, which may include unreachable code.
#[derive(Debug)]
pub struct RegisterAnalysis<S: RegisterProfile> {
    graph: FlowGraph<S>,
    // Local immutable inputs, independent of propagated register states.
    literals: BTreeMap<usize, (S::Location, u32)>,
    instructions: Vec<S::Instruction>,
    locations: Vec<S::Location>,
    // Keep the independent entry separate from arrivals on backedges.
    entry: Vec<Option<u32>>,
    before: Vec<Snapshot>,
    after: Vec<Snapshot>,
    delayed: Vec<Option<S::Location>>,
    pending_reads: Vec<PendingRead<S::Location>>,
}

impl<S: RegisterProfile<CodeLocation = u32>> RegisterAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = u32>,
{
    /// Like [Self::analyze], with aligned, immutable words in image byte order.
    /// The caller must establish the mapping and immutability, including across
    /// aliases. The whole supplied code inventory is checked for encodability,
    /// address wrap and overlap with the pool, including unreachable inputs.
    /// Only loads recognized by [RegisterProfile::literal] can use the words.
    pub fn analyze_with_literals(
        code: &[(u32, S::Instruction)],
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        literals: &[(u32, [u8; 4])],
    ) -> Result<Self, AnalysisError<S::SemanticError>> {
        Self::analyze_with_inputs_and_literals(code, entry, locations, &[], literals)
    }

    /// Combine the entry values of [Self::analyze_with_inputs] and the
    /// immutable image words of [Self::analyze_with_literals] in one graph.
    /// Both sets of requirements apply. In particular, the caller must
    /// establish that no write can change a supplied word through an alias.
    pub fn analyze_with_inputs_and_literals(
        code: &[(u32, S::Instruction)],
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
        literals: &[(u32, [u8; 4])],
    ) -> Result<Self, AnalysisError<S::SemanticError>> {
        let pool = memory::validate_image::<S>(code, literals, |_, _| {})?;
        Self::analyze_with_pool(code, entry, locations, inputs, &pool)
    }
}

impl<S: RegisterProfile> RegisterAnalysis<S>
where
    S::AnalysisPoint: LocatedPoint<CodeLocation = S::CodeLocation>,
    S::CodeLocation: Hash,
{
    /// Compute reaching definitions and constants for selected locations.
    /// Include source registers needed for folding. Untracked operands are
    /// unknown. Control conditions are never pruned using constants.
    pub fn analyze(
        code: &[(S::CodeLocation, S::Instruction)],
        entry: S::AnalysisPoint,
        locations: &[S::Location],
    ) -> Result<Self, AnalysisError<S::SemanticError>> {
        Self::analyze_with_inputs(code, entry, locations, &[])
    }

    /// As [Self::analyze], with known values at the independent entry.
    /// Each input must be tracked, distinct and admitted by
    /// [RegisterProfile::accepts_input].
    /// Values have [Definition::Entry] origins and join with incoming
    /// backedges. The caller establishes the inputs for this analysis only.
    pub fn analyze_with_inputs(
        code: &[(S::CodeLocation, S::Instruction)],
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
    ) -> Result<Self, AnalysisError<S::SemanticError>> {
        Self::analyze_with_pool(code, entry, locations, inputs, &BTreeMap::new())
    }

    fn analyze_with_pool(
        code: &[(S::CodeLocation, S::Instruction)],
        entry: S::AnalysisPoint,
        locations: &[S::Location],
        inputs: &[(S::Location, u32)],
        pool: &BTreeMap<u32, [u8; 4]>,
    ) -> Result<Self, AnalysisError<S::SemanticError>> {
        if let Some(i) = invalid_register::<S>(locations) {
            return Err(AnalysisError::Register(i));
        }
        let initial =
            values::entry_values::<S>(&entry, locations, inputs).map_err(AnalysisError::Input)?;
        let graph = FlowGraph::<S>::propagate_with_slots(code, entry, S::slot).map_err(
            |error| match error.unencodable_input::<S>(code) {
                Some(index) => AnalysisError::Encoding(index),
                None => AnalysisError::Flow(error),
            },
        )?;
        let items = graph.facts().instructions();
        let ins = |i| &code[graph.input_index(i).unwrap()].1;
        let mut delayed = Vec::with_capacity(items.len());
        let mut instructions = Vec::with_capacity(if S::RETAIN_INSTRUCTIONS {
            items.len()
        } else {
            0
        });
        for (i, item) in items.iter().enumerate() {
            S::with_instruction_bytes(ins(i), &item.point.code_location(), |_| ())
                .and_then(|_| S::form(ins(i)))
                .map_err(|_| AnalysisError::Encoding(graph.input_index(i).unwrap()))?;
            delayed.push(S::delayed(ins(i)));
            if S::RETAIN_INSTRUCTIONS {
                instructions.push(ins(i).clone());
            }
        }
        let mut forwarded = vec![false; items.len()];
        let mut pending_reads = Vec::new();
        for (i, item) in items.iter().enumerate() {
            for &pred in graph.predecessors(i).unwrap() {
                let Some(l) = &delayed[pred] else { continue };
                let bypass = paths::forwards::<S>(l, delayed[i].as_ref(), ins(pred), ins(i));
                if item.semantics.may_write::<S>(l) {
                    if !bypass {
                        return Err(AnalysisError::PendingWrite(graph.input_index(i).unwrap()));
                    }
                    forwarded[i] = true;
                }
                if !bypass && item.semantics.may_read::<S>(l) {
                    pending_reads.push(PendingRead {
                        producer: graph.input_index(pred).unwrap(),
                        input: graph.input_index(i).unwrap(),
                        location: l.clone(),
                    });
                }
            }
        }
        let seed: Snapshot = initial
            .entries
            .into_iter()
            .map(|(_, value)| {
                Arc::new(Tracked::new(Value {
                    definitions: BTreeSet::from([Definition::Entry]),
                    constant: value.constant(),
                }))
            })
            .collect();
        let entry = seed.iter().map(|t| t.value.constant).collect();
        let literals: BTreeMap<_, _> = items
            .iter()
            .enumerate()
            .filter_map(|(i, item)| {
                S::literal(ins(i), &item.point, &item.semantics, pool).map(|fact| (i, fact))
            })
            .collect();
        let mut incoming = vec![None; items.len()];
        incoming[0] = Some(State {
            visible: seed.clone(),
            settled: seed,
        });
        let mut after = vec![Vec::new(); items.len()];
        let mut work = VecDeque::from([0]);
        let mut queued = vec![false; items.len()];
        while let Some(i) = work.pop_front() {
            queued[i] = false;
            let item = &items[i];
            let state = incoming[i].as_ref().unwrap();
            let source = |j: usize| {
                if forwarded[i] && delayed[i].as_ref() == Some(&locations[j]) {
                    &state.settled[j]
                } else {
                    &state.visible[j]
                }
            };
            let read = |l: &S::Location| {
                let j = locations.iter().position(|r| r == l)?;
                source(j).value.constant
            };
            let mut out = State {
                visible: state.settled.clone(),
                settled: state.settled.clone(),
            };
            let literal = literals.get(&i);
            for (j, l) in locations.iter().enumerate() {
                let Writes {
                    exact,
                    possible,
                    overlap,
                } = writes::<S>(&item.semantics, l);
                if !possible && !exact {
                    continue;
                }
                let mut value = Value {
                    definitions: BTreeSet::from([Definition::Write(i)]),
                    constant: None,
                };
                if !exact {
                    value
                        .definitions
                        .extend(state.settled[j].value.definitions.iter().copied());
                }
                if let Some(overlap) = overlap {
                    value.constant =
                        overlap.constant::<S>(ins(i), &item.point, l, &item.semantics, read);
                } else if exact && !possible {
                    value.constant = literal
                        .filter(|(dest, _)| dest == l)
                        .map(|(_, value)| *value)
                        .or_else(|| S::constant(ins(i), &item.point, l, read));
                }
                let mut value = Tracked::new(value);
                if overlap.is_some() || (exact && !possible) {
                    value.refine(
                        locations,
                        |k| source(k).numbers(),
                        |input| {
                            if let Some(parts) = overlap {
                                let n = parts.constant::<S>(
                                    ins(i),
                                    &item.point,
                                    l,
                                    &item.semantics,
                                    input,
                                );
                                return (n.into(), None);
                            }
                            let result = S::value(ins(i), &item.point, l, |r| input(r).into());
                            let mask = if result.constant().is_none() {
                                S::result_mask(ins(i), &item.point, l, input)
                            } else {
                                None
                            };
                            (result, mask)
                        },
                    );
                }
                let value = Arc::new(value);
                if delayed[i].as_ref() != Some(l) {
                    out.visible[j] = Arc::clone(&value);
                } else if forwarded[i] {
                    // An ordinary use in the second delay cannot rely on
                    // either the pre-pair or the partial value. Never make
                    // the final merge visible early.
                    join_cell(&mut out.visible[j], &state.visible[j], Tracked::join);
                }
                out.settled[j] = value;
            }
            for &next in graph.successors(i).unwrap() {
                let changed = match &mut incoming[next] {
                    None => {
                        incoming[next] = Some(out.clone());
                        true
                    }
                    Some(other) => other.join(&out),
                };
                if changed && !queued[next] {
                    queued[next] = true;
                    work.push_back(next)
                }
            }
            after[i] = out.visible;
        }
        // Only the merge input sees the pending definition. On arrivals
        // with no pending write to this register both views already agree.
        for (i, state) in incoming.iter_mut().enumerate() {
            if forwarded[i]
                && let Some(j) = locations
                    .iter()
                    .position(|l| Some(l) == delayed[i].as_ref())
            {
                let state = state.as_mut().expect("reachable node");
                state.visible[j] = Arc::clone(&state.settled[j]);
            }
        }
        Ok(Self {
            graph,
            literals,
            instructions,
            locations: locations.to_vec(),
            entry,
            before: incoming
                .into_iter()
                .map(|s| s.expect("reachable node").visible)
                .collect(),
            after,
            delayed,
            pending_reads,
        })
    }

    /// Reachability and control successors, including composed slots.
    pub fn graph(&self) -> &FlowGraph<S> {
        &self.graph
    }

    /// An immutable literal load recognized from the supplied pool at
    /// this graph index. This local fact is independent of propagation.
    pub fn literal_write(&self, index: usize) -> Option<(&S::Location, u32)> {
        self.literals.get(&index).map(|(l, v)| (l, *v))
    }

    /// Constant at the independent entry, before joining any backedges.
    /// Includes architectural constants. An unknown or untracked location
    /// returns `None`. Use [Self::before] for facts on every arrival.
    pub fn entry_constant(&self, location: &S::Location) -> Option<u32> {
        let j = self.locations.iter().position(|l| l == location)?;
        self.entry[j]
    }

    /// Original instruction in graph order, when the profile opts into
    /// [RegisterProfile::RETAIN_INSTRUCTIONS] and the index is valid.
    pub fn retained_instruction(&self, index: usize) -> Option<&S::Instruction> {
        self.instructions.get(index)
    }

    /// Value visible to this instruction, including a forwarded merge
    /// input, before its writes.
    pub fn before(&self, index: usize, location: &S::Location) -> Option<&Value> {
        let j = self.locations.iter().position(|l| l == location)?;
        Some(&self.before.get(index)?.get(j)?.value)
    }

    /// Value visible on departure from this instruction, before joining
    /// other paths at its successor. A newly delayed result is still pending.
    /// A call reports only architectural effects, never a callee's output.
    pub fn after(&self, index: usize, location: &S::Location) -> Option<&Value> {
        let j = self.locations.iter().position(|l| l == location)?;
        Some(&self.after.get(index)?.get(j)?.value)
    }

    /// Sorted, nonempty set covering every value visible before this instruction.
    /// Distinct locations may be correlated. None means no finite proof within
    /// [MAX_ALTERNATIVES], an untracked location or an invalid graph index.
    pub fn values_before(&self, index: usize, location: &S::Location) -> Option<&[u32]> {
        let j = self.locations.iter().position(|l| l == location)?;
        self.before.get(index)?.get(j)?.numbers()
    }

    /// As [Self::values_before], on departure, including load delay rules.
    pub fn values_after(&self, index: usize, location: &S::Location) -> Option<&[u32]> {
        let j = self.locations.iter().position(|l| l == location)?;
        self.after.get(index)?.get(j)?.numbers()
    }

    /// Bits shared by every alternative in [Self::values_before].
    /// Without a finite proof this returns [KnownBits::UNKNOWN].
    pub fn known_bits_before(&self, index: usize, location: &S::Location) -> KnownBits {
        KnownBits::from_values(self.values_before(index, location).unwrap_or_default())
    }

    /// As [Self::known_bits_before], for [Self::values_after].
    /// This query adds no return edges to the graph.
    pub fn known_bits_after(&self, index: usize, location: &S::Location) -> KnownBits {
        KnownBits::from_values(self.values_after(index, location).unwrap_or_default())
    }

    /// Definition-to-use query. Includes conditional and overlapping reads.
    /// Returns None for an untracked location or a nonexistent definition.
    pub fn uses(&self, definition: Definition, location: &S::Location) -> Option<Vec<usize>> {
        let items = self.graph.facts().instructions();
        let j = self.locations.iter().position(|l| l == location)?;
        if let Definition::Write(i) = definition
            && !items.get(i)?.semantics.may_write::<S>(location)
        {
            return None;
        }
        Some(
            items
                .iter()
                .enumerate()
                .filter_map(|(i, item)| {
                    (item.semantics.may_read::<S>(location)
                        && self.before[i][j].value.definitions.contains(&definition))
                    .then_some(i)
                })
                .collect(),
        )
    }

    /// Register written after the next instruction's reads. Carry this
    /// hazard over an external successor even when no local user exists.
    pub fn delayed_write(&self, index: usize) -> Option<&S::Location> {
        self.delayed.get(index)?.as_ref()
    }

    /// All incoming edges on which an instruction can read a previous
    /// value. Includes untracked registers. Profile-proved forwarding is
    /// already accounted for. Use [Self::delayed_write] at exits too.
    pub fn pending_reads(&self) -> &[PendingRead<S::Location>] {
        &self.pending_reads
    }

    /// Loads whose destination may still be pending on arrival here.
    /// Only the incoming paths through these predecessors are affected.
    pub fn pending(&self, index: usize) -> impl Iterator<Item = (usize, &S::Location)> {
        self.graph
            .predecessors(index)
            .into_iter()
            .flatten()
            .filter_map(|&p| self.delayed_write(p).map(|l| (p, l)))
    }
}
