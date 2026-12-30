# V30 and V30MZ string verification

[Address rules and sources](../reference/analysis/segmented-strings.md) · [Analysis comparisons](analysis.md)

## Independent observations

| Lean model | Inputs | Rust observations |
| --- | --- | --- |
| [SegmentStrings](lean/Proofs/SegmentStrings.lean) | [912 local cases](lean/AnalysisInputs/SegmentStrings.lean) | [Events, exits, permissions and dependencies](compare/analysis/segment_strings.rs) |
| [StringPaths](lean/Proofs/StringPaths.lean) | [60 paths](lean/AnalysisInputs/StringPaths.lean) | [Reachability, boundary values and writes](compare/analysis/string_paths.rs) |
| [StringFlags](lean/Proofs/StringFlags.lean) | [96 flag cases](lean/AnalysisInputs/StringFlags.lean) | [Branch decisions and store addresses](compare/analysis/string_flags.rs) |

The local model starts with unsigned comparison outcomes and a decreasing
iteration count. It relates the final count, flags and indices to possible
stops. It enumerates bus bytes in order and searches previous writes.
Rust uses an inverse address calculation to find the most recent writer.
The 760 admitted local rows include 152 zero counts. The 152 refusals
exercise an unsupported word at offset `FFFFh`, including later iterations.
The model deliberately leaves subsequent data values unconstrained.

The path fixtures model MOVSB and CMPSB over five graph shapes and
29 policies per row. They separate an instruction's internal repeat
from explicit reentry, retain both directions after a join and gate
the following store with JCXZ. The flag fixtures use REPE SCASB and
CMPSW followed by two conditional jumps, with 16 policies per row.
They include an intervening STC and a zero count as controls.

A concrete control uses `FC F3 AE 75 04 73 02 88 05`. After a nonempty
comparison the fallthrough from JNE requires equality and the fallthrough
from JNC requires borrow. Projecting the two bits independently introduces
an impossible write. The paired model excludes it. Inserting STC or
starting at zero can still admit the write. The proof covers independent
orderings and the stated branch sequences, with no interrupt or external
writer. It does not model a full instruction decoder or a running machine.

## Symbolic Rust checks

- [Local harnesses](../crates/program-analysis/src/memory/strings/proofs.rs)
  check the first unsupported word with widened arithmetic, an arbitrary
  earlier byte writer against the reported latest writer, and a decoded
  scan's possible stop using an unsigned subtraction. The count, indices
  and proposed iteration range over 16-bit values.
- [Graph harnesses](../crates/program-analysis/src/memory/strings/graph/transfer/proofs.rs)
  check branch directions with partial inputs, CX and its byte views,
  scalar index movement and the set of possible ZF/CF pairs.
- The [local](../crates/program-analysis/tests/v30_strings.rs) and
  [graph](../crates/program-analysis/tests/v30_string_graph.rs) tests include
  a partial-word dependency, count widening, a full counter, image
  protection and mirrored writes. The graph worklist and arbitrary board
  mappings remain outside the symbolic proofs.
- [Row inclusion](../crates/program-analysis/src/memory/strings/graph/certificate.rs)
  checks both directions with arbitrary DF, independently optional ZF
  and CF and two optional u32 cells. A rejected inclusion has a concrete
  assignment outside the offered row.

## Arrival certificates

[StringCertificates](lean/Proofs/StringCertificates.lean) defines reachable
states separately from the proposed invariant. Its inputs are a direction
contract, an initial count and a fixed program. It covers reentry through
an ordinary JMP, a conditional store following JCXZ and a path through
JNE and JNC. Under arbitrary comparison data, both conditional branches
can fall through together only from the corresponding zero-count entry.
The 256-length precision limit is a separate analysis convention.

The [167 rows](lean/AnalysisInputs/StringCertificates.lean) exercise
17 permissions each through the [public checker](compare/analysis/string_certificates.rs),
a prepared image and a mapped image on V30 and V30MZ. For each CPU the
first two paths each accept 681 of 2,839 pairs. A code alias cuts the
mapped count to 446. Distinct controls drop an early exit, change a paired
flag, truncate a 257-byte read or widen at 256 instead of 257.
These comparisons cover byte strings on a fixed map and uninterrupted
normal paths. They do not establish the temporal order of device reads.
