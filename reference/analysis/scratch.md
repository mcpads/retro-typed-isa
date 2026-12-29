# Check temporary registers before inserting code

[Register facts](registers.md) · [Liveness](flow.md#entry-propagation-and-liveness) · [Runnable Thumb example](../../crates/program-analysis/examples/checked_thumb_guards.rs)

Call `RegisterAnalysis::verify_scratch_before` on the **original**
[supported graph](guarded.md). It checks whether the continuation could
observe a register or flag overwritten by an insertion.

```rust
old.verify_scratch_before(site, &fragment, &[result], |_, _| true)?;
```

* `site` is the graph discovery index. The old instruction at that
  index still runs. Use `graph().input_index(i)` to find its source row.
* `fragment` contains typed instructions. The check encodes them and
  derives read and write effects starting at the site. Every possible
  write counts, even a conditional one. The original list of tracked
  registers need not include the temporary.
* `outputs` explicitly authorizes changes to live storage. Use only the
  intended results. A byte of D0 cannot authorize a longword write.
* `external(exit, location)` returns true if code at that external point
  might use the location. Return true when unsure. Opaque exits always
  count as uses.

For each remaining write, every structural path must avoid a use until
a definite replacement of the same storage. An overlapping read counts.
A read and write in one instruction observes the incoming value. The
insertion might change a branch decision, so an arm excluded by the
original register inputs still counts.

The check accepts sequential instructions with immediate register or
flag effects. MOS permits registers and NZCV. SuperH permits resolved
general registers and T. Allegrex and PSX permit GPRs. Even a folded
PSP branch that skips the next word is a control transfer. An output
cannot authorize a memory access, a control transfer, a mode or bank
switch, or insertion in a delay slot.
`guarded::ScratchError::Live(step, location)` reports the first offending
write. The fragment index `step` starts at zero.

For [PS1 code](mips-guards.md#check-a-ps1-insertion),
`ScratchError::Pending { site, producer, location }` rejects a nonempty
insertion that could consume a load delay. Both indices are graph
indices. A pending register can be untracked. The old value is live
before the load if the following instruction can read it without
forwarding or an external successor may need it. The original
`pending_reads()` list uses inventory indices.

A successful check makes no claim about the intended output value, a
save and restore sequence, relocation, other entry points or the ABI.
Place the modified program and [verify its image](guarded.md#image-protection)
again. See [the path proof and comparisons](../../verification/arm-results.md).
