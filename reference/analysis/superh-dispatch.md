# SuperH indexed jumps and returning functions

[Dispatch rules](dispatch.md) · [Function contracts](calls.md) · [Runnable example](../../crates/program-analysis/examples/checked_superh_dispatch_calls.rs)

Use [`verify_sh2_calls` or `verify_sh4_calls`](../../crates/program-analysis/src/dispatch/superh.rs)
when the caller can establish the selector range and table base at a single
entry. Supply four placed instructions, a `SuperhTable`, all destination
bodies and direct callees as `Arm` entries, and one `ArmContract`. SH-4
also takes an explicit `FpscrState` immediately after the instructions.

## Local lookup

Use `verify_sh2_prefix(code, table, sp, &memory)` or
`verify_sh4_prefix(code, fpscr, table, sp, &memory)` when the caller owns
the continuations. Supply `None` for an unknown SP. A slot copying it
then yields no constant for its destination. `Some(0)` is a known zero.
Each row still needs logical read permission.

`SuperhPrefix` reports the logical code and table extents, jump PC,
ordered cases, known register arguments after the slot, input reads and
possible writes. The caller checks whether the targets can be entered,
physical placement, aliases and subsequent control flow. To verify these
against a supplied inventory, use the call API above. `SuperhCalls::prefix`
returns the local evidence checked during that call.

## Entry and transfer

The selector is the unsigned value of R0 on entry. The caller establishes
`R0 < destinations.len()` and `Rm == base`. These are preconditions.
The prefix contains no bounds check and defines no fallback. R0, Rm, Rn
and R15 must be distinct. Supply these four consecutive instructions.

| Instruction | Checked effect for selector `s` |
| --- | --- |
| `SHLL2 R0` | R0 becomes `4 * s`. |
| `MOV.L @(R0,Rm),Rn` | Read exactly four bytes starting at `base + 4 * s` into Rn. |
| `JMP @Rn` | Select the absolute target held in Rn before the slot. |
| `NOP`, `MOV #imm,Rd` or `MOV Rs,Rd` | Finish the slot before checking the destination's inputs. Rd cannot be R15. |

The slot can overwrite Rn or R0. For example, after `MOV #-128,Rn` the
arm receives `0xffff_ff80` in Rn. The jump still uses the table entry.
An unknown source removes the old destination fact. Reading R15 copies
the SP declared by `StackPlacement` in the call API.

Supply exactly four bytes per expected destination in a nonempty,
longword-aligned table. The SH-2 profile uses big-endian data and SH-4
uses little-endian data. Each load must fit a single readable interval.
The final byte can be at `0xffff_ffff`. Wrapping is rejected. Every
decoded target must equal its independently supplied, two-byte-aligned
destination. Repeated targets retain separate entry checks.

## Calls and storage

The prefix leaves PR and SP unchanged. The destination returns through
the original PR. [Arm verification](../../crates/program-analysis/src/calls/arms.rs)
checks each post-slot argument against the destination's declared bounds.
Every destination must guarantee the common return values and preserved
registers. A prefix write to a preserved register fails even for
`MOV R8,R8`. Arm preservation concerns the value at return.

Supply a stable `StorageWindow` map covering the entire fixed inventory,
protected ranges, required stack bytes and non-stack stores. The prefix,
table, arms and all callees must occupy distinct logical and mapped
storage, including slots. The private stack and non-stack stores must
avoid writes through mirrors of the prefix and table. The arm policy
checks private frames by stack placement and non-stack stores by the
logical write policy and storage identities. Non-stack reads in arm
bodies are unsupported.

On SH-4 use the primary general and floating banks throughout. Integer
dispatch works with each of the four PR/SZ profiles. PR=SZ=1 reserves
FPU instructions. The result assumes normally completing instructions,
the supplied installed code and immutable data, no outside entry and
no interfering writes or mapping changes. It gives no termination bound.

## Reading the result

- `jump()` locates the JMP. `destination(s)` returns its sampled target.
  `arm_input(s, location)` gives an established non-SP GPR value after
  the slot. Both queries return `None` outside the selector domain.
- `reads_input(location)` reports possible use before an unconditional
  replacement in the prefix. `may_write(location)` includes the slot.
  These register queries exclude any later demand from the destinations
  and their callers. They cannot certify scratch-register use on their own.
- `arms().roots()` lists distinct destinations. `arms().proof()` exposes
  the call graph. `arms().peak()` gives the largest checked stack depth
  in bytes across the destination trees.

Run the [two profiles](../../crates/program-analysis/examples/checked_superh_dispatch_calls.rs)
and their [source-based tests](../../crates/program-analysis/tests/superh_dispatch_calls.rs)
from the workspace root.

```sh
cargo run -p program-analysis --no-default-features --features sh2,sh4 --example checked_superh_dispatch_calls
cargo test -p program-analysis --no-default-features --features sh2,sh4 --test superh_dispatch_calls
```

The architectural rules come from Renesas
[SH-1/SH-2/SH-DSP Software Manual](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=190),
sections 6.1.25, 6.1.33–34 and 6.1.58, and the
[SH-4 Software Manual](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=331),
sections 9.48, 9.56–57 and 9.88. See also the SH-4
[FPSCR restrictions](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=147)
and sections 9.26 and 9.37 for the mode-specific arm tests.
