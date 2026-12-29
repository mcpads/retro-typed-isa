# Integer guards on Allegrex and PSX R3000A

[Guarded API](guarded.md) · [Graph edges](flow.md#entry-propagation-and-liveness) · [Independent checks](../../verification/mips-guards.md)

Use `RegisterAnalysis::<Allegrex>::analyze_with_inputs` or
`RegisterAnalysis::<PsxR3000A>::analyze_with_inputs` on placed code.
The entry is an `allegrex::AnalysisPoint` with a declared prefix state
on PSP and a `u32` PC on PS1. Call `let g = analysis.guarded();`.
Use graph indices for queries. Errors from memory and certificate
checks identify the original input indices.

## Choose a branch before executing its slot

Track each source of the branch and each register needed to resolve
memory. Zero needs no binding. `branch_taken(i)` covers BEQ, BNE,
BLEZ, BGTZ, BLTZ, BGEZ and the signed link branches. On PSP it also
covers their likely forms. Comparing a register with itself and testing
a known zero can give a decision even without tracking the source.
`flags_before(i)` is 1 at a reachable instruction and 0 elsewhere
in the graph. Coprocessor conditions stay unknown.

* A mandatory slot executes for both outcomes. The owner reads the
  original registers, including a source overwritten in the slot.
* On PSP a likely branch skips the slot on the false arm. When both
  destinations are PC+8 the two histories can still have different
  stores or register values. Check `memory_cases` at the slot itself.
* BLTZAL and BGEZAL establish the link before the slot, including on
  the false arm. The PSP likely forms also establish it when the slot
  is skipped. The calling arm ends at an opaque boundary. The other
  arm can continue at PC+8. No callee effect or return is inferred.
* PSP MOVZ and MOVN select the source or the old destination. An
  unknown selector can retain a common result shared by both arms.

Run the [Allegrex example](../../crates/program-analysis/examples/checked_allegrex_slot.rs)
with `cargo run --locked -p program-analysis --no-default-features --features allegrex --example checked_allegrex_slot`.
It protects just the last byte of a store. An unresolved branch still
requires permission to execute that store.

## Check a PS1 insertion

Run the [PS1 example](../../crates/program-analysis/examples/checked_psx_insertion.rs)
with `cargo run --locked -p program-analysis --no-default-features --features psx-r3000a --example checked_psx_insertion`.
It checks alternative insertion points around two merge loads, places
the chosen word, then checks the final image under both entry conditions.

A pending result is an obligation on an edge. `values_after` at an
ordinary load still shows the old register. The next instruction
reads that value, then the loaded data becomes unknown. An immediately
following admitted LWL/LWR merge sees the first unknown partial word
for its merge input. It schedules another delayed result. See the
[forwarding and readiness rules](registers.md).

For example, after `LW t0,0(a1)`, `BEQ t0,zero,label` compares the
previous t0. An SW through t0 in the branch slot uses the loaded value.
The old address cannot establish permission for that SW. This model
assumes uninterrupted normal completion. An intervening exception can
change what the first consumer sees.

* `analysis.pending_reads()` reports structural old reads even when a
  guard rules out the corresponding edge. `verify_ready_paths` applies
  the strict policy. A complete image requires an explicit `old_reads`
  declaration for each intentionally retained read.
* [Scratch checks](scratch.md) reject any nonempty fragment on a pending
  edge, including a NOP. A register read during a delay can also be live
  before the load itself.
* `g.certificate().check(&analysis, &policy)` checks proposed arrivals
  and logical accesses. `GuardedState::pending` is the owner's branch
  decision. The checker separately derives delayed register writes
  from predecessor instructions and proposed edges. At a join, any
  incoming unknown result prevents a stale finite claim after the read.

Use the [complete image checks](image.md#choose-the-per-entry-analysis)
for coverage, readiness and exit approvals. They retain opaque calls
and external edges even when the entry conditions exclude an access.
