# Typed ISA Protocol

The typed ISA protocol defines how an exact CPU profile identifies an
instruction, places it and checks its bytes. It applies the project-wide
[design principles](DESIGN.md). The [static semantics protocol](SEMANTICS.md)
defines what the placed instruction can do.

## Placement and patch contracts

| Stage | Rules |
| --- | --- |
| <a name="checked-assembly"></a>[Checked assembly](reference/assembly.md#checked-assembly) | <a name="resolved-labels"></a>[Resolved labels](reference/assembly.md#resolved-labels) · <a name="local-direct-control"></a>[Local direct control](reference/assembly.md#local-direct-control) · <a name="explicit-entry-modes"></a>[Explicit entry modes](reference/assembly.md#explicit-entry-modes) |
| <a name="inline-replacement"></a>[Inline replacement](reference/hooks.md#inline-replacement) | Check equal-length changes within a single-entry site. |
| <a name="relocation-and-call-hooks"></a>[Relocation and call hooks](reference/hooks.md#relocation-and-call-hooks) | <a name="register-and-memory-permissions"></a>[Register and memory permissions](reference/hooks.md#register-and-memory-permissions) · <a name="delayed-transfers"></a>[Delayed transfers](reference/hooks.md#delayed-transfers) · <a name="verifying-both-writes"></a>[Verify both writes](reference/hooks.md#verifying-both-writes) |
| <a name="comparing-recorded-hook-runs"></a>[Recorded hook runs](reference/hooks.md#comparing-recorded-hook-runs) | Compare the original and hooked paths using externally supplied observations. |
| <a name="final-write-boundary"></a>[Final-write boundary](reference/writes.md#final-write-boundary) | <a name="instruction-sources-and-fixed-images"></a>[Instruction sources and fixed images](reference/writes.md#instruction-sources-and-fixed-images) · <a name="source-resolution-and-audit"></a>[Source resolution and audit](reference/writes.md#source-resolution-and-audit) |

For worked examples, see the
[placement guide](guides/analysis.md#place-code-and-declare-inputs) and
[patch guide](guides/patching.md).

## Exact profile

One protocol implementation represents one exact processor, extension scope, byte
serialization, and decode state. Family names, consoles, host file formats, and
consumer defaults are not profiles.

State that selects instruction identity or extent is explicit in the profile type or
its required decode input. ARM and Thumb, Intel code-16 and code-32, W65C816 M/X
widths, SH-4 FPSCR.PR/SZ, and VR4300 Status.FR therefore cannot rely on implicit
defaults.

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

    fn with_decoded<R>(
        source: &[u8],
        at: &Self::CodeLocation,
        consume: impl FnOnce(Self::Instruction, &[u8]) -> R,
    ) -> Result<R, Self::DecodeError>;

    fn encode_one(
        instruction: &Self::Instruction,
        at: &Self::CodeLocation,
    ) -> Result<InstructionBytes, Self::EncodeError>;
}
```

The profile owns every associated type except the shared byte wrappers. Related
first-party profiles may reuse a type only under the ownership rules in
[Design principles](DESIGN.md#ownership).

## Instruction identity and form

`Instruction` preserves every typed operand and encoding choice required for exact
lowering. Distinct source encodings remain distinguishable when their identity
matters for analysis or round-trip preservation, even if an assembler normally
selects one canonical form.

`Form` is the operand-independent source form used for coverage and dispatch. It is
not a substitute for the placed instruction and does not imply that every operand
combination is valid.

Opaque raw bytes, unknown operation fields, emulator callbacks, and third-party
instruction values are not executable `Instruction` variants. Source bytes that do
not decode within the profile remain rejected source evidence.

## Code locations

`CodeLocation` is an architectural executable location, not a host file offset or
universal address integer. Its representation preserves every fact required for
instruction placement and target calculation, including alignment, wrapping rules,
banks, segments, or address-space identity.

Examples include bank plus program counter, segment plus offset, a logical PC plus
its narrower bus projection, and an aligned flat virtual address. A profile may use
an integer only when the architecture establishes that it fully identifies a code
location.

The common protocol never defines a packed integer convention for richer locations.
File mapping, ROM banks, executable sections, overlays, and disc extents belong to
consumers and must convert to a profile location explicitly.

The common protocol also does not define universal location arithmetic. Sequential
placement and decoding advance according to the exact profile's alignment, overflow,
wrapping, bank, segment, and address-space rules. That checked progression belongs
to the profile assembler or verifier; it must not be approximated by adding a byte
length to a packed integer.

Public APIs use `CodeLocation` and `location` for architectural instruction
placement. `address` remains appropriate only for an architectural address operand,
an address calculation, or an independently named non-code address-space fact.
Compatibility aliases must not leave two public names for the same code-location
concept.

## Exact bytes

`InstructionBytes` contains the non-empty bytes occupied by exactly one accepted
instruction. `DecodedInstruction` binds one typed instruction to the exact source
bytes consumed from the beginning of a caller-supplied slice.

[`TypedIsa::with_decoded`](reference/decoding.md) applies the same checks
as `decode_one`. It passes the instruction and its exact source prefix
to a callback once on success and never on error. The provided method
uses the owned decoder. Workspace profiles lend the original slice.

Trailing input is allowed when decoding one instruction. Truncation, misalignment,
address overflow, unavailable decode state, and invalid placement are structural
errors. They are not rejected instruction classifications and must not be recovered
as executable raw bytes.

Encoding validates the same exact profile boundary as decoding. Successful encoding
proves that the typed instruction is executable at the supplied architectural
location and yields its exact serialized bytes; it does not prove source
preconditions or authorize a write.

### Encode without allocation

[Borrow the result or write into caller storage](reference/encoding.md)
with `InlineEncode`. Use `UnplacedEncode` only for profiles that can
determine the entire encoding without a PC. Both capabilities keep the
owned interfaces available.

### Analyze source bytes

`StaticSemantics::decode_with_semantics(source, at)` returns the first decoded
instruction and its static facts together. The decoder owns the consumed
extent. Trailing input has no effect. Fallthrough, relative destinations,
return sites and trap resumption use that extent and the profile's PC rules.
`StaticSemantics::semantics` still describes a placed typed instruction with
its selected encoding. Extracting the typed value can lose source length.

The common path checks that lowering preserves the decoded length. A
profile that normalizes operand widths or prefixes must derive source facts
with the original extent or reject the mismatch. This applies to fixed
widths, state-selected widths and variable encodings alike. For example,
[V30 and V30MZ](reference/profiles/x86.md#nec-v30) can omit a zero displacement
when lowering. Encoding tests check the consumed bytes independently of
the semantic tests for the resulting addresses. Neither path relaxes
generated-code round trips, placement or final-write checks.

## Rejected encoding classification

Lossless rejected-byte classification is separate from strict decoding and is
exposed only when the architecture establishes the rejected source extent:

```rust
pub enum ClassifiedEncoding<I, R> {
    Instruction(DecodedInstruction<I>),
    Rejected {
        source: InstructionBytes,
        reason: R,
    },
}
```

`R` is profile-owned and source-bound. A generic unknown reason must not hide an
incomplete encoding catalog. Each profile declares one policy in
[CPU profile semantics](PROFILE_SEMANTICS.md):

- **Exact encoding** binds both accepted and rejected results to an architecturally justified complete byte extent.
- **Selector classification** classifies an opcode or first-word selector for source
  coverage but does not claim a lossless stream unit.
- **Strict decode only** exposes no rejected-byte recovery unit because a
  variable-length failure has no architecture-defined extent.

Classification never creates an executable instruction or decides that rejected bytes are data.

## Static meaning

An accepted, placed instruction may implement the common
[static semantics protocol](SEMANTICS.md). Its analysis point contains the code
location, exact decode profile, and minimal semantic context needed to interpret
successor state and physical storage.

Static meaning is total only after the profile passes an independent semantic
coverage gate. Encoding completeness does not imply semantic completeness, and the
byte protocol remains usable without publishing a partial semantic table.
