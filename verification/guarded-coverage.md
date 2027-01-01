# Where conditional propagation applies

[Guarded API](../reference/analysis/guarded.md) · [Structural slot checks](paths.md) · [Independent checker](guard-certificates.md)

All 31 register profiles across the 20 CPU crates implement `GuardedProfile`.
Each row describes the supported conditions. Opaque exits and unresolved
operands keep the limits of the underlying graph and memory profile.

| Profiles in program-analysis | Available checks |
| --- | --- |
| ARM7TDMI and ARM946E-S, each in ARM and Thumb state | Conditional register and memory facts, insertion checks and certificates. See [ARM results](arm-results.md). |
| SH-2, four SH-4 PR/SZ profiles, RP2A03, four W65C816 widths, MC68000, Z80 and SM83 | The same interfaces with profile-specific producers and [branch rules](../reference/analysis/guarded.md#propagation). |
| Allegrex and PSX R3000A | [Register facts](../reference/analysis/registers.md) and [memory operands](../reference/analysis/memory.md). [Integer guards](mips-guards.md) include likely slots on PSP and load delays on PS1. |
| V30 and V30MZ | [Jcc and counter branches](branch-conditions.md#v30-and-v30mz) over [segmented memory](banked-memory.md). The separate [string graph](segmented-strings.md) handles repeated instructions with DF, ZF, CF, CX and certificates. |
| HuC6280 | NZCV branch decisions and [correlated page checks](page-transfers.md#guarded-pages) for fetches, scalar operands and all five block transfers. |
| Gekko and PowerPC 750CL | [CR0 assignments, other CR bits and CTR](../reference/analysis/powerpc.md#branch-conditions). Linked and indirect exits remain opaque. |
| VR4300 FR=0 and FR=1, R5900 | [Doubleword integer predicates](branch-conditions.md#vr4300-and-r5900) and delayed links. Both coprocessor outcomes remain possible. |
| 80386 Code16 and Code32 | [Jcc, SETcc and count branches](../reference/analysis/i386.md#conditional-paths). Supply the current segment caches for linear operands and images. |
| V810 | [PSW and Bcond](../reference/analysis/v810.md#conditional-paths), both forms of SETF, and memory grants on the selected paths. |
| TLCS-900/H | [SCC, JR, JRL, JP, DJNZ and conditional stack accesses](../reference/analysis/tlcs900h.md#conditional-paths). RFP comes from the placed instruction. |

Z80 and W65C816 also support [whole repeats with control flags](guarded-repeats.md).
Each proof and comparison covers its specified observations only.

## Entry assignments

Run `verification/check.sh analysis`. The [profile list](lean/AnalysisInputs/GuardDomains.lean)
uses the public `PROFILE_ID` strings. Each case places two ordinary
instructions that preserve the condition fields. The first 31 cases
have no incoming register constants, memory grants or slot decisions.

| Independently variable fields | Profiles | Assignments per entry | Total |
| --- | ---: | ---: | ---: |
| None, MIPS integer state | 5 | 1 | 5 |
| SH T | 5 | 2 | 10 |
| SM83 Z and C | 1 | 4 | 4 |
| Four, including CR0 or a shared P/V | 16 | 16 | 256 |
| Five, including separate parity | 4 | 32 | 128 |
| **All** | **31** | | **403** |

[Lean](lean/Proofs/GuardDomains.lean) constructs the assignments from
independent bits, proves distinctness and bounds, and proves that
forgetting separate parity accepts exactly either choice of that bit.
The [Rust receiver](compare/analysis/guard_domains.rs) builds a complete
certificate from those assignments and independently checks the solver's
table. The checker must accept the intact proposal. Removing the highest
key only at the entry must give `MissingEntry`. Removing it only at the
next instruction must give `MissingSuccessor` for the edge from 0 to 1.
These cases measure entry and successor coverage. They say nothing
about the proportion of opcodes with precise flag results.

In temporary copies, restricting just the solver or just the checker
to the low 16 entry keys failed the comparison. So did returning only
the upper half in the compatibility query. Giving both SM83 flags
the same weight or projecting modulo eight broke the Lean proofs.

### Partial flag inputs

The solver and checker share an entry filter. To challenge both, Lean
sets aside the pinned bits, enumerates the free bits and adds the
contribution of the pinned ones. It proves that the resulting keys match
an independent test of each field on the unconstrained assignments.
The [receiver](compare/analysis/guard_domains/inputs.rs) checks both
masks and every offered flag cell at both instructions. It separately
checks that an input of 2 fails at construction for every listed field.

| Profiles | Fields available to the fixture | Single-field cases | Two-field cases |
| --- | --- | ---: | ---: |
| TLCS-900/H | S, Z, C, P/V | 8 | 2 |
| Gekko and 750CL | LT, GT, EQ, SO in CR0 | 16 | 4 |
| V810 | S, Z, CY, OV | 8 | 2 |
| 80386 Code16 and Code32, V30 and V30MZ | PF, SF, ZF, CF, OF | 40 | 8 |

The 88 cases bind each field to 0 and 1 separately. The pairs bind the
first and last listed fields to opposite values in both orders. These
partial assignments apply to the initial arrival. A [loop test](../crates/program-analysis/tests/power_guards.rs)
allows a backedge to bring a different value to that same point.

In temporary copies the comparison caught a shared entry filter that
ignored a bound zero or dropped the last of two inputs. Reading Z for C
on TLCS-900/H failed too. Skipping key 31 in the checker's bound entry
loop let an incomplete proposal through and failed the missing-entry
assertion. Reversing the pinned bits or halving their contribution in
Lean broke the constraints theorem. That run covered the earlier 111 cases. The current set has 119 cases
including eight more TLCS-900/H assignments.

## Allegrex and a store in a taken-only slot

Place `50800001 aca80000 00000000` at 0, 4, 8 with inactive VFPU
prefixes. This is BEQL a0,zero,+1 followed by SW t0,0(a1) and NOP.
Track a0 and a1. Seed a1 with `0x100`, grant writes to `0x100..=0x103`
and protect `0x103`. The branch target and the continuation after the
slot are both 8. [BEQL](https://courses.cs.washington.edu/courses/cse378/resources/mips32v2.pdf#page=64)
executes the slot only on a taken branch. See also [Allegrex pp. 19–20](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf).

The [example](../crates/program-analysis/examples/checked_allegrex_slot.rs)
uses `analyze_with_inputs`. The [image regression](../crates/program-analysis/tests/mips_guarded.rs)
also checks a mirror of the last byte in code. The successors below
are byte addresses.

| First word | Structural successors at the branch | Ordinary memory check | Guarded memory for a0=0 / a0=1 / unknown |
| --- | --- | --- | --- |
| `50800001` BEQL | 4, 8 | Deny | Deny / allow / deny |
| `10800001` BEQ | 4 | Deny | Deny / deny / deny |
| `54000001` BNEL zero,zero | 8 | Allow | Allow / allow / allow |

BNEL zero,zero always skips the next word. The memory check passes but
a complete image with that word listed and no other entry rejects it as
unreached. An insertion containing this branch would skip an existing
instruction and must fail the straight-line check.

## PSX R3000A and a pending load

Place the following words at successive four-byte addresses from 0.
Track t0 and a1, with a1=`0x100` and no load value supplied.

```text
34080080  ORI t0,zero,128
8ca80000  LW  t0,0(a1)
11000002  BEQ t0,zero,+2
ad0a0000  SW  t2,0(t0)
00000000  NOP
00000000  NOP
```

The [load delay](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=113)
and branch slot span different instructions. The observed incoming t0
at the branch is 128. `pending_reads()` reports producer 1 and input 2.
At the store in slot 3 the value comes from the load and is unknown.
The address remains unresolved. A permission for `0x80..=0x83` cannot
discharge the write.

The [load-delay checks](mips-guards.md#psx-r3000a)
test the old branch input and new slot address separately. Early reads
remain visible to `verify_ready_paths`. The [insertion example](../crates/program-analysis/examples/checked_psx_insertion.rs)
checks both a forwarded merge input and a second outstanding result.
There is no device or game-level claim.

## Shared errors

For the [MIPS](mips-guards.md) and [repeat](guarded-repeats.md)
extensions, the Rust analysis and certificate checker share some local
rules. Comparing their answers with each other alone would miss errors
in those rules. The following controls changed a shared dependency or
both implementations in an isolated source copy. The unchanged receiver
compared against the original Lean inputs. The unmodified build passed.
Each modified build compiled and reached a differing observation.

| Change | First distinguishing observation |
| --- | --- |
| Execute the slot even on the false likely arm in both implementations | BEQL with a0=0, a1=1 has no slot event. |
| Drop the structural non-calling edge of a mandatory conditional link | BLTZAL with a0=0 must reach PC+8 after the slot. |
| Keep the pre-load constant after the first read in both analyses | The branch sees 0 but the following SW base is unknown. |
| Remove forwarding at the producer and in the checker | The second merge input cannot retain the pre-pair value 128. |
| Exchange the two residual BC values in the shared CPIR register projection | With initial BC=2 the same marginal values pair with different HL values. Only the tuple fields differ. |
| Toggle bit 0 of the shared W65C816 source bank | MVN must be denied when the last source byte is excluded. |
| Omit the payload write at offset 1 from both permission checks | Both accepted an LDIR with BC=2 and a protected final byte. |
| Flip carry after each search in both flag rules | CPIR with BC=1 and A=0 following CP 1 must reach the carry branch with C set. |

These are development controls, separate from the comparisons run in
CI. They demonstrate sensitivity to these particular errors only.
