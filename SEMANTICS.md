# Static Semantics Protocol

This document defines the implementation vocabulary that CPU profiles use to expose static meaning. It extends the byte and placement contract in the [typed ISA protocol](ISA.md) and derives from the project-wide [design principles](DESIGN.md); it does not introduce a separate project purpose.

The intended readers are profile implementers and authors of source-lowering or binary-patching tools. The protocol describes facts available without executing an instruction.

## Semantic result

One placed typed instruction produces one semantic result with three independent parts:

```rust
pub struct InstructionSemantics<P, I, B, L, R> {
    pub control_flow: ControlFlow<P, I, B>,
    pub location_accesses: Vec<LocationAccess<L>>,
    pub static_references: Vec<StaticReference<R>>,
}
```

`P`, `I`, `B`, `L`, and `R` are owned by the exact CPU profile or a source-identical first-party profile family:

- `P` represents one static analysis point: an architectural code location plus the explicit decode profile and semantic context required at that location.
- `I` represents the statically known part of an indirect target, such as its source register, pointer form, and instruction-set-state rule.
- `B` identifies an architecture-defined control boundary, such as a trap kind, stop cause, wait state, or exit to another instruction-set profile.
- `L` represents one architectural storage location or symbolic memory location.
- `R` represents a statically resolvable non-control reference in the architecture's address model.

The shared protocol must not replace them with a universal integer address or register enum.

The common capability is an extension of the byte-oriented profile, not a profile-specific helper:

```rust
pub trait StaticSemantics: TypedIsa {
    type AnalysisPoint;
    type IndirectTarget;
    type Boundary;
    type Location;
    type Reference;
    type SemanticError: std::error::Error + Send + Sync + 'static;

    fn semantics(
        instruction: &Self::Instruction,
        at: &Self::AnalysisPoint,
    ) -> Result<
        InstructionSemantics<
            Self::AnalysisPoint,
            Self::IndirectTarget,
            Self::Boundary,
            Self::Location,
            Self::Reference,
        >,
        Self::SemanticError,
    >;

    fn storage_relation(
        left: &Self::Location,
        right: &Self::Location,
    ) -> StorageRelation;
}
```

`SemanticError` is limited to structural inability to form sound facts, such as an invalid analysis point or unavailable required context. An instruction with no non-sequential transfer, location access, or reference returns `Continue` with explicit empty access and reference sets; it is not an error.

## Analysis points, locations, and profile state

An analysis point is not a file offset or a mutable CPU snapshot. It contains only the architectural code location and state required to decode and statically interpret the instruction at that location. A profile may use a plain aligned address only when that address completely identifies the point.

State that changes instruction identity or extent selects the protocol profile used for decoding. State that changes physical storage identity without changing the encoded instruction belongs to profile-owned semantic context. Both are preserved in a direct successor analysis point. A runtime-derived successor preserves its known state rule in the indirect-target description.

Semantic context is not a general register-value environment. It contains only architecture state needed to identify static storage or successor meaning, such as W65C816 emulation state, HuC6280 T state, SH-4 register-bank state, ARM processor mode, x86 interrupt-recognition state, or a TLCS-900/H current register bank. Each required value is explicit and may be unknown only when the profile can return a conservative union. Instructions such as REP/SEP, SET, FSCHG/FRCHG, STI, or a known mode change therefore produce successor points with the changed context. If a sound successor point cannot be formed, sequence analysis fails closed at that boundary.

Misalignment, address overflow, unavailable decode state, and a truncated instruction are structural errors. They are not instruction semantics and must not be converted into a rejected encoding or an indirect target.

## Control flow

Control flow reports every statically possible continuation of the placed instruction.

```rust
pub struct ControlFlow<P, I, B> {
    pub action: ControlAction<P, I, B>,
    pub fallthrough: Option<P>,
    pub delay_slot: Option<DelaySlot<P>>,
}

pub enum ControlAction<P, I, B> {
    Continue,
    Transfer { target: ControlTarget<P, I> },
    LinkedTransfer {
        target: ControlTarget<P, I>,
        return_site: P,
    },
    Return { target: I },
    ExceptionReturn { target: I },
    Boundary(ControlBoundary<P, I, B>),
}

pub enum ControlTarget<P, I> {
    Direct(P),
    Indirect(I),
}

pub enum ControlBoundary<P, I, B> {
    Trap {
        kind: B,
        target: Option<ControlTarget<P, I>>,
        resume: Option<P>,
    },
    ProfileExit {
        kind: B,
        target: Option<ControlTarget<P, I>>,
    },
    Wait { kind: B, resume: P },
    Stop { kind: B },
}

pub struct DelaySlot<P> {
    pub point: P,
    pub execution: DelaySlotExecution,
}

pub enum DelaySlotExecution {
    Always,
    WhenTransferOccurs,
    WhenFallthroughOccurs,
}
```

The fields have one meaning across all profiles:

- `action` describes the instruction's sequential action, non-sequential transfer, or architecture-defined boundary.
- `fallthrough` is present exactly when sequential continuation remains possible.
- `delay_slot` identifies the analysis point that executes before the transfer takes effect and states which control-flow outcome executes it. This distinction preserves annulled or branch-likely slots.
- If a delay-slot instruction can change required semantic context, a target, fallthrough, or return site after that uncomposed slot must carry a conservative unknown context. Sequence analysis may replace it only with context derived by analyzing the actual slot.
- `ControlTarget::Indirect` means that the instruction names a runtime-derived target. Its profile-owned value preserves the known pointer and instruction-set-state rules; it does not mean that analysis failed.
- `Transfer` covers every non-linking branch or jump; direct versus indirect target and the presence of `fallthrough` carry the static distinction without importing mnemonic families.
- `LinkedTransfer` means that the instruction itself establishes an architectural return site. `return_site` is the logical continuation used by the matching return rule, not necessarily the raw value stored by the processor. An ABI convention or mnemonic alias must not turn an ordinary indirect transfer into a linked transfer or return.
- A discarded link establishes no return site. Keep the original encoding
  and target, report `Transfer` and omit the `ReturnSite` edge. An actual
  link to a writable register remains a `LinkedTransfer` even if the ABI
  does not use that register. Separate call proofs still check their own
  link location, slot and return convention.
- `Return` is reserved for a dedicated architectural subroutine-return form. `ExceptionReturn` is reserved for a dedicated exception-return form. Their indirect-target values preserve the stack, link, saved-PC, or state-restoration rule that supplies the destination.
- `Trap` is a synchronous instruction-caused boundary. Asynchronous interrupts are not instruction control flow. A statically known vector rule or resumption site is preserved even when the final handler address requires runtime state.
- `ProfileExit` identifies a documented transfer to an instruction set outside the selected profile.
- `Wait` resumes at its stated location after an external event; `Stop` has no architectural resumption except through the profile-owned reset or restart boundary.

A conditional transfer or boundary has both a non-`Continue` action and a fallthrough. A predicated instruction whose transfer may not occur uses the same rule. `Continue` requires a fallthrough and no delay slot. Profile-specific control-flow enums, boolean `conditional` fields, and separate direct/indirect variants must be replaced by this result rather than kept as competing public models.

`Trap` covers instruction forms whose architectural purpose explicitly invokes or checks for a synchronous exception, such as software-interrupt, trap-on-condition, breakpoint, and illegal-instruction forms accepted by the profile. General data, privilege, alignment, coprocessor-availability, and memory faults are not control-flow edges in this protocol. Adding a fault model would require a separate common design and whole-workspace review.

## Architectural location accesses

Location accesses report possible architectural reads and writes when an instruction reaches execution. They do not calculate values.

```rust
pub struct LocationAccess<L> {
    pub location: L,
    pub kind: AccessKind,
    pub occurrence: AccessOccurrence,
}

pub enum AccessKind {
    Read,
    Write,
}

pub enum AccessOccurrence {
    Always,
    Conditional,
}

pub enum StorageRelation {
    Same,
    Overlapping,
    Disjoint,
    Unknown,
}
```

A read-modify-write instruction reports both a read and a write. `Conditional` records architectural predication or an instruction-defined condition; ordinary fault behavior is not modeled as conditionality.

Each profile's location vocabulary must cover:

- explicit register operands;
- implicit general, special, status, link, and stack locations;
- architectural address-register updates;
- register banks and individually meaningful status fields where the source distinguishes them;
- symbolic memory locations, including width and addressing form when those facts are statically known.

`Same` means the two values name the same set of architectural storage bits. `Overlapping` means their sets intersect but are not equal. `Disjoint` is a proof that they do not intersect. `Unknown` means the static facts cannot decide, and consumers treat it as possible overlap.

Partial registers, register pairs, banked registers, floating stacks, vector lanes, and symbolic memory must not be treated as independent merely because they have different operand names. The relation is part of the common protocol even though each profile owns the location representation.

The program counter is represented through control flow rather than duplicated as an ordinary storage write. Device registers reached through memory-mapped I/O remain memory locations; the device behavior behind them is outside this workspace.

Queries such as `may_write(location)` or `written_registers()` may be provided as views over `location_accesses`. They must not maintain independent instruction tables.

## Static references

A static reference exists only when placement and typed operands establish a non-control address without runtime register values.

```rust
pub struct StaticReference<R> {
    pub target: R,
    pub kind: ReferenceKind,
    pub occurrence: AccessOccurrence,
}

pub enum ReferenceKind {
    Read,
    Write,
    Address,
}
```

PC-relative literal loads, absolute memory operands, address-producing instructions, and immediate block-transfer endpoints may produce static references. `Address` does not claim that the referenced bytes are data; executable-region ownership belongs to the consumer. Register-indirect memory access still appears in `location_accesses`, but it does not invent a static target. A separate value-analysis layer may refine a symbolic access after proving a register value; that derived result is not retroactively an ISA fact.

Code targets used by the instruction's control action are owned by `control_flow` and are not duplicated as static references.

## Sequence analysis

All profiles expose the same derived queries. `ControlAction::direct_transfer`
selects only direct transfers and linked transfers, excluding handlers and
profile exits. `may_read::<Profile>` and `may_write::<Profile>` consider both
conditional and unconditional accesses. Only a proven `Disjoint` relation
excludes a matching direction. The profile supplies the storage relation.

`StaticSemantics::analyze_sequence` takes ordered pairs of explicit analysis
points and typed instruction references. The caller supplies each point,
including the exact architectural context. Each profile's `LocatedPoint`
projection retains architectural address identity (including segment, logical
PC or bank). No output offset or integer arithmetic establishes adjacency.
One inventory assigns one analysis point per instruction start. Duplicate
locations and semantic errors fail the whole query with the input index.
Separate inventories can describe alternate interpretations of the same code.

`SequenceAnalysis::try_analyze` accepts a predicate for additional block
entries and a function that selects semantics for each point. Vary the
decode profile within one inventory only when the point records every
varying input. Keep implicit inputs such as i386 D and VR4300 FR fixed.
Supply the profile's `invalidates_fallthrough_profile` rule to detect an
ordinary instruction that can invalidate one of these inputs.

The result indexes instruction facts, block ranges, control destinations,
storage accesses and static references in input order. A destination is
`Internal` only when its complete point matches and the required profile
remains available. `ContextMismatch` records a different context at a known
location, including a possible alternative entry mode. Assembly checks
whether that arrival is admitted. `ProfileUnavailable` records a known
location reached by ordinary fallthrough after a loss of decode state,
such as a VR4300 Status write. `External` means that no supplied instruction
starts there. This lookup cannot authorize a jump into data or padding.

Blocks join only adjacent ordinary continuations with equal successor and
entry points. Control destinations and following instructions start new
blocks. Slot execution conditions, possible return sites and resumption
points remain distinct from ordinary successors. A delay slot is isolated
and its own ordinary flow describes independent entry only. No path through
a delayed transfer is certified by these uncomposed facts. Indirect targets,
returns and synchronous boundaries retain their complete profile rules.
Access and reference queries include the entire supplied inventory, including
unreachable instructions. These facts support consumer graph construction
without assuming reachability, ABI preservation or value equivalence.

This analysis derives from the admitted instruction rules across all
profiles. It adds no opcode or semantic coverage claims. Checked assembly
continues to own placement, local entry validation and slot composition.
W65C816 can additionally analyze a mixed-width assembly by selecting the
exact profile for each recorded lowering mode. A mode declaration permits
entry through a separately checked prologue and does not change point equality.

Source lowering and patch planning therefore consume the same ISA facts:

```text
source or patch intent
    -> typed instruction selection
    -> static semantic validation
    -> checked placement and encoding
    -> expected-write verification

declared source bytes
    -> strict typed decoding
    -> static sequence analysis
    -> replacement planning
    -> typed instruction selection
    -> static semantic validation
    -> checked placement and encoding
    -> expected-write verification
```

## Entry propagation and liveness

`FlowGraph::<Profile>::propagate` starts with one exact entry and a
caller-supplied inventory of typed instructions keyed by architectural
address. It follows ordinary fallthrough and direct non-linking transfers
until no new point is reachable. Each address must have a single context.
An incompatible arrival fails the graph. `propagate_with` allows point-based
selection such as W65C816 native width changes when the point carries every
varying input. This query assumes known instruction boundaries.

Graph queries use discovery order, with entry at index zero. Use
`input_index` to recover the original inventory index. `successors` and
`predecessors` link reached instructions, while `external_successors`
reports known destinations beyond the inventory. Keep a separate complete
inventory for incoming-edge checks. Unreachable instructions have no graph
index.

By default calls, delayed transfers, indirect control, boundaries and loss
of the selected profile stop traversal. `propagate_with_slots` can follow
an always-executed slot when a caller-supplied policy certifies that its
ordinary facts apply at this placement. A delayed branch leads to its slot,
then the slot leads to the branch destinations. A call or indirect transfer
ends in an opaque exit at its slot. `slot_owner` identifies that transfer.
Missing slots, conditional slot execution, nested transfers, lost context
and simultaneous slot and ordinary entry at one instruction are errors.
`facts()` still describes the ISA's original edges, including named targets
on opaque exits. Use the graph queries for execution order.

For an admitted mandatory slot, `StaticSemantics::after_delay_slot` combines
each destination's **location** with context proved by the slot's ordinary
fallthrough. The default preserves the destination. SH-4 carries the slot's
general bank, floating bank and FPSCR selection. Allegrex carries its VFPU
prefix state. Unknowns stay unknown. SH-2, PSX, R5900 and VR4300 carry no
such context in a destination. In particular a VR4300 Status write still
invalidates the profile before composition. Other profiles have no slots.
The rule also applies to the site reached after a summarized call. Resuming
asserts that the callee preserves the required post-slot context. A caller
unable to establish this must reject the call. This leaves standalone
semantics, instruction identity, placement and both coverage denominators
unchanged.

`live_in` queries one register or flag across the graph. A possible read
makes it live. Only an unconditional write to the same storage kills
incoming demand, and a read in the same instruction takes priority.
Demand propagates backward over all predecessors to a fixed point.
Opaque exits keep every query live. The caller specifies demand at known
external points and should return true for unknown continuations.
Use only for immediately visible writes. Pending results, load delays,
symbolic memory, asynchronous observation and ABI rules need additional
consumer analysis.

### Checking every path through a routine

`FlowGraph::verify_paths` checks a closed instruction inventory and an
explicit entry against a consumer's invariant. It uses the same profile
facts, point propagation and mandatory slot checks as `propagate_with_slots`.
All inputs must be reachable and encodable at their supplied locations.
The caller establishes instruction boundaries, physical aliases, independent
entries and applicable decode state. Branches keep every possible successor.
Falling out of the inventory, losing the profile or reaching a synchronous
boundary fails the check.

The policy transforms a clone of the incoming proof state for each
instruction. It must be deterministic and include every fact relevant to
future checks in state equality. Every arrival at an instruction, including
the initial entry and loop backedges, must agree exactly. Equal arrivals
reuse the same result. This finite check also requires a path from each
instruction to an approved exit. It does not prove termination. A consumer
can exclude loops by requiring successors later in its ordered inventory.

The policy explicitly acknowledges the action after each instruction.
For a delayed transfer the owner continues to its slot. The slot completes
the transfer. An ordinary routine can exit only by an unconditional
subroutine return or indirect transfer accepted by the policy.
The consumer must check the exact return
form, destination assumptions and restored state, including any pending
results. Known outgoing branches and unresolved calls cannot serve as exits.

By default the only extra edges in this private check are from unconditional direct
calls to external callees back to their architectural return sites inside
the inventory. The policy must explicitly summarize each such call after
its slot, identifying the allowed target and modeling all relevant clobbers
and preservation assumptions. An absent summary fails. Local, indirect and
conditional calls are excluded by default. The resulting edges are never exposed to
ordinary graph, liveness or register queries. Those still stop at calls.

This is a structural check over existing static facts for any profile with
a located point. It introduces no instruction forms, profile facts, ABI
defaults or changes to encoding or semantic coverage. The policy owns the
stack discipline, delay hazards and any restrictions on memory effects.
It assumes normal completion and the declared callee behavior. It cannot
establish that an external routine actually returns or satisfies a summary.

The [path closure test](crates/program-analysis/tests/path_closure.rs)
independently enumerates four-block routines with two possible states at
each block. It checks the verifier against transitive closure for every
combination of the selected transfers and Boolean slot effects. That test
checks the traversal and state agreement within this finite model.

#### Exception handlers

`FlowGraph::verify_handler_paths` checks a closed handler with exact joins
and the same direct-call summaries. The caller declares **every** exit by
original input index. Each declaration must name the transfer itself, occur
once and match the profile's action. At least one exit must be a dedicated
`ExceptionReturn`. Ordinary returns, indirect transfers, traps, conditional
exits, lost profile context and undeclared boundaries fail. A mandatory
slot still runs and acknowledges `Exit` on behalf of its owner. The caller
checks the saved state at the architectural point where it is consumed,
including any effects of the slot.

A handler can also end its proof at a declared `Wait` with an exact
architectural resume point outside the supplied inventory. The consumer
must validate the continuation separately. A wait proves neither a return
nor permanent suspension. For example, a consumer can check a fixed
branch and its slot that take the resume point back to the same wait.

This policy consumes existing control facts across all located profiles.
It changes neither their encoding and semantic coverage nor the exits of
ordinary routine checks. Stack layout, saved registers, permitted slots,
callee effects and any independent entries remain consumer obligations.

#### A region with an ordinary continuation

`FlowGraph::verify_fallthrough_paths` checks one entry up to an explicitly
named point outside the inventory. The only allowed way out is an ordinary
`Continue` instruction whose entire fallthrough point matches that
continuation. A slot, branch, call return site, return, wait, lost context
or other opaque exit cannot stand in for it. The visitor acknowledges
`Exit` after the last ordinary instruction. All inputs must be reached
and able to reach that boundary. Internal joins and direct calls have the
same obligations as in `verify_paths_with_join`.

This opt-in check uses existing control facts for every located profile.
It adds no inferred returns to normal propagation, liveness, routine or
handler checks and changes no encoding or semantic coverage gate. The
caller establishes the extent of the region, any independent entries,
slot safety and the code at the continuation.

#### Additional routine policies

`FlowGraph::verify_paths_with_join` admits a second kind of proof over the
same closed graph. On unequal arrivals a policy may reject the join or
supply a conservative state covering both paths. The join must be
associative, commutative and idempotent with finite ascending chains.
Transfers must be monotone and checks must hold for every represented
state. A changed input schedules another visit, including at the entry.
Callbacks must tolerate repeated visits. The exact check rejects every
unequal join. Both checks require the same actions, slots and exit paths
on every profile with a located point.

`FlowGraph::verify_paths_with_calls` additionally accepts a partial map
from original input indices to proposed indirect linked destinations.
Every listed owner must be an unconditional indirect call, with one
destination outside the inventory. The map only admits a return edge.
The profile still reports the indirect target. The policy must establish
the proposed target on **every** arrival at the owner, before any slot
can reuse the source register, and check the summary after the slot.
Unlisted indirect calls stay opaque. No ordinary indirect jump qualifies.

`FlowGraph::verify_paths_with_routes` also admits a separate list of
**local indirect jumps**. Each input owner must be an unconditional
non-linking indirect transfer with a single proposed point in the same
inventory. No return, link, trap, conditional edge, slot entry or external
destination qualifies. The policy must prove the proposed destination at
the owner on every path. A mandatory slot executes before the successor
and its composed state must agree with the proposal. These edges carry
the same frame, participate in joins and require a path to an approved
exit. They do not summarize a call or change ordinary graph queries.
The rule uses existing flow facts for all located profiles. Profiles
with interworking require the caller to prove instruction-set state too.

An opt-in call policy can also classify an indirect linked owner as an
**external callback**. It supplies no destination. The consumer must
prove the origin of the sampled target and explicitly assume an interface
for every possible invocation, including a normal return to this routine
from outside it. The same owner, slot, local continuation, profile and
inventory checks apply. This adds no edge to ordinary control flow or
liveness and gives no concrete target to reachability queries.

The optional path policy can refine a separate copy of the outgoing
state for each successor **before** its join. Both indices refer to the
original inventory, including a slot as the source of its outgoing
edges. Refinements must be deterministic, monotone and justified by
the control facts. They cannot remove an edge or change its destination.
With this policy, widen at entries and actual merges. A non-entry with
a single predecessor receives the predecessor's latest transfer directly.
Every cycle crosses an entry or a merge, so finite ascending joins still
ensure convergence. The original exact and joined APIs keep their joins.

## Register analysis

The [program-analysis consumer](crates/program-analysis/src/lib.rs) computes
constants and reaching definitions from one independent entry on SH-2,
the four SH-4 PR/SZ profiles, PSX R3000A, Allegrex, RP2A03, SM83, Z80, MC68000, the ARM and Thumb
profiles of ARM7TDMI and ARM946E-S, V30 and the four fixed W65C816 width
profiles.
Supply exact instruction starts, matching decode context, a list of distinct tracked
registers or flags, and no pending input. Include every source register
needed for folding. All reachable instructions must encode. The consumer
uses the graph's mandatory-slot policy and excludes SH-2 PC-relative
operands in slots.

`RegisterAnalysis::before` returns the definitions visible at a read.
`after` gives the value leaving that instruction, before any successor
join. This keeps values on different arms inspectable even when they
disagree at the join. A fresh delayed write is still pending there.
A call only has its own architectural effects.
`Definition::Entry` denotes the original value and `Write(i)` identifies
a writer by graph index. At a join, the definition sets are combined and
a constant survives only when all incoming paths agree. A partial,
conditional or uncertain write can keep earlier origins. Unmodeled writes
lose their known value. The worklist follows all branches to a fixed point.
`uses` finds possible readers for one definition, including overlapping
reads. An untracked register or nonexistent definition returns `None`.
A tracked definition with no local reader returns an empty list. External
consumers can still observe that value.

On Allegrex, track general registers, HI and LO. The zero register stays
zero. Selected word operations include ADDU, SUBU, ADDIU, AND, OR, SLTU,
logical immediates, LUI and immediate logical shifts. MULT and MULTU
produce both halves of an exact product. MFHI, MFLO, MTHI and MTLO
transfer each half independently. Loads and unmodeled results such as
division invalidate affected values. On PSX and Allegrex, JAL, JALR to
a writable register, BLTZAL and BGEZAL write PC + 8 before the mandatory
slot. Only control depends on the sign test. Inspect arguments after the slot. The
[tests](crates/program-analysis/tests/allegrex.rs) also exercise a
conditional write, a rejected likely slot and a call boundary. The
analysis supplies no memory values, preserved registers or VFPU results.

On MC68000, track the low byte, word or longword of Dn, physical address
registers and individual CCR bits. A7 uses the bank at the instruction.
Unresolved A7 writes invalidate both possible stack pointers. MOVE,
MOVEQ, immediate arithmetic, comparisons and immediate logical shifts
use the operation width for the result and flags. MOVEA.W and MOVEM.W
loads sign-extend into full registers. A MOVEM.W store reads the low
word of each data register. A brief Dn.W index uses only its low word.
See the [width and PC base cases](crates/m68000/tests/source_semantics.rs).
Address updates include the two-byte stack step on byte transfers.
`condition_before` queries the incoming flag facts without pruning paths.
The [profile rules](crates/program-analysis/src/profiles/m68000.rs) follow
the [Motorola programming manual](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf),
sections 1, 2 and 4. Unsupported results and undeclared loads lose values.

On Z80, track individual byte registers, SP and documented flags. Use
`Register16::byte_registers` for BC, DE and HL. Register pairs require
both halves. The flags byte and an individual flag cannot both act as
independent sources of truth. A pop or a write to F loses flag constants.
Conditional control still follows every edge. A separate, forward-only
byte-route check can partition declared inputs at known conditions. It
requires an exact flag value for every decision and excludes calls, stack
effects, memory reads, indirect transfers, loops and device behavior.

For W65C816 transfers, track the source and destination views. In M8/X16
track both accumulator bytes to follow `LDA #high / XBA / LDA #low / TAX`.
If B is missing, the resulting X is unknown. With X8 an index transfer to
a wide accumulator zero-extends. Emulation forces the stack high byte to
one on TXS and TCS. These rules apply within a fixed decode profile.

On RP2A03, select A, X, Y, S and individual status fields. Immediate loads,
transfers, index increments and decrements, stack deltas and explicit flag
assignments can establish constants. S wraps in eight bits. A pull can
therefore establish S even when the pulled value is unknown. Memory contents,
unofficial opcode results and cartridge bank selection remain unknown.

On SM83, track the physical high and low bytes returned by
`Register16::byte_registers`, or SP itself. `pair_before` requires both bytes
to be known. An unknown byte, a conflicting definition at a join or a
missing input loses the pair. `memory_accesses(i)` refines the existing
byte accesses from the values immediately before graph instruction `i`.
HL post-increment and post-decrement use the old pair. High-page C
needs only C. Stack and unresolved operands remain symbolic and every
access retains its original kind and occurrence. Selected bit, shift
and rotate operations fold known bytes using the
[RGBDS rules](https://rgbds.gbdev.io/docs/gbz80.7). Through-carry rotates
also require the incoming carry to be tracked and known.
`AssembledProgram::instruction_label` checks
a label against instruction starts, including programs with embedded data.
A consumer must bind the bank, mapping and restart handlers separately.

On ARM and Thumb, track physical registers selected by the analysis point. R0–R7
are available even with an unknown mode. Unresolved bank selectors and
the program counter are excluded. ARM946E-S extensions retain their own
access and flow facts. Only shared ARMv4T forms receive value rules.
ARM-state MOV, ADD, SUB and ORR accept rotated immediates and registers
with a fixed logical left shift. Conditional writes retain the previous
definitions and lose the constant. Carry-dependent and register-specified
shifts supply no value. An exchange address retains bit zero. A consumer
following it must check the required destination state and address.

Equal register values can coexist with different status writes. For example,
MOV and MOVS can produce the same word in R4. Inspect the instruction's
flag accesses when flags matter. Even a known source for MSR to the CPSR
control field leaves the next state and mode unknown in these profiles.
[ARM tests](crates/program-analysis/tests/arm.rs) cover both boundaries.

`RegisterAnalysis::analyze_with_inputs_and_literals` applies both sets
of checks to a single analysis. Only the entry bindings seed registers.
Recognized loads can then supply values from the image.
`RegisterAnalysis::analyze_with_literals` accepts an additional list of
aligned, immutable four-byte words in image order. It checks the full
inventory for encodability, address wrap and code/pool collisions, and
rejects repeated words. ARM and Thumb literal LDR use the profile's
resolved memory reference for an unconditional word load. For ARM-state
LDR the profile reads the aligned little-endian word and rotates it right
by `8 * (effective_address & 3)` on normal completion. The pool declaration
itself must still be aligned. No rotation applies to a halfword. SH-2 reads
big-endian MOV.L. SH-4 reads little-endian MOV.L and sign-extends either
MOV.W half. A missing word or an unsupported load supplies no constant.
The caller establishes mapping, immutability and non-aliasing, including
through external effects.

The [profile rules](crates/program-analysis/src/profiles.rs) fold selected
immediates, copies, arithmetic, address construction and link values.
They assume normally completing instructions. They infer no undeclared
memory contents, callee effects, ABI promises or timing. On PSX, an integer load
or supported coprocessor read into a nonzero GPR leaves the old value
visible for the next instruction. This includes a load in a slot followed
by a read at the branch destination. `pending` identifies the incoming
edges with that hazard. Carry `delayed_write` into any external continuation.
The [IDT R30xx manual, § load delay](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=113)
allows a consecutive LWL and LWR in either order targeting the same GPR.
Forward the pending result to the merge input only. Reject this exception
when the second instruction also needs that GPR as its address base.
Check execution edges, including edges out of a slot. Inventory order
does not imply adjacency. The second load starts a new delay. An ordinary read in
that delay has no guaranteed merged value. Retain the earlier possible
origins conservatively. Other collisions, including write cancellation,
are outside this policy. Forwarding alone proves no relationship between
the addresses of the two loads.
The ordinary `live_in` query still requires immediately visible writes.

For routines that must never consume an earlier value during a load delay,
`program_analysis::verify_ready_paths` adds a stricter policy to
[`verify_paths`](#checking-every-path-through-a-routine). It selects the
profile's slot rules and carries the pending location alongside the caller's
proof state. It assumes no pending input at entry or after a summarized call.
Except for this forwarded merge input, an immediate read or write of
overlapping storage fails, as does a pending
result at a call or exit boundary after its slot. A load in an internal
branch slot reaches each successor. A join with different pending locations,
including an arrival without a pending result, fails conservatively.
This uses the same register delay rules as `RegisterAnalysis`. It adds no
timing model or hardware interlocks.

### Values and byte ranges on checked paths

`program_analysis::verify_value_paths` combines the readiness check with
derived register values. The caller's proof state and pending register
still have to agree exactly. Each tracked value survives a join only if
all arrivals agree. A disagreement loses that value and propagates the
loss through subsequent instructions, even around loops. No value can
remove a control edge. A policy requiring a known value must reject an
unknown result.

The policy sees values before the instruction for address operands and
after the instruction for results. At a delayed call, check arguments
after the slot. On return only fixed architectural constants remain.
Delayed, conditional, unresolved and unsupported writes lose their values.
A single unconditional write with a known storage overlap can supply a
constant only if the profile accounts for every bit in the requested view.
This refinement retains possible earlier definitions. It applies to MC68000
data registers. All other views and profiles retain conservative invalidation,
including V30 subregisters, status aliases and unknown register banks.
Memory contents, physical aliases and callee behavior remain outside
this analysis.

`verify_value_paths_with_policy` also takes the explicit call and edge
policy described above. An edge transfer can update only the caller's
state. For example, a zero test on an external result can put distinct
obligations on the two successors after its slot. The transfer cannot
rewrite a register fact, mask a pending load or discard a successor.
The caller must still justify any proposed indirect interface or address
before the slot and all assumed effects at the call boundary.

All register profiles can fold constants. For PSX, Allegrex, SH-2, SH-4, ARM and Thumb
integer registers, selected copies and additions can also preserve a signed byte
offset from a named entry register, modulo 32 bits. Selected masks, shifts
and zero extensions can bound an unsigned index. A bound that could wrap
is discarded. V30 subregisters and fixed-width W65C816 profiles retain
their own constant and overlap rules without assuming flat word addresses.

`RegisterAnalysis::analyze_with_inputs` and `verify_value_paths_with_inputs`
can bind distinct tracked 32-bit entry bases to caller-supplied constants.
They also admit the [narrow inputs](API.md#check-memory-permissions)
declared by `RegisterProfile::accepts_input` at that point. These inputs
have exact values in their own width and cannot act as symbolic word bases.
The former keeps the [entry origin](crates/program-analysis/tests/entry_values.rs)
in the reaching definitions until a write supersedes it. Such a proof
applies only to the specified inputs. An input cannot override an architectural constant,
constrain an undeclared register view or supply a callee result. Each re-entry
merges with the original assumptions. A consumer checking a finite input
domain must establish that domain independently and check each member.
Selected PSX integer comparisons, subtractions and low product words can
be folded for exact operands. This supplies no multiply timing guarantee.

`RegisterValue::access_span` applies a signed displacement and a byte
width to a known numeric base or a bounded interval of bases.
`ByteSpan` checks the first and last byte of nonempty transfers and
strided accesses with unsigned, nonwrapping arithmetic. A strided span
includes gaps. The caller establishes the allocation, alignment and valid
entry bases, identifies the instruction's access width and checks order
and multiplicity in its path state. A relative offset alone says nothing
about a physical address or the size of its allocation. These are consumer
proofs over existing location accesses. They introduce no new ISA facts,
encoding forms, semantic coverage obligations or execution observations.

The [value closure test](crates/program-analysis/tests/value_closure.rs)
compares two return-value claims against all reachable block and bit
pairs in 1,728 small routines. It includes late arrivals, loops and
overwrites in branch slots. Its guarantee is limited to this finite model.

### Bounds of declared data objects

The optional `program_analysis::bounds` policy applies to any profile once
the caller maps addresses into one nonwrapping 32-bit byte space. Use
separate checks for distinct banks or allocations unless their mapping and
aliases are established. As with `ByteSpan`, these are consumer checks.
They leave the ISA protocol, storage relations and both coverage gates
unchanged.

Declare a `Table` from an independent layout using its start, nonzero
record count and record size in bytes. A single record can describe a
whole object. Select the declaration by the intended role of a reference.
Checking the pointer and count against that declaration requires an exact
match, even if another object of the same size would fit. A declaration
derived from the suspect pointer and count cannot establish this property.

Check a resolved access against its selected record, including the last
byte. A field over an inclusive index range must fit within each record
and meet the supplied alignment at every start. Its returned span includes
gaps. Both checks reject crossing a record boundary inside a larger table.
Use `check_disjoint` for allocations that must share no bytes. Declare
intentionally shared storage once and check each use against that storage.
The consumer establishes the mapping, allowed aliases, field widths,
index domain and any association between a reference and its declaration.

#### Strided fields

For an exact set of transfers, [keep the progression](API.md#check-strided-fields)
including its original index domain. Invert each allowed byte interval
to the indices whose entire element fits. Merge those index intervals
and find the first missing index. For writes also find the first element
that intersects any protected byte. Apply the ordinary single-access
policy at the earliest failure. Adjacent byte permissions cannot combine
to authorize one element. Work scales with the number of declared
intervals even when all 32-bit indices are selected.

Two progressions first intersect at a start of one of their elements.
Within the other progression's extent a start is covered when its offset
modulo the other stride is below the other width. Count these hits in
successively smaller prefixes to locate the first one in each direction.
This calculation uses widened integer arithmetic. It assumes no particular
loop structure or number of iterations beyond the supplied domain.
See the [independent byte and permission checks](crates/program-analysis/tests/strided.rs).

### Resolved memory operands

At the consumer layer, refine the existing memory accesses at a
reachable graph index using the exact instruction form, analysis point
and incoming register facts. Keep each original access, including its
direction, condition and multiplicity. Report each contiguous part as
a [byte span](#values-and-byte-ranges-on-checked-paths) in one declared
CPU byte space. A wrap splits a span. A missing input, unsupported rule
or failed alignment check stays visible as an error for that operand.
A pointer fetch proves no contents for the indirect operand.
See [usage and example](API.md#check-memory-permissions).

The layout policy checks each part against one declared readable or
writable interval. Any overlap with a write-protected interval forbids
the write. Check conditional effects as possible accesses. Include every
reachable instruction in the supplied graph and reject unresolved effects.
The caller establishes entry facts, mappings, aliases, permissions,
interrupt assumptions and the coverage of opaque exits. Multiple byte
effects remain separate, including the two SM83 stores of SP. To prove
that a sequence addresses one specific object, check its parts against
that declaration separately. No policy here
selects a mapper, device model or runtime memory contents.

This is a derived view for the RP2A03, W65C816, SM83, Z80, MC68000, PSX,
ARM7TDMI, SH-2 and SH-4 register analyses. Existing explicit alignment
and bounds consumers can supply
checked spans in the same space. Other profiles keep their own address
and update rules. No width-based default applies to unresolved, banked,
segmented, aggregate or I/O locations. The protocol, encoded forms and
source denominators are unchanged. The [inventory tests](crates/program-analysis/tests/memory_inventory.rs)
check that refining a location preserves the underlying effects.

* SM83 uses the same pair and high-page inputs as `memory_accesses`.
  [Stack operations](https://rgbds.gbdev.io/assets/files/gbz80.7-f996438beda0455286987ce61fc8490d.pdf#page=14)
  decrement before a write and increment after a read. SP wraps in 16 bits.
* Z80 [loads, exchanges and stack operations](https://www.zilog.com/docs/z80/um0080.pdf)
  use 16-bit memory addresses. Sign-extend the displacement from IX or IY.
  Split a word starting at `$FFFF` into two spans. PUSH, CALL and RST write
  at SP minus two. POP, returns and exchanges use the old SP. Conditional
  calls and returns retain their occurrence. A non-repeating block operation
  exposes one step. Keep port cycles and repeated block effects unsupported
  even if an associated memory byte is known.
* MC68000 [effective addresses and transfers](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=232)
  use logical addresses. Reject each transfer whose extent crosses a
  24-bit bus boundary. Bytes can be odd, words and longwords must be even.
  A7 steps by two on byte transfers. The second operand sees earlier
  address updates, even when two reads share a storage fact. A single
  read-modify-write destination updates its register once. MOVEM uses
  the selected register count, including for predecrement. Its PC base
  follows the mask. MOVEP exposes two or four separate byte lanes.
  Empty masks, exception frames and unknown stack banks cannot certify
  a memory policy. The caller handles aliases of the logical addresses.
* RP2A03 [indexed operands](https://www.masswerk.at/6502/6502_instruction_set.html)
  distinguish zero-page and 16-bit addition. S names the next page-one
  store. Pushes decrement S after each byte and pulls increment it first.
  `MemoryAddress::pointer_bytes` preserves NMOS page wrap for both zero
  page and indirect JMP. AHX, SHX, SHY and TAS stores remain unsupported.
* W65C816 uses DBR for absolute data and PBR for indexed indirect control.
  Absolute indexing and word transfers can carry into a different
  data bank. Indexed control pointers stay in the program bank. D and
  stack-relative offsets address bank zero. The [WDC rules, §§7.1–7.3](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=50)
  distinguish direct-page wrap in emulation with DL zero, including
  the exceptions for PEI and long pointers. PEA and other listed transfers
  can cross the stack page before S settles in page one. See the
  [boundary examples](https://wiki.superfamicom.org/instruction-wrapping).
  The [SNES CPU test notes](https://github.com/gilyon/snes-tests/tree/main/cputest)
  identify undocumented behavior for PLB at S = $01FF and (d,X) with
  nonzero DL in emulation. Keep a disputed page or bank crossing
  unsupported. Non-indexed indirect control pointers at an unresolved
  bank edge stay symbolic. A single iteration cannot certify an entire
  MVN or MVP transfer. Both block operands remain unsupported.
* PSX resolves the signed displacement with the visible base GPR,
  including a delayed base. This establishes addressed bytes only.
  Use the [readiness check](#register-analysis) separately.

#### Image protection

The optional [image check](API.md#protect-code-and-literals) validates
the encoding of every supplied instruction and protects every byte,
including unreachable inputs. Instruction spans must be disjoint.
Reject wrapping encodings, including a W65C816 PC crossing its program
bank. Use the same logical address space for code, literals and data.
Protect all supplied literal words whether or not they were read.

Check all reachable writes, including conditional effects and every
contiguous part of a split access. Each additional protected region
may admit explicitly declared data exceptions wholly inside that region
and disjoint from code and literals. All ordinary policy checks and
other regions remain in force. The result covers this entry and graph.
It assumes that the supplied instructions and words match the image
at entry. Physical aliases, external writers, opaque exits, interrupts
and device behavior remain caller obligations.

#### SuperH address updates

Use the [SH-2](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual)
and [SH-4](https://www.renesas.com/en/document/mas/sh-4-software-manual)
transfer rules at the placed point. Resolve pre-decrement at the reduced
address and post-increment at the incoming address. Propagate the update
by the selected transfer width, including eight bytes for an SH-4 FMOV
pair with PR=0 and SZ=1. The [SH-4 manual](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=165)
leaves quadword transfer in double precision undefined. The reserved
PR=SZ=1 profile rejects F-group instructions. See the
[FMOV selector tests](crates/program-analysis/tests/sh4_memory.rs).
A MOV that loads its own address register loses the old pointer.
A same-register MAC reads two consecutive operands and advances twice.
Each read has its own address check even when the symbolic source is shared.
See the [register combinations](crates/program-analysis/tests/superh_memory.rs).

An entry may bind GBR explicitly. R0 indexing uses the bank at the site.
Preserve both sides of read-modify-write instructions. Report unknown
banks, exception frames and cache effects as unresolved or unsupported.
The graph retains its existing [slot rules](crates/program-analysis/tests/superh_slots.rs).
The standalone alignment checks still require every operand to resolve.

#### ARM7TDMI access when executed

Use the original ARM or Thumb instruction and the physical registers at
its analysis point. A conditional memory effect means the access takes
place if the condition holds. No predicate is assumed true for the
successor. Preserve both effects of SWP and a separate error for every
unresolved operand. The permission check considers every possible write.
The caller owns the address map, device restrictions and IRQ conventions.

Keep the effective address separate from the storage bytes. For a
normally completing ARMv4T scalar word transfer use the aligned word.
Record the right rotation on loads. A strict field check additionally
requires natural alignment at the effective address. A load into PC
must itself be aligned. Reject odd halfwords, misaligned multi-register
transfers and arithmetic overflow in the address or span. The existing
`verify_arm_offset` contract still requires an unconditional scalar
offset without write-back.

Use the incoming base for post-indexing and the adjusted base for
pre-indexing. Check block and stack ranges from the first addressed
word through the last, independent of the final base. An address proof
does not certify write-back, a loaded value or an indirect destination.
For subsequent instructions, propagate known unconditional scalar
and block base updates. A conditional base update loses the constant.
Keep a Thumb multiple-load base unknown when the list also loads it.
An unknown bank, missing carry input for RRX or coprocessor-defined
width cannot authorize an access.
See [ARM DDI 0100I](https://documentation-service.arm.com/static/5f8dacc8f86e16515cdb865a),
sections A2.8, A4, A5 and A7.

### Data alignment at a known instruction

An aligned instruction can address misaligned data. The optional
`program_analysis::alignment` checks are consumer obligations for a
declared 32-bit address space. They do not change decoding, static
accesses, storage overlap, control flow, or either completeness gate.
In particular, no exception edge or guarantee of successful execution
follows from an alignment check.

For a resolved address use `check`. For a table use `check_indexed`
with inclusive indices, byte stride, access width and required
power-of-two alignment. The first selected address must be aligned.
For two or more consecutive indices the stride must also preserve the
alignment. The result is the inclusive [byte extent](#values-and-byte-ranges-on-checked-paths),
including gaps. Empty sets, zero widths or strides, invalid requirements,
arithmetic wrap and misalignment are errors. The caller proves the
alignment requirement and the mapping, ownership and bounds of the bytes.

`verify_arm_offset` uses the same `location_accesses` in the ARM and Thumb
states of ARM7TDMI and ARM946E-S. It accepts one unconditional scalar
transfer (1, 2 or 4 bytes) with a register base and no write-back. The
offset may be immediate, a register, or a register scaled by LSL. Supply
the selected register bank, exact address inputs and the alignment
required by the consumer. The field check also requires natural alignment,
so a rotated word access cannot certify an unaligned four-byte field.
For example, a frame-relative check can use
zero as the SP origin if the caller establishes the real frame's alignment
and nonwrapping extent. The result gives the direction and full byte span
in that coordinate system. It can be checked against an individual record.
An unknown bank, a missing value, a lost high bit in the scale, an address
wrap or an unsupported form fails the check. PC-relative literals still use
the profile's static references. This check makes no assumptions about
device handling of unaligned transfers.

`verify_sh2` and `verify_sh4` derive **ordinary data** operands from
the placed instruction's `location_accesses`. Supply exact pre-instruction
values for the named address registers, including the correct bank and
implicit R0. The checks require an encodable instruction in the supplied
profile and at least one memory access. They return the direction and
checked byte extent of each access. A missing input, unresolved bank,
unsupported access, or failing operand rejects the instruction. Use the
actual points, slot rules and register values at each site. A standalone
PC-relative load requires its ordinary PC base. These checks neither
propagate state nor read through pointers for the caller.

The SuperH rules use natural alignment for 1, 2 and 4 bytes, and for
SH-4's 8-byte register-pair transfers. Check pre-decrement at the
decremented address and post-increment at the old address. Two MAC
reads through the same register cover successive operands. Results are
an inventory, without an execution-order guarantee. Cache and store
queue operations and exception frames are outside this policy. See the
[SH-2 address error sources](https://www.renesas.com/en/document/mah/sh-2-sh7047-group-hardware-manual?r=1054726#page=105)
and [SH-4 Software Manual, Data Address Error](https://www.renesas.com/en/document/mas/sh-4-software-manual?language=en#page=126).

For PSX, `verify_psx` uses natural alignment for ordinary integer and
COP2 transfers. Use the [merge rules](PROFILE_SEMANTICS.md#playstation-r3000a)
for LWL, LWR, SWL and SWR. These transfer between one and four bytes
within a word. The effective byte can occupy any lane.

There is no default alignment inferred from the size of an arbitrary
profile location. This applies to the byte-addressed and banked 8/16-bit
profiles, segmented x86 profiles, MC68000, TLCS-900/H and V810 as well
as ARM/Thumb, the MIPS family and PowerPC. Address spaces, update and
merge rules, aggregate transfers, and the required alignment vary by
profile and operation. These consumers can use the explicit layout check
once they have independently established the addresses and requirements.
The SuperH, [MC68000](crates/program-analysis/src/alignment/mc68000.rs)
and PSX adapters derive the alignment rule for supported instructions.

### Required writes on checked paths

Some routines must initialize a fixed set of outputs once before a
particular handoff. The optional `program_analysis::writes::RequiredWrites`
state pairs each distinct destination with an independently specified
value. The consumer selects the interval, resolves the destination,
access width and source from the placed instructions, and accounts for
every possible alias. A path must write each destination exactly once
with its declared value. Order between independent destinations is free.
An omitted write, a second write (even of the same value), a mismatched
source or an unexpected destination fails the contract.

At a join, a write is guaranteed only if every incoming path performed
it. A possible prior write on any incoming path precludes another write.
The same rules apply to a back edge. Distinct sites on mutually exclusive
branches can satisfy the same requirement. Check completion on every
exit, including a conditional return's taken arm. Start a fresh interval
for each invocation or loop iteration that owns its own outputs. An
external call, ambiguous store or intervening code cannot implicitly
preserve a checked value. The consumer must reject it or justify its
effects. These are policies over existing storage and control facts.

### SM83 call frames

The optional `program_analysis::calls::sm83` policy checks one placed
SM83 routine or inline hook at a time. It consumes the profile's existing
control and storage facts. The consumer supplies the bank mapping, stack
interface, external calls and continuations. These declarations do not
change the ISA protocol or its coverage gates.

Declare the visible bytes starting at entry SP. A returning routine
identifies its two-byte return address within those bytes. An inline
hook can instead hand its frame to declared continuations. Every path to
RET must expose the original return word at the top, in order. A
conditional RET must satisfy the same check on its taken arm. Its
fallthrough must independently lead to an exit, so a cycle with only
conditional returns is conservatively rejected. Every
continuation is a checked boundary before any instruction there. Check
the remaining depth, saved bytes and live registers there independently.
For example, leaving BC on the stack for an epilogue does not establish
that C already holds its input when the next instruction consumes it.

PUSH and POP track both bytes, including the distinction between a packed
flag byte and an unrestricted register byte. LD HL,SP+e8 can select
individual saved bytes. The caller grants each writable entry byte
explicitly. POP can consume an argument. A subsequent PUSH back into
a read-only argument slot must restore the same byte. Stack offsets
are relative to the current SP at an access,
and to entry SP in the grant. Joins require the same depth and retain
only common origins. An ambiguous SP-relative HL at a join cannot
authorize a memory access. A lost origin cannot prove preservation. The
[RGBDS stack instructions](https://rgbds.gbdev.io/assets/files/gbz80.7-299012a18f4179fc7cfe1d8a0fffb216.pdf#page=14)
describe the pair order and the behavior of AF.

Only declared unconditional CALL and RST sites can resume. Each assumes
a balanced return, fresh register results, and preservation of the live
caller stack except for an explicit prefix of output bytes. Local peak
usage includes the two-byte link at a call. A consumer that needs a
nested bound must also account for the selected bodies. Reject missing
or overlapping instruction starts, incomplete paths, undeclared exits,
unrecognized SP changes and unapproved stores. Valid nonwrapping stack
placement, disjoint non-stack writes, actual callee behavior, interrupts
and cartridge state remain consumer obligations.

`calls::sm83::verify_with_writes` combines the frame check with required
direct byte stores from A. Declare the address and the expected byte
origin, such as a constant or a register from a specific returning call.
Both absolute and immediate high-page stores use the resolved address.
The outputs must be disjoint from the stack. Other writes require
independent evidence of disjointness from both the outputs and the stack.
Neither an overlapping two-byte store nor a write of unknown origin
satisfies a byte requirement. A call after any required write fails
because the call interface makes no non-stack preservation guarantee.
Origins identify reaching definitions. Repeated executions of a site
need not produce identical data.

### SM83 conditional outputs

`verify_with_write_arms` partitions a checked frame by declared instruction
entries. A returning path or continuation must cross exactly one entry.
Each arm declares required byte writes, register origins at the handoff
and an optional signed change to HL since selection. Only definite
increments and decrements of HL, including auto-indexing, contribute to
that change. Other writes to H or L lose the relation. The relation is
modulo 65536 and grants no permission to access memory.

Before selection the union of the outputs is protected. After selection
only the chosen requirements apply, and a call or another selection fails.
At a join, arrivals for the same arm must agree as in an ordinary frame.
Different arms retain separate write coverage and origins, even for a
shared store. Public frame observations still contain only common facts.
The [byte routes](#sm83-byte-routes) establish which input selects an arm.
A write contract by itself says nothing about that choice or termination.

### SM83 byte routes

On a checked frame, `Proof::verify_byte_routes` checks a half-open
instruction interval against an independent mapping from each possible
entry A byte to the first PC outside it. The interval must be contiguous,
have one entry and use only forward internal jumps. Immediate CP supplies
the unsigned Z and C tests for conditional JR and JP. Each branch needs
a unique reaching comparison inside the interval. Register copies that
leave A unchanged, 16-bit increments and decrements, and NOP are allowed.
The frame proof must identify the requested origin of A.
`Proof::verify_single_entry` also checks an enclosing interval for
outside branches that skip a test entirely.

This partitions all 256 inputs, including values the caller might never
produce. It leaves the frame graph intact. A route back to a reader ends
at that reader. Progress, the next byte, the selected bank and the effects
after each exit require their own evidence.

### SM83 counted byte copies

`Proof::verify_byte_copies` takes a single-entry interval, one source
extent and an ordered list of loop heads and destination extents. Each
setup supplies an immediate DE and a nonzero byte count in B. Only the
first setup initializes HL. Each loop reads through HL with postincrement,
stores the same byte from A through DE, increments DE and decrements B.
The NZ back edge must test that decrement and target the declared head.
NOPs and independent reorderings are allowed.

At iteration `i`, the source and destination cursors have advanced by
`i` and the counter holds `count - i` on entry. Exactly one byte crosses
from source to destination before the next test. The loop falls through
after exactly `count` iterations. The next loop inherits the advanced HL.
The resulting extents must cover the source exactly and match each
destination, without overlap or 16-bit cursor wrap.

The caller establishes the memory mapping, permissions, stack separation
and absence of aliases or asynchronous changes. The check covers this
interval only. It does not discover loops, infer buffer sizes, inspect
the data or establish that the interval is reached.

### SM83 mapped copies and padded prefixes

`Proof::verify_mapped_copy` extends a single counted copy with a forward
decision between the HL postincrement read and the DE store. The caller
supplies an independent byte mapping. For every one of the 256 possible
inputs, follow the edges selected by comparisons of A, checking the value
of A at the store. No path can skip the store, touch a second byte or
change either cursor inside the decision. The usual copy bounds and
counter rule then lift this result to every position. A mismatch reports
the input byte and both output bytes.

`Proof::verify_padded_prefix` checks a read-only validation idiom. HL
walks a declared source, B counts remaining bytes and C counts accepted
bytes. The first loop consumes successive values starting at a declared
byte. The first mismatch starts a second loop at the **same** byte.
Only the declared padding byte may occur from then on. The two classes
must be disjoint. Success requires a nonempty prefix and a full scan,
and leaves its length in C. All failures must reach the declared reject
PC. The proof checks the two loops, their exits and their setup against
the typed instructions. It requires a stable, ordinary source, including
the repeated read at the boundary.

These claims can be composed for the same input bytes. The caller must
establish that both routines see the same data and mapping when using
one routine's result as a precondition for the other.

### SM83 word routes and padded word scans

`Proof::verify_word_routes` checks a forward decision whose input is a
16-bit word. A holds the high byte and a named register holds the low
byte. The caller supplies the expected first exit PC for each word.
Immediate comparisons, switching A to the low byte and direct branches
partition all 65,536 inputs. Loading the low byte leaves the previous
comparison flags intact. A mismatch identifies a word and both exits.
The result is conditional on those input registers at the interval entry.

`Proof::verify_padded_words` establishes these inputs in a counted scan.
On entry C holds the length of the used prefix. At iteration k, D is k,
B is the number of remaining words, and HL points at the low byte of
word k. After reading both bytes, saving AF and comparing D against C,
both arms restore the high byte. For k < C the word must satisfy the
caller's predicate. For k >= C it must equal the declared padding word.
Only accepted words advance HL to the next pair. Failure exits at the
declared reject PC and success falls through after the final word.

The source must be stable, little-endian and disjoint from the stack.
The caller binds C to a length within the word count, for example with
an adjacent padded prefix proof of the same count. Check both exit
handlers separately. This reasoning does not enumerate combinations of
whole buffers or assume which combinations arise at runtime.

### SM83 counted byte fills

`Proof::verify_byte_fill` checks a routine prefix, a declared loop head,
an exact destination extent and a byte value. The prefix starts at the
frame entry, with no incoming edges, and ends immediately after the NZ
back edge. Setup initializes HL to the destination, B to the nonzero
byte count and A to the requested constant. The only branch in the
prefix must test the unique DEC B and return to the declared head.
No branch from outside may enter the prefix.

After `i` iterations HL points `i` bytes past the start, B holds
`count - i` and A still holds the supplied byte. Each iteration stores
A once through HL with postincrement and decrements B once, in either
order. NOPs are permitted. Fallthrough therefore follows exactly
`count` stores. The final increment must fit in 16 bits and the
destination must be disjoint from the checked code.

The same mapping, permissions, stack separation and alias assumptions
as for byte copies apply. The result describes the prefix at fallthrough.
Later writes and asynchronous changes require separate evidence.

### SM83 packed words

`Proof::verify_word_packing` checks a single-entry straight-line interval
against a list of pushed words and their low bit widths. Each push PC
and register pair must match. Both bytes must still come from that push
on every arrival. Keep this fact separately from the byte value, so two
different values saved by the same instruction can still be packed.
Pop, replacement, declared callee output and disagreeing joins invalidate
the affected evidence.

Read stack bytes through proved SP-relative HL addresses. Treat their bits
as independent variables, including bits above each requested width.
Register copies, nibble swaps, immediate AND and register OR preserve the
description of each bit as zero or a disjunction of inputs. A disjunction
of distinct bits cannot equal a single bit for all inputs. Require the
exact low-first, little-endian concatenation in stores via DE, one store
per byte in order, with DE advanced by the byte count. The caller supplies
a disjoint writable destination with room for the final cursor. This
per-visit proof leaves the values prepared before each push, iteration
count, initial DE and later writes to separate contracts.

### SM83 counted stores

`Proof::verify_counted_stores` checks successive loops sharing DE. The
caller declares each head, the ordered store PCs for one pass and the
exact destination span for all passes. The setup loads DE once and a
nonzero immediate B for each loop. Between loops, explicit increments
can leave holes. Check each span against the incoming cursor and the
product of the count and the number of store sites. Reject code overlap
and wrap, including after the final byte.

Cut the NZ back edge and check the entire body as one pass. At the head
of pass `k`, B is `count - k` and DE is `base + k * width`. Both arms of
every internal branch must agree on store progress at joins. A store
must use DE at the next byte. At the back edge DE must have advanced
by exactly the width and B and Z must still reflect a decrement of the
incoming B. Local pushes can save the count and cursor. Restore only
from the matching live word of the checked frame. Calls discard both
register facts and may replace only their declared stack results.

These invariants bound each store even on a path that stays in an
internal cycle. On fallthrough the destination spans have each been
written once per byte. Termination of inner work, the contents of the
bytes and the initial contents of holes are separate obligations.
Combine with a fill, a packing check or both on the same proof. The
caller establishes the mapping, disjoint stack, ordinary writable
memory and the absence of aliases or external writes to the output.

### Function contracts across calls

The optional `program_analysis::calls` checks are consumers of the closed
path and register analyses. They check a supplied collection of functions
as one unit. A declaration gives an entry, parameter bounds, preserved
registers, return facts and writable incoming stack bytes. A definition
also supplies its entire typed body. No summary is certified until **all**
definitions, call sites and dependencies pass. External declarations are
assumptions, identified separately even if they have identical contracts.
For a chosen definition, reachability includes the entry, its transitive
callees and the assumptions they use. It stops at each external entry.
Other supplied definitions and unused assumptions cannot inflate this scope.

The PSX convention uses R29 as SP, JAL or JALR linking R31 and JR through
R31. The SH-2 and SH-4 conventions use R15 as SP, BSR or JSR and RTS
through PR. All require a word-aligned stack, an explicit call alignment
and normally completing instructions. The generic profile
facts still classify JR as an indirect transfer. An unresolved call, tail
jump, conditional call, recursive component, missing target, overlapping
inventory or jump into a different function cannot certify a return.
For each concrete register-indirect site the value analysis must prove
its exact destination at the owner. Open interfaces require the additional
guards below. Each policy can take aligned immutable words separately
from executable code. SH-2 and SH-4 use the same PC-relative literal
rules as the register analysis. PSX reads a little-endian word
only with LW at a proven absolute address, still subject to load delay.
Reject a known store overlap with these words. The caller establishes
the supplied bytes, immutability and disjointness through all aliases
and external effects. The ordinary graph and liveness still stop at calls.

The SH-4 policy `verify_sh4_with_literals` takes explicit FPSCR precision
and transfer size. It requires the same profile and primary general and
floating-point banks throughout, including every slot and assumed return.
It supports R15 word frames, PR and general register saves, and single-lane
FMOV pushes and pops. The store predicate covers other writes. An
external function must honor all supplied register and stack guarantees.

`Function::with_local_jumps` gives exact owner and destination addresses
for non-linking JR through a register other than R31 or JMP through a
general register. The register is sampled before the slot. The slot can
reuse it. The destination belongs to the same body. An explicit
`with_exit_jumps` site instead leaves the inventory at a specified aligned
continuation outside every declared body, entry, literal and tracked word.
It must restore SP and the incoming link and establish its output contract
after its slot. A body with such an exit cannot serve as a returning
callee. The caller must justify the external continuation and its required
state. General tail-call summaries remain unsupported.

The call slot must leave the architectural link pointing at the return
site and establish every input bound. Verify each body with fresh entry
identities and its declared input ranges. A return must use the incoming
link **before** its slot, with SP balanced, registers restored and output
claims established **after** it. Pending results cannot cross either
boundary. At an internal join keep the union of possibly pending loads
and require the next instruction to avoid every such register except
where a PSX merge input has a proved bypass on every affected edge.
This relaxation is local to function contracts. The single-routine
readiness and value checks still require identical pending locations.
Only architectural constants, SP, declared preservation and
declared outputs survive a call. Substitute entry-relative outputs using
the callee's actual inputs at the end of the slot, simultaneously. Numeric
joins round outwards to a finite set of bounds from the contracts. Unequal
symbolic values become unknown. No bound removes a branch.

In the PSX function policy an immediate less-than test or an unsigned
comparison with a proved constant register followed directly
by a branch on a nonzero result can bound the tested unsigned value on
the taken edge. A signed comparison additionally requires the entire
incoming interval to be nonnegative. Distinct operands, an unchanged
source through the branch slot and distinct destinations are required.
The comparison limit supplies a finite join landmark. This uses existing
PSX value and control facts. No other profile inherits this comparison
rule. All profiles keep the same instruction and completeness gates.

Both function conventions accept optional (cursor, index, stride)
queries for word registers. This is a request to track an affine relation,
never a bound supplied by the caller. Infer the intercept from simultaneous
constants and track the difference between the cursor and the scaled index
modulo the register width. Only known increments, unchanged registers and
agreement at joins retain this relation. Drop it on unmodeled changes.
An unsigned interval follows only when the corresponding products and
sums fit. Keep index registers independent of all selected cursors to
preserve finite widening. The consumer must still check the entire access
width and any allocation boundaries.

Track private saved words by signed offset from entry SP. Only recognized
stack adjustments and aligned accesses inside the live frame or declared
incoming area are admissible. A copied SH-2 frame pointer can address
a proven local longword or restore SP within the live frame, provided
its entry-relative offset still holds. Partial writes invalidate an entire
saved word. Dropping a frame, lending an outgoing argument area or exposing
scratch to a callee discards the affected facts. Incoming argument bytes
are never evidence of a private save. A separate, explicitly declared
output word can hold a register saved on behalf of the caller. It is
outside the incoming argument area and starts unknown. Every return must
leave the exact entry value there. The caller must own that entire word
in its live frame and substitutes the register value at callee entry.
No intervening bytes are implicitly lent. Stack depths must agree at joins.
The checked peak includes each caller's live frame at that call plus its
callee's peak. A reachable external assumption precludes a total bound.

The consumer establishes valid, disjoint code and stack placement, entry
alignment, stable data and all aliases, including pointers passed into
callees. It must explicitly admit other stores as disjoint from protected
words and account for any exposed scratch. The checks do not infer
arbitrary memory contents, certify an external implementation, establish
termination or model asynchronous interference.

Selected PSX comparisons yield at most one, and unsigned byte and
halfword loads provide width bounds once ready. The
[call composition test](crates/program-analysis/tests/call_closure.rs)
enumerates 2,916 combinations of leaf results, interface limits, saved
link positions and writable argument areas. It independently checks
inclusion of every declared output in the next function's input domain
and disjointness of the link from all writable bytes.

These policies use the existing word register models and mandatory slot
checks. V30 and W65C816 call frames use different segmented, width and
stack rules. They retain their existing register and hook checks. Other
profiles do not opt into either convention by sharing an opcode or word
size. No profile instruction, semantic fact, encoding or completeness
gate changes.

### Object field reads

`Function::with_field_reads` binds a word load to a register at function
entry plus a signed byte offset and names the destination and its consuming
instructions. The address must resolve exactly before the load. Every path
reaching each named use must carry that definition in the same register.
A use must read the register unconditionally. A read followed by a write
in one instruction consumes the old value. Replacing the register or
returning from a call ends this evidence. A join retains only definitions
that agree on all incoming paths. Mandatory slot and load delay rules still
apply.

The supported loads are PSX LW and SuperH MOV.L with a register, a
displacement or an R0 index. The declared base and destination must be
general registers other than SP, the link and architectural constants.
The displacement is a multiple of four. Load sites are unique within
a body, with a nonempty list of distinct uses in that same body.

The caller supplies a valid aligned object and the intended field layout.
Reading a particular address proves neither its contents nor the identity
of the last writer. A site requirement does not prove that the site runs
on every invocation or what a later computation does with the value.

### Object field updates

`Function::with_field_updates` links a declared field read to a particular
store. Between the two, the loaded register may undergo explicit constant
additions. A SuperH test may read this register and other general registers
and write only T. Its result is outside the update contract. The verifier
adds the deltas modulo 2 to the power of 32 and
requires the resulting register to supply one full word to the original
entry-relative address. The interval is straight-line and excludes branch
slots, side entries, intervening memory accesses and calls. Unresolved
addresses and unsupported operations fail. The existing store policy still
has to authorize the destination and account for other aliases.

This is a local read, compute and store relation. It does not promise
atomicity, an initial value, persistence after the store, or visibility
to other code.

### SuperH field routes

`Function::with_field_routes` checks the first declared destination
reached from a particular field load, conditional on reaching that load.
Each query specifies either the loaded word or the result of a declared
update of that word. In the latter case the comparison must see the same
value as the store, even if the store intervenes between test and branch.
Adding a fixed word modulo 2 to the power of 32 is a bijection, so the
updated value also ranges over all words. The caller supplies disjoint
inclusive ranges of raw 32-bit values and a destination for the remainder.

Use the checked body's edges. Interior edges must go forward, with no
side entry. Stops may be earlier in the body but never in a delay slot.
Allow BT and BF using one reaching T definition, BRA with a NOP slot,
and straight-line work preserving the tested register and T. Exclude
calls, other stores and transfers. Compare against a sign-extended EQ
immediate, zero (PL or PZ) or a proved register constant (EQ, GE, GT,
HS or HI). Split the domain at the sign bit, at each comparison constant
and its successor, and at every requested range boundary. All comparisons
and the expected destination are constant on each resulting interval.
Check one representative of every interval, retaining both edges in the
ordinary call verification. No reachable state set, eventual execution,
or effect after the first destination follows from this check.

### SuperH comparisons between loads

`Function::with_comparison_routes` applies the same first-destination
rules to two independently varying loads on SH-2 and SH-4. Name each
load by its PC and result width (sign-extended MOV.W or full MOV.L).
The earlier load starts the decision. Require straight-line control
through the later load, two distinct destination registers and a live
definition for each operand. The caller proves the addresses, alignment
and table layout separately. These checks do not assume a memory value.

Compare the two loaded words in either operand order with EQ, GE, GT,
HS or HI. Each branch must receive T from a unique such comparison.
The claim supplies a signed or unsigned ordering and a first destination
for less, equal and greater. For equal sign bits the two orderings agree.
For differing sign bits the orderings are opposite and determined by
which operand has the sign bit. These five cases exhaust every joint
outcome of the supported predicates. Zero, one and minus one suffice
to witness them even for sign-extended halfwords. A counterexample
identifies both loads, both words and both destinations. This does not
establish that a particular pair occurs during execution.

### SH-4 call arguments and converted fields

`verify_sh4_call_setups` adds obligations to the SH-4 call proof in
primary-bank single precision and single transfer mode. A setup is a
straight-line interval through a call and its delay slot. Control may
enter only at the first instruction. The target is sampled at the call,
the argument registers after the slot. The check uses the final incoming
register facts at each instruction and never refines the call graph.

Name integer inputs by entry register or by load PC and width. Byte
and halfword loads sign-extend. Full words keep their bits. Copies
preserve origin, and additions of proved constants accumulate modulo
2^32. For a converted field, prove that this integer reached FPUL, that
FLOAT produced the stored single lane and that a four-byte FMOV wrote
the declared entry-relative offset exactly once. All stores in the
interval must be accounted for. Other writes discard affected facts,
including aliases. A match establishes the conversion and its source,
without predicting a floating-point result or exception behavior.

The caller proves the load addresses, alignment, mapping, valid objects,
physical disjointness and ordinary completion. The pointed-to data and
the callee's behavior after entry are separate obligations.

### SH-4 constant field initialization

`verify_sh4_initialized_calls` extends the same interval through the call
slot with required 32-bit field values. Each store must satisfy exactly
one declaration, either a constant bit pattern or a conversion from a
named integer. Keys are disjoint across both sets. A constant store
requires an unconditional MOV.L or single-lane FMOV, a proved address
relative to an entry register and a known source at the store PC.
The ordinary caller-supplied store policy still applies.

The constants come from incoming register facts after joins and call
effects. A value set before an earlier call needs a preservation guarantee
or another proof of its value on return. FLDI0 and FLDI1 supply exact
single-lane bits. No floating-point arithmetic or equivalence between
different bit patterns is inferred. Proving an interval after a call
requires the caller to anchor its start to the return site and account
for writes outside the interval.

### Register operands across calls in a region

The word-stack policies for PSX R3000A, SH-2 and the four SH-4 PR/SZ
profiles can check a region and all of its callees in one proof. This
lets a consumer check a prefix of an interrupt routine without giving
that prefix a subroutine return contract. The region starts with fresh
register identities and aligned SP. It must reach its declared ordinary
continuation with balanced SP and no pending result. It cannot be used
as a callee. All callees must have definitions. Their existing call,
stack, store, literal, preservation and return obligations still apply.
The continuation is separate from the supplied bodies and literals.

The proof reports the region's register operands by instruction address.
A register read sees the joined value before the instruction. Unread
locations have no value in that observation. This excludes unavailable
pending results on PSX. A call samples the target at the owner, applies
the callee contract after the slot and resumes only at the exact return
site. Other incoming paths to that site join independently. The facts
are conditional on normal completion from the stated entry. Starting
at a different entry needs its own proof. No names or assumed return
edges provide register values.

### Writable words and guarded callbacks

The optional word policy extends the two function conventions above.
It operates on an explicit finite set of aligned, disjoint four-byte
locations outside code and literal pools. A word starts as its own
symbolic entry value. The policy imports no initial bytes from an image.
It can distinguish a constant, an incoming register, an incoming word
and a value captured at a named call. Unknown values establish no equality.
At joins retain a source only on agreement. A whole-word exchange can
return the old word and install an argument in its return slot. Substitute
all outputs from a single pre-call state, taken **after** the calling
slot. Unspecified word effects forget the value, including at external
and callback boundaries. Verify the declared effects at every return of
each definition. As with register contracts, an external effect is an
assumption. A capture names the pre-call word returned by an exchange.
Revisiting its site must invalidate old copies before creating a new
identity. Stack copies follow the existing ownership and scratch rules.

Only exact, unconditional PSX LW/SW or SH-2 register-indirect MOV.L
accesses can transfer word identities. Reject overlapping partial,
ambiguous or unsupported writes. When a numeric address interval crosses
the end of the address space, conservatively include every word in the
possible overlap check. An unresolved store needs an explicit
disjointness assertion from the consumer. Physical aliases, memory
placement, interference from other execution contexts and reentrancy
remain consumer obligations. A lost source cannot certify a target.

A guarded callback is a separate, open edge. Require a load from the
declared word and a zero test on that very register on all incoming
paths. PSX uses BEQ against zero. SH-2 uses TST of a register with itself
immediately followed by BT or BT/S. Only the nonzero fallthrough can
carry the guard, after any mandatory slot. No source overwrite, word
replacement, call or bypass may intervene. Check the register before
the indirect call slot and the interface after it. Both branch arms
remain in the graph. A known nonzero address at a detour entry, inside the current routine,
inside a declared data word or at an invalid instruction alignment
contradicts the assumed external interface. Separate checks of other
routines do not identify them as implementations of the interface.
Record the site, word and caller depth separately
from calls with a known callee. Any such edge prevents a total stack
bound. A concrete call through a writable word still requires proof of
its **exact** value under the ordinary indirect call policy.

This is a consumer of the existing memory, control and register facts.
The optional external-call classification is profile-independent. Only
the two word-stack policies implement these word and guard idioms.
All other profiles retain their existing boundaries. No instruction
classification, encoding denominator, semantic table or completeness
gate changes. These checks do not enumerate possible writers outside
the inventory or establish which callback, if any, will run.

### SH-2 longword selection and word stores

Two local checks consume placed SH-2 instructions. Each starts at a
declared independent entry outside a delay slot, assumes normal completion
and uses immutable, big-endian literals supplied separately from text.
The caller establishes the mapping including aliases, checks incoming
edges and is responsible for live registers and the destination code.

* A selector reads one aligned longword through a known address. PC-relative
  loads supply constants. CMP/EQ feeds an adjacent BT or BF that skips one
  replacement of the jump register. Check its value on each edge before
  the join, then the common JMP and NOP slot. Equality with one exact key
  and its complement partition all 32-bit inputs. A matching word says
  nothing about the rest of the object or which destination is available.
* A single MOV.W load starts a chain of operations on the low 16 bits.
  Track copies, unsigned multiplication through MACL, addition and masks
  from exact PC-relative word literals. Each operand comes from the required
  step or the named entry register. The final MOV.W must store the last
  result at the declared register or sum of registers, optionally in the
  slot of a BRA to a declared exit. Word sign extension and overflow above
  bit 15 cannot affect the low bits for these operations. No other write
  to memory is allowed. The caller checks the data addresses, alignment,
  disjointness and the origin of the entry values.

These checks reject unsupported fragments. They add no dynamic targets
to the ordinary graph and make no claim about invocation or coverage.

### Z80 byte routes

`dispatch::Z80ByteRoutes::from_bytes` accepts canonical contiguous code at
a logical 16-bit address, with a representable exclusive end. All instructions
must be reachable in the ordinary graph. Internal targets must be later
instruction starts. The accepted transfers are direct JP, JR, conditional
forms of both and sequential fallthrough.

The [register rules](crates/program-analysis/src/profiles/z80.rs) use the
[Zilog CPU manual](https://www.zilog.com/docs/z80/um0080.pdf), in particular
the flag register and 8-bit arithmetic groups. `prove` binds distinct
primary bytes or documented flags and follows only decisions established
by their incoming values. Unknown storage contents supply no facts.
One byte store through unmodified entry HL is allowed per case. The result
keeps the value at that store separately from later register changes.
The caller checks the intended exit, live values, preserved registers,
case coverage, isolation of the store from the code and the actual bank
or device selected by the write. No mapper state is inferred.

### MC68000 indexed longwords

`alignment::verify_m68000` derives the logical address and direction of a
scalar access including a signed brief index. Byte transfers allow odd
addresses. Words and longwords require even addresses. A span crossing
the 24-bit bus boundary is rejected. The consumer maps logical aliases.

`dispatch::M68000WordTable::verify` checks a three-instruction lookup.
It requires one immediate LSL.W and one immediate MOVEA.L, followed by
a word-indexed MOVEA.L. It binds each admitted ID independently and checks
that the decoded access covers exactly its four-byte slot. Keys come from a
contiguous zero-based domain of 1 to 8192 entries. The consumer must verify
the ID source and range, actual table contents and uses of the loaded value.

### Bounded PSX jump tables

The local dispatch check starts at a positive immediate SLTIU and an
adjacent BEQ that sends a false result to an explicit default. The
selector and flag are distinct. This partition is over all 32-bit
selector values. Enter at the comparison with no pending load, and
check the branch slot on both arms. After the guard, a straight-line
address calculation must load exactly the selected little-endian table
word, observe the load delay, and use that register for a non-linking
JR. The jump has its own mandatory slot. Check the address separately
for every in-range selector with the ordinary typed value analysis.

The caller supplies the exact immutable table bytes, their address, and
the expected destination of every row in order. Several rows may enter
the same code. Reject truncation, extra rows, misalignment, wrapping
extents and overlaps between code and data. Report absolute destinations
as stored. A virtual alias of the dispatch code never rebases the table
contents. The caller owns physical placement, stack isolation, alternate
entries and the semantics of each destination.

This establishes a finite mapping at a particular guard. It neither
proves which selector occurs nor closes an indirect exit in ordinary
flow, liveness or the function policy. No other profile, encoding,
instruction semantics or coverage denominator changes.

## Semantic coverage gate

A profile exposes this protocol only after an independent source-derived semantic denominator covers every instruction form in that exact profile.

The gate is a reviewed body of evidence with three distinct roles:

1. an independent source-derived denominator establishes the exact profile boundary and reaches every admitted form and required context;
2. the exhaustive production rule mapping is reviewed against the architecture source for the meaning of each denominator entry;
3. source-focused behavioral tests preserve the architecture distinctions most likely to be lost by refactoring.

The combined evidence must establish:

1. every source-listed form has one auditable semantic rule covering every required profile and context combination;
2. all explicit and implicit architectural location accesses are represented;
3. all control-transfer, delay-slot, predication, trap, wait, stop, and instruction-set-exit cases in scope are represented;
4. every static reference follows the architecture's placement and address rules;
5. forms inherited from a related profile are rechecked against the exact profile boundary;
6. forms with no access, transfer, or reference are explicitly present in the denominator.

An exhaustive Rust match ensures that implementation variants are handled; it is not the independent denominator. A test that only calls `semantics` for every source entry proves total dispatch but not correctness. Tests derived from the same production table are mirror tests and do not establish semantic completeness. Repeating the complete production table as expected test output is not a substitute for reviewing the semantic rules against the architecture source.

## Workspace adoption rule

The shared vocabulary and every applicable profile migrate as one reviewed workspace change. The migration removes older profile-specific public models and updates their consumers; it does not leave permanent aliases with different meanings.

No consumer-specific method lands before this protocol. No profile may publish a partial semantic table under the common API. Architecture-specific exclusions are recorded in the profile design and enforced by types or fail-closed errors rather than undocumented omissions.

If implementation work exposes a contradiction or missing concept, the implementation pauses and triggers the whole-design review required by [Congruence](DESIGN.md#congruence). A local API addition, profile exception, or implementation-shaped test cannot close that review. The common protocol, every applicable profile design, consumer obligations, and coverage gates are reviewed together before implementation resumes.
