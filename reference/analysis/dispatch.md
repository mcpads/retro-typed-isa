# Dispatch rules

[Static semantics](../../SEMANTICS.md) · [Dispatch guide](../../guides/dispatch.md#callbacks-and-jump-tables) · [Guarded callbacks](calls.md#writable-words-and-guarded-callbacks)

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
for every in-range selector with the ordinary typed value analysis.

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
