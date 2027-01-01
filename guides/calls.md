# Check calls and required writes

[API guide](../API.md) · [Function contracts](../reference/analysis/calls.md#function-contracts-across-calls) · [SM83 frames](../reference/analysis/sm83.md#sm83-call-frames) · [Callbacks](dispatch.md#callbacks-and-jump-tables)

## Calls and stack frames

For a complete PSX, Allegrex or SuperH routine, check the function and its callees
together. Use a [caller region](#follow-a-register-through-a-call) for
a fragment with a known continuation. For [VR4300 and R5900](#vr4300-and-r5900),
use the wide GPR interfaces. SM83 has a separate [frame check](#check-an-sm83-restart-frame).

To [check a set of functions](../reference/analysis/calls.md#function-contracts-across-calls),
declare the inputs, preserved registers, results and writable argument
area for each body. The PSX, Allegrex, SH-2 and SH-4 policies check the link, stack and
registers across nested calls, including declared indirect targets. The
[SH-4 tests](../crates/program-analysis/tests/sh4_calls.rs) also show how to
check a local register jump and a detour back to external code. The
[call example](../crates/program-analysis/examples/checked_calls.rs) proves a
bounded result and the peak nested depth, then moves a saved return address
into the callee's writable argument area.

```sh
cargo run --locked -p program-analysis --example checked_calls
```

In `program_analysis::calls`, use `Function::new` to check a body and
`Function::external` to state a callee assumption. A successful check
can still have an unknown bound on nested stack use. The store callback
grants access outside the verified stack. Start with `|_| false` and
allow only the writes you can show are separate from protected memory.

Use [`proof.check_output`](installed-calls.md) on the final snapshot to
check all definitions, slots and supplied immutable words. The PSX
example changes a callee instruction without exceeding its return bound.

### VR4300 and R5900

Enable `vr4300` or `r5900` and import `program_analysis::calls::wide`.
Use its `Contract` and `Function` types with the CPU's `GeneralRegister`.
Declare the exact target of each JALR and prove the address from the
incoming values. After verification, check `proof.stack(entry)?.bound()`
when you need a closed bound. See the [register and stack rules](../reference/analysis/wide-calls.md).

The [VR4300 example](../crates/program-analysis/examples/checked_vr4300_calls.rs)
returns a call-slot argument through a child and rejects a target with the
wrong upper bits. The [R5900 example](../crates/program-analysis/examples/checked_r5900_calls.rs)
checks a packed register across an external call with a writable argument area.

```sh
cargo run --locked -p program-analysis --no-default-features --features vr4300 --example checked_vr4300_calls
cargo run --locked -p program-analysis --no-default-features --features r5900 --example checked_r5900_calls
```

### Check a stack budget and write sites

For PSX, Allegrex, SH-2 and SH-4, start with the returned `calls::Proof`
or the `graph` in a word proof. See [the exact rules](../reference/analysis/call-obligations.md).

1. Pass an inclusive byte limit and one allowance per open dependency to
   `verify_stack_limit`. Inspect the chain and all assumptions. Recheck
   proposed peaks with `LimitCertificate::check`.
2. Supply the entry SP, allocation and storage windows to
   `verify_stack_storage` or `LimitCertificate::check_storage`. The
   [PSX example](../crates/program-analysis/examples/checked_call_limits.rs)
   finds a code mirror even though the 40-byte stack fits.
3. Declare tracked words with `verify_*_with_words`. For a closed root,
   check the exact store sites with `verify_word_writes` or forbid writes
   to a subset with `verify_words_untouched`. The [restoring return slot](../crates/program-analysis/examples/checked_word_writes.rs)
   leaves the value unchanged after two stores.
4. To [check storage aliases](../reference/analysis/call-obligations.md#map-all-stores),
   call `proof.verify_store_aliases(root, limit, placement)`. Inspect
   `stores` for the callee, instruction PC and possible CPU bytes. Use
   `verify_words_untouched_mapped(root, &words, limit, placement)` when
   even a permitted store to one of the words would violate the contract.
   In the [PSX mirror example](../crates/program-analysis/examples/checked_call_aliases.rs)
   a return-slot store at `0x1700` can change the tracked word at `0x700`.
   Moving its backing to `0x703` still overlaps by one byte.

```sh
cargo run --locked -p program-analysis --example checked_call_limits
cargo run --locked -p program-analysis --example checked_word_writes
cargo run --locked -p program-analysis --example checked_call_aliases
```

### Allegrex

Enable the `allegrex` feature for PSP. Pass the alignment in bytes to
`calls::verify_allegrex(&functions, alignment, allow)`. The check requires
JR to sample the original R31. Add R31 to `Contract::preserves` if its
value must also survive the return slot.

Use `calls::verify_allegrex_with_words` for LW literals, writable words
and [guarded callbacks](dispatch.md#guarded-callbacks).
The [scalar tests](../crates/program-analysis/tests/allegrex_calls.rs)
show a 16-byte frame, a saved R31 at SP+12, a declared JALR target
and a word exchange in a return slot.

## Follow a register through a call

Use a [caller region](../reference/analysis/calls.md#register-operands-across-calls-in-a-region)
when the surrounding routine continues with other work. The
[SH-4 example](../crates/program-analysis/examples/checked_call_region.rs)
loads a pointer, increments it in a call slot, proves that the callee
preserves it and checks the alignment of the read after return.

```sh
cargo run --locked -p program-analysis --example checked_call_region
```

1. Put the caller's instructions in `calls::Region`. Include all branches,
   direct calls, slots and return sites. Give the exact external PC that
   follows the last ordinary instruction.
2. Supply every callee as a checked `Function`. Call `verify_sh4_region`,
   `verify_sh2_region`, `verify_psx_region` or `verify_allegrex_region` with
   the immutable words, stack alignment and store policy. SH-4 also
   requires explicit FPSCR state.
3. Look up `proof.operands(pc)` by the caller's execution address. Use
   `get(&location).constant()` for a known register operand. A volatile
   register or disagreeing incoming paths can leave the value unknown.
   Check each independent entry separately.

For your own path invariant,
[`FlowGraph::verify_fallthrough_paths`](../reference/analysis/paths.md#a-region-with-an-ordinary-continuation)
checks the exit and joins. You supply the call summaries and slot policy.

### Recover an argument at a later call

Use [verified callees](../reference/analysis/call-regions.md) to reuse
the same checked bodies across caller fragments. The
[SH-2 example](../crates/program-analysis/examples/checked_region_inputs.rs)
follows two indirect calls to the same target. The first callee must
preserve R9. At the second call the register holds 1, but the copy
already pushed onto the stack still holds 48.

```sh
cargo run --locked -p program-analysis --no-default-features --features sh2-core --example checked_region_inputs
```

### Check an SM83 restart frame

For an [SM83 call frame](../reference/analysis/sm83.md#sm83-call-frames), name the saved
bytes that a callee can replace and check the live registers on return.
The [restart example](../crates/program-analysis/examples/checked_sm83_frame.rs)
shows two hooks that leave the same word on the stack. Only one restores
the register that the continuation reads immediately.

```sh
cargo run --locked -p program-analysis --example checked_sm83_frame
```

## Required writes and byte routes

When a handoff also requires [specific writes on every path](../reference/analysis/paths.md#required-writes-on-checked-paths),
track the destination and value with
[`RequiredWrites`](../crates/program-analysis/src/writes.rs).
For SM83, `calls::sm83::verify_with_writes` checks direct byte stores
against the same origins used by the frame proof. The
[path tests](../crates/program-analysis/tests/required_writes.rs)
show how two branches can each initialize a byte once and why a store to
the wrong permitted address fails.

For [conditional SM83 outputs](../reference/analysis/sm83.md#sm83-conditional-outputs), declare
one `WriteArm` per outcome. The [arm tests](../crates/program-analysis/tests/sm83_write_arms.rs)
show two branches sharing a store while requiring different byte origins,
registers and cursor changes at the handoff.

To check which path a byte selects, give the frame proof an independent
exit PC for each possible input. The [SM83 route tests](../crates/program-analysis/tests/sm83_guards.rs)
cover unsigned bounds and inverted branches. The [route policy](../reference/analysis/sm83.md#sm83-byte-routes)
stops at the first exit, including a jump back to a reader.
