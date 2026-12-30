# Conditional register and memory facts

[Register analysis](registers.md) · [Example](../../crates/program-analysis/examples/checked_guarded.rs) · [Proof scope](../../verification/guarded-paths.md)

Call `analysis.guarded()` to derive facts on executing paths from an
ordinary `RegisterAnalysis`. See the [profile table](../../verification/guarded-coverage.md)
for supported processors and the boundaries of their checks.
Keep the structural graph for inventory, opaque exits
and coverage. A graph index is distinct from the original input index.

## Queries

| Query | Result |
| --- | --- |
| `reachable(i)` | A possible arrival. A skipped ARM instruction still has an arrival. Invalid indices return false. |
| `flags_before(i)` | A 16-bit mask of possible [assignments](#assignment-numbers). It combines both parity choices on profiles with a separate parity bit. Zero means unreachable. None means an invalid index. |
| `assignments_before(i)` | The full mask as a `u32`. Bit number `k` denotes assignment `k`. |
| `executes(i)` | Whether all arrivals execute or all skip. None for mixed, unreachable or invalid inputs. |
| `branch_taken(i)` | Shared direction of a supported conditional branch, including conditional MIPS links. A direction alone supplies no target or continuation. None for disagreement, a slot or a missing decision. |
| `values_before(i, &location)`, `values_after(i, &location)` | Sorted values for an explicitly tracked location. None if unavailable or beyond the finite limit. |
| `memory_cases(i)` | One operand list per distinct executing alternative. An empty outer list means no execution. An empty inner list means no operands. Unresolved accesses retain their errors. |
| `verify_memory(&policy)` | Check every executing alternative. Errors identify the original input and operand. |

## Assignment numbers

The number also identifies a row in a [certificate](#check-the-arrival-states-independently).
A number of zero is a possible assignment. Its singleton mask is 1.

| Profiles | Assignment number |
| --- | --- |
| ARM, Thumb, RP2A03, W65C816, HuC6280, MC68000 | `8*N + 4*Z + 2*C + V` |
| [V810](v810.md#conditional-paths) | `8*S + 4*Z + 2*CY + OV` |
| Z80 and [TLCS-900/H](tlcs900h.md#conditional-paths) | `8*S + 4*Z + 2*C + PV`, where PV is the shared parity or overflow flag |
| [80386](i386.md#conditional-paths), V30 and V30MZ | `16*PF + 8*SF + 4*ZF + 2*CF + OF` |
| SM83 | `4*Z + 2*C` |
| SH-2 and SH-4 | T |
| [Gekko and 750CL](powerpc.md#branch-conditions) | CR0, with LT, GT, EQ and SO from high to low |
| MIPS profiles | 0 for the integer state |

## Propagation

Use physical locations selected at the entry. Supply all source registers
needed by a comparison. The analysis follows the incoming flags even when
they are omitted from the location list. It seeds assignments consistent with
explicit entry constants, then joins revisits by assignment.
A producer may split a bounded set of register values again. When a
product exceeds [the limit](registers.md#finite-alternatives), fall back
to the unsplit transfer. Unknown producers forget flags they may replace.

Conditional direct branches carry only the selected outcomes. SH BT/S
and BF/S select using T before the slot and forward the slot's results,
including a new T. A coincident target and fallthrough keeps both outcomes.
Unclassified structural edges remain possible. No opaque continuation or
call return is inferred. See [comparison producers](../../verification/compare-flags.md).

HuC6280 tracks NZCV for the eight status branches. Immediate CMP, CPX
and CPY produce NZC. CLC, SEC and CLV set individual bits. Selected
loads, transfers and integer operations can supply N and Z. A memory bit
test keeps both arms. T comes from the structural analysis point. Scratch
code can clear an already clear T, but cannot consume a pending SET or
replace a page register. Use [guarded pages](banked-memory.md#guarded-pages)
to check active MPRs or whole transfers.

For [Allegrex and PSX](mips-guards.md), [VR4300](vr4300.md#integer-branches)
and [R5900](r5900.md#integer-branches), the integer source values
determine the branch before the slot. A likely branch can skip a store
even if both arms meet at PC+8. A PSX load remains pending during the
next ordinary read. An insertion can change that observation.

For [80386 linear addresses](i386.md#conditional-paths), pass the guarded
analysis to the same segment snapshot used for placement. The ordinary
query without descriptors keeps its unresolved data accesses.

V30 and V30MZ use all five arithmetic flags for Jcc. JCXZ tests CX as
supplied. LOOP, LOOPE and LOOPNE test the decremented word and update
both byte views. Register and immediate comparisons, logical operations,
additions and subtractions can determine the flags. INC and DEC retain
carry. Track the segment and offset sources for [memory checks](banked-memory.md#v30-and-v30mz).
Use [`with_strings`](segmented-strings.md#graphs-and-images) for repeated
memory operations. The scalar query cannot certify their footprints.

For [Z80 and W65C816 whole repeats](guarded-repeats.md), use
`analysis.with_guarded_repeats()?` to retain the control flags through
the transfer. The ordinary `guarded()` query keeps its single-step rules.

MC68000 Bcc and DBcc, Z80 JP, JR and DJNZ, and SM83 JP and JR use
the incoming status or counter. Track Dn (word or long) for DBcc and B
for DJNZ. On DBcc a true condition exits with the old Dn. A false
condition decrements its low word. Each edge receives its own updated
counter values, including loop revisits. A missing counter keeps every
direction the flags allow. On Z80 and SM83, a skipped conditional CALL
or RET has no stack access or SP update. Both remain structural call
or return boundaries. See [worked examples](../../verification/counted-branches.md).

Only normal completion is covered. A missing fact cannot establish an
address. `guarded().verify_memory` checks logical permissions alone.
For an insertion, [check scratch writes](scratch.md) against the structural
graph before checking the new image.

## ARM and Thumb conditions

In ARM state, a skipped instruction leaves the registers and status unchanged.
On execution the same incoming carry feeds RRX and carry arithmetic.
A post-indexed access uses the old base. A following access sees its
update. Original operand occurrences remain visible. A memory permission
does not certify a nonwrapping base update. Use the [word API](arm-words.md)
for the separate block write-back check.

In Thumb state, a conditional branch itself executes on every arrival.
Use `branch_taken(i)` to ask which successor it selects. The flag producers
include shifts, immediate and register arithmetic, CMP, CMN, TST and
the other low-register ALU operations. A high-register CMP needs both
physical inputs. Missing inputs can leave both successors possible.

On both cores a flag-setting product supplies N and Z at the result
width. On ARM7TDMI the short forms leave C unknown and long forms
leave C and V unknown. On ARM946E-S both flags survive. See
[the result rules](../../verification/arm-results.md) and
[a protected Thumb store](../../crates/program-analysis/examples/checked_thumb_guards.rs).
`arm_predicates()` remains specific to ARM state. The single-instruction
`verify_arm_offset` still requires an unconditional transfer.

## Image protection

Use `PreparedImage::verify_guarded(entry, locations, inputs, policy)`
to check each executing alternative against both the policy and the
[fixed inventory](image.md#fixed-inventory). A skipped instruction has
no data operands, but its code bytes are still protected. A possible
write must respect even unused literals and unreachable instructions.
All overlapping regions must permit the whole write.

After [mapping storage](image.md#storage-aliases), call
`MappedImage::verify_guarded(entry, locations, inputs)` to include
the bound policy and protected aliases. A write needs a mapping for
every byte. A region exception applies only at its declared logical
address. Reads require logical permission.

Both methods return the structural `RegisterAnalysis`. Call `.guarded()`
on the result for conditional queries. Check its original graph for
opaque and external exits. The caller supplies stable mappings and
accounts for device effects and interrupts. See the
[examples and verification scope](../../verification/guarded-image.md).

## Check the arrival states independently

Export `let cert = analysis.guarded().certificate();` and use
`cert.check(&analysis, &policy)?` to check a proposed invariant. Each
`GuardedState` lists its incoming flag assignment, any branch decision
pending at a slot, and the possible values of each tracked register.
Keep one row per key. Use a sorted, unique, nonempty set up to the
[finite limit](registers.md#finite-alternatives) or `None` for unknown.
Tracked control flags have singleton cells consistent with the key.
Finite candidates must fit their register views. In particular, every
W65C816 data bank and byte index must fit eight bits, even on extra rows.

The checker derives the executing accesses and obligations on internal
edges, including revisits. The proposal cannot provide its own seed,
successors, literal contents or memory policy. A successful logical
check concerns the given entry, with no inference about unlisted code.
See [the independent verifier and its scope](../../verification/guard-certificates.md).
