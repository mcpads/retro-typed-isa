# Segments and page registers

[Examples](../../guides/banked-memory.md) · [Memory policy](memory.md) · [Verification](../../verification/banked-memory.md)

## V30 and V30MZ

Keep the segmented program counter for control flow. Form a 16-bit offset
from the selected registers and displacement, reducing the sum modulo
65,536. Add sixteen times the selected segment and reduce modulo
1,048,576. BP-based operands normally use SS. Segment overrides, string
destinations, interrupt vectors and implicit stack operands follow the
individual location facts. XLAT uses BX and AL. LEA writes the offset
alone. See the [NEC addressing modes](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=24)
and [V30MZ hardware §§3.4–3.5](https://www.renesas.com/en/document/lbr/v30mztm-hardware-preliminary#page=36).

| Situation | Result |
| --- | --- |
| Contiguous data bytes within an offset range | A span beginning at the first projected bus byte |
| Bus wraps with all offsets still in range | Two spans in access order, one ending at `$fffff` and one beginning at zero |
| Word at offset `$ffff` on native V30, admitted ModR/M MOV between memory and a general register or POP to a general register | First byte at `$ffff` and high byte at offset zero in the same segment |
| Other offsets crossing the segment end, including V30MZ | `Unsupported` |
| Instruction encoding crossing either boundary | Image preparation fails because the encoding needs one contiguous span |
| Missing address component | `Unresolved` |
| Port, coprocessor command, repeat prefix or packed decimal string with a memory effect | `Unsupported` in the scalar API. Use [segmented strings](segmented-strings.md) for supported repeats |

The native crossing rule uses [scoped bus observations](../../verification/banked-memory.md#native-word-boundary).
The direct AX form is excluded because a typed instruction can lose the
distinction between the source ModR/M encoding and the accumulator form.
Image checks use the placed encoding of the supplied instruction. Preserve
the [original source extent](../../guides/analysis.md#place-code-and-declare-inputs)
when analyzing existing noncanonical code.

Every reported part keeps the source direction and occurrence. Check
them all, including implicit and conditional accesses. Additional board
mirrors require an explicit storage map. A pointer read proves the
address of the pointer bytes only.

## HuC6280 registers and operands

[Hudson's software manual](https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf)
defines the logical address modes and TAM/TMA. A, X, Y, S and MPR0–7 take
byte inputs. TAM copies the incoming A into each selected MPR. A zero
mask changes none. If A is unknown, each selected MPR loses its constant.
TMA requires a single selected register. Keep unknown data unknown.

Zero-page references use `$20xx` and the stack uses `$21xx`. Indices on
the direct page wrap within that page. A push starts at S and a pull at
S+1. Absolute indexing wraps at 16 bits. A known pointer fetch and the
indirect data access remain separate. Unsupported ports, unresolved
targets and whole blocks cannot pass the scalar memory policy. Use
[whole-block checks](repeats.md) for a transfer at a fixed map.

## HuC6280 instruction images

The [hardware manual §2.2](https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Hardware%20Manual.pdf)
places the selected bank number on A13–A20. For logical byte `a` the CPU
bus address is `8192 × MPR[a / 8192] + a % 8192`. `PageMap::project`
splits a logical range at every page boundary. `windows` omits unknown
pages. `after_tam` and `tma` take a typed instruction for a single step.

`PreparedImage<HuC6280>::verify_pages` checks the following obligations.

1. The initial mapping covers every instruction, literal, image region
   and policy protection. Fixed bytes cannot share an identity. Entry
   declarations stay at their original bus addresses after TAM.
2. Every byte of every reachable instruction encoding must have its
   original bus address on every incoming path. A changed or unknown
   bank fails, including after a back edge or on a trailing operand byte.
3. Each complete logical data operand passes the ordinary logical policy
   and image checks. Every page piece needs a known bank and must pass
   the separate bus data policy. Writes must also respect protected aliases.
   A writable exception applies only through its original logical view.
4. Every incoming bank is checked for each logical alternative. This can
   reject a combination that is impossible due to a correlation between
   an index and a bank. Reported alternatives may overlap and do not
   describe the order of bus cycles.

`PreparedImage::verify` alone checks logical operands. A fixed
`map_storage` rejects a nonempty TAM anywhere in the supplied inventory
with `StorageError::MappingChange`. It cannot express a sequence of
different maps. Use `verify_pages` for such sequences. Instruction fetch
checks cover encoded bytes. Device mirrors, implicit bus cycles, DMA,
prefetch, opaque exits, asynchronous execution and installation remain
outside this check.

## Blocks after TAM

For TII, TDD, TAI, TIA and TIN the [page analysis](../../crates/program-analysis/src/memory/image/storage/pages.rs)
treats the instruction as one graph point. The three temporary saves,
all source and destination bytes, and three pulls each have an operand
ordinal. A zero length field means 65,536 iterations. Apply the
[block rules](repeats.md) under every incoming page choice. For each
stack event include all possible S values paired with all MPR1 values.
The payload can change a saved byte. S returns to its entry value and
A, X and Y become unknown.

`PagedAnalysis::accesses` groups alternatives by event. Its
`MAX_TRANSFER_ACCESSES` limit counts retained block accesses across
the report. A larger report fails with `TransferLimit`. The streaming
`check_pages` has the same memory obligations and returns the ordinary
register analysis without these lists. Neither method checks the value
of copied data. To diagnose a particular possible overlap under a fixed
mapping, use the [dependency checks](repeats.md#storage-mirrors).

## Page certificates

A [`PageCertificate`](../../crates/program-analysis/src/memory/image/storage/pages/certificate.rs)
proposes one state **before** each point in structural discovery order.
Each of A, X, Y, S and the eight MPRs has its own nonempty, sorted,
duplicate-free byte set or `None` for unknown. An unknown input or
result requires an unknown cell, even if an explicit list has 256 values.

`check_page_certificate` reconstructs the graph from the original code
and checks every entry fact and every internal edge, including both
branch arms and loop arrivals. A successor may have extra values.
Every proposed arrival must still pass the fetch, operand and protection
checks above. The proof uses the same local memory expressions and
permissions as the ordinary check. It carries no trusted worklist output,
edge list or authorization. See [verification scope](../../verification/page-transfers.md).

## Guarded pages

[`verify_guarded_pages`](../../crates/program-analysis/src/memory/image/storage/pages/guarded.rs)
takes the same entry, registers, pages and policies as `verify_pages`.
It keeps a set of simultaneous byte assignments for each graph point
and NZCV combination. The graph determines T. All 16 flag combinations
are possible initially. Unknown conditions retain both arms.

A `GuardedPageState` carries the number `8*N + 4*Z + 2*C + V` and twelve
optional bytes in A, X, Y, S, MPR0 through MPR7 order. One cell set to
`None` admits any byte in that position. Above 256 distinct rows for one
flag combination, the solver keeps only constants common to the rows.
A safe access can become unprovable. Each distinct byte tuple needs one
check per instruction, even if several flag assignments admit it.

- `GuardedPagedAnalysis::certificate()` exports the sets. The streaming
  `check_guarded_pages` returns them without saving the access lists.
- `check_guarded_page_certificate` takes the original inputs and an extra
  `&GuardedPageCertificate`. Each incoming edge must fit one complete row.
  Every proposed row must pass the fetch and data checks. Extra rows may
  widen the obligations. Duplicate rows and invalid flags are rejected.

These checks retain the page and block assumptions above. See the
[example](../../crates/program-analysis/examples/checked_guarded_pages.rs)
and the [independent checks](../../verification/page-transfers.md#guarded-pages).
