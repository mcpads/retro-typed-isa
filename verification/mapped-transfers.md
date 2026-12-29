# Repeated transfers through storage aliases

## Specification

Use the [architectural byte order](repeats.md) and a fixed
[storage map](../reference/analysis/image.md#storage-aliases) supplied
independently of the transfer. Two events alias exactly when their storage
space **and** byte offset agree. Distinct logical addresses can alias.
The entire possible trace, including the last conditional read and all
temporary saves and restores, must be mapped to claim a complete result.

For a payload read, search all strictly earlier writes. For a restore,
search only writes strictly between its own save and the restore. Another
save can interfere if it maps to the same byte, even when the payload
never touches the stack. Choose the earliest affected read, then the
earliest interfering writer. An earlier write may have stored equal data.

Independently require the logical permission at each byte. A write may
not alias a protected byte through a second view. A region exception
cannot grant permission through a mirror. A missing window, ambiguous
logical window or overflowing translation cannot certify a transfer.

## Evidence and limits

- The [Lean specification](lean/Proofs/MappedTransfers.lean) uses explicit
  pairs of event indices. It proves that the minimum pair chooses the
  earliest affected reader, then its earliest conflicting writer. An
  empty result excludes every such pair. A separate theorem relates
  translated equality to the original offsets and window origins.
- [Concrete traces](lean/AnalysisInputs/MappedTransfers.lean) give
  three iterations of all five Hudson operations. Cross two destination
  spaces, three offsets and five stack mappings. The
  [Rust receiver](compare/analysis/mapped_transfers.rs) decodes each
  instruction and compares event positions, space and offset or an
  explicit absence of interference. Run `verification/check.sh analysis`.
- [Kani](../crates/program-analysis/src/memory/image/storage/blocks/proofs.rs)
  checks any three save identities, an eight-bit stack pointer and the
  four classes of read. It also checks an arbitrary byte against a
  single representable window, including gaps and the last byte.
  Run `verification/check.sh kani analysis`.
- [Public tests](../crates/program-analysis/tests/mapped_transfers.rs)
  cover code mirrors, the store after a repeat, denied pushes,
  overlapping saves, full mapping after a positive witness, banked index
  wrap and earliest repeated writers. The graph image contract requires
  mapping writes. The standalone mapped block requires mapping all events.

### Distinguishing address sequences

Changing TIA to use an increasing destination initially left the same
earliest pair in every fixture. To distinguish them, place the X save at
offset 6 in space 2, start the destination at offset 4 in that space and
keep the source in space 1. The TIA offsets are 4, 5, 4. Only the increasing
sequence 4, 5, 6 corrupts X. The comparison now detects that substitution,
direction changes in TII and TDD and replacing TIN or TAI with an ascending
stream. The tests also distinguish a write to the same offset in another
space and the legitimate matching save of X.

The trace theorem assumes the right event order and storage identities.
It does not determine a board mapping or prove that conflicting writes
change a value. The checks do not establish device or interrupt behavior.
