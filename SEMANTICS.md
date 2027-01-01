# Static Semantics Protocol

This protocol defines the facts a CPU profile reports for one placed
instruction without executing it. It extends the [typed ISA protocol](ISA.md)
under the [design principles](DESIGN.md). For a particular CPU, start at
the [profile matrix](PROFILE_SEMANTICS.md#profile-matrix).

## Find a contract

Use the [semantic result](#semantic-result) to interpret an instruction.
For a sequence or routine, choose a check according to the evidence you need.
The [API guide](API.md) pairs common tasks with runnable examples.
See [where routine checks belong](reference/analysis/policies.md) for the
boundary between shared facts, CPU rules, routine policies and caller inputs.

| Scope | Rules |
| --- | --- |
| Instruction | <a name="control-flow"></a>[Control flow](reference/effects.md#control-flow) · <a name="architectural-location-accesses"></a>[Architectural location accesses](reference/effects.md#architectural-location-accesses) · <a name="static-references"></a>[Static references](reference/effects.md#static-references) |
| Reachability | <a name="sequence-analysis"></a>[Sequence analysis](reference/analysis/flow.md#sequence-analysis) · <a name="entry-propagation-and-liveness"></a>[Entry propagation and liveness](reference/analysis/flow.md#entry-propagation-and-liveness) |
| Paths | <a name="checking-every-path-through-a-routine"></a>[Every path through a routine](reference/analysis/paths.md#checking-every-path-through-a-routine) · <a name="exception-handlers"></a>[Exception handlers](reference/analysis/paths.md#exception-handlers) · <a name="a-region-with-an-ordinary-continuation"></a>[Ordinary continuation](reference/analysis/paths.md#a-region-with-an-ordinary-continuation) |
| Path obligations | <a name="additional-routine-policies"></a>[Call and edge policies](reference/analysis/paths.md#additional-routine-policies) · <a name="required-writes-on-checked-paths"></a>[Required writes](reference/analysis/paths.md#required-writes-on-checked-paths) |
| Registers | <a name="register-analysis"></a>[Register analysis](reference/analysis/registers.md#register-analysis) · <a name="values-and-byte-ranges-on-checked-paths"></a>[Values and byte ranges on checked paths](reference/analysis/registers.md#values-and-byte-ranges-on-checked-paths) |
| Conditional paths and insertions | [Register and memory cases](reference/analysis/guarded.md) · [Scratch registers and flags](reference/analysis/scratch.md) · [MIPS slots and load delays](reference/analysis/mips-guards.md) · [Guarded repeats](reference/analysis/guarded-repeats.md) |
| Data layout | <a name="bounds-of-declared-data-objects"></a>[Object bounds](reference/analysis/bounds.md#bounds-of-declared-data-objects) · <a name="strided-fields"></a>[Strided fields](reference/analysis/bounds.md#strided-fields) · <a name="data-alignment-at-a-known-instruction"></a>[Alignment at an instruction](reference/analysis/bounds.md#data-alignment-at-a-known-instruction) |
| Memory access | <a name="resolved-memory-operands"></a>[Resolved memory operands](reference/analysis/memory.md#resolved-memory-operands) · <a name="image-protection"></a>[Image protection](reference/analysis/memory.md#image-protection) |
| Image verification | [Fixed inventory](reference/analysis/image.md#fixed-inventory) · [Installed bytes](reference/analysis/image.md#installed-bytes) · [Storage aliases](reference/analysis/image.md#storage-aliases) · [Independent entries](reference/analysis/image.md#independent-entries) · [Coverage and readiness](reference/analysis/image.md#coverage-and-readiness) |
| Additional address models | [V810](reference/analysis/v810.md) · [TLCS-900/H](reference/analysis/tlcs900h.md) · [VR4300](reference/analysis/vr4300.md) · [R5900](reference/analysis/r5900.md) · [Gekko and 750CL](reference/analysis/powerpc.md) · [Intel 80386](reference/analysis/i386.md) |
| Segment and page mapping | [V30 and V30MZ bus bytes](reference/analysis/banked-memory.md#v30-and-v30mz) · [HuC6280 fetch and data](reference/analysis/banked-memory.md#huc6280-instruction-images) |
| Whole transfers and continuations | [V30 strings](reference/analysis/segmented-strings.md) · [HuC6280 page certificates](reference/analysis/banked-memory.md#page-certificates) |
| Call dependencies | [Stack budgets and placement](reference/analysis/call-obligations.md) · [Stores through callees](reference/analysis/call-obligations.md#check-writes-during-the-call) · [Store aliases](reference/analysis/call-obligations.md#map-all-stores) |
| Addressing by CPU | <a name="superh-address-updates"></a>[SuperH address updates](reference/analysis/memory.md#superh-address-updates) · <a name="arm7tdmi-access-when-executed"></a>[ARM7TDMI access when executed](reference/analysis/memory.md#arm7tdmi-access-when-executed) · [ARM register lists](reference/analysis/arm-words.md) |
| Private stack frames | [Common obligations](reference/analysis/frames.md#common-obligations) · [ARM and Thumb](reference/analysis/frames.md#arm7tdmi-and-arm946e-s) · [MC68000](reference/analysis/frames.md#mc68000) · [W65C816](reference/analysis/frames.md#w65c816) · [Z80](reference/analysis/frames.md#z80) |
| Calls | <a name="function-contracts-across-calls"></a>[Function contracts](reference/analysis/calls.md#function-contracts-across-calls) · <a name="register-operands-across-calls-in-a-region"></a>[Registers across calls in a region](reference/analysis/calls.md#register-operands-across-calls-in-a-region) · <a name="writable-words-and-guarded-callbacks"></a>[Writable words and guarded callbacks](reference/analysis/calls.md#writable-words-and-guarded-callbacks) |
| Dispatch | <a name="z80-byte-routes"></a>[Z80 byte routes](reference/analysis/dispatch.md#z80-byte-routes) · <a name="mc68000-indexed-longwords"></a>[MC68000 indexed longwords](reference/analysis/dispatch.md#mc68000-indexed-longwords) · <a name="bounded-psx-jump-tables"></a>[Bounded PSX jump tables](reference/analysis/dispatch.md#bounded-psx-jump-tables) · [PSX return paths](reference/analysis/dispatch.md#psx-return-paths) · [Dispatch into functions](guides/dispatch.md#dispatch-into-functions) |

### SM83, PSX and SuperH checks

| Scope | Rules |
| --- | --- |
| VR4300 and R5900 calls | [64-bit scalar and 128-bit packed preservation](reference/analysis/wide-calls.md) · [Checked assumptions](verification/wide-calls.md) |
| SM83 routines | <a name="sm83-call-frames"></a>[Call frames](reference/analysis/sm83.md#sm83-call-frames) · <a name="sm83-conditional-outputs"></a>[Conditional outputs](reference/analysis/sm83.md#sm83-conditional-outputs) · <a name="sm83-byte-routes"></a>[Byte routes](reference/analysis/sm83.md#sm83-byte-routes) |
| SM83 loops | <a name="sm83-counted-byte-copies"></a>[Counted copies](reference/analysis/sm83.md#sm83-counted-byte-copies) · <a name="sm83-mapped-copies-and-padded-prefixes"></a>[Mappings and padded prefixes](reference/analysis/sm83.md#sm83-mapped-copies-and-padded-prefixes) · <a name="sm83-word-routes-and-padded-word-scans"></a>[Word routes and scans](reference/analysis/sm83.md#sm83-word-routes-and-padded-word-scans) |
| SM83 writes | <a name="sm83-counted-byte-fills"></a>[Fills](reference/analysis/sm83.md#sm83-counted-byte-fills) · <a name="sm83-packed-words"></a>[Packed words](reference/analysis/sm83.md#sm83-packed-words) · <a name="sm83-counted-stores"></a>[Counted stores](reference/analysis/sm83.md#sm83-counted-stores) |
| PSX and SuperH fields | <a name="object-field-reads"></a>[Reads](reference/analysis/fields.md#object-field-reads) · <a name="object-field-updates"></a>[Updates](reference/analysis/fields.md#object-field-updates) |
| SuperH branches | <a name="superh-field-routes"></a>[Field routes](reference/analysis/fields.md#superh-field-routes) · <a name="superh-comparisons-between-loads"></a>[Compare two loads](reference/analysis/fields.md#superh-comparisons-between-loads) |
| SH-4 calls | <a name="sh-4-call-arguments-and-converted-fields"></a>[Arguments and conversions](reference/analysis/fields.md#sh-4-call-arguments-and-converted-fields) · <a name="sh-4-constant-field-initialization"></a>[Constant field initialization](reference/analysis/fields.md#sh-4-constant-field-initialization) |
| SH-2 fragments | <a name="sh-2-longword-selection-and-word-stores"></a>[Longword selection and word stores](reference/analysis/fields.md#sh-2-longword-selection-and-word-stores) |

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

- `P` represents one static analysis point: an architectural code location plus the
  explicit decode profile and semantic context required at that location.
- `I` represents the statically known part of an indirect target, such as its source
  register, pointer form, and instruction-set-state rule.
- `B` identifies an architecture-defined control boundary, such as a trap kind, stop
  cause, wait state, or exit to another instruction-set profile.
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

`SemanticError` is limited to structural inability to form sound facts, such as an
invalid analysis point or unavailable required context. An instruction with no
non-sequential transfer, location access, or reference returns `Continue` with
explicit empty access and reference sets; it is not an error.

## Analysis points, locations, and profile state

An analysis point is not a file offset or a mutable CPU snapshot. It contains only
the architectural code location and state required to decode and statically
interpret the instruction at that location. A profile may use a plain aligned
address only when that address completely identifies the point.

State that changes instruction identity or extent selects the protocol profile used
for decoding. State that changes physical storage identity without changing the
encoded instruction belongs to profile-owned semantic context. Both are preserved in
a direct successor analysis point. A runtime-derived successor preserves its known
state rule in the indirect-target description.

Semantic context is not a general register-value environment. It contains only
architecture state needed to identify static storage or successor meaning, such as
W65C816 emulation state, HuC6280 T state, SH-4 register-bank state, ARM processor
mode, x86 interrupt-recognition state, or a TLCS-900/H current register bank. Each
required value is explicit and may be unknown only when the profile can return a
conservative union. Instructions such as REP/SEP, SET, FSCHG/FRCHG, STI, or a known
mode change therefore produce successor points with the changed context. If a sound
successor point cannot be formed, sequence analysis fails closed at that boundary.

Misalignment, address overflow, unavailable decode state, and a truncated
instruction are structural errors. They are not instruction semantics and must not
be converted into a rejected encoding or an indirect target.

## Semantic coverage gate

A profile exposes this protocol only after an independent source-derived semantic
denominator covers every instruction form in that exact profile.

The gate is a reviewed body of evidence with three distinct roles:

1. an independent source-derived denominator establishes the exact profile boundary
   and reaches every admitted form and required context;
2. the exhaustive production rule mapping is reviewed against the architecture
   source for the meaning of each denominator entry;
3. source-focused behavioral tests preserve the architecture distinctions most likely to be lost by refactoring.

The combined evidence must establish:

1. every source-listed form has one auditable semantic rule covering every required profile and context combination;
2. all explicit and implicit architectural location accesses are represented;
3. all control-transfer, delay-slot, predication, trap, wait, stop, and instruction-set-exit cases in scope are represented;
4. every static reference follows the architecture's placement and address rules;
5. forms inherited from a related profile are rechecked against the exact profile boundary;
6. forms with no access, transfer, or reference are explicitly present in the denominator.

An exhaustive Rust match ensures that implementation variants are handled; it is not
the independent denominator. A test that only calls `semantics` for every source
entry proves total dispatch but not correctness. Tests derived from the same
production table are mirror tests and do not establish semantic completeness.
Repeating the complete production table as expected test output is not a substitute
for reviewing the semantic rules against the architecture source.

## Workspace adoption rule

The shared vocabulary and every applicable profile migrate as one reviewed workspace
change. The migration removes older profile-specific public models and updates their
consumers; it does not leave permanent aliases with different meanings.

No consumer-specific method lands before this protocol. No profile may publish a
partial semantic table under the common API. Architecture-specific exclusions are
recorded in the profile design and enforced by types or fail-closed errors rather
than undocumented omissions.

If implementation work exposes a contradiction or missing concept, the
implementation pauses and triggers the whole-design review required by
[Congruence](DESIGN.md#congruence). A local API addition, profile exception, or
implementation-shaped test cannot close that review. The common protocol, every
applicable profile design, consumer obligations, and coverage gates are reviewed
together before implementation resumes.
