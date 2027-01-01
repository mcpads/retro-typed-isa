# Image verification

[Memory rules](memory.md#image-protection) · [Final writes](../writes.md) · [Patch guide](../../guides/patching.md)

An image describes one fixed CPU profile, the placed typed instructions and
the immutable words supplied to the analysis. The consumer declares the
logical address space, placement and entry assumptions. These checks use
the existing profile facts and introduce no new instruction semantics.

## Fixed inventory

`Image::prepare` validates the entire inventory before any entry is chosen.
Each instruction must encode at its declared CPU location and occupy a
contiguous interval in logical byte space. All instruction and literal
intervals must be disjoint. A region exception must be inside its region
and disjoint from all fixed bytes. The prepared inventory can be reused
with different initial registers. Every entry starts a new graph.

A custom `RegisterProfile` can rely on `TypedIsa::encode_one` through
the default `with_instruction_bytes`. An implementation that already has
`InlineEncode` can forward this method to `with_encoded` to avoid a
temporary byte vector. The callback must receive the entire nonempty
encoding once, after the placement checks. An encoding error must leave
it uncalled. See the [owned-only profile](../../crates/program-analysis/tests/placed_bytes.rs).

## Segment and bank placement

For V30 and V30MZ the graph keeps segmented PCs and the inventory uses
20-bit bus bytes. For HuC6280, use [`verify_pages`](banked-memory.md#huc6280-instruction-images)
to bind the initial inventory to the CPU bus and recheck instruction
fetches after TAM. A fixed map rejects mapping changes in its inventory.

For [80386 code](i386.md#protect-a-segmented-image) use `prepare_i386` to
supply cached descriptors. The graph retains the selector and offset
while protection uses linear addresses. The [VR4300](vr4300.md) accepts
a sign-extended 32-bit virtual window. [TLCS-900/H](tlcs900h.md) keeps
instruction bytes, words and external entry addresses below 16 MiB.
An encoded instruction or a supplied word must fit in full, even when
a data operand on the same CPU can split at a bus boundary.

## Whole repeat instructions

Use [`verify_strings`](segmented-strings.md) for V30 and V30MZ and
[`verify_pages`](banked-memory.md#blocks-after-tam) for HuC6280 blocks.
Both keep the complete placed inventory protected.

For Z80 or W65C816, `PreparedImage::verify_repeats(entry, locations,
inputs, policy)` checks [complete repeats](repeats.md#whole-instructions-in-a-graph)
and their ordinary successors. Every write must respect all fixed spans,
including instructions unreachable from this entry. It returns the
repeat-aware analysis. The ordinary `verify` method retains its
single-step operand rules.

Use `verify_guarded_repeats` with the same arguments on either type of
image when [flags affect execution](guarded-repeats.md). It returns a
`GuardedRepeatAnalysis` with control facts and the full blocks.

After `map_storage`, use `MappedImage::verify_repeats(entry, locations,
inputs)` with the policy already bound to the image. This checks writes
through aliases. Data reads still use logical permissions. For each
block in the returned analysis, `mapped.first_dependency(block)?` also
requires storage identities for every read. See
[storage mirrors](repeats.md#storage-mirrors).

## Installed bytes

`PreparedImage::check_output` compares a nonempty code inventory and every
supplied literal to one output snapshot. It includes unreachable instructions
and unused words. The caller maps each logical byte address to a file offset.
The mapping may be discontinuous. Each fixed byte must have one in-bounds
offset of its own. Compare the exact encoding in the profile's byte order
and require decoding at the original location to consume that encoding
and recover the declared instruction. Literal bytes must match in order.

For a single contiguous file slice use
`prepared.check_linear_output(&file[header..], base)`. Here `base` is the
logical address of `file[header]`. Offsets in errors are relative to
that slice. A fixed address below `base` is unmapped. A position at or
beyond the slice length is outside. Bytes in gaps are unconstrained.

Preparation has already excluded overlapping CPU spans. Subtracting
one fixed base preserves distinct positions, so the linear check needs
no collision table. Keep `check_output` for bank windows, split regions
or any other mapping. The caller must establish the layout independently.

Keep the intended code and words independent of the output. A different
pointer can still address permitted memory. The [write plan](../writes.md#source-resolution-and-audit)
checks the original image, ownership, writes and gaps. This comparison
checks that the output contains the inputs used by the analysis. Run both
on the same output and repeat the checks after a change. This establishes
no mapping from file offsets to runtime storage.

## Storage aliases

`PreparedImage::map_storage` takes a logical memory policy and a fixed
set of `StorageWindow` declarations. A window maps logical address `a`
to the byte at `offset + (a - logical.first())` in the named storage
space. The caller assigns the same space and offset to every view of
the same byte. Equal offsets in different spaces are independent.
The mapping must remain valid for the entire check. Use separate maps
for different bank configurations. A dynamic selector with no established
value cannot be resolved by this check.

Logical windows must be disjoint and their storage offsets must fit in
32 bits. A span can cross windows. Reject any mapping gap within the
fixed inventory, image regions, policy protections or a reachable write.
The map is used for write protection. Ordinary data reads still require
logical read permission. Projections split at window boundaries without
enumerating large regions or filling gaps between sparse operands.

Distinct fixed bytes must occupy distinct storage. A writable exception
must also be disjoint from fixed storage through every view. Apply all
logical checks first to each complete operand part. Reject a write
through another view of any instruction, literal, image region or
policy-protected byte. Region exceptions authorize only the named logical
range. They never grant access through a mirror. These rules also apply
to conditional writes and the write side of a read-modify-write operation.

## Independent entries

Supply a nonempty list of `ImageEntry` cases for one fixed inventory and
policy. Each case has its own full analysis point, tracked locations
and incoming constants. Check all cases, including repeated PCs and
identical points with different bindings. Each starts with fresh register
state and no pending result. No facts or delay-slot context flow between
entries. A mapped inventory applies the same storage protections to every
case. Use separate inventories for different decode profiles.

The batch reports every failed case by declaration index and returns
analyses only on complete success. The report keeps graph order within
each case. Coverage and exit diagnostics use original inventory indices.
An instruction reached from another entry is covered by that graph but
has not necessarily been checked as an independent entry. `missing_points`
checks an independent list of full starting points, including processor
context. The caller supplies all relevant initial register assignments.

An opaque exit reports where propagation stopped, including a mandatory
slot and its owner when present. An external exit reports a known point
outside the inventory. Neither establishes safety beyond the checked
graph. The report makes no claim about undeclared entry paths, opaque
continuations or the behavior of external code.

## Choose the per-entry analysis

| Memory obligations | Independent starts | Require complete coverage |
| --- | --- | --- |
| Ordinary instructions | `verify_entries` | `verify_complete` |
| [Executing alternatives](guarded.md) | `verify_guarded_entries` | `verify_guarded_complete` |
| [Whole repeats](repeats.md) and their continuations | `verify_repeat_entries` | `verify_repeat_complete` |
| [Guarded whole repeats](guarded-repeats.md) | `verify_guarded_repeat_entries` | `verify_guarded_repeat_complete` |

All eight methods exist on both prepared and mapped images for the indicated
profiles. Pass the list of entries first. Prepared images take a logical
policy next. Complete checks take a final `ImageContract`. The guarded
report retains ordinary analyses, so `report.analyses()[i].guarded()`
reconstructs the refined facts. A repeat report retains each
`RepeatAnalysis`, including `blocks`, `values_after` and `ordinary`.

Select one analysis for the batch. The ordinary guarded check requires
a separate whole-instruction method for reachable repeats. The repeat
check alone follows structural branches. The combined method checks
repeats on each possible execution. Every completion check uses the original
graph for coverage and boundaries, including a branch whose predicate
always fails under the supplied bindings. See [the independent entry
tests](../../crates/program-analysis/tests/image_variants.rs).

To check externally supplied arrival tables, use
[`check_certificate` and `check_certified_complete`](../../guides/certificates.md).
They bind the same inventory, policy and storage obligations to the
original entries and the supplied tables.

## Coverage and readiness

The optional `verify_complete` first applies the ordinary independent
entry checks. On those graphs, every inventory input must be visited
by at least one entry. Each known edge leaving the graph requires one
matching `External` declaration, including the full target point. An
unconditional return, exception return or unlinked indirect exit requires
its specific action and destination descriptor. An unconditional direct
call requires its target and a separate declared entry at the exact
return point. An executed delay slot determines the exit site and can
refine the destination and return context. Conditional opaque transfers,
indirect calls, traps and loss of profile context are unsupported.

A direct external target must start outside all supplied instruction and
literal spans. A mapped check also requires its first byte to be mapped
and distinct from fixed storage. It does not decode the target. The caller
establishes the external code, indirect destinations, normal returns and
initial values at each restart. Every visited node must have some path
to a terminal, following paired continuations across calls. This allows
loops with exits and makes no termination guarantee.

Check delayed results on every incoming edge, including untracked
locations and slots, under the same forwarding rules as register analysis.
An intentional read of an old value needs its own entry, producer, reader
and register. Each exit or read declaration must be consumed exactly
once. Conflicting writes and pending results at a boundary fail. A join
may have different incoming pending writes when all uses are safe.
The [path policy](registers.md#folding-and-delayed-loads) has its own
requirements for agreement between incoming states.
