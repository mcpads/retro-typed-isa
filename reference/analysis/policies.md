# Where routine checks belong

[Analysis contracts](../../SEMANTICS.md#find-a-contract) · [Place and analyze a routine](../../guides/analysis.md)

Choose the owner by asking which changes invalidate the claim.

| Claim | Owner | Examples |
| --- | --- | --- |
| The architectural effect of one placed instruction | ISA profile | Operands, flag writes, control successors |
| A fact that follows from instruction effects and declared inputs | Program analysis | Reaching definitions, path obligations, memory permissions, stack limits |
| A fact that also needs a processor's transfer rules | CPU-specific analysis | SM83 register and stack origins, SuperH slots, segmented operands |
| A property of a supported family of instruction sequences | Routine policy | Counted scans, two-way selectors, dispatch prefixes |
| The concrete record, calling convention and required behavior | Caller | Addresses, allocation, accepted values, layout of a particular patch |

The same division applies to each CPU. A routine policy uses typed facts
without extending the instruction protocol, claiming broader profile
coverage or changing the meaning of a frame or register fact. Unsupported
sequences fail that policy. Other analyses can still use the instructions.

## Choosing features

Existing CPU names and the default selection include the same checks as
before. To use only the analyses in the middle column, disable defaults
and select the feature on the left. Each includes register and memory
analysis for its CPU. See the [setup examples](../../guides/setup.md#calls-and-frames-without-routine-policies).

| Feature | Also available in this profile | Added by the CPU name without `-core` |
| --- | --- | --- |
| `allegrex-core` | Word calls, field reads and regions | `field-routines` |
| `psx-r3000a-core` | Word calls, field reads, regions and load delays | `field-routines` and [PSX dispatch](dispatch.md) |
| `sh2-core` | Word calls, field reads, regions and literal loads | `field-routines`, [dispatch](superh-dispatch.md), longword choices and word-store fragments |
| `sh4-core` | Word calls, field reads, regions and literal loads | `field-routines`, [dispatch](superh-dispatch.md) and [call setups](fields.md#sh-4-call-arguments-and-converted-fields) |
| `m68000-core` | Frames and guarded paths | [Indexed longword dispatch](dispatch.md#mc68000-indexed-longwords) |
| `z80-core` | Frames and guarded paths | Byte routes |
| `sm83-core` | Frames, guarded paths and byte and word decisions | [Buffer routines](sm83.md#sm83-mapped-copies-and-padded-prefixes) |

`field-routines` adds [field updates and route declarations](fields.md#object-field-updates)
to the shared word-call API. It selects no CPU on its own. SuperH route
instructions still require a SuperH profile. For example, use
`["sh2-core", "field-routines"]` to check a field decision without a
jump table. Selecting `["sh2-core", "sh4"]` also enables field routines
on SH-2, but only SH-4 gets dispatch. Cargo combines features across
dependencies. Include a fallback when matching call errors across
configurations because the optional checks add diagnostics.

## Adding a check

1. Start from declarations independent of the instructions being checked.
   Keep a one-off sequence in the caller. Bind it to the same inventory
   that supplies the control and register facts.
2. For a reusable policy, identify the invariant at the loop head or join,
   the observations required at each exit and the effects that can break
   them. Distinguish registers required by the ISA from a chosen assignment.
   Document the accepted instruction family and any external assumptions.
3. Implement the policy over the public analysis results. Keep format
   predicates, memory maps and exit handlers in the caller. Preserve a
   counterexample when an input disagrees with a required output.
4. Check at least one different valid implementation when the claim permits
   it. Challenge the invariant independently, for example by changing the
   producer of a tested flag while keeping the final counter values.

## Existing checks

The [SM83 scans](sm83.md#sm83-mapped-copies-and-padded-prefixes) separate
the choice of counters from the byte or word decisions. The original
methods on the frame proof supply the conventional registers.

Other entry points have narrower sequence contracts. Examples include
[SH-2 fragments](fields.md#sh-2-longword-selection-and-word-stores),
[MC68000 indexed reads](dispatch.md#mc68000-indexed-longwords) and
[SuperH dispatch](superh-dispatch.md). Check the documented prefix,
slot and register constraints before applying them to another generator.
Matching the result of a different instruction sequence in one execution
does not establish those constraints.
