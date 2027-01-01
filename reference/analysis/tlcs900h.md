# TLCS-900/H registers and memory

[Instruction profile](../profiles/tlcs900h.md) · [Register analysis](registers.md#register-analysis) · [Memory policy](memory.md) · [Image protection](image.md)

Enable the optional `tlcs900h` feature on `program-analysis`. Use
`default-features = false` to select just this CPU. The
[conditional CALL example](../../crates/program-analysis/examples/checked_tlcs900h_memory.rs)
checks a four-byte stack write, then protects the last byte to show why
that same instruction fails the policy.

```sh
cargo run -p program-analysis --no-default-features --features tlcs900h --example checked_tlcs900h_memory
```

## Register inputs

Supply a placed instruction inventory, an `AnalysisPoint`, tracked
locations and initial constants to
`RegisterAnalysis::<Tlcs900H>::analyze_with_inputs`. Use
`AnalysisPoint::with_current_bank(pc, bank)` for a known RFP or
`AnalysisPoint::new(pc)` for an unknown one. The
[register file](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=5)
has four banks of XWA, XBC, XDE and XHL. XIX, XIY, XIZ and XSP retain
their identities across bank changes.

Initial general-purpose register values are 32 bits. Each physical register has
one accepted input spelling to prevent conflicting values for overlapping
views. Use `Location::Register` with `OperandSize::Long` for the first
three rows.

| Physical register | Input spelling |
| --- | --- |
| XWA, XBC, XDE or XHL in the known entry bank | `RegisterLocation::Current`, entry bank and compact index 0 through 3 |
| XWA, XBC, XDE or XHL in another bank, or any absolute bank when RFP is unknown | `RegisterLocation::Extended` with code `16 * bank + 4 * index` |
| XIX, XIY or XIZ | `RegisterLocation::Current`, entry bank tag (including `Unknown`) and index 4 through 6 |
| XSP | `Location::Implicit(ImplicitState::StackPointer)` |

Track aligned byte, word and long views of fixed storage as needed.
The [extended register map](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=6)
uses byte offsets. A occupies the low byte of WA, W the next byte.
A narrow write preserves the other bytes when their values are known.
Operand evaluation can extract a narrow value from a tracked wider
register. Entry constants are attached only to their declared locations.

Use fixed views in the tracking list. A banked compact selector with
`Unknown` RFP and extended selectors `D0..EF` may change identity, so
they cannot serve as tracked locations. As instruction operands they
select the current or previous bank at that instruction. Unknown selection
leaves an address unresolved and an uncertain write invalidates any
constant it may affect. Restoring SR loses bank knowledge. The graph
continues to enforce its existing rules for incompatible entry contexts.

The analysis folds immediate loads, register moves, selected arithmetic,
address formation and known pointer adjustments. An exact result needs
all its inputs and an unambiguous write. Ordinary loads from memory leave
the loaded value unknown. Use `before` and `after` for a single constant
and `values_before` or `values_after` for bounded alternatives.

## Conditional paths

Call [`analysis.guarded()`](guarded.md) for JR, JRL, JP and DJNZ.
SCC stores 0 or 1 in the selected byte or word. The condition uses
[the current S, Z, C and P/V](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=5).
You can bind `Location::SignFlag`, `ZeroFlag`, `CarryFlag` and
`ParityOverflowFlag` separately to 0 or 1. Other status fields such as
H and N are tracked for register dependencies but cannot be pinned as
branch inputs. These four bits cannot recover F or SR. POP F can replace
all four. The guard for DJNZ uses the selected byte or word at the
instruction's RFP. Unknown banks can leave both branches possible.

Register comparisons, arithmetic with known operands, logical operations
and carry instructions can determine subsequent conditions. A byte or
word logical result supplies even parity over its entire width. Both
values of [P/V on a long](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00123.pdf?did=7763&prodName=TMP95C061BDFG#page=39)
remain possible. ZCF copies the complement of Z to C.

For a conditional CALL or RET, `executes(i)` describes the selected
transfer. A miss preserves XSP and has no stack operand. An unknown
condition still requires permission for a possible four-byte access.
An opaque exit remains a boundary, even when its stack access is ruled
out. Check structural coverage separately before relying on the result
for a whole image. See [worked verification cases](../../verification/branch-conditions.md#tlcs-900h).

For [automatic address updates on JP or CALL](../profiles/tlcs900h.md#branches-with-automatic-address-updates),
the instruction profile first needs an unambiguous pointer effect. A
condition other than always true returns `UnresolvedBranchUpdate` while
building the graph, before entry flags or memory permissions can be used.
For example, `F5 F1 D0 B4 41` is `JP F,(XIX+)` followed by `LD (XIX),A`.
With XIX at `4000h`, the two interpretations give `4000h` and `4002h`
for the store. Neither address can be certified from this sequence.
In the [plain JP control](../../crates/program-analysis/tests/tlcs900h/guards.rs),
`B4 D0 B4 41`, the store is reachable and uses `4000h`.

## Addresses and effects

`memory_operands` retains the source, direction and occurrence of each
typed memory access. `memory_cases` also considers finite alternative
register values. Use `verify_memory` to require permission for all
possible accesses, including conditional writes. The
[addressing modes](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00115.pdf?did=7755&prodName=TMP95C061BDFG#page=16)
give the following rules.

* Direct fields are unsigned. A word starting at `$FF` continues at
  `$100`. Displacements and byte or word register indices are signed.
  Pointer arithmetic wraps at 32 bits. Only the low 24 bits select
  data bytes. A transfer crossing `$FFFFFF` splits at zero, with both
  pieces retaining the same source access.
* [LDA and LDAR](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00121.pdf?did=7761&prodName=TMP95C061BDFG#page=8)
  produce addresses without reading data. LDAR adds a signed displacement
  to the placed PC plus four. For a long result the placement assumes
  a PC in the 24-bit program range. A calculation crossing that boundary
  leaves the long value unknown. The static address reference still
  identifies the low 24 bits.
* Predecrement uses the adjusted pointer. Postincrement uses the old one.
  Pages 17–18 describe the adjustment by operand width and
  [page 43](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00119.pdf?did=7759&prodName=TMP95C061BDFG#page=4)
  specifies the encoded step. A mismatch leaves the update unknown and
  the affected memory operand `Unsupported`.
* Pushes write below the incoming XSP. Pops read at XSP. A and F transfer
  one byte each, SR two, a call or return four and an interrupt frame
  six. A false CALL or RET has no stack effect. A flag-dependent one
  retains its conditional access. RETD applies its signed adjustment
  after popping. LINK saves the old frame register before allocation.
  UNLK reads at the incoming frame register. MULA reads separate words
  through XDE and XHL. See the
  [stack and register instructions](../profiles/tlcs900h.md#stack-and-register-operands).

Missing address inputs remain `Unresolved`. Simultaneous automatic
and implicit XSP updates, the product-specific SWI vector and repeating
block transfers are `Unsupported`. The
[block instruction table](https://toshiba.semicon-storage.com/info/TMP95C061BDFG_catalog_en_20010316_ALT00124.pdf?did=7765&prodName=TMP95C061BDFG#page=4)
requires a complete stream for a repeat. Each source or destination
effect remains visible even when its extent cannot be verified.

## Image boundary

Use `Image::<Tlcs900H>::prepare` to check the complete inventory before
verifying an entry. Instruction encodings and supplied literal words must
fit entirely within `$000000..=$FFFFFF`. Writes are checked in this same
bus space. Declare additional fixed mirrors with `map_storage`. The caller
owns device behavior, mappings, entry assumptions, interrupt interference
and execution beyond the declared graph.
