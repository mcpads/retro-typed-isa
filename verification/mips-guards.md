# Conditional MIPS transfers and PS1 load delays

[API and examples](../reference/analysis/mips-guards.md) · [Worked counterexamples](guarded-coverage.md) · [Analysis stream](analysis.md)

The Lean modules construct execution observations from instruction
fields and entry assumptions. The receivers decode fixed words and
inspect the public APIs. No Rust branch table, computed target or
list of reachable registers supplies a Lean expectation.

## Allegrex

[Sony ALLEGREX pp. 19–35](https://github.com/Decompollaborate/rabbitizer/files/11356332/ALLEGREX-Instruction_Manual-English.pdf)
and [MIPS32 Vol. II, BEQL](https://courses.cs.washington.edu/courses/cse378/resources/mips32v2.pdf#page=64)
describe the branch condition and slot. [AllegrexPaths](lean/Proofs/AllegrexPaths.lean)
relates signed order and equality to selection from a known or unknown
source. It compares a list of events to each concrete arm. The slot
reads the link or overwrites the branch source. The original selection
still applies after that write. Deleting all delay events covers the
original observations exactly when no slot could execute.

The [generator](lean/AnalysisInputs/AllegrexPaths.lean) and
[receiver](compare/analysis/allegrex_paths.rs) compare 384 cases.
Cross eight predicates, mandatory or likely execution, coincident or
distinct destinations, five boundary words or an unknown source, and
two slot bodies. With a1=1, the words for a0 are 0, 1, 7FFFFFFFh,
80000000h and FFFFFFFFh. Compare the branch decision, the decisions
actually arriving at the slot, ra and v0 around the slot, each first
local destination and a proposed table with the slot deleted. The
calling arm remains opaque, even at PC+8.

## PSX R3000A

[IDT R30xx ch. 1 and Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf#page=19)
and [PSX-SPX on load delay](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#caution-load-delay)
separate ordinary reads from later writeback. [PsxDelay](lean/Proofs/PsxDelay.lean)
models consecutive observations of one register and a pending optional
word. It proves the two visibility projections, branch decisions, slot
addresses and the effect of a NOP inserted before BEQ. At a join, a
single unknown incoming load to t0 prevents any set of at most 256
words from covering every later t0. Two consecutive issues expose
the first partial word at the merge input and delay the second result.
The independent little-endian byte identity requires complementary
addresses. The admission rule alone cannot establish that relationship.

The [generator](lean/AnalysisInputs/PsxDelay.lean) and
[receiver](compare/analysis/psx_delay.rs) compare 74 cases.

| Tag | Count | Observations |
| --- | ---: | --- |
| `psx-delay` | 32 | Old or unknown branch input, load destination, optional gap, BEQ/BNE and slot store base. Check readiness, reachability, address, grant, intact and deleted-slot proposals. |
| `psx-forward` | 24 | First LW/LWL/LWR, second LWL/LWR, base alias and optional gap. Check admission, early reads, visibility and the later SW address. The addresses need not be complementary. |
| `psx-join` | 18 | NOP or load to t0 or t1 in each incoming jump slot. Compare two store addresses, independent permission verdicts, readiness and a stale singleton proposal at the second store. |

The implementation admits only opposite-side merge pairs with the
same nonzero destination and a distinct second base. Hardware bypass
can be broader. These tests assume uninterrupted normal completion
without an intervening interrupt, exception or reset.

## Symbolic Rust checks

* [MIPS predicates](../crates/program-analysis/src/guarded/mips/proofs.rs)
  use arbitrary source indices, optional 32-bit words, aliasing and
  zero. Compare against the sign bit, positive interval or XOR. Check
  link values against PC+8 in wider arithmetic given a link write.
  The raw-word tests separately check whether the link is written.
* The MOVZ/MOVN check uses zero and three independent nonzero GPRs
  for the alias patterns. Hide any subset of their values and check
  each claimed result against the selected concrete source.
* The PSX destination check includes all encoded GPR and coprocessor
  indices. [COP0 selectors 16–31](https://psx-spx.consoledev.net/dev/ps1/cpu/cpuspecifications/#cop0r16-r31-na)
  leave the GPR unchanged. The pair check varies both destinations,
  bases and offsets independently.
* [Slot selection](../crates/program-analysis/src/guarded/proofs.rs)
  tests the union of possible outcomes at shared and distinct PCs.
  The [structural checks](../crates/typed-isa-core/src/flow/slots.rs)
  cover the opaque call, explicit non-calling continuation and bypass.
  [Link tests](../crates/program-analysis/tests/link_slots.rs) also
  exercise prefix composition and additional liveness reads.

These are local properties, finite observations and separate checks
of the Rust implementation. They do not prove the entire fixed point,
the compiler, data values in RAM, a callee, or machine timing.
