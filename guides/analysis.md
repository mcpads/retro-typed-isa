# Analyze a placed routine

[API guide](../API.md) · [Sequence and flow](../reference/analysis/flow.md#sequence-analysis) · [Register facts](../reference/analysis/registers.md#register-analysis) · [Path checks](../reference/analysis/paths.md#checking-every-path-through-a-routine)

## Place code and declare inputs

Start with the [single-instruction example](../API.md#decode-one-instruction)
if you only need to decode a byte sequence. For a routine, keep the
instruction addresses and the initial state available for [register queries](#query-registers-by-graph-index)
and [path checks](#check-every-path).

1. Choose the [exact CPU profile](../PROFILE_SEMANTICS.md) and supply its
   [code location](../ISA.md#code-locations) and required mode. For SM83 a
   PC is enough for instruction semantics. For SH-4 choose the FPSCR
   interpretation and register banks. Use `Sh4Pr0Sz1` for register-pair
   FPU transfers. The reserved `Sh4Pr1Sz1` rejects all F-group words.
   The patch tool owns the mapping
   between file offsets, banks and CPU addresses.
2. For generated code use the profile's [checked assembler](../reference/assembly.md#checked-assembly).
   Keep the resulting bytes, instruction spans, labels and literal data.
   A general [label](../reference/assembly.md#resolved-labels) can also point at data or the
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

## Original instruction lengths

Use [`StaticSemantics::decode_with_semantics`](../ISA.md#analyze-source-bytes)
when inspecting a byte stream. Keep the returned facts with the exact
bytes in `decoded.source()`. For example, a V30 call through `[BX+0]` can
consume three bytes and lower to two. Only the source length locates the
original return site. The [V30MZ example](../crates/v30mz/src/lib.rs)
shows this distinction.

For a list of known instruction starts, pass the bytes and their points to
[`SequenceAnalysis::try_analyze`](../crates/v30mz/tests/source_extent.rs)
with a callback that returns the facts from `decode_with_semantics`.
Passing just the typed instruction to `analyze_sequence` instead uses the
lowered length. Keep using the exact round-trip checks for generated code.

## Control flow and registers

Use `StaticSemantics::analyze_sequence` with each instruction's architectural
address and required context. The [sequence analysis](../reference/analysis/flow.md#sequence-analysis)
reports basic blocks, control destinations, storage accesses and references.
The [Z80 example](../crates/z80/src/lib.rs) shows how to find an internal branch.
For W65C816, `AssembledProgram::analyze()` uses the mode recorded for each
instruction during assembly.

Use [`FlowGraph::propagate`](../reference/analysis/flow.md#entry-propagation-and-liveness)
to follow direct control flow from a known entry. It stops at calls,
indirect transfers and delayed execution. Use `propagate_with_slots` when
you can supply a policy that validates each executed delay slot. For a
conditional branch-likely instruction, inspect the edge through the slot
and the edge that skips it.
Inspect `opaque_exits()` before treating the graph as a complete routine.
For multiple starts or initial states, [check each entry](image.md#check-independent-entries)
and inspect the combined coverage and exit sites.

### Query registers by graph index

For [register analysis](../reference/analysis/registers.md#register-analysis), pass the code,
entry point and registers to `RegisterAnalysis::<Cpu>::analyze`.
Include the source registers needed to compute each result. Use
`analyze_with_inputs` for known entry values or `analyze_with_literals`
for immutable, aligned words from the image on supported profiles.
To combine both, call `RegisterAnalysis::<Cpu>::analyze_with_inputs_and_literals`
with the code, entry, tracked registers, inputs and image words in that
order. The [ARM7 IRQ test](../crates/program-analysis/tests/arm7_memory.rs)
binds the banked stack pointer at entry and reads a separate pointer from
an image word before checking both stores in the same graph.

| Query | How to interpret it |
| --- | --- |
| `facts.graph().facts().instructions()[i].point` | The architectural point at discovery index `i`. Entry has index zero. |
| `facts.graph().input_index(i)` | The corresponding position in the original instruction list. Unreachable instructions have no discovery index. |
| `facts.before(i, &reg)` | The value visible to this instruction. `None` means the index or location is missing. A present value with `constant == None` means no single constant was proved. |
| `facts.after(i, &reg)` | The outgoing value before the next join. A delayed result may still be pending. |
| `facts.uses(Definition::Write(i), &reg)` | The discovery indices of reads that this write may supply. |

The [PSX example](../crates/program-analysis/src/profiles.rs) shows a load in
a branch slot. An adjacent LWL and LWR to the same register can forward
the merge input in either order. A read of that register as the second
address base still fails. Use `verify_ready_paths` to reject early reads
after the second instruction. The [merge tests](../crates/program-analysis/tests/psx_merges.rs)
include producers on different incoming edges. Other tests illustrate
[MC68000 partial registers and condition codes](../crates/program-analysis/tests/m68000.rs),
[RP2A03 reset and stack values](../crates/program-analysis/tests/rp2a03.rs),
[W65C816 mixed-width transfers](../crates/program-analysis/tests/w65c816.rs),
[SM83 register pairs](../crates/program-analysis/tests/sm83.rs),
[ARM immediates and predication](../crates/program-analysis/tests/arm.rs) and
[Thumb literal loads](../crates/program-analysis/tests/thumb.rs) on ARM7TDMI
and ARM946E-S.

Before inserting code, [check scratch writes](../reference/analysis/scratch.md)
against the original continuation. The [Thumb example](../crates/program-analysis/examples/checked_thumb_guards.rs)
inserts a square before CMP. Moving it past CMP would overwrite Z before
BNE reads it. The example then checks the new image with two inputs.

### SM83 register pairs and carry

On SM83, handle the `Result` from `sm83::encode_bytes(&op)?` and
`op.form()?` when upgrading from the infallible API. `Load8` with two
`IndirectHl` operands would encode HALT and is rejected. Use
`Instruction::Halt` for the actual wait. See the
[operand matrix](../crates/sm83/tests/public_api.rs).
`RegisterAnalysis::<Sm83>::memory_accesses(i)` yields one access per
memory byte for a reachable graph index. Look for
`MemoryAddress::Direct(address)` and handle unresolved operands explicitly.
Use `graph().input_index(i)` to report the original instruction.
Include `Location::Status(StatusLocation::Carry)` alongside the byte
registers to follow addresses computed with ADC, SBC or a rotate through
carry. For example, after SCF and SBC A,A, the accumulator is $FF and
the output carry is one for every input A. A subsequent LD C,A and
LDH [C],A writes $FFFF. A missing or conflicting carry leaves that
address unresolved. See the [carry and join tests](../crates/program-analysis/tests/sm83.rs).

### ARM7TDMI branch targets and PC-relative loads

For [ARM7TDMI interworking](../crates/arm7tdmi/tests/placed_pc.rs), use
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

To check a conditional store or a rotated load, see
[ARM7TDMI memory accesses](memory.md#arm7tdmi-conditional-accesses).

### Check synthetic routines

These examples show how to check placed code without a ROM. The
[SM83 example](../crates/program-analysis/examples/checked_sm83.rs) follows
two paths to a call and catches a change to L on just one path. The
[Thumb example](../crates/program-analysis/examples/checked_thumb.rs) reads
a literal from the image and checks the exact BX destination, including
the instruction state. The [Allegrex example](../crates/program-analysis/examples/checked_allegrex.rs)
binds two entry registers, follows a product through LO and checks a table's
end offset after the call's delay slot.

```sh
cargo run --locked -p program-analysis --example checked_sm83
cargo run --locked -p program-analysis --example checked_thumb
cargo run --locked -p program-analysis --example checked_allegrex
```

For indirect transfers or table lookups, see the [dispatch guide](dispatch.md).

## Check every path

For a whole routine, [check every path](../reference/analysis/paths.md#checking-every-path-through-a-routine)
with `FlowGraph::verify_paths`. Specify the state that must agree at joins,
the effects of allowed external calls and the exact exit conditions.
`program_analysis::verify_ready_paths` also rejects early uses of delayed
register results. The [link preservation example](../crates/program-analysis/examples/checked_paths.rs)
checks a conditional call, then removes the restore on just one path.

```sh
cargo run --locked -p program-analysis --example checked_paths
```

### Check handler exits

For an interrupt handler, use
[`FlowGraph::verify_handler_paths`](../reference/analysis/paths.md#exception-handlers).
List `(input_index, HandlerExit::ExceptionReturn)` for every permitted
return instruction. With a delay slot, check the frame before the return,
then acknowledge `PathAction::Exit` at the slot. A separately checked wait
continuation can be declared as `HandlerExit::Wait { resume }` with its
exact external point. The [handler tests](../crates/program-analysis/tests/handler_paths.rs)
cover SH-2 and SH-4 slots, an ARM conditional return and the SM83 distinction
between a subroutine return and an interrupt return.

### Check addresses and arguments along paths

To check addresses and call arguments, use
[`verify_value_paths`](../reference/analysis/registers.md#values-and-byte-ranges-on-checked-paths).
Read the register values before a store or after a call's delay slot.
Track ordering and counts in your own path state. The
[table example](../crates/program-analysis/examples/checked_table.rs) checks a
store for every possible input index. It then widens the mask and moves
the field past the last record to show two rejected programs.

```sh
cargo run --locked -p program-analysis --example checked_table
```
