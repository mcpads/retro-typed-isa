# Using the Retro Typed ISA API

Start with [a single instruction](#decode-one-instruction) or use the
[task index](README.md#analyzing-placed-instructions) to find a specific
check. The examples use synthetic inputs and run from the workspace root.
For a separate Rust project, follow [the dependency setup](#use-the-crates-in-another-project).

## Decode one instruction

The [first example](crates/sm83/examples/placed_instruction.rs) decodes a
conditional branch at CPU address `0x0200`, encodes it again and checks
both destinations.

```sh
cargo run --locked -p sm83 --example placed_instruction
```

It prints `Taken 0x0204, fallthrough 0x0202`.

Import `TypedIsa` and `StaticSemantics` from `typed_isa_core` to use the
shared methods on a profile such as `sm83::Sm83`.

| Call | What to keep |
| --- | --- |
| `Sm83::decode_one(&window, &pc)?` | The typed instruction and the exact prefix it consumed. A slice may contain more instructions. |
| `Sm83::encode_one(decoded.instruction(), &pc)?` | The encoded bytes. At the original location compare these with `decoded.source()`. |
| `Sm83::semantics(decoded.instruction(), &pc)?` | The control action, fallthrough, delay slot, location accesses and static references. |

In this example the next byte after the branch belongs to a NOP. Comparing
the encoded branch with the whole input window would reject a valid decode.
The two destinations describe possible control flow. Choosing one requires
a fact about the zero flag.

## Use the crates in another project

The [workspace](README.md#crates) contains separate Cargo packages.
Add the [CPU profile](#choose-a-profile-type) and the crates whose APIs you call directly. Use
`typed-isa-core` for the shared traits and `program-analysis` for register
and routine checks. Rust imports use underscores in place of hyphens.

### Local checkout

Run this in a POSIX shell at the repository root. It creates a new binary
in a temporary directory and runs the same example as a downstream user.

```sh
repo="$PWD"
demo="$(mktemp -d)/isa-demo"
cargo new --bin --vcs none "$demo"
cp "$repo/crates/sm83/examples/placed_instruction.rs" "$demo/src/main.rs"
(
    cd "$demo"
    cargo add --path "$repo/crates/typed-isa-core"
    cargo add --path "$repo/crates/sm83"
    cargo run --locked
)
```

The new project is at `$demo`. For example, to try the buffer check there,
add the analysis crate and copy the example into its own Cargo target.

```sh
(
    cd "$demo"
    cargo add --path "$repo/crates/program-analysis"
    mkdir -p examples
    cp "$repo/crates/program-analysis/examples/checked_sm83_buffer.rs" examples/
    cargo run --locked --example checked_sm83_buffer
)
```

### Git revision

To pin the first example's dependencies in a fresh project, run this
from the consuming project. Set `$repo` to the path of a local checkout
whose current commit is available on the remote.

```sh
url=https://github.com/mcpads/retro-typed-isa.git
rev=$(git -C "$repo" rev-parse HEAD)
cargo add --git "$url" --rev "$rev" typed-isa-core sm83
```

For the routine examples add `program-analysis` and the appropriate
CPU package, such as `sh4`, to that same command. Use a single source
and revision across the related packages. A trait from a path dependency
and one from a Git dependency can have different Cargo identities.

Commit the application's `Cargo.lock`. If Rust reports a missing trait
implementation for a profile you expect to work, check `cargo tree -d`
and the source entries in the lockfile for duplicate crate identities.

### Select CPU profiles for program-analysis

The default build enables all twelve profiles. To use the
[ARM7TDMI IRQ example](#arm7tdmi-conditional-accesses) from a project
beside this checkout, select the `arm7tdmi` feature. It covers both ARM
and Thumb. Keep the three dependencies on the same checkout or Git revision.

```toml
[dependencies]
program-analysis = { path = "../retro-typed-isa/crates/program-analysis", default-features = false, features = ["arm7tdmi"] }
arm7tdmi = { path = "../retro-typed-isa/crates/arm7tdmi" }
typed-isa-core = { path = "../retro-typed-isa/crates/typed-isa-core" }
```

Feature names match the [CPU packages](#choose-a-profile-type) that
implement `RegisterProfile`. Combine them as needed. `arm946e-s` also
enables `arm7tdmi` for its base instruction types. With defaults disabled
and no CPU features, only the shared analysis APIs are available.

From this repository, check one profile in isolation and run its example.

```sh
cargo tree --locked -p program-analysis --no-default-features --features arm7tdmi -e normal,build
cargo run --locked -p program-analysis --no-default-features --features arm7tdmi --example checked_arm7_memory
```

The only ISA workspace packages in that tree should be `program-analysis`,
`arm7tdmi` and `typed-isa-core`. In a consuming project, run
`cargo tree -e features -i program-analysis` to find other dependencies
that enable profiles. [Cargo combines features](https://doc.rust-lang.org/cargo/reference/features.html#feature-unification)
across dependencies, so a workspace build that includes `checked-trampoline`
can enable the defaults again.

## Find signatures and run the examples

From the workspace root, build the local API reference and test its examples.

```sh
cargo doc --locked --workspace --no-deps
cargo test --locked --workspace --doc
```

Open `target/doc/typed_isa_core/index.html` for the protocol or
`target/doc/program_analysis/index.html` for the checks. A custom
`CARGO_TARGET_DIR` replaces `target`. In Rustdoc, open a trait's
*Implementors* section to see which profiles support it. For example,
all CPU crates provide `StaticSemantics`, while value tracking requires
[`RegisterProfile`](crates/program-analysis/src/lib.rs).

Most examples check a valid input first, then deliberately change it.
A diagnostic printed by an example can be the expected rejection. The
example exits successfully only if its assertions hold.

## Choose a profile type

All of these types implement `TypedIsa` and `StaticSemantics`.
Choose one type for the mode at the instruction being checked. Consult
the [profile matrix](PROFILE_SEMANTICS.md#profile-matrix) for the
additional state to supply at the analysis point. For example, an SH-4
profile selects PR and SZ, while its analysis point supplies bank state.

| Cargo package | Rust imports after `use` | `RegisterProfile` |
| --- | --- | --- |
| `allegrex` | `allegrex::Allegrex` | Yes |
| `arm7tdmi` | `arm7tdmi::{Arm7TdmiArm, Arm7TdmiThumb}` | Yes |
| `arm946e-s` | `arm946e_s::{Arm946EsArm, Arm946EsThumb}` | Yes |
| `huc6280` | `huc6280::HuC6280` | No |
| `i386` | `i386::{I386Code16, I386Code32}` | No |
| `m68000` | `m68000::Mc68000` | Yes |
| `powerpc-gekko-750cl` | `powerpc_gekko_750cl::{PowerPcGekko, PowerPc750Cl}` | No |
| `psx-r3000a` | `psx_r3000a::PsxR3000A` | Yes |
| `r5900` | `r5900::R5900` | No |
| `rp2a03` | `rp2a03::Rp2A03` | Yes |
| `sh2` | `sh2::Sh2` | Yes |
| `sh4` | `sh4::{Sh4Pr0Sz0, Sh4Pr0Sz1, Sh4Pr1Sz0, Sh4Pr1Sz1}` | Yes |
| `sm83` | `sm83::Sm83` | Yes |
| `tlcs900h` | `tlcs900h::Tlcs900H` | No |
| `v30` | `v30::V30` | Yes |
| `v30mz` | `v30mz::V30Mz` | No |
| `v810` | `v810::V810` | No |
| `vr4300` | `vr4300::{Vr4300Fr0, Vr4300Fr1}` | No |
| `w65c816` | `w65c816::{W65C816M8X8, W65C816M8X16, W65C816M16X8, W65C816M16X16}` | Yes |
| `z80` | `z80::Z80` | Yes |

`RegisterProfile` enables `RegisterAnalysis` for selected locations on
that CPU. Call, frame and memory policies each have their own scope.
You can still use sequence analysis and the common flow graph on
profiles without register analysis.

## Place code and declare inputs

1. Choose the [exact CPU profile](PROFILE_SEMANTICS.md) and supply its
   [code location](ISA.md#code-locations) and required mode. For SM83 a
   PC is enough for instruction semantics. For SH-4 choose the FPSCR
   interpretation and register banks. Use `Sh4Pr0Sz1` for register-pair
   FPU transfers. The reserved `Sh4Pr1Sz1` rejects all F-group words.
   The patch tool owns the mapping
   between file offsets, banks and CPU addresses.
2. For generated code use the profile's [checked assembler](ISA.md#checked-assembly).
   Keep the resulting bytes, instruction spans, labels and literal data.
   A general [label](ISA.md#resolved-labels) can also point at data or the
   end of the output. Use an instruction label or check membership in the
   instruction spans before using it as a code entry.
3. For a placed routine, supply the instructions at their CPU addresses,
   including required delay slots. Keep data out of that inventory.
   For an installed-image check, decode the actual output at those addresses
   and compare it with the intended program. Checking the assembler's own
   inventory alone cannot detect later file changes.
4. Declare expectations from the surrounding format or calling convention.
   For example, use the record's allocated length to check a loop count.
   Using the same immediate for both would let a generator error pass.

## Control flow and registers

Use `StaticSemantics::analyze_sequence` with each instruction's architectural
address and required context. The [sequence analysis](SEMANTICS.md#sequence-analysis)
reports basic blocks, control destinations, storage accesses and references.
The [Z80 example](crates/z80/src/lib.rs) shows how to find an internal branch.
For W65C816, `AssembledProgram::analyze()` uses the mode recorded for each
instruction during assembly.

Use [`FlowGraph::propagate`](SEMANTICS.md#entry-propagation-and-liveness)
to follow direct control flow from a known entry. It stops at calls,
indirect transfers and delayed execution. Use `propagate_with_slots` when
you can supply a policy that validates each mandatory delay slot.
Inspect `opaque_exits()` before treating the graph as a complete routine.

For [register analysis](SEMANTICS.md#register-analysis), pass the code,
entry point and registers to `RegisterAnalysis::<Cpu>::analyze`.
Include the source registers needed to compute each result. Use
`analyze_with_inputs` for known entry values or `analyze_with_literals`
for immutable, aligned words from the image on supported profiles.
To combine both, call `RegisterAnalysis::<Cpu>::analyze_with_inputs_and_literals`
with the code, entry, tracked registers, inputs and image words in that
order. The [ARM7 IRQ test](crates/program-analysis/tests/arm7_memory.rs)
binds the banked stack pointer at entry and reads a separate pointer from
an image word before checking both stores in the same graph.

| Query | How to interpret it |
| --- | --- |
| `facts.graph().facts().instructions()[i].point` | The architectural point at discovery index `i`. Entry has index zero. |
| `facts.graph().input_index(i)` | The corresponding position in the original instruction list. Unreachable instructions have no discovery index. |
| `facts.before(i, &reg)` | The value visible to this instruction. `None` means the index or location is missing. A present value with `constant == None` means no single constant was proved. |
| `facts.after(i, &reg)` | The outgoing value before the next join. A delayed result may still be pending. |
| `facts.uses(Definition::Write(i), &reg)` | The discovery indices of reads that this write may supply. |

The [PSX example](crates/program-analysis/src/profiles.rs) shows a load in
a branch slot. An adjacent LWL and LWR to the same register can forward
the merge input in either order. A read of that register as the second
address base still fails. Use `verify_ready_paths` to reject early reads
after the second instruction. The [merge tests](crates/program-analysis/tests/psx_merges.rs)
include producers on different incoming edges. Other tests illustrate
[MC68000 partial registers and condition codes](crates/program-analysis/tests/m68000.rs),
[RP2A03 reset and stack values](crates/program-analysis/tests/rp2a03.rs),
[W65C816 mixed-width transfers](crates/program-analysis/tests/w65c816.rs),
[SM83 register pairs](crates/program-analysis/tests/sm83.rs),
[ARM immediates and predication](crates/program-analysis/tests/arm.rs) and
[Thumb literal loads](crates/program-analysis/tests/thumb.rs) on ARM7TDMI
and ARM946E-S.

On SM83, handle the `Result` from `sm83::encode_bytes(&op)?` and
`op.form()?` when upgrading from the infallible API. `Load8` with two
`IndirectHl` operands would encode HALT and is rejected. Use
`Instruction::Halt` for the actual wait. See the
[operand matrix](crates/sm83/tests/public_api.rs).
`RegisterAnalysis::<Sm83>::memory_accesses(i)` yields one access per
memory byte for a reachable graph index. Look for
`MemoryAddress::Direct(address)` and handle unresolved operands explicitly.
Use `graph().input_index(i)` to report the original instruction.
Include `Location::Status(StatusLocation::Carry)` alongside the byte
registers to follow addresses computed with ADC, SBC or a rotate through
carry. For example, after SCF and SBC A,A, the accumulator is $FF and
the output carry is one for every input A. A subsequent LD C,A and
LDH [C],A writes $FFFF. A missing or conflicting carry leaves that
address unresolved. See the [carry and join tests](crates/program-analysis/tests/sm83.rs).

For [ARM7TDMI interworking](crates/arm7tdmi/tests/placed_pc.rs), use
`TypedIsa::decode_one` with the instruction address. BX PC has a direct
ARM destination. For a proven BX register value use
`AnalysisPoint::exchange_target(value)`. For an ARMv4T ARM-state LDR pc use
`armv4t_ldr_pc_target(address, value)` with the address of the loaded word.
Both return the destination point or `None` on an invalid operand. Check
the resulting state and instruction boundary against the actual image.

For a PC-relative ARM load, `ArmInstruction::pc_relative_address(pc)`
returns the effective byte address. Use it to enforce natural alignment
in a pointer pool. The static memory reference identifies the storage
word, which can start earlier for a rotated LDR.

```sh
cargo test --locked -p program-analysis --doc
```

For MC68000 use `AnalysisPoint::address_register` to select physical A7
storage. Supply the *incoming* register values to `alignment::verify_m68000`.
An even longword address can still refer to the wrong slot. Pass the
independently declared layout to
[`dispatch::M68000WordTable`](crates/program-analysis/examples/checked_m68000_table.rs)
to check each ID in a word-indexed table.

```sh
cargo run --locked -p program-analysis --example checked_m68000_table
```

For short, forward-only Z80 fragments use
[`dispatch::Z80ByteRoutes`](crates/program-analysis/examples/checked_z80_routes.rs).
Construct it once from the installed bytes and logical PC. Call `prove` for
each declared byte or flag assignment and compare the exit, register facts
and optional byte store with an independent layout. An unknown condition
is an error. An unknown output does not establish a required value.

```sh
cargo run --locked -p program-analysis --example checked_z80_routes
```

These examples show how to check placed code without a ROM. The
[SM83 example](crates/program-analysis/examples/checked_sm83.rs) follows
two paths to a call and catches a change to L on just one path. The
[Thumb example](crates/program-analysis/examples/checked_thumb.rs) reads
a literal from the image and checks the exact BX destination, including
the instruction state. The [Allegrex example](crates/program-analysis/examples/checked_allegrex.rs)
binds two entry registers, follows a product through LO and checks a table's
end offset after the call's delay slot.

```sh
cargo run --locked -p program-analysis --example checked_sm83
cargo run --locked -p program-analysis --example checked_thumb
cargo run --locked -p program-analysis --example checked_allegrex
```

## Check every path

For a whole routine, [check every path](SEMANTICS.md#checking-every-path-through-a-routine)
with `FlowGraph::verify_paths`. Specify the state that must agree at joins,
the effects of allowed external calls and the exact exit conditions.
`program_analysis::verify_ready_paths` also rejects early uses of delayed
register results. The [link preservation example](crates/program-analysis/examples/checked_paths.rs)
checks a conditional call, then removes the restore on just one path.

```sh
cargo run --locked -p program-analysis --example checked_paths
```

For an interrupt handler, use
[`FlowGraph::verify_handler_paths`](SEMANTICS.md#exception-handlers).
List `(input_index, HandlerExit::ExceptionReturn)` for every permitted
return instruction. With a delay slot, check the frame before the return,
then acknowledge `PathAction::Exit` at the slot. A separately checked wait
continuation can be declared as `HandlerExit::Wait { resume }` with its
exact external point. The [handler tests](crates/program-analysis/tests/handler_paths.rs)
cover SH-2 and SH-4 slots, an ARM conditional return and the SM83 distinction
between a subroutine return and an interrupt return.

To check addresses and call arguments, use
[`verify_value_paths`](SEMANTICS.md#values-and-byte-ranges-on-checked-paths).
Read the register values before a store or after a call's delay slot.
Track ordering and counts in your own path state. The
[table example](crates/program-analysis/examples/checked_table.rs) checks a
store for every possible input index. It then widens the mask and moves
the field past the last record to show two rejected programs.

```sh
cargo run --locked -p program-analysis --example checked_table
```

## Addresses and bounds

Use `program_analysis::alignment` to derive the accessed bytes and
`program_analysis::bounds::Table::new(base, count, stride)` to describe
the expected records. A `ByteSpan` takes a start and a nonzero byte count.
For example, `ByteSpan::new(0xC000, 4)` has an inclusive last address of
`0xC003` and `ByteSpan::new(0xC000, 0)` returns `None`. Keep the caller's
byte counts separate from encoded displacements that a CPU scales.

For [data alignment](SEMANTICS.md#data-alignment-at-a-known-instruction),
check the effective addresses of SH-2, SH-4, MC68000 and PSX data
operands with the corresponding profile adapter, or
provide an explicit alignment for a strided layout or a register-relative
[ARM or Thumb scalar transfer](crates/program-analysis/tests/arm_offsets.rs). To check
[object bounds](SEMANTICS.md#bounds-of-declared-data-objects), declare the
expected tables independently and verify pointers, counts, individual
record accesses and disjoint allocations. The
[SH-4 example](crates/program-analysis/examples/checked_alignment.rs)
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
[strided example](crates/program-analysis/examples/checked_strided.rs)
allows a protected gap and rejects a write touching the final selected byte.

```sh
cargo run --locked -p program-analysis --no-default-features --example checked_strided
```

### Check memory permissions

Use [`memory::Policy`](crates/program-analysis/src/memory/policy.rs) to
check a reachable graph of SM83, Z80, RP2A03, W65C816, MC68000, PSX,
ARM7TDMI, SH-2 or SH-4 instructions.
Declare the ranges independently of the code. All addresses in a check
must belong to the same logical CPU space.

1. Build a `RegisterAnalysis` with the registers that supply each address.
   Use `analyze_with_inputs` if the calling context guarantees entry values.
   The inputs must be distinct and tracked. Values outside the selected
   width fail with `AnalysisError::Input`.
2. Inspect `facts.memory_operands(i)` at a graph index. Each element
   retains its source access and a `bytes` result. A wrap can split one
   access into two spans. An unresolved operand remains an error even if
   the pointer bytes are known. An empty vector means no data accesses.
   `None` means no such graph index.
3. Call `facts.verify_memory(&policy)` to check every reachable access.
   `readable` and `writable` are separate lists. Empty lists deny access.
   Any byte in `protected` blocks a write. Both conditional effects and
   both directions of a read-modify-write are checked. Errors identify
   the original input index, the operand and the reason.
4. Check opaque exits and external effects separately. The library does
   not select cartridge banks, resolve physical mirrors or model devices.
   Use `Table::check_access` when an instruction must use a specific record.

| Profile | Useful entry inputs | Address rules |
| --- | --- | --- |
| [SM83](crates/program-analysis/tests/memory_policy.rs) | Individual byte registers and SP | Track both halves of a pair. The common query resolves stack bytes from SP. The existing `memory_accesses` query preserves symbolic stack locations. |
| [Z80](crates/program-analysis/tests/z80_memory.rs) | Byte registers, including both halves of IX or IY, and SP | Use `index_before` or `pair_before` for the incoming word. Ports and repeating block effects stay unsupported. |
| [MC68000](crates/program-analysis/tests/m68000_memory.rs) | Physical address registers and four-byte data registers | Resolve A7 with `at.address_register`. MOVEM checks a contiguous range. MOVEP checks each transferred byte. Keep logical addresses and handle physical aliases separately. |
| [RP2A03](crates/program-analysis/tests/rp2a03_memory.rs) | X, Y and the eight-bit S | Zero-page indexing wraps in eight bits. Stack addresses stay on page one. An indirect data address needs memory contents. |
| [W65C816](crates/program-analysis/tests/w65c816_memory.rs) | DBR, D, S and X/Y at the selected index width | PBR comes from the placed point. In emulation supply S in `$0100..=$01FF`. [Bank and page rules](SEMANTICS.md#resolved-memory-operands) depend on the form. |
| [PSX R3000A](crates/program-analysis/tests/psx_memory.rs) | Nonzero GPRs | `alignment::verify_psx` checks one placed operand. Ordinary halfwords and words need natural alignment. Merge operations report the transferred lanes. |
| [ARM7TDMI](crates/program-analysis/tests/arm7_memory.rs) | Physical registers from `at.register_location(r)` | ARM and Thumb preserve conditional effects and banked SP. Inspect the [effective address and rotation](#arm7tdmi-conditional-accesses) for scalar word accesses. |
| [SH-2](crates/program-analysis/tests/sh2_memory.rs) | `Location::Register(r)` and `Gbr` | Supply the incoming R15 for stack operations. An exception frame stays unsupported. |
| [SH-4](crates/program-analysis/tests/sh4_memory.rs) | `Location::General(at.general_register(r))` and `Gbr` | Supply the physical bank and PR/SZ profile. Cache operations cannot pass an ordinary data policy. |

For another profile, pass each independently resolved
`alignment::Access` to `policy.check(access)`. You own the inventory in
that case. `ByteSpan::ALL` covers all concrete 32-bit addresses. It cannot
authorize an unresolved operand.

The [memory example](crates/program-analysis/examples/checked_memory.rs)
checks a load pair against a specific four-byte field. It catches an
early use, a one-byte overlap with protected data and a misaligned LW.

```sh
cargo run --locked -p program-analysis --example checked_memory
```

### Protect code and literals

Use [`memory::Image`](crates/program-analysis/src/memory/image.rs) to
check writes against the same inventory used to build the graph.
For a profile with 32-bit code locations, pass any aligned, immutable
image words with `with_literals`. The [SH-4 example](crates/program-analysis/examples/checked_image.rs)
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
See the [assumptions](SEMANTICS.md#image-protection).

The [MC68000 example](crates/program-analysis/examples/checked_m68000_memory.rs)
admits a MOVEP store to four alternating bytes and rejects a store to
the other lanes. The [Z80 example](crates/program-analysis/examples/checked_z80_memory.rs)
detects a conditional CALL whose return address could overwrite a reset
instruction at zero. Run each example with its own CPU feature.

```sh
cargo run --locked -p program-analysis --no-default-features --features sh4 --example checked_image
cargo run --locked -p program-analysis --no-default-features --features m68000 --example checked_m68000_memory
cargo run --locked -p program-analysis --no-default-features --features z80 --example checked_z80_memory
```

### ARM7TDMI conditional accesses

For a placed instruction, pass the original instruction, its
`AnalysisPoint` and a physical register lookup to
[`memory::arm7::arm_operands` or `thumb_operands`](crates/program-analysis/src/memory/arm7.rs).
At a graph index use `facts.arm7_memory_operands(i)` for the same details.
Use the incoming register values. For IRQ entry, select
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

The [IRQ example](crates/program-analysis/examples/checked_arm7_memory.rs)
uses the same address for STR and STRNE. Protecting the fourth byte
rejects STRNE even though it only writes when its condition holds.
The caller supplies the memory map and device rules. See the
[scope and limits](SEMANTICS.md#arm7tdmi-access-when-executed).

```sh
cargo run --locked -p program-analysis --example checked_arm7_memory
```

## Calls and stack frames

To [check a set of functions](SEMANTICS.md#function-contracts-across-calls),
declare the inputs, preserved registers, results and writable argument
area for each body. The PSX, SH-2 and SH-4 policies check the link, stack and
registers across nested calls, including declared indirect targets. The
[SH-4 tests](crates/program-analysis/tests/sh4_calls.rs) also show how to
check a local register jump and a detour back to external code. The
[call example](crates/program-analysis/examples/checked_calls.rs) proves a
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

### Follow a register through a call

Use a [caller region](SEMANTICS.md#register-operands-across-calls-in-a-region)
when the surrounding routine continues with other work. The
[SH-4 example](crates/program-analysis/examples/checked_call_region.rs)
loads a pointer, increments it in a call slot, proves that the callee
preserves it and checks the alignment of the read after return.

```sh
cargo run --locked -p program-analysis --example checked_call_region
```

1. Put the caller's instructions in `calls::Region`. Include all branches,
   direct calls, slots and return sites. Give the exact external PC that
   follows the last ordinary instruction.
2. Supply every callee as a checked `Function`. Call `verify_sh4_region`,
   `verify_sh2_region` or `verify_psx_region` with the immutable words,
   stack alignment and store policy. SH-4 also requires explicit FPSCR state.
3. Look up `proof.operands(pc)` by the caller's execution address. Use
   `get(&location).constant()` for a known register operand. A volatile
   register or disagreeing incoming paths can leave the value unknown.
   Check each independent entry separately.

For your own path invariant, [`FlowGraph::verify_fallthrough_paths`](SEMANTICS.md#a-region-with-an-ordinary-continuation)
checks the exit and joins. You supply the call summaries and slot policy.

For an [SM83 call frame](SEMANTICS.md#sm83-call-frames), name the saved
bytes that a callee can replace and check the live registers on return.
The [restart example](crates/program-analysis/examples/checked_sm83_frame.rs)
shows two hooks that leave the same word on the stack. Only one restores
the register that the continuation reads immediately.

```sh
cargo run --locked -p program-analysis --example checked_sm83_frame
```

## Required writes and byte routes

When a handoff also requires [specific writes on every path](SEMANTICS.md#required-writes-on-checked-paths),
track the destination and value with
[`RequiredWrites`](crates/program-analysis/src/writes.rs).
For SM83, `calls::sm83::verify_with_writes` checks direct byte stores
against the same origins used by the frame proof. The
[path tests](crates/program-analysis/tests/required_writes.rs)
show how two branches can each initialize a byte once and why a store to
the wrong permitted address fails.

For [conditional SM83 outputs](SEMANTICS.md#sm83-conditional-outputs), declare
one `WriteArm` per outcome. The [arm tests](crates/program-analysis/tests/sm83_write_arms.rs)
show two branches sharing a store while requiring different byte origins,
registers and cursor changes at the handoff.

To check which path a byte selects, give the frame proof an independent
exit PC for each possible input. The [SM83 route tests](crates/program-analysis/tests/sm83_guards.rs)
cover unsigned bounds and inverted branches. The [route policy](SEMANTICS.md#sm83-byte-routes)
stops at the first exit, including a jump back to a reader.

## SM83 buffer checks

Run the [buffer example](crates/program-analysis/examples/checked_sm83_buffer.rs)
to check a four-byte clear followed by packing two nibbles into a byte.

```sh
cargo run --locked -p program-analysis --example checked_sm83_buffer
```

1. Call `program_analysis::calls::sm83::verify` with the placed instructions,
   entry PC and frame contract. The two-argument callback identifies
   permitted non-stack stores. The caller must justify their separation
   from the stack.
2. Call [`Proof::verify_byte_fill`](SEMANTICS.md#sm83-counted-byte-fills)
   with the half-open PC interval, loop head, intended byte span and fill
   value. The interval starts at entry and ends just after the NZ branch.
3. Use `proof.before(pack_pc)` to check D and E before packing. This SM83
   method takes a CPU address. The register analysis above uses a graph
   index.
4. Describe the saved register pairs in output order with `PackedWord`.
   Each `push` is the PC of the saving instruction, even when a later push
   has moved the saved word relative to SP. Pass the packing interval and
   the words to [`Proof::verify_word_packing`](SEMANTICS.md#sm83-packed-words).

The valid program passes. A count of five produces `GuardError::Invalid`.
With a mask of `0x1F`, C bit 4 leaks into the position reserved for E bit 0.
`PackingError::Bit` reports the store PC, output byte and bit, and the
expected stack byte and bit. Indices start at zero. A successful packing
check covers one visit and the cursor advance. Check the surrounding loop
count, destination capacity and any later writes separately.

For [counted SM83 byte copies](SEMANTICS.md#sm83-counted-byte-copies),
give `Proof::verify_byte_copies` the interval, loop heads and expected
source and destination spans. The [copy tests](crates/program-analysis/tests/sm83_copies.rs)
cover two consecutive buffers, an interior entry and cursor wrap.

See the [fill tests](crates/program-analysis/tests/sm83_fills.rs) for
changes to the count, stride, flags and setup. The
[packing tests](crates/program-analysis/tests/sm83_packing.rs) distinguish
two live saves, follow individual bits through masks, swaps and ORs, and
check each store via DE.

### Padded prefixes and byte mappings

The [format example](crates/program-analysis/examples/checked_sm83_mapping.rs)
accepts one to three consecutive tags starting at `0x30`. Any remaining
positions must contain `0xFF`. An input of `30 FF 32` must fail even
though the first tag is correct. On success the copy writes the tags
unchanged and replaces padding with zero.

```sh
cargo run --locked -p program-analysis --example checked_sm83_mapping
```

1. After `calls::sm83::verify`, give `Proof::verify_padded_prefix` the
   scan interval, source span, first tag, padding and reject PC. The end
   of the interval is the success PC. Check the code at both exits.
2. Give `Proof::verify_mapped_copy` the copy interval, the same source,
   one `CopyLoop` and an independent `u8 -> u8` mapping. The copy proof
   tests **all** input bytes, including those rejected by the scan.
   If your format omits the last tag, `GuardError::MappedByte` reports
   the store PC, input `0x32`, expected zero and actual `0x32`.
3. Check that the source remains unchanged between the intervals.
   [The accepted loops](SEMANTICS.md#sm83-mapped-copies-and-padded-prefixes)
   require ordinary memory. The [tests](crates/program-analysis/tests/sm83_mapping.rs)
   cover a skipped padding read, a stale flag and a bypassed store.

### SM83 word checks

In the [word example](crates/program-analysis/examples/checked_sm83_words.rs)
the first two little-endian words must be in `0x1200..=0x1234`. The third
must be `0xFEED`. All six bytes must remain stable and disjoint from the stack.

```sh
cargo run --locked -p program-analysis --example checked_sm83_words
```

1. Run `calls::sm83::verify`. Establish the number of used slots in C,
   from a constant as in the example or from a preceding
   [prefix scan](#padded-prefixes-and-byte-mappings) with the same capacity.
2. Give `Proof::verify_padded_words` the scan interval, a `PaddedWords`
   declaration and an independent predicate for a used word. The source
   span counts **bytes**. The capacity is 1 to 255 **words**. Set
   `advance` to the increment of HL after the high byte. Check the success
   handler at the exclusive end and the failure handler at `reject`.
3. For a single decision use `Proof::verify_word_routes` with A holding
   the high byte, a distinct low register and a function giving the first
   exit PC for each word. Narrowing the range by one in the example yields
   `GuardError::WordRoute` with word `0x1234` and both exit PCs.

See the [accepted instructions](SEMANTICS.md#sm83-word-routes-and-padded-word-scans)
and the [tests](crates/program-analysis/tests/sm83_words.rs) for branch
joins, skipped slots and padding errors.

### Counted stores through DE

Use [`Proof::verify_counted_stores`](SEMANTICS.md#sm83-counted-stores)
to connect per-visit checks to the destination of an entire loop.
The [store example](crates/program-analysis/examples/checked_sm83_stores.rs)
checks two tags, skips one reserved byte and writes two pairs.

```sh
cargo run --locked -p program-analysis --example checked_sm83_stores
```

1. Give each `StoreLoop` the head PC, the ordered store PCs for **one**
   pass and a `ByteSpan` covering **all** passes. In the example the
   second loop has two store sites and a four-byte destination.
2. Pass all loops sharing DE in one interval. Start at the setup of the
   first loop and end just after the last NZ branch. The example rejects
   a three-byte destination even though the individual stores are valid.
3. To check a reserved zero, first verify a zero fill on the same
   `Proof`. Check that the second interval begins where the fill ends and
   that later code and callees preserve the byte. Skipping a byte alone
   establishes no value for it.

The [store tests](crates/program-analysis/tests/sm83_stores.rs) include
a helper call inside a loop. A callee that replaces even one byte of
the saved DE can invalidate the next store. Inner loops must preserve
the store count at joins. Full coverage assumes that control reaches
the end of the interval.

## Object fields and SuperH routes

To check which [object field](SEMANTICS.md#object-field-reads) supplies a register,
use `Function::with_field_reads` with the entry pointer, byte offset, load
and consuming sites. The [field tests](crates/program-analysis/tests/field_reads.rs)
show why an aligned load from a neighboring field or a register overwrite
on just one branch fails. For a [field update](SEMANTICS.md#object-field-updates),
add `Function::with_field_updates` to require the same address, register
and signed change through the [word store](crates/program-analysis/tests/field_updates.rs).

For [SuperH field routes](SEMANTICS.md#superh-field-routes), use
`Function::with_field_routes` to specify which PC each range of loaded
or updated words must reach first. The
[route tests](crates/program-analysis/tests/field_routes.rs) cover the
remaining values, signed and unsigned boundaries and a store between
comparison and branch. A mismatch reports a word and both destinations.

The [SH-4 example](crates/program-analysis/examples/checked_field_routes.rs)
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

### Compare two SuperH loads

When **both** operands vary, use
[`Function::with_comparison_routes`](SEMANTICS.md#superh-comparisons-between-loads).
The [SH-4 example](crates/program-analysis/examples/checked_comparison.rs)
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
expected and actual first destinations. The [comparison tests](crates/program-analysis/tests/comparison_routes.rs)
also cover reversed operands, unsigned order and a branch bypassing a
load. Verify the [effective addresses](#addresses-and-bounds) and the
contents of any immutable table separately. The comparison holds for
arbitrary loaded values under the declared memory assumptions.

### SH-4 call setup

Use [`calls::verify_sh4_call_setups`](SEMANTICS.md#sh-4-call-arguments-and-converted-fields)
to check the normal SH-4 call graph and one or more straight-line setup
intervals in PR=SZ=0. In the [example](crates/program-analysis/examples/checked_sh4_setup.rs)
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
   for an unadjusted byte. Check [load addresses](#addresses-and-bounds)
   and supply a separate store policy.
3. Match `calls::Error::Setup`. `SetupError::Argument` identifies the
   register, expected source and observed source if known. In the example
   the diagnostic reads `R5 expected MOV.W at 0x00000004 -2, found MOV.B at 0x00000002`.
   The addresses point to the load instructions. The signed adjustment
   applies to the loaded value.
   `SetupError::Field` reports missing, repeated or incorrect writes.
   The [tests](crates/program-analysis/tests/sh4_setups.rs) also exercise
   lost origins, side entries and a field store in the slot.

### SH-4 constant fields

Use [`calls::verify_sh4_initialized_calls`](SEMANTICS.md#sh-4-constant-field-initialization)
to check constant words alongside the arguments and converted fields.
The [example](crates/program-analysis/examples/checked_sh4_initializers.rs)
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
   `SetupError::Invalid`. The [tests](crates/program-analysis/tests/sh4_initializers.rs)
   cover call preservation, conflicting incoming values and signed zero.

## SH-2 longword choices and word stores

Use these [local checks](SEMANTICS.md#sh-2-longword-selection-and-word-stores)
when the code and its immutable literal pool have separate ranges. Decode the
installed instructions with `sh2::verify_placed_program`, pair each with its
PC and supply the literal bytes at their image addresses. Describe the
expected result independently of those bytes.

```sh
cargo run --locked -p program-analysis --example checked_sh2_choice
cargo run --locked -p program-analysis --example checked_sh2_store
```

* The [choice example](crates/program-analysis/examples/checked_sh2_choice.rs)
  calls [`Sh2LongwordChoice::verify`](crates/program-analysis/src/dispatch/choice.rs).
  Set `probe` to the address read by MOV.L, `key` to the expected word and
  `equal` and `different` to the two JMP destinations. Reversing BT to BF
  produces a `Mapping` error with both destinations exchanged. Check the
  actual code at each destination separately.
* The [store example](crates/program-analysis/examples/checked_sh2_store.rs)
  calls [`Sh2WordStore::verify`](crates/program-analysis/src/writes/word.rs).
  Name the entry pointer, ordered operations on the low 16 bits and
  destination. For `Indexed`, specify the entry register copied into R0
  as `index`. Set `branch` to `Some(exit_pc)` when the store is in a BRA
  slot. A wrong operand fails at its operation, and using an earlier
  intermediate at the correct destination fails at the store.

The fragment starts outside any slot. Check alternate entries, register
liveness, data placement and aliasing in the surrounding program. A local
proof cannot establish whether a particular arm is taken at run time.

## Callbacks and jump tables

For [writable words and guarded callbacks](SEMANTICS.md#writable-words-and-guarded-callbacks),
declare the aligned words, their effects at each return and the interface
at each indirect site. The [callback example](crates/program-analysis/examples/guarded_callback.rs)
checks a pointer exchange and the argument passed on the nonzero branch.
It rejects an overwrite in the branch slot. The callback remains an open
dependency, so the proof gives no total stack bound.

```sh
cargo run --locked -p program-analysis --example guarded_callback
```

For a [bounded PSX jump table](SEMANTICS.md#bounded-psx-jump-tables),
pass the guard, lookup and jump with their slots to
[`dispatch::verify_psx`](crates/program-analysis/src/dispatch.rs).
It checks the address selected by each input and compares each stored
destination with the expected row. You can check the destination blocks
separately. Ordinary flow analysis still leaves the indirect exit open.

## Checking a patch before writing

Keep the original image, proposed write ranges, typed programs and
address mapping together. Verify instruction changes with the appropriate
[replacement or hook check](#inline-replacements-and-call-hooks), then
bind code and data to one write plan. Reopen the produced bytes for an
independent audit if the patch passes through another writer.

For a fixed-size image, use [`FixedImagePlan`](ISA.md#instruction-sources-and-fixed-images)
to check code, data, metadata and retained bytes together. Supply an
independent typed assembly and map each instruction byte to its file offset.
The plan checks the original bytes before writing. Its `audit` method also
accepts output built by another tool.

For an existing `WritePlan`, `TypedSources` can bind several code writes to
one region. Enable the `expected-write` feature of `w65c816` to use
[`bind_program_writes`](crates/w65c816/src/writes.rs). The
[W65C816 example](crates/expected-write/examples/w65c816_runs.rs) grows an
image and binds the entire routine using the accumulator and index widths
recorded by the assembler.

```sh
cargo run --locked -p expected-write --example w65c816_runs
```

If your generator already keeps an assembly catalog and a complete plan,
[`mapped_verifier`](ISA.md#source-resolution-and-audit) can borrow the typed
instructions by source ID. Supply the target's address mapping to check
every instruction byte against its destination during application and audit.

## Inline replacements and call hooks

Use `checked_replacement::InlineReplacement::check` for a straight-line
edit. For a transfer to a separate body, start with
`checked_trampoline::Hook::check` on a supported call profile. Review the
displaced instructions, return path, memory permissions and stack budget
before authorizing either write.

The [inline replacement policy](ISA.md#inline-replacement) covers equal-size
straight-line code. Its scope depends on the code ranges, entry points,
address mapping and protected storage supplied by the patch generator.

The [V30 example](crates/checked-replacement/examples/v30_inline.rs) changes
one glyph width in a synthetic image. It checks the input, a retained branch,
a protected register and a segmented data reference before handing the
validated bytes and original typed assembly to `expected-write`.

```sh
cargo run --locked -p checked-replacement --example v30_inline
```

The [call hook example](crates/checked-trampoline/examples/v30_hook.rs)
sets a column count, replays a displaced width assignment and returns.
It submits the call and body to one write plan. See the [relocation and
hook policy](ISA.md#relocation-and-call-hooks) for supported forms and
required evidence.

```sh
cargo run --locked -p checked-trampoline --example v30_hook
```

The [PSX example](crates/checked-trampoline/examples/psx_hook.rs) saves RA,
calls across jump regions and [checks both writes](ISA.md#verifying-both-writes)
with independent CPU and file address mappings.

```sh
cargo run --locked -p checked-trampoline --example psx_hook
```

Use [recording comparison](ISA.md#comparing-recorded-hook-runs) to check
external observations of V30, native W65C816, SH-2 and PSX R3000A hooks.
The [stack tests](crates/checked-trampoline/tests/trace.rs) and
[delay and memory tests](crates/checked-trampoline/tests/recordings.rs)
show the required inputs and rejection cases.
