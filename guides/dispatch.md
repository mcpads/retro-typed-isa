# Callbacks and jump tables

[API guide](../API.md) · [Dispatch rules](../reference/analysis/dispatch.md) · [Callback contracts](../reference/analysis/calls.md#writable-words-and-guarded-callbacks)

## Guarded callbacks

For [writable words and guarded callbacks](../reference/analysis/calls.md#writable-words-and-guarded-callbacks),
declare the aligned words, their effects at each return and the interface
at each indirect site. The [callback example](../crates/program-analysis/examples/guarded_callback.rs)
checks a pointer exchange and the argument passed on the nonzero branch.
It rejects an overwrite in the branch slot. The callback remains an open
dependency. A [conditional stack limit](calls.md#check-a-stack-budget-and-write-sites)
requires an explicit allowance for the site.

For PSP use [the Allegrex word policy](calls.md#allegrex). A scalar LW
can feed an ordinary BEQ immediately. Test the same register used by
JALR and keep its value intact through the branch slot.

For SH-4, pass explicit FPSCR precision and transfer size to
`verify_sh4_with_words`. The [SH-4 cases](../crates/program-analysis/tests/sh4_words.rs)
use a GPR MOV.L, TST of the register with itself, BT or BT/S to skip the
zero case and JSR through that same register.

```sh
cargo run --locked -p program-analysis --example guarded_callback
```

## PSX jump tables

For a [bounded PSX jump table](../reference/analysis/dispatch.md#bounded-psx-jump-tables),
pass the guard, lookup and jump with their slots to
[`dispatch::verify_psx`](../crates/program-analysis/src/dispatch.rs).
It checks the address selected by each input and compares each stored
destination with the expected row. You can check the destination blocks
separately. Ordinary flow analysis still leaves the indirect exit open.

For a [leaf routine with returns](../reference/analysis/dispatch.md#psx-return-paths),
put the same five inputs in `PsxTable`. Supply the remaining instructions
once, including the default and each return slot. In `PsxPathContract`
set the entry constants, registers to preserve, required return values,
data permissions and any storage windows. Include every table read.

Call `table.verify_paths(&arms, &contract)`. In the
[example](../crates/program-analysis/examples/checked_psx_paths.rs),
both selectors jump to the same store, but only one can reach byte 519.
Inspect `dispatch().cases()` for both rows and `successors(24)` for the
distinct destinations after the JR slot. Use `live_in(R::V0, true)` to
locate instructions where the caller needs the incoming result.

```sh
cargo run --locked -p program-analysis --no-default-features --features psx-r3000a --example checked_psx_paths
```

## MC68000 indexed longwords

For [MC68000 indexed loads](../reference/analysis/dispatch.md#mc68000-indexed-longwords),
use `AnalysisPoint::address_register` to select physical A7 storage.
Supply the *incoming* register values to `alignment::verify_m68000`.
An even longword address can still refer to the wrong slot. Pass the
independently declared layout to
[`dispatch::M68000WordTable`](../crates/program-analysis/examples/checked_m68000_table.rs)
to check each ID in a word-indexed table.

```sh
cargo run --locked -p program-analysis --example checked_m68000_table
```

## Z80 byte routes

For [forward-only Z80 fragments](../reference/analysis/dispatch.md#z80-byte-routes) use
[`dispatch::Z80ByteRoutes`](../crates/program-analysis/examples/checked_z80_routes.rs).
Construct it once from the installed bytes and logical PC. Call `prove` for
each declared byte or flag assignment and compare the exit, register facts
and optional byte store with an independent layout. An unknown condition
is an error. An unknown output does not establish a required value.

```sh
cargo run --locked -p program-analysis --example checked_z80_routes
```
