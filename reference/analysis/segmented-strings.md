# V30 and V30MZ repeated strings

[Use the API](../../guides/banked-memory.md#v30-strings) · [Segment addressing](banked-memory.md#v30-and-v30mz) · [Verification](../../verification/segmented-strings.md)

## One instruction

[`Repeat::v30` and `Repeat::v30mz`](../../crates/program-analysis/src/memory/strings.rs)
take a validated instruction and its incoming register values. The
[NEC instruction manual](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=137)
uses CW, IX, IY, DS0 and DS1 for CX, SI, DI, DS and ES respectively.

| Operation | Memory roles per iteration | Completion |
| --- | --- | --- |
| MOVSB, MOVSW | Read source then write destination | Count exhausted |
| LODSB, LODSW | Read source | Count exhausted |
| STOSB, STOSW | Write destination | Count exhausted |
| CMPSB, CMPSW | Read both operands | Count exhausted or comparison stops |
| SCASB, SCASW | Read destination | Count exhausted or comparison stops |

A source uses SI and DS or the permitted segment override. A destination
uses ES and DI. Index motion is ±1 or ±2 modulo 65,536 according to DF
and operand width. Each resulting address projects to the 20-bit bus.
A word that crosses the bus end has two parts in operand order. A string
word starting at offset `FFFFh` fails even if only a conditional iteration
could reach it. Port strings and LOCK are outside this contract.

For CMPS the [native V30 observations, A6/A7](https://github.com/SingleStepTests/v30/blob/2ba1d259fa3fc9a334f2825595454d7fc70e539a/README.md#instruction-and-operand-notes)
give destination first. [V30MZ hardware p. 15](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=17)
gives source first. Both subtract the destination value from the source.
SCAS subtracts the destination value from AL or AX.

## Counts and dependencies

At CX zero no operand executes. The first iteration of a nonempty
comparison requires no incoming comparison flags. REPE continues on
equality and REPNE on inequality. Native V30 also admits REPC on borrow
and REPNC on no borrow. Exhaustion permits any final comparison result.
A single subtraction cannot produce both equality and borrow.

`lengths()` gives the admitted iteration counts, `exit(n)` the remaining
CX, indices and flag constraints. Treat each comparison as an independent
unsigned ordering. Memory contents can restrict the actual outcomes.
`events()` covers the longest stream, including conditional suffixes.
`verify_memory` checks each part. For MOVS, `first_dependency()` reports
the earliest read touching an earlier write and the latest writer of
the first affected byte. It uses bus identity before any board mapping.

## Graphs and images

[`RegisterAnalysis::with_strings`](../../crates/program-analysis/src/memory/strings/graph.rs)
restarts at the original entry, replacing a repeat's internal iteration
edge by its completions. Explicit jumps back to the same instruction
remain edges. Unknown DF covers both directions. CLD, STD and flag
writes update the alternatives. Comparison outcomes keep ZF and CF
paired across subsequent branches. A separate STC can make both true.

Supported Jcc and LOOP decisions use the available flags and counter.
JCXZ observes CX before any decrement. LOOP tests the decremented CX.
Unknown decisions retain both paths. For more than `MAX_ALTERNATIVES`
comparison lengths, the modified count and indices become unknown.
The three unsigned outcomes and the complete memory obligations remain.
Widening at joins can also discard register correlations.

[`verify_strings`](../../crates/program-analysis/src/memory/image/strings.rs)
checks all possible repeat and ordinary operands. The mapped form adds
storage checks for writes. `verify_string_entries` accepts an independent
direction per entry. `verify_string_complete` requires coverage and exit
declarations on the original structural graphs. Instruction encoding,
entry state, image placement and interrupt-state compatibility still
apply. Assume uninterrupted execution, stable code and a fixed map.
