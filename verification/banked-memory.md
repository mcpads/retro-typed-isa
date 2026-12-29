# Independent segment and page checks

[Address contracts](../reference/analysis/banked-memory.md) · [Analysis comparison](analysis.md) · [Symbolic Rust checks](analysis-kani.md)

Run `verification/check.sh analysis` to compare public APIs and
`verification/check.sh kani analysis` to check selected Rust operations.
The models below produce 1,234 rows. The Rust side independently builds
instructions, supplies registers and checks the input keys before accepting
the expected results. Rust round trips supply no expected addresses.

## V30 and V30MZ

[SegmentBytes](lean/Proofs/SegmentBytes.lean) describes the addressing
expression for each r/m selector using the
[NEC instruction manual, table 2-5](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=24),
[NEC V20/V30 §§10–11](https://www.ceibo.com/eng/datasheets/NEC-V20-V30-Users-Manual.pdf#page=40)
and [V30MZ hardware §§3.4–3.5 and 3.7.2](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=36).
It assigns addresses one byte at a time. Rust returns at most two spans
per scalar location. The comparison expands the obligation to include
the last byte of every span, both permission directions and image aliases.

Theorems cover BP selection, signed displacement, overrides, stack offsets,
the relation between resolved values and complete register assignments,
bus equivalence, byte permission and collisions with placed code. A
valid encoding extent and the operation's admission rule are inputs.

[Lean cases](lean/AnalysisInputs/Segmented.lean) and the [Rust receiver](compare/analysis/segmented.rs)
cover 960 effective addresses, 28 stack transfers and 72 image queries.
There are 494 scalar rows per CPU. The native profile resolves 362, the
MZ profile 297. Both lack required components in 131. The remaining
one native and 66 MZ rows decline a crossing. In each profile eight
image rows hit code and 28 avoid it.

### Native word boundary

The manuals leave an ambiguity about the bus cycles of a word starting
at offset `$ffff`. The native exception is restricted to the documented
[comparison scope](../reference/analysis/banked-memory.md#v30-and-v30mz).
It uses the following [V30 hardware capture records](https://github.com/SingleStepTests/v30/tree/2ba1d259fa3fc9a334f2825595454d7fc70e539a/v1/full/core)
at `2ba1d259fa3fc9a334f2825595454d7fc70e539a`. Use the zero-based
test index in the named MOO 1.2 stream. Observe non-revoked T1 memory
cycles in order, excluding instruction fetches.

| Stream and index | Observation |
| --- | --- |
| `89.MOO.gz` 56 | `89 15`, DS = `6bab`, DI = `ffff`. Writes at `7baaf` then `6bab0`. |
| `8B.MOO.gz` 40 | The high byte is read at offset zero in the selected segment. |
| `58.MOO.gz` 865 | SS = `144a`, SP = `ffff`. Reads `3e` at `2449f` then `91` at `144a0`. AX becomes `913e`. |

The records support the native MOV and POP rule only. No inference about
PUSH, a wider transfer, a direct accumulator encoding or V30MZ follows.
These captures are outside the build. The Rust tests also cover that
exclusion, 20-bit rollover within a segment and incoming register widths.

[Four Kani harnesses](../crates/program-analysis/src/memory/v30/proofs.rs)
cover independent byte/word views, signed ModR/M offset arithmetic, the
byte and length of a data span under an explicit crossing decision and
the contiguous instruction span. The general bus arithmetic does not
establish which opcodes get the exception.

## HuC6280

[PageMap](lean/Proofs/PageMap.lean) starts from the
[hardware manual §2.2](https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Hardware%20Manual.pdf)
and the [software manual](https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf).
It relates bus lines to bank numbers, aliases and completion of partial
maps. The window model intersects the request with each of eight pages.
Rust advances from the first uncovered byte. The transfer trace includes
three saves and three pulls, in addition to every payload event.

[PageImage](lean/Proofs/PageImage.lean) checks each logical and physical
byte against explicit permissions and the original code and reserved
bytes. [PagePaths](lean/Proofs/PagePaths.lean) uses concrete paths and a
single accumulator for all selected banks at an edge. Under entry coverage
and closure on every edge, each reached page value is represented and
admission protects the supplied fetch and data bytes. This covers finite
paths through loops. A counterexample forgets the branch that selects
bank 255. Its remaining address passes locally while closure fails.

| Lean inputs and Rust receiver | Rows | Observations |
| --- | ---: | --- |
| [PageMap](lean/AnalysisInputs/PageMap.lean) · [Rust](compare/analysis/page_map.rs) | 104 | 33 register operations, 36 projections and 35 block transfers with multiple protection probes |
| [PageImage](lean/AnalysisInputs/PageImage.lean) · [Rust](compare/analysis/page_image.rs) | 70 | 48 data joins, 16 split fetches, six split fetches after a join |

Among the data joins, 27 pass the initial policy, 12 lack a page and nine
alias a protected byte. Additional policy probes check both directions.
The fetch at `$a000` can be the last operand byte of an instruction starting
on the previous page. With entry bank 8, both `[8,9]` and `[7,8]` must fail.
The joined fetch rows were added because a first-predecessor-only check
could pass the first 64 rows.

Kani checks [byte identity and page clipping](../crates/program-analysis/src/memory/huc6280/proofs.rs),
[stack and indexed scalar coverage plus TAM/TMA selection](../crates/program-analysis/src/memory/hudson.rs)
and [the fetch verdict for two incoming banks](../crates/program-analysis/src/memory/image/storage/pages.rs).
The last check also rejects an absent or empty candidate set.

The path result presumes a complete graph, correct logical operands,
entry placement and sufficient incoming facts. It does not verify the
Rust worklist, writable exceptions or the whole-interval policy from
first principles. [Concrete tests](../crates/program-analysis/tests/huc6280_image.rs)
exercise these boundaries. A CPU bus address alone establishes no device
or cartridge identity.
