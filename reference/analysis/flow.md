# Sequences, reachability and liveness

[Static semantics](../../SEMANTICS.md) · [Routine guide](../../guides/analysis.md#control-flow-and-registers) · [Instruction effects](../effects.md#control-flow)

## Sequence analysis

All profiles expose the same derived queries. `ControlAction::direct_transfer`
selects only direct transfers and linked transfers, excluding handlers and
profile exits. `may_read::<Profile>` and `may_write::<Profile>` consider both
conditional and unconditional accesses. Only a proven `Disjoint` relation
excludes a matching direction. The profile supplies the storage relation.

`StaticSemantics::analyze_sequence` takes ordered pairs of explicit analysis
points and typed instruction references. The caller supplies each point,
including the exact architectural context. Each profile's `LocatedPoint`
projection retains architectural address identity (including segment, logical
PC or bank). No output offset or integer arithmetic establishes adjacency.
One inventory assigns one analysis point per instruction start. Duplicate
locations and semantic errors fail the whole query with the input index.
Separate inventories can describe alternate interpretations of the same code.

`SequenceAnalysis::try_analyze` accepts a predicate for additional block
entries and a function that selects semantics for each point. Vary the
decode profile within one inventory only when the point records every
varying input. Keep implicit inputs such as i386 D and VR4300 FR fixed.
Supply the profile's `invalidates_fallthrough_profile` rule to detect an
ordinary instruction that can invalidate one of these inputs.

The result indexes instruction facts, block ranges, control destinations,
storage accesses and static references in input order. A destination is
`Internal` only when its complete point matches and the required profile
remains available. `ContextMismatch` records a different context at a known
location, including a possible alternative entry mode. Assembly checks
whether that arrival is admitted. `ProfileUnavailable` records a known
location reached by ordinary fallthrough after a loss of decode state,
such as a VR4300 Status write. `External` means that no supplied instruction
starts there. This lookup cannot authorize a jump into data or padding.

Blocks join only adjacent ordinary continuations with equal successor and
entry points. Control destinations and following instructions start new
blocks. Slot execution conditions, possible return sites and resumption
points remain distinct from ordinary successors. A delay slot is isolated
and its own ordinary flow describes independent entry only. No path through
a delayed transfer is certified by these uncomposed facts. Indirect targets,
returns and synchronous boundaries retain their complete profile rules.
Access and reference queries include the entire supplied inventory, including
unreachable instructions. These facts support consumer graph construction
without assuming reachability, ABI preservation or value equivalence.

This analysis derives from the admitted instruction rules across all
profiles. It adds no opcode or semantic coverage claims. Checked assembly
continues to own placement, local entry validation and slot composition.
W65C816 can additionally analyze a mixed-width assembly by selecting the
exact profile for each recorded lowering mode. A mode declaration permits
entry through a separately checked prologue and does not change point equality.

Source lowering and patch planning therefore consume the same ISA facts:

```text
source or patch intent
    -> typed instruction selection
    -> static semantic validation
    -> checked placement and encoding
    -> expected-write verification

declared source bytes
    -> strict typed decoding
    -> static sequence analysis
    -> replacement planning
    -> typed instruction selection
    -> static semantic validation
    -> checked placement and encoding
    -> expected-write verification
```

## Entry propagation and liveness

`FlowGraph::<Profile>::propagate` starts with one exact entry and a
caller-supplied inventory of typed instructions keyed by architectural
address. It follows ordinary fallthrough and direct non-linking transfers
until no new point is reachable. Each address must have a single context.
An incompatible arrival fails the graph. `propagate_with` allows point-based
selection such as W65C816 native width changes when the point carries every
varying input. This query assumes known instruction boundaries.

For a closed routine with varying decode state use
`FlowGraph::verify_paths_with_profiles`. The selector returns one
`PathProfile::of::<T>()` per full incoming point, or fails if the state
is insufficient. The same exact profile supplies both encoding and
semantics there. Compatible profiles share the representation, storage
relation, slot context transfer and invalidation rules. The ordinary
entry, call, join and exit obligations still apply. See the
[W65C816 mode test](../../crates/w65c816/tests/mode_paths.rs).
Fixed-profile queries keep their original decode state.

Graph queries use discovery order, with entry at index zero. Use
`input_index` to recover the original inventory index. `successors` and
`predecessors` link reached instructions, while `external_successors`
reports known destinations beyond the inventory. Keep a separate complete
inventory for incoming-edge checks. Unreachable instructions have no graph
index.

By default calls, delayed transfers, indirect control, boundaries and loss
of the selected profile stop traversal. `propagate_with_slots` can follow
a delay slot admitted by the caller. Before recording its facts, the
graph supplies the transfer, slot, slot entry point and standalone facts
to `StaticSemantics::refine_delay_slot`. A profile can reject the operand
pair or refine the references and accesses. The default leaves the facts
unchanged. The caller must account for any remaining placement constraints.
A mandatory slot leads to all destinations of its owner. On a direct
[branch-likely instruction](../profiles/mips.md#branches-with-a-fixed-outcome)
with an unresolved condition, the taken path reaches its target through
the slot. The other path goes directly to PC + 8. The two paths remain
distinct even if the taken target is also PC + 8. A statically annulled
slot contributes no edge. [MIPS assemblers](../profiles/mips.md#delay-slot-placement)
can still reject the two adjacent words. [SH-2 literals](../profiles/superh.md#sh-2)
require a single effective address across the owner's possible paths.

A call or indirect transfer ends in an opaque exit at its executed slot.
A conditional link with a mandatory slot also has the explicit
non-calling successor after that slot. It uses the slot's outgoing
context, even if the callee and the successor have the same address.
A likely call retains a separate bypass at the owner on the non-calling
path. An opaque edge still blocks a proof that requires all paths.
`slot_owner` identifies the governing transfer. Missing required slots,
nested transfers, loss of profile context, unsupported conditional targets
and simultaneous slot and ordinary entry at one instruction are errors.
`facts()` still describes the ISA's original edges, including named targets
on opaque exits. Use the graph queries for execution order.

For each executed slot, `StaticSemantics::after_delay_slot` combines
each destination's **location** with context proved by the slot's ordinary
fallthrough. The default preserves the destination. SH-4 carries the slot's
general bank, floating bank and FPSCR selection. Allegrex carries its VFPU
prefix state. Unknowns stay unknown. SH-2, PSX, R5900 and VR4300 carry no
such context in a destination. In particular a VR4300 Status write still
invalidates the profile before composition. Other profiles have no slots.
The rule also applies to the site reached after a summarized call. Resuming
asserts that the callee preserves the required post-slot context. A caller
unable to establish this must reject the call. This leaves standalone
semantics, instruction identity, placement and both coverage denominators
unchanged.

`live_in` queries one register or flag across the graph. A possible read
makes it live. Only an unconditional write to the same storage kills
incoming demand, and a read in the same instruction takes priority.
Demand propagates backward over all predecessors to a fixed point.
Opaque exits keep every query live. The caller specifies demand at known
external points and should return true for unknown continuations.
Use `live_in` only for immediately visible writes.
`live_in_with_reads(location, external, additional_read)` also treats
each graph index satisfying `additional_read` as reading the old value
before a write. The [PSX scratch check](scratch.md) uses this to account
for delayed reads. Memory, asynchronous observation and ABI rules
require separate evidence.
