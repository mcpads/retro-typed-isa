# Encoding into caller storage

Allocation is a storage choice at the [byte lowering boundary](../ISA.md#exact-bytes).
It changes neither the profile nor the evidence required to write a patch.
The owned interfaces remain available. An external implementation of
`TypedIsa` need not implement the additional capabilities.

## Placed instructions

`InlineEncode: TypedIsa` provides `with_encoded(instruction, at, consume)`
and `encode_into(instruction, at, output)` on all 31 workspace profiles.
For the same input, the byte sequence or profile error, including error
precedence, must match `TypedIsa::encode_one`. Check all operands, modes
and placement constraints before exposing any byte. A profile with no
per-instruction placement restriction gains none from this interface.
Sequence layout and local control checks still belong to the assembler.

A successful call lends exactly one nonempty instruction to the consumer
once and returns the consumer's result. A failed encoding never calls it.
There is no borrow of the encoder's scratch storage after return.
Instruction construction, the consumer's actions and conversions to
owned bytes are outside the allocation-free operation. There is no default
implementation through an owned encoder.

The slice form applies the same checks, then tests the actual instruction
extent against the destination. It returns a nonzero byte count, changing
only that prefix. An encoding error wins even for an empty buffer.
A short buffer reports the required and available lengths. Both errors
leave the complete destination untouched. Consumers decide whether an
unchanged buffer is reusable. Bytes outside the returned extent are never
part of this instruction.

## Encoding without an origin

`UnplacedEncode: InlineEncode` provides `with_unplaced(instruction, consume)`
and `encode_unplaced_into(instruction, output)` when the instruction and
profile alone determine a serialization. These methods preserve the
instruction's raw operand and profile checks. They never guess a PC.
For instance, the bytes for Thumb BX PC exist independently of the
word-aligned address it needs in code. Success here establishes no
placement, control-flow, memory or source-byte fact.

| Profiles | Count | Unplaced serialization and remaining placed checks |
| --- | ---: | --- |
| ARM7TDMI and ARM946E-S, ARM and Thumb | 4 | Select state explicitly. Preserve the base instruction checks in the newer CPU. Placement checks alignment, PC-dependent operands and control flow as specified by each profile. |
| SH-2 and four SH-4 PR/SZ profiles | 5 | Preserve byte order and the selected FPU interpretation. Check placement alignment in the placed call. |
| SM83, RP2A03, HuC6280, Z80, four W65C816 width profiles | 8 | Widths, prefixes and operand sizes are part of serialization. |
| MC68000, TLCS-900/H and V810 | 3 | Emit extension and operand bytes in profile order. MC68000 and V810 also check code alignment. |
| V30 and V30MZ | 2 | Canonical encoding may be shorter than the decoded source. Preserve the MZ exclusions. |
| Intel 80386 code-16 and code-32 | 2 | Enforce code mode and instruction length. Check the segment extent on placement. |
| PSX R3000A, Allegrex, R5900, both VR4300 FR profiles, Gekko and 750CL | 7 | Placed only. A branch or jump can require the PC to choose its actual encoding. |

## Review boundaries

Variable-width encoders need storage for the entire instruction, including
intermediate extensions and legal prefixes. A per-profile scratch capacity
is an implementation bound, never a new ISA length restriction. Invalid
inputs must still return the profile error. In particular, decoding a
noncanonical prefix sequence and preserving its exact source is separate
from serializing its typed instruction.

The [encoding and semantic completeness gates](../DESIGN.md#completeness)
are unchanged. Compare to independent byte and error fixtures, including
mode changes, invalid operands and placement boundaries. Comparing just
two users of the same encoder cannot certify an instruction. Separately
check callback counts, untouched storage and allocation behavior. No
inference about program speed, executable ownership or static effects
follows from this capability.
