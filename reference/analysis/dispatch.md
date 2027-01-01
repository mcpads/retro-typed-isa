# Dispatch rules

[Static semantics](../../SEMANTICS.md) · [Dispatch guide](../../guides/dispatch.md#callbacks-and-jump-tables) · [Guarded callbacks](calls.md#writable-words-and-guarded-callbacks)

To follow an explicit table into a closed set of returning functions, see
[MC68000](m68000-dispatch.md), [PS1](#psx-calls) or
[SH-2 and SH-4](superh-dispatch.md). These checks keep table selection
and function contracts local to the supplied inventory.

## Z80 byte routes

`dispatch::Z80ByteRoutes::from_bytes` accepts canonical contiguous code at
a logical 16-bit address, with a representable exclusive end. All instructions
must be reachable in the ordinary graph. Internal targets must be later
instruction starts. The accepted transfers are direct JP, JR, conditional
forms of both and sequential fallthrough.

The [register rules](../../crates/program-analysis/src/profiles/z80.rs) use the
[Zilog CPU manual](https://www.zilog.com/docs/z80/um0080.pdf), in particular
the flag register and 8-bit arithmetic groups. `prove` binds distinct
primary bytes or documented flags and follows only decisions established
by their incoming values. Unknown storage contents supply no facts.
One byte store through unmodified entry HL is allowed per case. The result
keeps the value at that store separately from later register changes.
The caller checks the intended exit, live values, preserved registers,
case coverage, isolation of the store from the code and the actual bank
or device selected by the write. No mapper state is inferred.

## MC68000 indexed longwords

`alignment::verify_m68000` derives the logical address and direction of a
scalar access including a signed brief index. Byte transfers allow odd
addresses. Words and longwords require even addresses. A span crossing
the 24-bit bus boundary is rejected. The consumer maps logical aliases.

`dispatch::M68000WordTable::verify` checks a three-instruction lookup.
It requires one immediate LSL.W and one immediate MOVEA.L, followed by
a word-indexed MOVEA.L. It binds each admitted ID independently and checks
that the decoded access covers exactly its four-byte slot. Keys come from a
contiguous zero-based domain of 1 to 8192 entries. The consumer must verify
the ID source and range, actual table contents and uses of the loaded value.

## Bounded PSX jump tables

The local dispatch check starts at a positive immediate SLTIU and an
adjacent BEQ that sends a false result to an explicit default. The
selector and flag are distinct. This partition is over all 32-bit
selector values. Enter at the comparison with no pending load, and
check the branch slot on both arms. After the guard, a straight-line
address calculation must load exactly the selected little-endian table
word, observe the load delay, and use that register for a non-linking
JR. The jump has its own mandatory slot. Check the address separately
for every in-range selector using the profile's constant transfers.
Instruction effects and load readiness are independent of that selector.
Check them once before evaluating the addresses.

Use [`PsxTable::verify`](../../crates/program-analysis/src/dispatch/paths.rs)
or `verify_psx` for this local mapping. The path and call checks below
bind the same validated rows and graph to the post-slot inputs. They
also replay the guard slot for the out-of-range case, with an unknown ID.

The caller supplies the exact immutable table bytes, their address, and
the expected destination of every row in order. Several rows may enter
the same code. Reject truncation, extra rows, misalignment, wrapping
extents and overlaps between code and data. Report absolute destinations
as stored. A virtual alias of the dispatch code never rebases the table
contents. The caller owns physical placement, stack isolation, alternate
entries and the semantics of each destination.

This establishes a finite mapping at a particular guard. It neither
proves which selector occurs nor closes an indirect exit in ordinary
flow, liveness or the function policy. No other profile, encoding,
instruction semantics or coverage denominator changes.

## PSX return paths

[`PsxTable::verify_paths`](../../crates/program-analysis/src/dispatch/paths.rs)
rechecks the local guard and table, then verifies a single-entry leaf.
The BEQ slot leads to the lookup and default. The JR slot leads to
the verified row destinations. Slots can change the values seen at a
destination. They cannot change a previously sampled transfer target.
Each repeated destination is checked with every corresponding input.
An out-of-range selector stays unknown on the default path.

- Bind each known entry GPR once, excluding zero and the selector.
  RA, SP and any additional preserved registers must remain unwritten.
  Each required result must be known after every JR ra slot.
- Grant the individual four-byte table reads, any guard-slot store
  through a known SP and all reachable arm accesses. Protect the whole
  image, including the table. Supply stable storage windows for mirrored
  views. Omitting the windows assumes distinct logical bytes have distinct
  backing storage.
- Every instruction must be covered and have a structural path to a
  return. Check both arms of ordinary conditional branches. Reject entry
  into a slot, reentry into the prefix, detached code, calls, other
  unresolved exits, stale reads and loads pending at return.
- `successors` gives sorted distinct PCs. `dispatch().cases()` retains
  selector order and multiplicity. `live_in(r, out)` reports possible
  demand for the **visible** register before each instruction. A pending
  load can supply a later use even when the old value is dead. A forwarded
  merge can consume the pending result. A ready arrival at a shared PC
  can still require the old register there.

The result belongs to this inventory only. Loops with exits are possible.
Termination, exception handling, outside writers and secondary entries
remain caller obligations. See the [slot and path models](../../verification/dispatch-paths.md).

## PSX calls

[`PsxTable::verify_calls`](../../crates/program-analysis/src/dispatch/paths/calls.rs)
uses the same guard and slot rules as the leaf path check. Pass distinct
constant inputs other than zero, SP, RA and the selector. SP comes from
`ArmContract::placement`. RA carries the external return address. No load
may be pending on entry. Check the [example](../../crates/program-analysis/examples/checked_psx_dispatch_calls.rs)
for a helper whose argument becomes available in the JAL slot.

- Give each root and direct callee one `Arm` with a complete function
  body and a [call contract](calls.md). Verify input bounds separately on
  every row and the default, including repeated targets. Declare common
  return constants and preserved registers at every root. The prefix must
  leave preserved registers unwritten. No incoming stack arguments or
  stack outputs are admitted at roots.
- Grant the prefix's table reads and any guard-slot store. Private frames
  use the stack placement. Other body stores must pass both the data
  policy and the storage checks. Non-stack body reads, external or indirect
  calls, unused definitions and recursive call cycles are unsupported.
- `arms().peak()` bounds additional stack depth across all roots. A JAL
  slot transfers to the callee. The safety checks use that call's own
  continuation at the JAL PC plus eight. For conservative register demand,
  `paths().successors(pc)` unions all internal continuations of a shared
  return slot. `paths().returns_to_caller(pc)` records the independent
  external exit, even if the same function also has internal callers.

Establish the installed bytes, the fixed mapping, normal completion,
exclusive entry and absence of outside writers. The proof does not bound
iterations. See [independent checks](../../verification/dispatch-calls.md).
