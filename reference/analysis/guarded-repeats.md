# Branches around whole repeat instructions

[Repeat operations](repeats.md) · [Image verification](image.md#choose-the-per-entry-analysis) · [Independent checks](../../verification/guarded-repeats.md)

Use `RegisterAnalysis::with_guarded_repeats()` for Z80 and the four
W65C816 width profiles when flags control whether a transfer executes
or what its continuation may do. It consumes the ordinary analysis.
The entry values must suffice to bound each **reachable** repeat.
An unresolved count or address on a possible path fails the check.

```rust
let paths = analysis.with_guarded_repeats()?;
paths.verify_memory(&policy)?;
let proposal = paths.certificate();
proposal.check(paths.ordinary(), &policy)?;
```

## Follow the search result

Run [the Z80 example](../../crates/program-analysis/examples/checked_guarded_repeat.rs)
with `cargo run --locked -p program-analysis --no-default-features --features z80 --example checked_guarded_repeat`.

CPIR starts with HL at 8000h and BC=2. JP PO skips the following
`LD (HL),A` when BC is exhausted. A match on the first byte leaves
BC=1 and P/V set, permitting a store at 8001h. The other outcomes
leave BC=0, P/V clear and no store. With BC=3, a second-byte match
can also write 8002h. A grant for 8001h alone now fails.

| Operation | Complete exits used by the graph |
| --- | --- |
| Z80 LDIR, LDDR | Exhaust BC, clear P/V and preserve S, Z and C. |
| Z80 CPIR, CPDR | Preserve C. A stop before exhaustion sets Z and P/V and clears S. At exhaustion P/V is clear. A zero or either sign of a nonzero difference is possible. |
| W65C816 MVN, MVP | Use the full accumulator plus one for the length. Advance each index at its active width, leave the full accumulator at FFFFh and set DBR to the destination bank. Preserve the control flags. |

## Query or check the result

`memory::block::GuardedRepeatAnalysis` exposes `ordinary`, `blocks`,
`reachable`, `flags_before`, `executes`, `branch_taken`, `values_before`
and `values_after`. Use graph indices. Only the internal repeat edge is
replaced. A real outer loop must still close. A skipped conditional Z80
call or return has no stack access. Its structural boundary remains.

A state binds a full row of register values to one incoming flag
assignment. Rows retain correlations between registers up to 256
alternatives per assignment. An overflowing join keeps only values
shared by every row. A search with more than 256 possible lengths
forgets the registers it can write but retains all possible exit flags
and all payload reads. An unresolved later address still fails.

`GuardedRepeatCertificate::states[i]` holds one or more
`GuardedRepeatState { flags, values }` rows for a covered point. Each
value is a single constant or `None` for unknown in tracked-location
order. Tracked flag bits must agree with the assignment. The checker
validates every row, including extra rows. It checks each possible
exit against an entire proposed successor row. A list of separate
register projections cannot authorize a missing combination.

Use `verify_guarded_repeats` on a prepared or mapped image to protect
the inventory. For multiple entries use `verify_guarded_repeat_entries`
or `verify_guarded_repeat_complete`. The latter keeps structural coverage,
exit approvals and readiness obligations. Use `check_certificate` or
`check_certified_complete` to check supplied tables under the same
image rules. Storage windows must stay fixed. Reads use logical
permissions. Check [read aliases](repeats.md#storage-mirrors) separately.

These checks assume an uninterrupted, normally completing transfer.
The processor profile owns the mode. The caller owns device behavior,
interrupts, mapping changes and the contents of memory.
