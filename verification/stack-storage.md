# Concrete stack reservations

## Specification

Fix a verified routine set, a starting routine, its architectural SP on
entry, an allocated byte interval and a stable storage map. An observation
at nested depth `d` requires the first `d` private stack bytes counted
downward. Use the [nested upper bound](nested-frames.md) to cover every
such observation, including suspended frames and outgoing return records.
The entry's own return bytes are additional and must survive the body.

Let `p` be the entry pointer in bus coordinates and `r` the number of
incoming record bytes. For each zero-based private byte number `i < d`
and incoming byte number `j < r`, use the following addresses.

| Profile | Private byte | Incoming byte | Pointer range | Source |
| --- | --- | --- | --- | --- |
| ARM, Thumb | p − 1 − i | LR, r = 0 | 0…2³²−1 | [ARM ARM A5, STMDB and LDMIA](https://e2e.ti.com/cfs-file/__key/communityserver-discussions-components-files/1023/ARM-Architecture.pdf#page=488) |
| MC68000 | p − 1 − i | p + j, r = 4 | 0…2²⁴−1 | [RTS](https://www.nxp.com/docs/en/reference-manual/M68000PRM.pdf#page=273) and [address bus](https://www.nxp.com/docs/en/reference-manual/MC68000UM.pdf#page=32) |
| Z80 | p − 1 − i | p + j, r = 2 | 0…65535 | [Zilog UM008011-0816, PUSH and RET](https://www.shop-tes.com/content/Reference/Z80%20CPU%20User%20Manual%20%28UM008011-0816%29.pdf#page=299) |
| W65C816 | p − i | p + 1 + j, r = 2 for RTS or 3 for RTL | 0…65535 native, 256…511 emulation | [W65C816S §2.11 and stack cycles 22h–i](https://www.mouser.com/datasheet/2/436/w65c816s-1062580.pdf#page=7) |

Check the contract alignment on the architectural pointer. MC68000
uses the low 24 bits of A7 on the bus. The CPU retains the full register
value. All other pointers must be representable as supplied. The lowest
SP (`p − d`) and the SP after return (`p + r`) must stay in range, even
when a wrapped pointer would leave all addressed bytes individually valid.
For example, Z80 RET at SP = 65534 reads two addressable bytes but would
leave SP = 0. W65C816 emulation PHA at S = 256 would write an addressable
byte but leave the permitted linear interval.

Both byte sets must fit the declared allocation. Include reserved space
and alignment gaps within the peak. An empty set needs no storage.
For every reserved, code or independently protected byte require exactly
one storage identity. Different code bytes cannot alias. Distinct private
and incoming bytes must all have distinct identities, and none may equal
the identity of any code or protected byte. Equal offsets in different
storage spaces are independent. Coverage includes code in supplied routines
outside this root's active chains.

The caller supplies valid entry facts, contents of the incoming record
or LR, an accurate storage map, permissions and isolation from other
writers. No device state, asynchronous activity or termination is modeled.

## Verification scope

- The [Rust tests](../crates/program-analysis/tests/stack_storage.rs)
  place nested Z80 calls, a bare RET, ARM and Thumb links and saves,
  MC68000 LINK/UNLK and W65C816 short and long returns. They include
  adjacent windows, code and protected mirrors, a mirrored stack byte,
  gaps at the final byte, and an unused region of the allocation. Run
  `cargo test --locked -p program-analysis --test stack_storage`.
- The [Kani harness](../crates/program-analysis/src/frames/storage/proofs.rs)
  compares the production calculation against signed 64-bit byte
  distances. It uses symbolic entry SP, depth, power-of-two alignment
  and any representable nonempty allocation with a 32-bit length.
  It checks acceptance, the two optional spans and the architectural
  SP after return. It covers all four processor families, including
  both W65C816 return widths in native and emulation modes. Run
  `verification/check.sh kani analysis`.

The arithmetic check starts at a supplied depth. It does not establish
the depth of a program or the storage identity of an actual board.
The window projection uses the existing [storage checks](analysis-kani.md).
The tests exercise the combined inventory and reservation scan.

## Independent range check

[Stack cycle ordinals](lean/Proofs/StackStorage.lean) describe private
and incoming bytes separately. Lean proves the interval occupied by
each, their disjointness, separation under an injective mapping and
the equivalence between checking both extreme pointers and checking every
intermediate depth. [Concrete inputs](lean/AnalysisInputs/StackStorage.lean)
enumerate 20 stack boundaries and 21 independent storage assignments.
The [receiver](compare/analysis/stack_storage.rs) certifies the typed
bodies before asking for a reservation. Run `verification/check.sh analysis`.
