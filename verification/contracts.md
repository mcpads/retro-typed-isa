# Checking register, call and write contracts

Run `verification/check.sh contracts` from the repository root. It checks
[the proofs](lean/Proofs.lean), then pipes [50,048 cases](lean/ContractCases.lean)
to the [Rust comparison](compare/contracts/main.rs). Rust independently
enumerates the inputs in order. The [receiver](compare/rows.rs) checks
the tag, arguments, result and end of input. Each row counts once even
when several profiles or input permutations are checked. See the
[Kani harnesses](contracts-kani.md) for symbolic Rust checks.

| Contract | Lean inputs | Rust comparison | Rows |
| --- | --- | --- | ---: |
| Register facts | [Registers](lean/ContractInputs/Registers.lean) | [Profiles and paths](compare/contracts/registers.rs) | 2,556 |
| Exactly one store per path | [Outputs](lean/ContractInputs/Outputs.lean) | [Stores and calls](compare/contracts/outputs.rs) | 4,331 |
| Call graph and interfaces | [Interfaces](lean/ContractInputs/Interfaces.lean) | [PS1 functions](compare/contracts/interfaces.rs) | 1,012 |
| Dispatch | [Routes](lean/ContractInputs/Routes.lean) | [Code and tables](compare/contracts/routes.rs) | 6,525 |
| [Installed functions](../guides/installed-calls.md) | [Installation](lean/ContractInputs/Installation.lean) | [SH-2 code and pool](compare/contracts/installation.rs) | 336 |
| [Linear image output](../reference/analysis/image.md#installed-bytes) | [Installation](lean/ContractInputs/Installation.lean) | [Two SH-2 spans and a pool](compare/contracts/installation.rs) | 1,050 |
| Final image | [Image](lean/ContractInputs/Image.lean) | [Apply and audit](compare/contracts/image.rs) | 10,842 |
| [PS1 cursors](loops.md#ps1) | [Cursor](lean/ContractInputs/Cursor.lean) | [Loops and buffers](compare/contracts/cursor.rs) | 780 |
| [SM83 counted loops](loops.md#sm83) | [Counted](lean/ContractInputs/Counted.lean) | [Fills, copies and scans](compare/contracts/counted.rs) | 16,431 |
| [Stack limits](call-obligations.md#costs-and-proposed-peaks) | [CallLimits](lean/ContractInputs/CallLimits.lean) | [Peaks and proposals](compare/contracts/call_limits.rs) | 704 |
| [Tracked stores](call-obligations.md#stores-versus-final-values) | [WordWrites](lean/ContractInputs/WordWrites.lean) | [Closed and open roots](compare/contracts/word_writes.rs) | 112 |
| [Stack placement](call-obligations.md#storage) | [CallStorage](lean/ContractInputs/CallStorage.lean) | [Reserved bytes](compare/contracts/call_storage.rs) | 128 |
| [Store aliases](call-aliases.md) | [CallAliases](lean/ContractInputs/CallAliases.lean) | [Mapped stores](compare/contracts/call_aliases.rs) | 215 |
| [SH and PSP slots](call-aliases.md#stores-in-superh-and-allegrex-slots) | [StoreProfiles](lean/ContractInputs/StoreProfiles.lean) | [Mapped bytes](compare/contracts/store_profiles.rs) | 228 |
| [SuperH frame words](lean/Proofs/FrameWords.lean) | [FrameWords](lean/ContractInputs/FrameWords.lean) | [SH-2 and SH-4](compare/contracts/frame_words.rs) | 672 |
| [Outgoing stack arguments](lean/Proofs/CallArguments.lean) | [CallArguments](lean/ContractInputs/CallArguments.lean) | [Post-slot inputs](compare/contracts/call_arguments.rs) | 144 |
| [Normal returns and bypasses](lean/Proofs/CallRegions.lean) | [CallRegions](lean/ContractInputs/CallRegions.lean) | [Checked callers](compare/contracts/call_regions.rs) | 360 |
| [Masked agreement](lean/Proofs/KnownBits.lean) | [KnownBits](lean/ContractInputs/KnownBits.lean) | [Registers and stack words](compare/contracts/known_bits.rs) | 322 |
| [MC68000 immediate moves](lean/Proofs/ImmediateMoves.lean) | [ImmediateMoves](lean/ContractInputs/ImmediateMoves.lean) | [Preservation and frame depth](compare/contracts/immediate_moves.rs) | 152 |
| [MC68000 leaf storage](lean/Proofs/LeafAccess.lean) | [LeafAccess](lean/ContractInputs/LeafAccess.lean) | [Byte aliases](compare/contracts/leaf_access.rs) | 252 |
| [MC68000 dispatch](dispatch-calls.md#mc68000) | [M68kDispatch](lean/ContractInputs/M68kDispatch.lean) | [Selections and storage](compare/contracts/m68k_dispatch.rs) | 201 |
| [PS1 calls](dispatch-calls.md#ps1) | [PsxCallPaths](lean/ContractInputs/PsxCallPaths.lean) | [Call and return slots](compare/contracts/psx_call_paths.rs) | 79 |
| [SuperH dispatch](dispatch-calls.md#superh) | [SuperHDispatch](lean/ContractInputs/SuperHDispatch.lean) | [Slots and calls](compare/contracts/superh_dispatch.rs) | 320 |
| [VR4300 and R5900 calls](wide-calls.md) | [WideCalls](lean/ContractInputs/WideCalls.lean) | [Register halves and stack bytes](compare/contracts/wide_calls.rs) | 2,296 |

## Register facts

[RegisterFacts](lean/Proofs/RegisterFacts.lean) describes partial updates,
byte reconstruction and possible origins. [Values](lean/Proofs/Values.lean)
proves that joining two facts and adding a signed displacement still
admits every represented word. The facts include an unknown, an exact
word, an entry register plus an offset and an inclusive unsigned interval.
They use the same entry register identities on both paths.

[KnownBits](lean/Proofs/KnownBits.lean) checks a masked result by
applying the mask to every alternative. It proves the agreement
criterion for any nonempty list and the unconstrained 32-bit case.
The comparison covers 280 SH-2 projections through a branch, a call,
a copy and a stack argument, plus 42 projections of small intervals
including the signed boundary. Lean enumerates every integer in those
intervals independently of the Rust common-prefix calculation.

[Snapshots](lean/Proofs/Snapshots.lean) proves that the same arrival
cannot add a constant, an origin or a possible word at a join, given a
valid set within budget. The 384 V30 cases compare both branch exits,
the merge and the low-byte update. They check word alternatives and the
source positions of all contributors, including two writers of an equal
constant. The [snapshot tests](../crates/program-analysis/tests/register_snapshots.rs)
also exercise a backedge, the 256-value bound and delayed PS1 loads.

- Exercise V30 AX/AH/AL across JZ, MOV and XCHG, MC68000 byte and word
  writes to D0, W65C816 A/B and index widths, and SM83 and Z80 BC updates
  with one or both bytes missing. See [register views](../reference/analysis/registers.md),
  [NEC Appendix A.1](https://www.renesas.com/en/document/mah/16-bit-v-seriestm-instruction#page=198),
  [Motorola §§1, 2, 4](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf),
  [WDC §2.7](https://www.westerndesigncenter.com/wdc/documentation/w65c816s.pdf#page=7),
  [RGBDS](https://rgbds.gbdev.io/docs/gbz80.7) and
  [Zilog UM0080](https://www.zilog.com/docs/z80/um0080.pdf).
- Check both origins on a possible MOV and the replacement on an
  unconditional MOV. Compare the [ARM profiles](../reference/profiles/arm.md)
  for condition fields 0 through 14. The [Allegrex](../reference/profiles/mips.md)
  MOVZ cases use an unknown condition register or the zero register.
- Compare the converged PS1 facts before and after ADDIU at a join of
  two branch arms. Each arm has 14 choices. The five displacements include
  both signed 16-bit limits. [IDT R30xx Appendix A](https://cgi.cse.unsw.edu.au/~cs3231/doc/R3000.pdf)
  also supplies the delay-slot rules for the PS1 checks below.

## Stores and calls

[CallRegions](lean/Proofs/CallRegions.lean) quantifies over the results
allowed by an input/output relation and an optional bypass. It proves
when the value at the push is unique. A body that leaves the register
unchanged or writes a fixed constant must honor its promise for every
entry. The comparison checks both SH-2 and SH-4 PR0/SZ0 per row.
The target may be unknown, wrong or correct before a slot writes the
target or the argument. A later call changes the register after the
push. The model covers these small bodies and control paths, without
assuming that every unmentioned register is preserved.

[Outputs](lean/Proofs/Outputs.lean) starts with the complete sequence of
stores on each path. A common store can complete a key only if no
arrival has used it yet and its value is correct. Check three arrivals,
two destinations and up to two common stores against `RequiredWrites`.
[WriteTrace](lean/Proofs/WriteTrace.lean) proves that checking every
completed path and excluding undeclared stores agrees with both orders
of the repeated-key and wrong-value diagnostics. The receiver compares
the 2,304 decisions before reporting diagnostic differences.
Also check 27 SM83 branches and 2,000 [SH-4 initializers](../reference/analysis/fields.md#sh-4-constant-field-initialization)
with two fields. The [BSR slot](https://www.renesas.com/en/document/mas/sh-4-software-manual#page=172)
counts as the last store site. A successful initializer still requires
the ordinary store policy. Callers establish disjoint field addresses.

[Interfaces](lean/Proofs/Interfaces.lean) relates inclusive containment
to every possible argument, checks that a save misses the outgoing
argument area, and derives peak stack use from chains of active callers.
A cycle of internal calls cannot clear the check at any depth. The 512
PS1 graphs use three bodies, so three concrete levels suffice for every
acyclic graph here. Check both declaration orders, repeated call sites,
undeclared targets, reachable assumptions and stack use after slots.
A self-call may make its continuation unreachable before cycle detection.
An external implementation leaves the total bound open. Another 500
cases combine input and return ranges, preservation and stack arguments.
For MOV.L, the frame model uses entry-relative byte intervals, including
misaligned and stale pointers. It proves the change of coordinates to
live SP and the disjointness of distinct aligned words. The receiver
decodes concrete prologues, all 16 displacements and a load with or
without a preceding store. Check both admission with R14 preserved and
the stronger R0 result claim. The two CPUs share each expected pair.
This model assumes valid placement and no wrap. It does not establish
a particular external store policy or verify arbitrary function bodies.

For outgoing arguments, the model describes a four-byte value by
its individual lanes. An aligned word must fit entirely in the declared
area. A missing lane precludes the claim and writes confined below a
word preserve it. The receiver uses two pushes, the last in a BSR slot,
and checks SH-2 and SH-4 data and origins before the callee runs. The
model assumes independent, nonwrapping storage.

An immediate replacement maps inputs zero and one to the same result.
[The two witnesses](lean/Proofs/ImmediateMoves.lean) decide preservation
for any fixed payload, including a sign-extended word. Check each legal
width for D0–D7 and A0–A6 in both banks, with and without an enclosing
longword save and restore. A rejection counts only at RTS for the named
destination. The [Kani check](../crates/program-analysis/src/frames/m68000/proofs.rs)
varies the payload, destination, even depth and live frame pointer at
the register transfer. The claims concern identity, not numerical results
or flags.

See the [function contracts](../reference/analysis/calls.md) for caller obligations.

## MC68000 leaf storage

Assume a legal placement and logical permission for one absolute MOVE.
[The model](lean/Proofs/LeafAccess.lean) checks each byte's storage key
against the forbidden keys. It proves the condition for arbitrary byte
maps. The [receiver](compare/contracts/leaf_access.rs) constructs a push,
absolute transfer, pop and RTS. For every byte of each transfer width,
test both directions at 16 physical offsets, a gap and a different
storage space. The receiver checks the conflicting byte and its alias.
Ignoring the second byte of a word must fail on a code mirror. Omitting
write protection must fail even on a single byte.

[Kani](../crates/program-analysis/src/memory/m68000.rs) checks all
32-bit starts and widths against the next 16 MiB boundary. This includes
intervals that circle the bus and have ordered low endpoints. Actual
instruction widths are much smaller. [Directed tests](../crates/program-analysis/tests/m68000_frames/memory.rs)
also vary permissions, branch paths and register preservation.

## Dispatch

[Routes](lean/Proofs/Routes.lean) separates the selector domain from
table contents and proves the four-byte slot partition. The [dispatch
checks](../reference/analysis/dispatch.md) include 84 PS1 table variants,
80 [SH-2](https://www.renesas.com/en/document/mas/sh-1sh-2sh-dsp-software-manual#page=120)
CMP/EQ and BT/BF choices, and 217 MC68000 signed word lookups. Index
zero alone cannot distinguish scales. The first index beyond 8,192
longwords needs an offset of 32,768.
`wordIndex_iff` proves that the function used to emit the MC68000 verdict
accepts exactly the nonempty, even-based tables that fit the bus window
and have the correct signed displacement and scale for every selector.
[PS1 guard cases](conditions.md#ps1-dispatch) vary the registers independently. Z80 CP and conditional JR cover
each byte, six thresholds and four carry or zero conditions. Table
immutability, bus mapping and code at each destination remain assumptions.

## Final image

[Image](lean/Proofs/Image.lean) treats writes as individual byte claims.
For a valid plan the length, claimed values and all other retained bytes
determine one image, independent of padding and declaration order.
[Gaps](lean/Proofs/Gaps.lean) proves that the scan of sorted starts
covers exactly the unowned bytes in a half-open interval. The Rust
[write protocol](../reference/writes.md) separately checks original
bytes, region permissions and typed source placement.

The 10,800 layouts use input lengths 0, 4 and 6, output lengths 0 through
7, an optional protected byte at offset 1 and two optional writers of
one or two bytes. Check both declaration orders and the first unowned
byte in an otherwise valid extension. For admitted plans submit the model image to `audit` before
calling `apply`. Change each byte individually and vary the output length
and original preconditions. Another 42 cases place a Z80 JP after a
protected header, including a missing or shifted mapping for each byte.
The model assumes the supplied mapping and original image are authoritative.

## Installed functions

[Installation.installed_iff](lean/Proofs/Installation.lean) proves the
nonempty code requirement, exact values, distinct positions within each
body, disjointness across bodies and separation from the literal pool.
Two admitted graphs must agree at every shared byte of code under
one mapping and snapshot, even if their function boundaries differ.
The theorem assumes a fixed inventory and mapping. The Rust checks own
profile selection, encoding, exact decoding and the inventory itself.

Two SH-2 RTS/NOP bodies and an unused immutable word occupy 12 scrambled
positions. For each logical byte, select any of the 12 positions, the
first position beyond the file or no position, then keep or change the
original byte. Exactly 12 of these 336 rows accept. Separate
[call tests](../crates/program-analysis/tests/installed_calls.rs) and
[frame tests](../crates/program-analysis/tests/installed_frames.rs)
exercise actual graph construction, address widths and error details.

[LinearOutput.scan_linear](lean/Proofs/LinearOutput.lean) assumes
distinct logical byte addresses. Under that hypothesis a successful
scan is equivalent to finding each required value at a position
`i` with `base + i = address`. The 1,050 comparisons use position
search by addition over independently declared bytes. Both Rust methods
check slices with different origins, lengths and altered bytes. They must
agree on the first error as well. The high fixture ends at `0xffffffff`.
The Lean decision covers placement and values. Exact decoding and the
diagnostic order are checked in Rust.
