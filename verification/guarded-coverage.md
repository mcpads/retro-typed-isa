# Where conditional propagation applies

[Guarded API](../reference/analysis/guarded.md) · [Structural slot checks](paths.md) · [Independent checker](guard-certificates.md)

| Profiles in program-analysis | Available checks |
| --- | --- |
| ARM7TDMI and ARM946E-S, each in ARM and Thumb state | Conditional register and memory facts, insertion checks and certificates. See [ARM results](arm-results.md). |
| SH-2, four SH-4 PR/SZ profiles, RP2A03, four W65C816 widths, MC68000, Z80 and SM83 | The same interfaces with profile-specific producers and [branch rules](../reference/analysis/guarded.md#propagation). |
| Allegrex and PSX R3000A | [Register facts](../reference/analysis/registers.md) and [memory operands](../reference/analysis/memory.md). The graph records slots. Neither profile offers `guarded()`. |
| V30 | Register facts. A general memory policy would first need an explicit segmented address and span contract. |
| HuC6280 | Optional whole-instruction block plans. No general register graph in this crate. |

## Allegrex and a store in a taken-only slot

Place `50800001 aca80000 00000000` at 0, 4, 8 with inactive VFPU
prefixes. This is BEQL a0,zero,+1 followed by SW t0,0(a1) and NOP.
Track a0 and a1. Seed a1 with `0x100`, grant writes to `0x100..=0x103`
and protect `0x103`. The branch target and the continuation after the
slot are both 8. [BEQL](https://courses.cs.washington.edu/courses/cse378/resources/mips32v2.pdf#page=64)
executes the slot only on a taken branch. See also [Allegrex pp. 19–20](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf).

The following results use `analyze_with_inputs` and ordinary `verify_memory`.
The successors are input indices directly after the branch.

| First word | Successors for a0=0 and 1 | Observed policy for both | Required when distinguishing a0=0 / a0=1 |
| --- | --- | --- | --- |
| `50800001` BEQL | 1, 2 | Deny | Deny / allow |
| `10800001` BEQ | 1 | Deny | Deny / deny |
| `54000001` BNEL zero,zero | 2 | Allow | Allow / allow |

Start here if adding another guarded profile. Resolve the branch before
selecting the slot or bypass. Require a slot write when the condition is
true or unknown. Keep the bypass when false or unknown. Check this
separately in the producer and certificate verifier. An invariant with
only the final PC cannot distinguish the two histories. The existing
[slot comparisons](paths.md) cover the structural graph.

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

A future proof needs both the value visible to the branch and the
pending update. It must keep early reads visible to `verify_ready_paths`
and respect the [LWL/LWR forwarding cases](../crates/program-analysis/tests/psx_merges.rs).
An insertion can consume a load delay even if it writes no registers.
These are static cases. They give no evidence about a device or game.
