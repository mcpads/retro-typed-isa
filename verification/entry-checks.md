# Independent entries and complete images

## Acceptance conditions

An image has one immutable instruction inventory. An ordered nonempty
list of starts names a full point and independent register bindings per
case. An entry is never deduplicated by PC. Check all cases. If any fail,
return exactly the failed indices and errors in declaration order.
Only a completely successful list yields reusable graph results.

The guarded policy must permit every access on every executing path.
The repeat policy must permit every step, every possible stop and every
access after that stop. Both retain the structural graph for coverage,
pending reads, opaque boundaries, mapped external targets and paths to
approved exits. An unexecuted arm cannot justify dropping a declared
structural exit. Changing the policy cannot invent a return or discharge
a stale, duplicate or missing approval.

## Witness programs

* Z80 LDIR from 8000h to C000h followed by LD (DE),A. Starting BC=n
  for n in 1,2,3 requires n readable bytes and n+1 writable bytes.
  The next store is at C000h+n. Approval of PC 3 belongs to one entry.
* Z80 CP 0 then JP NZ,20h and LD (DE),A at PC 5. With A=1, DE is
  unnecessary. A=0 or an unknown A must check DE. Both exits (20h and
  6) require separate declarations even when A is known.
* W65C816 native M8 X8 MVN from bank 12h to 34h. The full accumulator
  determines the length even in this mode. A final write that crosses
  Y=FFh uses offset 00h in the same destination bank.

Instruction references and the scope of each individual graph are in
[counted branches](counted-branches.md) and [whole repeats](repeat-graphs.md).

## Evidence

[Lean](lean/Proofs/EntryChecks.lean) proves the exact failed indices,
multiplicity of accepted exit declarations, and the complete byte
requirement of the example copy and final store. The [84 input
rows](lean/AnalysisInputs/EntryChecks.lean) exercise the [public
API](compare/analysis/entry_checks.rs). Kani compares the production
approval matcher with the two permutations of two independent starts.

[Tests](../crates/program-analysis/tests/image_variants.rs) also cover
a disconnected input, a closed loop, and mapped storage for the final
store and external target. Eleven local negative controls were detected.
They admitted an empty list, used only the first start, reversed failure
indices, reused the first bindings, omitted target mapping, ignored a
write alias, omitted a continuation store, skipped exit reachability,
ignored coverage, allowed stale declarations, or used ordinary memory
analysis on guarded paths. These checks concern the stated obligations
on supplied graphs. The caller establishes the inventory of real starts.
