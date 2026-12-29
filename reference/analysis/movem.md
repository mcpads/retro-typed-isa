# MC68000 MOVEM register transfers

Enable `program-analysis` with feature `m68000`. The
[example](../../crates/program-analysis/examples/checked_m68000_movem.rs)
checks the memory policy, inspects each register and verifies the routine
with a private [stack frame](frames.md#mc68000).

```sh
cargo run -p program-analysis --no-default-features --features m68000 --example checked_m68000_movem
```

Use [`memory::m68000::movem`](../../crates/program-analysis/src/memory/m68000/movem.rs)
with a placed instruction, its analysis point and consistent incoming
register values. For a graph, `analysis.movem(index)` uses the tracked
constants. An absent instruction or a different opcode returns `None`.
The returned `source` preserves the memory direction. Check `bytes` for
the full operand before using any slot. The existing `memory_operands`
and `verify_memory` continue to use one aggregate per MOVEM.

## Matching save and restore positions

For incoming USP `$9000`, `48e7 8021` saves D0/A2/A7 with predecrement.
The corresponding postincrement load is `4cdf 8401`. Each raw mask is
read from bit zero upward. The decoder normalizes both to `$8401`.

| Register | Logical bytes | Store order | Load order | Load result |
| --- | --- | --- | --- | --- |
| A7 (USP) | `$8ffc..=$8fff` | 1 | 3 | Discard the read and finish with USP `$9000` |
| A2 | `$8ff8..=$8ffb` | 2 | 2 | Load the longword |
| D0 | `$8ff4..=$8ff7` | 3 | 1 | Load the longword |

[Motorola M68000PRM pp. 4-128–130](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=232)
specifies that MC68000 stores the **incoming** base when it occurs in the
predecrement list. MC68020 uses the base minus one operand. For a control
mode the cursor advances with no write-back, so a load into the base
takes its memory value. PC-relative forms use the EA extension at `PC+4`
(§§2.2.11–12). [MC68000UM §6.1](https://www.nxp.com/docs/en/reference-manual/MC68000UM.pdf)
selects USP or SSP. An unknown A7 stays explicit.

`Value::Store(None)` means the register contents are unknown. A word store
takes the low 16 bits. `Value::loaded(datum)` sign-extends word loads into
either register class. A discarded read still requires read permission.
Only a complete longword can restore an arbitrary entry identity. Equal
stack depths or equal register counts alone cannot establish preservation.

## Limits

A zero mask has no transfers or update and retains `Error::Unsupported`.
An unresolved base, invalid alignment or crossing a 24-bit bus window
leaves all slots present with the aggregate layout error. `update.after`
is the wrapping 32-bit result assuming normal completion. Address mapping,
faults, bus cycles and memory contents remain outside this query.

See the [stack correspondence theorem](../../verification/lean/Proofs/MovemWords.lean),
[comparison fixtures](../../verification/lean/EffectInputs/MovemWords.lean),
[public checks](../../verification/compare/effects/movem_words.rs)
and [Kani domains](../../verification/analysis-kani.md).
