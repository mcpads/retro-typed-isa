# Path checks and write obligations

[Static semantics](../../SEMANTICS.md) · [Path guide](../../guides/analysis.md#check-every-path) · [Required writes](../../guides/calls.md#required-writes-and-byte-routes) · [Value tracking](registers.md#values-and-byte-ranges-on-checked-paths)

## Checking every path through a routine

`FlowGraph::verify_paths` checks a closed instruction inventory and an
explicit entry against a consumer's invariant. It uses the same profile
facts, point propagation and delay slot checks as `propagate_with_slots`.
All inputs must be reachable and encodable at their supplied locations.
The caller establishes instruction boundaries, physical aliases, independent
entries and applicable decode state. Branches keep every possible successor.
Falling out of the inventory, losing the profile or reaching a synchronous
boundary fails the check.

If a profile rejects a reachable instruction during propagation,
`FlowError::unencodable_input` checks the original input's encoding at its
supplied address. Path checks and register analysis report `Encoding(i)`
when that check fails. Encodable instructions that require unavailable
state or have undefined execution retain the profile error. The index
refers to the input slice, including for a delay slot reached out of order.

The policy transforms a clone of the incoming proof state for each
instruction. It must be deterministic and include every fact relevant to
future checks in state equality. Every arrival at an instruction, including
the initial entry and loop backedges, must agree exactly. Equal arrivals
reuse the same result. This finite check also requires a path from each
instruction to an approved exit. It does not prove termination. A consumer
can exclude loops by requiring successors later in its ordered inventory.

The policy explicitly acknowledges the action after each instruction.
A delayed transfer continues to its slot on each executing arm. An
annulled arm propagates the owner's state directly to its destination.
Both arrivals must satisfy the join rule even at a shared destination.
The [Allegrex path tests](../../crates/program-analysis/tests/likely_paths.rs)
compare these arrivals with the reachable values in three-branch loops.
An ordinary routine can exit only by an unconditional
subroutine return or indirect transfer accepted by the policy.
The consumer must check the exact return
form, destination assumptions and restored state, including any pending
results. Known outgoing branches and unresolved calls cannot serve as exits.

By default the only extra edges in this private check are from unconditional direct
calls to external callees back to their architectural return sites inside
the inventory. The policy must explicitly summarize each such call after
its slot, identifying the allowed target and modeling all relevant clobbers
and preservation assumptions. An absent summary fails. Local, indirect and
conditional calls are excluded by default. The resulting edges are never exposed to
ordinary graph, liveness or register queries. Those still stop at calls.

This is a structural check over existing static facts for any profile with
a located point. It introduces no instruction forms, profile facts, ABI
defaults or changes to encoding or semantic coverage. The policy owns the
stack discipline, delay hazards and any restrictions on memory effects.
It assumes normal completion and the declared callee behavior. It cannot
establish that an external routine actually returns or satisfies a summary.

The [path closure test](../../crates/program-analysis/tests/path_closure.rs)
independently enumerates four-block routines with two possible states at
each block. It checks the verifier against transitive closure for every
combination of the selected transfers and Boolean slot effects. That test
checks the traversal and state agreement within this finite model.

### Exception handlers

`FlowGraph::verify_handler_paths` checks a closed handler with exact joins
and the same direct-call summaries. The caller declares **every** exit by
original input index. Each declaration must name the transfer itself, occur
once and match the profile's action. At least one exit must be a dedicated
`ExceptionReturn`. Ordinary returns, indirect transfers, traps, conditional
exits, lost profile context and undeclared boundaries fail. A mandatory
slot still runs and acknowledges `Exit` on behalf of its owner. The caller
checks the saved state at the architectural point where it is consumed,
including any effects of the slot.

A handler can also end its proof at a declared `Wait` with an exact
architectural resume point outside the supplied inventory. The consumer
must validate the continuation separately. A wait proves neither a return
nor permanent suspension. For example, a consumer can check a fixed
branch and its slot that take the resume point back to the same wait.

This policy consumes existing control facts across all located profiles.
It changes neither their encoding and semantic coverage nor the exits of
ordinary routine checks. Stack layout, saved registers, permitted slots,
callee effects and any independent entries remain consumer obligations.

### A region with an ordinary continuation

`FlowGraph::verify_fallthrough_paths` checks one entry up to an explicitly
named point outside the inventory. The only allowed way out is an ordinary
`Continue` instruction whose entire fallthrough point matches that
continuation. A slot, branch, call return site, return, wait, lost context
or other opaque exit cannot stand in for it. The visitor acknowledges
`Exit` after the last ordinary instruction. All inputs must be reached
and able to reach that boundary. Internal joins and direct calls have the
same obligations as in `verify_paths_with_join`.

This opt-in check uses existing control facts for every located profile.
It adds no inferred returns to normal propagation, liveness, routine or
handler checks and changes no encoding or semantic coverage gate. The
caller establishes the extent of the region, any independent entries,
slot safety and the code at the continuation.

### Regions with declared calls

`FlowGraph::verify_region_paths` combines the routes of a routine with
one explicit `RegionExit` for any located profile. Use `Fallthrough(next)`
for the ordinary boundary above. Use `Call { site, resume }` to stop at
the transfer to a callee after checking its inputs. Both points include
the architectural context. The only exit must be the specified
unconditional linked owner, after its executed slot if present, with
exactly that external return point. An ordinary edge to the same point
does not qualify. No path to the continuation is analyzed.

The visitor must prove each proposed target on entry to the owner,
before a slot can change it. Check the interface after any slot and
acknowledge the final transfer with `Exit`. Interior calls require
`ResumeCall` and a local return site. A region accepts only concrete
indirect call targets. Local jump obligations, joins, reachability,
encoding and slot checks apply throughout. Declaring a destination
does not establish its identity or any register guarantee.

### Additional routine policies

`FlowGraph::verify_paths_with_join` admits a second kind of proof over the
same closed graph. On unequal arrivals a policy may reject the join or
supply a conservative state covering both paths. The join must be
associative, commutative and idempotent with finite ascending chains.
Transfers must be monotone and checks must hold for every represented
state. A changed input schedules another visit, including at the entry.
Callbacks must tolerate repeated visits. The exact check rejects every
unequal join. Both checks require the same actions, slots and exit paths
on every profile with a located point.

`FlowGraph::verify_paths_with_calls` additionally accepts a partial map
from original input indices to proposed indirect linked destinations.
Every listed owner must be an unconditional indirect call, with one
destination outside the inventory. The map only admits a return edge.
The profile still reports the indirect target. The policy must establish
the proposed target on **every** arrival at the owner, before any slot
can reuse the source register, and check the summary after the slot.
Unlisted indirect calls stay opaque. No ordinary indirect jump qualifies.

`FlowGraph::verify_paths_with_routes` also admits a separate list of
**local indirect jumps**. Each input owner must be an unconditional
non-linking indirect transfer with a single proposed point in the same
inventory. No return, link, trap, conditional edge, slot entry or external
destination qualifies. The policy must prove the proposed destination at
the owner on every path. A mandatory slot executes before the successor
and its composed state must agree with the proposal. These edges carry
the same frame, participate in joins and require a path to an approved
exit. They do not summarize a call or change ordinary graph queries.
The rule uses existing flow facts for all located profiles. Profiles
with interworking require the caller to prove instruction-set state too.

An opt-in call policy can also classify an indirect linked owner as an
**external callback**. It supplies no destination. The consumer must
prove the origin of the sampled target and explicitly assume an interface
for every possible invocation, including a normal return to this routine
from outside it. The same owner, slot, local continuation, profile and
inventory checks apply. This adds no edge to ordinary control flow or
liveness and gives no concrete target to reachability queries.

The optional path policy can refine a separate copy of the outgoing
state for each successor **before** its join. Both indices refer to the
original inventory, including a slot as the source of its outgoing
edges. Refinements must be deterministic, monotone and justified by
the control facts. They cannot remove an edge or change its destination.
With this policy, widen at entries and actual merges. A non-entry with
a single predecessor receives the predecessor's latest transfer directly.
Every cycle crosses an entry or a merge, so finite ascending joins still
ensure convergence. The original exact and joined APIs keep their joins.

## Required writes on checked paths

Some routines must initialize a fixed set of outputs once before a
particular handoff. The optional `program_analysis::writes::RequiredWrites`
state pairs each distinct destination with an independently specified
value. The consumer selects the interval, resolves the destination,
access width and source from the placed instructions, and accounts for
every possible alias. A path must write each destination exactly once
with its declared value. Order between independent destinations is free.
An omitted write, a second write (even of the same value), a mismatched
source or an unexpected destination fails the contract.

For diagnostics, `RequiredWrites::record` checks membership first. It
reports `Repeated` when any path has written the key, even if the new
value would also give `Value`. A rejected store leaves the state intact.

At a join, a write is guaranteed only if every incoming path performed
it. A possible prior write on any incoming path precludes another write.
The same rules apply to a back edge. Distinct sites on mutually exclusive
branches can satisfy the same requirement. Check completion on every
exit, including a conditional return's taken arm. Start a fresh interval
for each invocation or loop iteration that owns its own outputs. An
external call, ambiguous store or intervening code cannot implicitly
preserve a checked value. The consumer must reject it or justify its
effects. These are policies over existing storage and control facts.
