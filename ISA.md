# Typed ISA Protocol

This document defines the CPU-independent static protocol implemented by each exact ISA profile. It applies the project-wide [design principles](DESIGN.md) to byte identity, placement, and checked lowering. Static instruction meaning is defined separately by the [static semantics protocol](SEMANTICS.md).

## Exact profile

One protocol implementation represents one exact processor, extension scope, byte serialization, and decode state. Family names, consoles, host file formats, and consumer defaults are not profiles.

State that selects instruction identity or extent is explicit in the profile type or its required decode input. ARM and Thumb, Intel code-16 and code-32, W65C816 M/X widths, SH-4 FPSCR.PR/SZ, and VR4300 Status.FR therefore cannot rely on implicit defaults.

`PROFILE_ID` is a stable identity for this exact boundary. It is not a completeness certificate or a package version.

## Core types

The common byte-oriented capability has this conceptual shape:

```rust
pub trait TypedIsa {
    const PROFILE_ID: &'static str;

    type Instruction;
    type Form;
    type CodeLocation;
    type DecodeError;
    type EncodeError;

    fn form(
        instruction: &Self::Instruction,
    ) -> Result<Self::Form, Self::EncodeError>;

    fn decode_one(
        source: &[u8],
        at: &Self::CodeLocation,
    ) -> Result<DecodedInstruction<Self::Instruction>, Self::DecodeError>;

    fn encode_one(
        instruction: &Self::Instruction,
        at: &Self::CodeLocation,
    ) -> Result<InstructionBytes, Self::EncodeError>;
}
```

The profile owns every associated type except the shared byte wrappers. Related first-party profiles may reuse a type only under the ownership rules in [Design principles](DESIGN.md#ownership).

## Instruction identity and form

`Instruction` preserves every typed operand and encoding choice required for exact lowering. Distinct source encodings remain distinguishable when their identity matters for analysis or round-trip preservation, even if an assembler normally selects one canonical form.

`Form` is the operand-independent source form used for coverage and dispatch. It is not a substitute for the placed instruction and does not imply that every operand combination is valid.

Opaque raw bytes, unknown operation fields, emulator callbacks, and third-party instruction values are not executable `Instruction` variants. Source bytes that do not decode within the profile remain rejected source evidence.

## Code locations

`CodeLocation` is an architectural executable location, not a host file offset or universal address integer. Its representation preserves every fact required for instruction placement and target calculation, including alignment, wrapping rules, banks, segments, or address-space identity.

Examples include bank plus program counter, segment plus offset, a logical PC plus its narrower bus projection, and an aligned flat virtual address. A profile may use an integer only when the architecture establishes that it fully identifies a code location.

The common protocol never defines a packed integer convention for richer locations. File mapping, ROM banks, executable sections, overlays, and disc extents belong to consumers and must convert to a profile location explicitly.

The common protocol also does not define universal location arithmetic. Sequential placement and decoding advance according to the exact profile's alignment, overflow, wrapping, bank, segment, and address-space rules. That checked progression belongs to the profile assembler or verifier; it must not be approximated by adding a byte length to a packed integer.

Public APIs use `CodeLocation` and `location` for architectural instruction placement. `address` remains appropriate only for an architectural address operand, an address calculation, or an independently named non-code address-space fact. Compatibility aliases must not leave two public names for the same code-location concept.

## Exact bytes

`InstructionBytes` contains the non-empty bytes occupied by exactly one accepted instruction. `DecodedInstruction` binds one typed instruction to the exact source bytes consumed from the beginning of a caller-supplied slice.

Trailing input is allowed when decoding one instruction. Truncation, misalignment, address overflow, unavailable decode state, and invalid placement are structural errors. They are not rejected instruction classifications and must not be recovered as executable raw bytes.

Encoding validates the same exact profile boundary as decoding. Successful encoding proves that the typed instruction is executable at the supplied architectural location and yields its exact serialized bytes; it does not prove source preconditions or authorize a write.

## Rejected encoding classification

Lossless rejected-byte classification is separate from strict decoding and is exposed only when the architecture establishes the rejected source extent:

```rust
pub enum ClassifiedEncoding<I, R> {
    Instruction(DecodedInstruction<I>),
    Rejected {
        source: InstructionBytes,
        reason: R,
    },
}
```

`R` is profile-owned and source-bound. A generic unknown reason must not hide an incomplete encoding catalog. Each profile declares one policy in [CPU profile semantics](PROFILE_SEMANTICS.md):

- **Exact encoding** binds both accepted and rejected results to an architecturally justified complete byte extent.
- **Selector classification** classifies an opcode or first-word selector for source coverage but does not claim a lossless stream unit.
- **Strict decode only** exposes no rejected-byte recovery unit because a variable-length failure has no architecture-defined extent.

Classification never creates an executable instruction or decides that rejected bytes are data.

## Static meaning

An accepted, placed instruction may implement the common [static semantics protocol](SEMANTICS.md). Its analysis point contains the code location, exact decode profile, and minimal semantic context needed to interpret successor state and physical storage.

Static meaning is total only after the profile passes an independent semantic coverage gate. Encoding completeness does not imply semantic completeness, and the byte protocol remains usable without publishing a partial semantic table.

## Checked assembly

A checked assembler owns labels, declared data, instruction placement, and exact lowering for one profile. It resolves labels to `CodeLocation`, rejects unrepresentable or misaligned targets, and keeps declared data structurally distinct from executable instructions.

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

Every checked assembler exposes this same base span through `instruction_spans()`. Profile-specific placement evidence does not change the span shape: W65C816 width state, SH-4 FPSCR state, and V-series control-flow analysis are exposed separately and refer back to the same instruction offsets and code locations. A length-only span, a typed-instruction-only list, or a profile-specific placement value cannot substitute for this contract or be published under the `InstructionSpan` name.

Instruction progression is profile-owned. An assembler or verifier must fail closed when advancing would violate the profile's alignment, representable range, bank, segment, or explicit decode-state boundary.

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

### Resolved labels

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

### Local direct control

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
mode through the validated entry prologue described below. ARM assemblers compare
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

### Explicit entry modes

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
[profile applicability review](PROFILE_SEMANTICS.md#entry-mode-convergence)
states these boundaries. Shared types do not imply unsupported capabilities.

## Inline replacement

`checked-replacement` is a consumer of the shared [sequence
analysis](SEMANTICS.md#sequence-analysis). Its single-entry policy applies to
equal-length inline changes under one exact profile. It can be used across
profiles without extending the instruction model.

Before calling `InlineReplacement::check`, the patch generator must establish
the input revision, both instruction boundaries of the original site and the
full byte extents of retained code. A source signature that covers only a
prefix is insufficient. Retained instructions must be disjoint from the
site, including their operand bytes. Supply their analysis, independently
known entries, protected storage and the checked replacement assembly.
Check profile-specific lowering state against the selected context where
the base spans do not record it. When changing several sites, check all of
them against the original and proposed surrounding code before writing.

The caller maps each site byte and the resume point to architectural
coordinates. A second mapping identifies byte aliases such as ROM mirrors.
For every static reference the caller supplies all addressed bytes, an
empty set for a proven separate address space, or a failure when mapping
is unavailable. A file offset alone supplies none of these facts.

The check enforces the following rules.

- Both ranges must decode and re-encode exactly. Every replacement byte
  must belong to a matching placed instruction span. Instructions may
  change size within the site.
- Each instruction must have ordinary fallthrough to the supplied next
  point, including the resume context. Transfers, traps, slots and loss of
  the selected decode profile in either range fail.
- Possible writes to protected locations fail, including conditional writes,
  partial-register overlap and unknown aliasing. The consumer chooses these
  locations from its calling convention and liveness evidence.
- The ordered static reference lists must agree, including direction,
  occurrence and multiplicity. References in the replacement or retained
  code must be mapped and disjoint from the overwritten bytes.
- Every supplied entry and named incoming edge that touches the site must
  reach its exact first point. This includes return sites, resumes and
  direct trap vectors. Delayed arrivals require separate slot analysis and
  are refused. Retained indirect transfers, returns, unresolved handlers
  and profile exits also require a different policy.

The result borrows the checked bytes and exposes both sets of facts. Pass
those bytes and the same assembled source to final-write verification.
The result covers the supplied inventories only. It does not discover
additional callers, resolve symbolic memory, prove ABI or value preservation,
or permit arbitrary detours.

## Relocation and call hooks

`checked-trampoline::relocate` takes one typed instruction and two exact
points. It admits only reviewed forms, checks both encodings by strict
decoding and compares access and reference facts. The caller establishes
independent instruction boundaries, excludes pending results and slot
execution, and keeps literal data intact.

| Profile | Relocatable forms | Call hook |
| --- | --- | --- |
| V30 | NOP and word MOV to a general register from an immediate or register, excluding SP | Same-segment near CALL and RET, stable enabled or disabled interrupt state |
| Native W65C816 | NOP, immediate LDA/LDX/LDY and INX/INY/DEX/DEY at fixed M/X | JSL and RTL, including across banks |
| SH-2 | NOP, immediate and register MOV, PC-relative MOV.W, MOV.L and MOVA with recomputed unsigned displacement | Unsupported |
| PSX R3000A | ADDIU, ADDU, ORI and SLL including NOP | Unsupported |

`Hook::check` decodes the full original site and builds a direct call with
one-byte NOP padding. Its paired return lands immediately after the call
and falls through any padding to the resume point. The body runs the
payload, replays the displaced instructions in order, then returns.
Neither range may wrap. Physical byte identities must include mirrors.
Retained edges and mapped references follow the inline policy across
both ranges. Only the exact site entry permits an incoming edge.

Payloads use the same register forms plus matched LIFO saves of V30
word registers excluding SP or W65C816 A, X and Y at their actual widths.
Every register and flag is assumed live at resume. An unsaved write
requires a proven kill before use in replay or an explicit output.
Declaring an output permits changing replay inputs and downstream results.
Pulls still undergo flag checks. The peak includes the two-byte near
or three-byte long return frame.

The caller supplies complete boundaries and entries, authorizes free
executable space and guarantees isolated scratch stack space, including
interrupt and reentrancy constraints. Check retained instruction extents
independently. The plan does not discover callers, prove timing or handle
runtime aliases. Verify both expected byte slices and checked assemblies
against one immutable input in a single final-write plan.

## Comparing recorded hook runs

`Hook::compare` accepts two externally collected sequences of
`checked_trampoline::trace::Sample` for a supported call profile. It
repeats static preflight with the same address and reference mapping.
Capture both runs from matching inputs. Take a sample **before** every
instruction, starting at the site. Append one final sample at resume with
empty instruction bytes. Record the entire active stack extension in
ascending address order, from SP through entry SP minus one on V30 or
from S plus one through entry S on native W65C816. The initial and final
extensions are empty. Stack pointer wrap is unsupported.

The original path covers the displaced instructions. The hooked path
covers the call, body including return, and site padding. Each sample
must match the placed address, bytes, execution mode, stack pointer and
active frame. This includes the saved return offset on V30 and the bank
and offset of the last JSL byte on W65C816. The verifier checks saved
register values, matching pulls and peak depth. A register or flag may
change only after a modeled write to that exact view.

Entry registers must match across runs. At resume, an expected pair
such as `(Location::Register16(Register16::CX), 40)` requires both
authorization in `Hook::outputs` and the value 40 in the hooked recording.
All omitted views must match the original result. A mismatch identifies
the run and zero-based sample or the divergent resume value.

The collector owns capture integrity, immutable image identity, comparable
starting memory and the absence of unrecorded activity. The comparison
covers the supplied observations. It cannot detect identical faults in
both runs, infer arithmetic results of every instruction, inspect writes
outside the sampled stack, or certify device behavior or timing. External
emulators remain manual comparison tools outside the workspace.

## Final-write boundary

Typed decoding, static analysis, placement, and encoding establish intended machine code. The `expected-write` protocol separately establishes immutable-source preconditions, ownership, protected regions, collision policy, and final output bytes. Neither protocol infers the other's evidence.

An Expected Write adapter obtains each architectural code location from its externally resolved typed assembly source or from an explicit consumer mapping. A write offset, file extent, or disc location must never be cast or otherwise treated as a CPU code location. Re-decoding generated bytes at a location invented from the destination write would make the implementation validate itself instead of validating the declared source program.

`MachineCodeVerifier::pin_source` binds one `ResolvedMachineCode` to one
machine-code write. The Allegrex, i386, R5900, V30 and V30MZ adapters resolve
the source once per write and use its bytes, locations and typed instructions
throughout decoding and reassembly. A resolution failure ends verification.
Adapters implementing the three original operations remain responsible for
keeping the source and placement consistent across calls.

`WritePlan::apply` reuses the validated ranges and source checks when auditing
its own output. A separate `WritePlan::audit` validates the plan and resolves
sources afresh. Both paths check planned bytes, protected regions and every
gap between writes. Every byte added by image growth must have an owner.
