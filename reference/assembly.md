# Checked assembly

[Typed ISA protocol](../ISA.md) · [Placement guide](../guides/analysis.md#place-code-and-declare-inputs) · [Entry modes by CPU](../PROFILE_SEMANTICS.md#entry-mode-convergence)

A checked assembler owns labels, declared data, instruction placement, and exact
lowering for one profile. It resolves labels to `CodeLocation`, rejects
unrepresentable or misaligned targets, and keeps declared data structurally distinct
from executable instructions.

An assembled instruction span records both its output offset and architectural code location:

```rust
pub struct InstructionSpan<C, I> {
    pub offset: usize,
    pub location: C,
    pub bytes: InstructionBytes,
    pub instruction: I,
}
```

The output offset indexes the assembled byte buffer. It is not an alternative architectural address.

Every checked assembler exposes this same base span through `instruction_spans()`.
Profile-specific placement evidence does not change the span shape: W65C816 width
state, SH-4 FPSCR state, and V-series control-flow analysis are exposed separately
and refer back to the same instruction offsets and code locations. A length-only
span, a typed-instruction-only list, or a profile-specific placement value cannot
substitute for this contract or be published under the `InstructionSpan` name.

Instruction progression is profile-owned. An assembler or verifier must fail closed
when advancing would violate the profile's alignment, representable range, bank,
segment, or explicit decode-state boundary.

HuC6280, RP2A03, SM83, W65C816 and Z80 resolve relative labels with the
same wrapping 16-bit program counter used for numeric displacements.
The signed distance must fit the instruction's field. W65C816 keeps the
program bank fixed, including for BRL and PER. A wrapping successor does
not permit an assembled byte extent to cross its placement boundary.

For i386, the final occupied byte can use the maximum offset of the selected
Code16 or Code32 window. Additional bytes or a label beyond that position
fail placement. Placed decoding, encoding and static semantics enforce the
same bound. Exhaustive matches on the placed codec errors must handle
`LocationOverflow`. Consumers matching profile facts exhaustively must also
handle W65C816 `RegisterLocation::XHigh` and `YHigh` and the immediate
`Reference::Port` variant on i386, V30 and V30MZ.

## Resolved labels

Every assembled-program type, including separate ARM and Thumb results, exposes
`resolved_labels() -> &[ResolvedLabel<CodeLocation>]` using the shared core type:

```rust
pub struct ResolvedLabel<C> {
    pub name: String,
    pub offset: usize,
    pub location: C,
}
```

The inventory contains all user-defined labels once, sorted by name. Distinct
names may bind the same position. Offsets count the complete output, including
data, padding and literal pools, and are recorded during layout. Architectural
locations follow the profile's checked placement rules. `label_location(name)`
is a lookup over these bindings; existing Allegrex and R5900 `labels()` maps are
compatibility views of the same resolution.

A label may name an instruction, data or a representable end position. Its
presence does not certify an executable entry. An end label must not overflow or
wrap to another address. `Debug` output is not a label interface.

## MC68000 symbolic branches

The [MC68000 assembler](../crates/m68000/src/assembler.rs) keeps
`bra`, `bsr` and `bcc` at Word. Use `branch(kind, size, label)` with
`BranchSize::Byte` to require a two-byte encoding, `Word` for four bytes,
or `Auto` to permit either. The assembler finds the least widths satisfying
the symbolic ranges in this contiguous, fixed-order source. It checks the
resulting direct destinations against the final labels and the ordinary
local control rules. DBcc keeps its word field.

If any site uses Auto, declare every movable branch by label. Numeric
PC-relative instructions, including indexed effective addresses, are
rejected. Absolute addresses remain fixed. Check their intended bindings,
external references and any use of a return address as data separately.
See [the placement proof and counterexamples](../verification/branch-layout.md).

## Local direct control

Before returning success, every checked assembler checks direct `Transfer` and
`LinkedTransfer` destinations against its own output. Control classification and
target calculation reuse the profile's static-semantic rules. Symbolic and
numeric operands receive the same check. A local destination must begin a declared
instruction; an operand byte, data, padding or a defined end is rejected.
Architectural address identity and progression remain profile-owned, including
bank and segment identity. An undefined destination outside the output is an
external obligation, not a verified entry.

The entry-state check covers state explicitly selected by assembly. W65C816
compares the full emulation/native and M/X mode, or admits an explicitly declared
mode through the [validated entry prologue](#explicit-entry-modes). ARM assemblers compare
the arriving ARM/Thumb state. SH-4 composes the actual taken delay slot's FPSCR.PR/SZ
transition before comparing the destination, and checks the slot's own declared
state. VR4300 requires a supplied ordinary slot that does not invalidate its
selected Status.FR profile. Unavailable required arrival state is refused.
Profiles without a declared varying entry state still enforce local instruction
boundaries. Semantic context not asserted by assembly is not replaced by an
invented known value or certified as preserved.

Outside an explicitly declared prologue, these checks do not prove fallthrough
assumptions. They do not prove eventual call returns, indirect targets,
trap/interrupt entry, external routines or cross-object linking.
A call's return site is not a callee preservation summary. Without an explicit
entry-mode declaration, a prologue's single declared entry state must match,
even if its first opcode is mode-independent. Assembly
annotations do not change machine state or override a contradictory incoming
edge. Data references and addresses of indirect-control pointers remain distinct
from direct destinations.

Failures use `LocalControlError<C, S>` with a `LocalControlSite` (source offset,
source and target locations, `DirectControlKind`), destination label names and a
`LocalControlFailure`: `NotInstruction`, `StateMismatch { arrival, required }`,
`UnadmittedState { arrival, admitted }`, or `UnavailableState`. Profile errors
expose this as `LocalControl`; V30MZ retains its existing base-assembler error
wrapper. No per-edge success report or public
instruction-analysis-point inventory is implied by these diagnostics.

This strengthens assembly admission: previously accepted local transfers into
data, defined ends or incompatible states now fail. Existing byte codecs and
standalone placed-byte verifiers do not acquire this assembler inventory check.
Construct MC68000 programs through `Assembler::assemble`; its result now retains
private label bindings and cannot be constructed by an external struct literal.
Generic PowerPC assembler users must also supply the profile's `StaticSemantics`
implementation alongside `TypedIsa`.

## Explicit entry modes

A profile with known straight-line mode convergence can validate an explicit set
of entry modes. The common result is `EntryModes<C, S>`:

```rust
pub struct EntryModes<C, S> {
    pub entry: C,
    pub settled: C,
    pub modes: Vec<S>,
    pub settled_mode: S,
}
```

W65C816 implements this capability through
`declare_entry_modes(entry_label, modes, settled_label)` and exposes successful
records through `entry_modes()`, ordered by entry address. For example, a native
M8/X16 and M16/X16 entry may share a `SEP #$20` prologue whose settlement label
names the following M8/X16 instruction. The declaration emits no bytes and does
not change the mode used to lower source instructions.

Both endpoints must name instructions, with settlement at or after entry. The
mode set must be nonempty; repeated modes are deduplicated in declaration order.
Two declarations at the same entry address, including aliases, are rejected.
Every declared mode is validated even without a known incoming edge. Numeric
targets and label aliases use the same address-bound admission. A direct arrival
outside the set is rejected even if it matches the entry's lowering mode.
Intermediate prologue instructions retain their own entry rules.

For each admitted mode, all emitted spans before `settled` must be contiguous and
decode to the same typed instruction and exact extent. Their static accesses and
references must agree with those under their lowering modes. Control must be
ordinary fallthrough with known successor mode; calls, branches, returns, other
control boundaries, data and unknown transitions are rejected. Actual modes are
propagated through profile semantics, never reset by source assumptions. At
`settled`, the derived mode must equal that instruction's declared mode. The
settlement instruction itself is outside the prologue check. An empty prologue
therefore admits only the already-matching mode.

This establishes instruction identity, static-effect agreement and mode
convergence within the declared interval. It does not establish runtime value
equivalence, infer the actual modes of external callers, or prove fallthrough
elsewhere in the program. W65C816 REP/SEP normalize M/X while preserving E;
native M8/X8 and emulation are distinct modes.

Invalid declarations produce `EntryModeError<C, S>` with the entry, failing
location, initial mode being tested (absent for layout errors), and an
`EntryModeFailure`. Reasons distinguish empty/duplicate declarations, invalid
ranges or instruction boundaries, encoding/effect mismatch, unsupported control,
unavailable state and failure to reach the settled mode. W65C816 exposes this as
`AssemblerError::EntryMode`. The new error variants require updates to exhaustive
error matches; unannotated assembly retains its existing admission rules.

W65C816 is currently the applicable profile. Other assemblers do not expose this
capability: their selected modes either lack a known straight-line convergence
rule or are fixed by the assembler profile. The
[profile applicability review](../PROFILE_SEMANTICS.md#entry-mode-convergence)
states these boundaries. Shared types do not imply unsupported capabilities.
