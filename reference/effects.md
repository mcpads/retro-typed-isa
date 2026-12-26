# Instruction effects

[Static semantics](../SEMANTICS.md) · [Decode an instruction](../API.md#decode-one-instruction) · [CPU profiles](../PROFILE_SEMANTICS.md)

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
- `delay_slot` identifies the analysis point that executes before the transfer takes
  effect and states which control-flow outcome executes it. This distinction
  preserves annulled or branch-likely slots.
- If a delay-slot instruction can change required semantic context, a target,
  fallthrough, or return site after that uncomposed slot must carry a conservative
  unknown context. Sequence analysis may replace it only with context derived by
  analyzing the actual slot.
- `ControlTarget::Indirect` means that the instruction names a runtime-derived
  target. Its profile-owned value preserves the known pointer and
  instruction-set-state rules; it does not mean that analysis failed.
- `Transfer` covers every non-linking branch or jump; direct versus indirect target
  and the presence of `fallthrough` carry the static distinction without importing
  mnemonic families.
- `LinkedTransfer` means that the instruction itself establishes an architectural
  return site. `return_site` is the logical continuation used by the matching return
  rule, not necessarily the raw value stored by the processor. An ABI convention or
  mnemonic alias must not turn an ordinary indirect transfer into a linked transfer
  or return.
- A discarded link establishes no return site. Keep the original encoding
  and target, report `Transfer` and omit the `ReturnSite` edge. An actual
  link to a writable register remains a `LinkedTransfer` even if the ABI
  does not use that register. Separate call proofs still check their own
  link location, slot and return convention.
- `Return` is reserved for a dedicated architectural subroutine-return form.
  `ExceptionReturn` is reserved for a dedicated exception-return form. Their
  indirect-target values preserve the stack, link, saved-PC, or state-restoration
  rule that supplies the destination.
- `Trap` is a synchronous instruction-caused boundary. Asynchronous interrupts are
  not instruction control flow. A statically known vector rule or resumption site is
  preserved even when the final handler address requires runtime state.
- `ProfileExit` identifies a documented transfer to an instruction set outside the selected profile.
- `Wait` resumes at its stated location after an external event; `Stop` has no
  architectural resumption except through the profile-owned reset or restart
  boundary.

A conditional transfer or boundary has both a non-`Continue` action and a
fallthrough. A predicated instruction whose transfer may not occur uses the same
rule. `Continue` requires a fallthrough and no delay slot. Profile-specific
control-flow enums, boolean `conditional` fields, and separate direct/indirect
variants must be replaced by this result rather than kept as competing public
models.

`ControlFlow::trap_occurrence` returns `None` when no trap is possible.
A trap with an ordinary fallthrough is conditional. A handler's saved
resumption point alone does not provide a non-trapping path.

`Trap` covers instruction forms whose architectural purpose explicitly invokes or
checks for a synchronous exception, such as software-interrupt, trap-on-condition,
breakpoint, and illegal-instruction forms accepted by the profile. General data,
privilege, alignment, coprocessor-availability, and memory faults are not
control-flow edges in this protocol. Adding a fault model would require a separate
common design and whole-workspace review.

## Architectural location accesses

Location accesses report possible architectural reads and writes when an instruction
reaches execution. They do not calculate values.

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

A read-modify-write instruction reports both a read and a write. `Conditional`
records architectural predication or an instruction-defined condition; ordinary
fault behavior is not modeled as conditionality.

Each profile's location vocabulary must cover:

- explicit register operands;
- implicit general, special, status, link, and stack locations;
- architectural address-register updates;
- register banks and individually meaningful status fields where the source distinguishes them;
- symbolic memory locations, including width and addressing form when those facts are statically known.

`Same` means the two values name the same set of architectural storage bits.
`Overlapping` means their sets intersect but are not equal. `Disjoint` is a proof
that they do not intersect. `Unknown` means the static facts cannot decide, and
consumers treat it as possible overlap.

Partial registers, register pairs, banked registers, floating stacks, vector lanes,
and symbolic memory must not be treated as independent merely because they have
different operand names. The relation is part of the common protocol even though
each profile owns the location representation.

`RelativeBytes` compares short byte ranges derived from a common base
in a 32- or 64-bit address space. `ByteSelection` uses increasing memory
address order. The profile selects the block, element size and direction.
With unknown base alignment, the helper compares every possible residue
and returns `Unknown` when the relations differ. It does not establish
base equality, address translation or device aliasing.

The program counter is represented through control flow rather than duplicated as an
ordinary storage write. Device registers reached through memory-mapped I/O remain
memory locations; the device behavior behind them is outside this workspace.

Queries such as `may_write(location)` or `written_registers()` may be provided as
views over `location_accesses`. They must not maintain independent instruction
tables.

## Static references

A static reference exists only when placement and typed operands establish a
non-control address without runtime register values.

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

PC-relative literal loads, absolute memory operands, address-producing instructions,
and immediate block-transfer endpoints may produce static references. `Address` does
not claim that the referenced bytes are data; executable-region ownership belongs to
the consumer. Register-indirect memory access still appears in `location_accesses`,
but it does not invent a static target. A separate value-analysis layer may refine a
symbolic access after proving a register value; that derived result is not
retroactively an ISA fact.

Code targets used by the instruction's control action are owned by `control_flow` and are not duplicated as static references.
