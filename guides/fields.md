# Object fields and SuperH routes

[API guide](../API.md) · [Call checks](calls.md#calls-and-stack-frames) · [Field contracts](../reference/analysis/fields.md#object-field-reads) · [SH-2 fragments](../reference/analysis/fields.md#sh-2-longword-selection-and-word-stores)

Start with the [function contract](calls.md#calls-and-stack-frames)
for the code you want to check. A field read identifies the origin of
a value. A route checks which branch that value takes. The examples use
byte offsets from the object pointer.

To check which [object field](../reference/analysis/fields.md#object-field-reads) supplies a register,
use `Function::with_field_reads` with the entry pointer, byte offset, load
and consuming sites. The [field tests](../crates/program-analysis/tests/field_reads.rs)
show why an aligned load from a neighboring field or a register overwrite
on just one branch fails. For a [field update](../reference/analysis/fields.md#object-field-updates),
add `Function::with_field_updates` to require the same address, register
and signed change through the [word store](../crates/program-analysis/tests/field_updates.rs).

For [SuperH field routes](../reference/analysis/fields.md#superh-field-routes), use
`Function::with_field_routes` to specify which PC each range of loaded
or updated words must reach first. The
[route tests](../crates/program-analysis/tests/field_routes.rs) cover the
remaining values, signed and unsigned boundaries and a store between
comparison and branch. A mismatch reports a word and both destinations.

The [SH-4 example](../crates/program-analysis/examples/checked_field_routes.rs)
checks a mode field and an adjacent counter. It supplies the FPSCR state,
a four-byte stack alignment and a single permitted store to
`verify_sh4_with_literals`.

```sh
cargo run --locked -p program-analysis --example checked_field_routes
```

| Declaration | Value being checked | Common mistake |
| --- | --- | --- |
| `FieldRead` | The register at the named uses still holds the loaded word. | Passing the encoded MOV.L displacement of 1 where the API expects a byte offset of 4. |
| `FieldUpdate` | The same field receives the original word plus the declared delta modulo 2³². | Assuming this also grants store permission. |
| `FieldInput::Loaded(pc)` | The original word at the load PC. | Giving the comparison PC. |
| `FieldInput::Updated(pc)` | The new word stored by the update starting at that load PC. | Giving the store PC or using the old word for the threshold. |

`FieldRoutes` takes disjoint inclusive ranges of raw `u32` words and a
destination for the remainder. Leave at least one word for the remainder.
For a signed test `counter >= 7`, the matching range is
`7..=i32::MAX as u32`. The example catches an inverted mode branch at
input 0, a strict comparison at 7 and an unsigned comparison at
`0x80000000`. Inspect the `calls::Error::Route` variant for
`RouteError::Mismatch(load, word, expected, actual)`. It gives the load
PC, the input word and both destinations. The word is a counterexample
under the declared contract. Whether it occurs during a run and what
happens after the stop are separate questions.

`RouteError::Invalid` means the verifier could not establish the route.
For example, `FieldRoutes` needs a proved constant when the threshold is
in a second register.

## Compare two SuperH loads

When **both** operands vary, use
[`Function::with_comparison_routes`](../reference/analysis/fields.md#superh-comparisons-between-loads).
The [SH-4 example](../crates/program-analysis/examples/checked_comparison.rs)
compares a 32-bit value against a sign-extended 16-bit limit.

```sh
cargo run --locked -p program-analysis --example checked_comparison
```

For `value > limit`, put the value's MOV.L PC in
`ComparisonLoad::Word32` on the left and the limit's MOV.W PC in
`ComparisonLoad::Signed16` on the right. Either may load first. Set
`signed` for the intended 32-bit ordering after extension. Assign the same
destination to `less` and `equal`, and a different one to `greater`.

The example then changes the equality requirement. A
`RouteError::PairMismatch` gives both load PCs, a pair of words, and the
expected and actual first destinations. The [comparison tests](../crates/program-analysis/tests/comparison_routes.rs)
also cover reversed operands, unsigned order and a branch bypassing a
load. Verify the [effective addresses](memory.md#addresses-and-bounds) and the
contents of any immutable table separately. The comparison holds for
arbitrary loaded values under the declared memory assumptions.

## SH-4 call setup

Use [`calls::verify_sh4_call_setups`](../reference/analysis/fields.md#sh-4-call-arguments-and-converted-fields)
to check the normal SH-4 call graph and one or more straight-line setup
intervals in PR=SZ=0. In the [example](../crates/program-analysis/examples/checked_sh4_setup.rs)
the delay slot moves a signed byte into R5. The memory field at entry
R4 + 8 receives a converted halfword with a bias of -2.

```sh
cargo run --locked -p program-analysis --example checked_sh4_setup
```

1. In each `Sh4CallSetup`, set `first` to the first instruction needed
   to explain the values, including the loads. Set `call` to the owner
   PC. The verifier includes its slot automatically.
2. Name required registers in `arguments` and every store in
   `float_fields`. Field keys use an entry register and a byte offset.
   A `Sh4Integer` combines an entry register or load PC with a signed
   addend applied before conversion. Use `Sh4Input::Signed8(pc).into()`
   for an unadjusted byte. Check [load addresses](memory.md#addresses-and-bounds)
   and supply a separate store policy.
3. Match `calls::Error::Setup`. `SetupError::Argument` identifies the
   register, expected source and observed source if known. In the example
   the diagnostic reads `R5 expected MOV.W at 0x00000004 -2, found MOV.B at 0x00000002`.
   The addresses point to the load instructions. The signed adjustment
   applies to the loaded value.
   `SetupError::Field` reports missing, repeated or incorrect writes.
   The [tests](../crates/program-analysis/tests/sh4_setups.rs) also exercise
   lost origins, side entries and a field store in the slot.

## SH-4 constant fields

Use [`calls::verify_sh4_initialized_calls`](../reference/analysis/fields.md#sh-4-constant-field-initialization)
to check constant words alongside the arguments and converted fields.
The [example](../crates/program-analysis/examples/checked_sh4_initializers.rs)
stores an integer at entry R4 and a single-precision value at R4 + 4
in the call slot.

```sh
cargo run --locked -p program-analysis --example checked_sh4_initializers
```

1. Wrap a [`Sh4CallSetup`](#sh-4-call-setup) in `Sh4InitializedCall`.
   Include every required store from `first` through the call slot.
   Keep the ordinary store policy and prove object alignment and disjointness.
2. In `constant_fields` pair each entry register and aligned byte offset
   with the expected `u32` bits. Each key belongs to one list and must
   be written exactly once. For a floating-point constant use
   `1.0_f32.to_bits()`. Passing integer `1` in the example produces
   `SetupError::Constant` with expected `0x00000001` and actual `0x3f800000`.
3. If a source was set before an earlier call, the callee contract must
   establish its value on return. An unknown source gives
   `SetupError::Invalid`. The [tests](../crates/program-analysis/tests/sh4_initializers.rs)
   cover call preservation, conflicting incoming values and signed zero.

## SH-2 longword choices and word stores

Use these [local checks](../reference/analysis/fields.md#sh-2-longword-selection-and-word-stores)
when the code and its immutable literal pool have separate ranges. Decode the
installed instructions with `sh2::verify_placed_program`, pair each with its
PC and supply the literal bytes at their image addresses. Describe the
expected result independently of those bytes.

```sh
cargo run --locked -p program-analysis --example checked_sh2_choice
cargo run --locked -p program-analysis --example checked_sh2_store
```

* The [choice example](../crates/program-analysis/examples/checked_sh2_choice.rs)
  calls [`Sh2LongwordChoice::verify`](../crates/program-analysis/src/dispatch/choice.rs).
  Set `probe` to the address read by MOV.L, `key` to the expected word and
  `equal` and `different` to the two JMP destinations. Reversing BT to BF
  produces a `Mapping` error with both destinations exchanged. Check the
  actual code at each destination separately.
* The [store example](../crates/program-analysis/examples/checked_sh2_store.rs)
  calls [`Sh2WordStore::verify`](../crates/program-analysis/src/writes/word.rs).
  Name the entry pointer, ordered operations on the low 16 bits and
  destination. For `Indexed`, specify the entry register copied into R0
  as `index`. Set `branch` to `Some(exit_pc)` when the store is in a BRA
  slot. A wrong operand fails at its operation, and using an earlier
  intermediate at the correct destination fails at the store.

The fragment starts outside any slot. Check alternate entries, register
liveness, data placement and aliasing in the surrounding program. A local
proof cannot establish whether a particular arm is taken at run time.
