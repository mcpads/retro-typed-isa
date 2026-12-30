# Check memory accesses

[API guide](../API.md) · [Bounds](../reference/analysis/bounds.md#bounds-of-declared-data-objects) · [Memory rules](../reference/analysis/memory.md#resolved-memory-operands) · [Image protection](../reference/analysis/memory.md#image-protection)

## Addresses and bounds

Use a table to check which record an access reaches. To check every
reachable access against readable and writable ranges, use a [memory policy](#check-memory-permissions).
Add [image protection](#protect-code-and-literals) when a store could change
an instruction or a literal used by the analysis.

For Z80, W65C816 and HuC6280 repeats with known initial registers, check
the [entire transfer](../reference/analysis/repeats.md) including possible
search tails and temporary stack bytes. To follow Z80 or W65C816
registers into the next instruction, call `.with_repeats()?` on the
register analysis, then `.verify_memory(&policy)?` on its result.
See [the copy and its successor](../crates/program-analysis/examples/checked_repeat.rs).
For [storage mirrors](../reference/analysis/repeats.md#storage-mirrors)
check permissions and prior writes separately. A permitted copy can
still read a byte produced by an earlier iteration.

Use `program_analysis::alignment` to derive the accessed bytes and
`program_analysis::bounds::Table::new(base, count, stride)` to describe
the expected records. A `ByteSpan` takes a start and a nonzero byte count.
For example, `ByteSpan::new(0xC000, 4)` has an inclusive last address of
`0xC003` and `ByteSpan::new(0xC000, 0)` returns `None`. Keep the caller's
byte counts separate from encoded displacements that a CPU scales.

For [data alignment](../reference/analysis/bounds.md#data-alignment-at-a-known-instruction),
check the effective addresses of SH-2, SH-4, MC68000 and PSX data
operands with the corresponding profile adapter, or
provide an explicit alignment for a strided layout or a register-relative
[ARM or Thumb scalar transfer](../crates/program-analysis/tests/arm_offsets.rs). To check
[object bounds](../reference/analysis/bounds.md#bounds-of-declared-data-objects), declare the
expected tables independently and verify pointers, counts, individual
record accesses and disjoint allocations. The
[SH-4 example](../crates/program-analysis/examples/checked_alignment.rs)
follows a pointer through a correctly placed literal and rejects a
misaligned load and two aligned loads that read the wrong record.
Use `alignment::verify_sh4` on the placed instruction with the register
values visible before it. Compare the returned access kind and byte span
with the required operation and `Table::field` for the expected index.

```sh
cargo run --locked -p program-analysis --example checked_alignment
```

### Check strided fields

Use `table.field_spans(indices, offset, width, alignment)` to keep the
individual transfers. For an address progression independent of a table,
use `bounds::StridedSpan::new(base, indices, stride, width, alignment)`.
The caller supplies the inclusive index range and proves the expression.

* `fields.element(i)` returns one selected byte range.
* `fields.first_overlap(bytes)` returns the first index touching an interval.
* `fields.first_shared_byte(other)` finds the first byte used by both layouts.
* `policy.check_strided(Write, fields)` checks each selected write and
  reports the first failing index and its usual permission error.

`Table::field` and `fields.extent()` include the gaps. The
[strided example](../crates/program-analysis/examples/checked_strided.rs)
allows a protected gap and rejects a write touching the final selected byte.

```sh
cargo run --locked -p program-analysis --no-default-features --example checked_strided
```

### Check memory permissions

Use [`memory::Policy`](../crates/program-analysis/src/memory/policy.rs) to
check a reachable graph of SM83, Z80, RP2A03, W65C816, MC68000, PSX,
Allegrex, ARM7TDMI, ARM946E-S, SH-2 or SH-4 instructions.
Declare the ranges independently of the code. All addresses in a check
must belong to the same logical CPU space.

1. Build a [`RegisterAnalysis`](analysis.md#query-registers-by-graph-index)
   with the registers that supply each address.
   Use `analyze_with_inputs` if the calling context guarantees entry values.
   The inputs must be distinct and tracked. Values outside the selected
   width fail with `AnalysisError::Input`.
2. Inspect `facts.memory_operands(i)` at a graph index. Each element
   retains its source access and a `bytes` result. A wrap can split one
   access into two spans. An unresolved operand remains an error even if
   the pointer bytes are known. An empty vector means no data accesses.
   `None` means no such graph index.
   For a masked index or distinct incoming addresses, inspect
   `facts.memory_cases(i)`. Iterate `alternatives()` for all operand
   lists. In the [array example](../crates/program-analysis/tests/memory_cases.rs)
   the expression `0x2000 + ((a0 & 3) << 3)` yields four word stores.
   Protecting byte `0x2004` leaves the stores legal. Protecting byte
   `0x201B` rejects the last one. A [sparse mask](../crates/program-analysis/tests/masked_values.rs)
   such as `a0 & 0x18` gives the same four offsets without a shift.
   [Bounds and limits](../reference/analysis/memory.md#finite-addresses)
   apply even when the underlying index is untracked.
3. Call `facts.verify_memory(&policy)` to check every reachable access.
   `readable` and `writable` are separate lists. Empty lists deny access.
   Check every candidate. Any byte in `protected` blocks a write.
   Both conditional effects and
   both directions of a read-modify-write are checked. Errors identify
   the original input index, the operand and the reason.
4. Check opaque exits and external effects separately or supply explicit
   [image boundaries](image.md#require-complete-coverage). The library does
   not select cartridge banks, resolve physical mirrors or model devices.
   Use `Table::check_access` when an instruction must use a specific record.

| Profile | Useful entry inputs | Address rules |
| --- | --- | --- |
| [V30 and V30MZ](banked-memory.md#v30-and-v30mz) | Complete words and DS, ES or SS | The segmented PC supplies CS. Compare code and data on the 20-bit bus. Use [`verify_strings`](banked-memory.md#v30-strings) for REP. |
| [HuC6280](banked-memory.md#huc6280) | A, X, Y, S and MPR0–7 | Ordinary operands are logical. Use `verify_pages` to check bus permissions and instruction bytes after TAM. |
| [SM83](../crates/program-analysis/tests/memory_policy.rs) | Individual byte registers and SP | Track both halves of a pair. The common query resolves stack bytes from SP. The existing `memory_accesses` query preserves symbolic stack locations. |
| [Z80](../crates/program-analysis/tests/z80_memory.rs) | Byte registers, including both halves of IX or IY, and SP | Use `index_before` or `pair_before` for the incoming word. Ports stay unsupported. Use `with_repeats` for whole copies and searches. |
| [MC68000](../crates/program-analysis/tests/m68000_memory.rs) | Physical address registers and four-byte data registers | Resolve A7 with `at.address_register`. MOVEM checks a contiguous range. MOVEP checks each transferred byte. Keep logical addresses and handle physical aliases separately. |
| [RP2A03](../crates/program-analysis/tests/rp2a03_memory.rs) | X, Y and the eight-bit S | Zero-page indexing wraps in eight bits. Stack addresses stay on page one. An indirect data address needs memory contents. |
| [W65C816](../crates/program-analysis/tests/w65c816_memory.rs) | Full C, DBR, D, S and X/Y at the selected index width | PBR comes from the placed point. In emulation supply S in `$0100..=$01FF`. [Bank and page rules](../reference/analysis/memory.md#resolved-memory-operands) depend on the form. |
| [PSX R3000A](../crates/program-analysis/tests/psx_memory.rs) | Nonzero GPRs | `alignment::verify_psx` checks one placed operand. Ordinary halfwords and words need natural alignment. Merge operations report the transferred lanes. |
| [Allegrex](../crates/program-analysis/tests/allegrex_memory.rs) | Nonzero base GPRs | Scalar, floating and VFPU transfers select their own bytes. Check SC and branch-likely slots as possible stores. CACHE stays unsupported. |
| [ARM7TDMI](../crates/program-analysis/tests/arm7_memory.rs) | Physical registers from `at.register_location(r)` | ARM and Thumb preserve conditional effects and banked SP. Inspect the [effective address and rotation](#arm7tdmi-conditional-accesses) for scalar word accesses. |
| [ARM946E-S](../crates/program-analysis/tests/arm946_memory.rs) | The same physical register lookup as ARM7TDMI | Use `memory::arm946` for ARMv5TE. LDRD and STRD require eight-byte alignment. |
| [SH-2](../crates/program-analysis/tests/sh2_memory.rs) | `Location::Register(r)` and `Gbr` | Supply the incoming R15 for stack operations. An exception frame stays unsupported. |
| [SH-4](../crates/program-analysis/tests/sh4_memory.rs) | `Location::General(at.general_register(r))` and `Gbr` | Supply the physical bank and PR/SZ profile. Cache operations cannot pass an ordinary data policy. |

For the other six CPU packages, see [address models and examples](operand-profiles.md).
Intel 80386 data checks require a descriptor snapshot.

### Check individual accesses

To check a separate inventory, pass each independently resolved
`alignment::Access` to `policy.check(access)`. You own the inventory in
that case. `ByteSpan::ALL` covers all concrete 32-bit addresses. It cannot
authorize an unresolved operand.

The [memory example](../crates/program-analysis/examples/checked_memory.rs)
checks a load pair against a specific four-byte field. It catches an
early use, a one-byte overlap with protected data and a misaligned LW.

```sh
cargo run --locked -p program-analysis --example checked_memory
```

### Protect code and literals

Use [`memory::Image`](../crates/program-analysis/src/memory/image.rs) to
check writes against the same inventory used to build the graph.
For a profile with 32-bit code locations, pass any aligned, immutable
image words with `with_literals`. The [SH-4 example](../crates/program-analysis/examples/checked_image.rs)
combines a stack pointer, a pointer loaded from the image and a writable
four-byte buffer inside an otherwise protected section.

```rust
let facts = Image::<Cpu>::new(&code)
    .with_literals(&words)
    .with_regions(&regions)
    .verify(entry, &registers, &inputs, &policy)?;
```

Omit both builders for code alone. Each `ImageRegion` may have explicit
writable data exceptions. One exception must contain the entire write
within each overlapping region. An exception grants no permission under
`Policy` and cannot touch code or any supplied word. `ImageError::Write`
identifies the store and the affected instruction, word or region.
Instruction indices always refer to the original code list.
See the [assumptions](../reference/analysis/memory.md#image-protection).
To reuse the inventory with a final write plan, [check the installed bytes](image.md#compare-the-installed-bytes).

The [MC68000 example](../crates/program-analysis/examples/checked_m68000_memory.rs)
admits a MOVEP store to four alternating bytes and rejects a store to
the other lanes. The [Z80 example](../crates/program-analysis/examples/checked_z80_memory.rs)
detects a conditional CALL whose return address could overwrite a reset
instruction at zero. Run each example with its own CPU feature.

```sh
cargo run --locked -p program-analysis --no-default-features --features sh4 --example checked_image
cargo run --locked -p program-analysis --no-default-features --features m68000 --example checked_m68000_memory
cargo run --locked -p program-analysis --no-default-features --features z80 --example checked_z80_memory
```

### Follow conditional addresses

Run [checked_guarded](../crates/program-analysis/examples/checked_guarded.rs)
with `cargo run --locked -p program-analysis --example checked_guarded`.
The IRQ example checks a post-indexed store and the next load for a
known zero and an unknown input. See [guarded facts](../reference/analysis/guarded.md)
for SH and MOS branches and the query limits.

In the [Thumb example](../crates/program-analysis/examples/checked_thumb_guards.rs),
a square followed by CMP and BNE determines whether a store reaches a
protected byte. The example also checks the proposed arrival states
against the placed image.

```sh
cargo run --locked -p program-analysis --no-default-features --features arm7tdmi --example checked_thumb_guards
```

### ARM7TDMI conditional accesses

For a placed instruction, pass the original instruction, its
`AnalysisPoint` and a physical register lookup to
[`memory::arm7::arm_operands` or `thumb_operands`](../crates/program-analysis/src/memory/arm.rs).
At a graph index use `facts.arm7_memory_operands(i)` for the same details.
For ARM946E-S, select the `arm946e-s` feature and use
`memory::arm946::arm_operands`, `memory::arm946::thumb_operands` or
`facts.arm946_memory_operands(i)`. Both sets of functions use the
same transfer fields. For IRQ entry, select
`ProcessorMode::Irq` and bind the IRQ SP returned by
`at.register_location(Register::SP)`. An unknown bank stays unresolved.

* Read `op.source.kind` and `op.source.occurrence` before using the result.
  `Conditional` describes a possible access. Keep the condition on the
  instruction. No inference about the current flags is required.
* Inspect `op.transfer` for `effective_address`, storage `bytes` and
  `rotate_right_bits`. The common `memory_operands` and `verify_memory`
  queries check the storage bytes. A word at an unaligned effective
  address can touch the preceding aligned byte.
* Use `op.check_alignment(2)` to require a two-byte layout alignment
  plus natural transfer alignment. This rejects a rotated word load.
  The existing `alignment::verify_arm_offset` still rejects conditional
  instructions. For an individual instruction check every operand,
  including both sides of SWP. Propagate each error.

The [IRQ example](../crates/program-analysis/examples/checked_arm7_memory.rs)
uses the same address for STR and STRNE. Protecting the fourth byte
rejects STRNE in the default check.

On either ARM-state profile, track the sources of a flag producer and call
`let guards = facts.arm_predicates()`. Use `guards.executes(i)` for the
instruction at graph index `i` and `guards.condition_before(i, cc)` for
a particular ARM condition. `guards.verify_memory(&policy)` skips an
instruction only on `Some(false)`. For `CMP r0,#0` followed by
`STRNE r0,[r1,#4]`, an established zero in r0 rules out the store. A one
or an unknown value still fails on the protected byte. Check each
independent entry, including any resume after an opaque call.

The caller supplies the memory map and device rules. See the
[scope and limits](../reference/analysis/memory.md#arm7tdmi-access-when-executed).

```sh
cargo run --locked -p program-analysis --example checked_arm7_memory
```

### ARM and Thumb register lists

Use `arm_block` or `thumb_block` in `memory::arm7` or `memory::arm946`
to [locate the word for each physical register](../reference/analysis/arm-words.md).
The [caller example](../crates/program-analysis/examples/checked_arm_words.rs)
checks which of two equally sized saves provides the IRQ link to a
subsequent PC load.

```sh
cargo run --locked -p program-analysis --no-default-features --features arm7tdmi --example checked_arm_words
```
