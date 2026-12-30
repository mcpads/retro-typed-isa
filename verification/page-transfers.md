# HuC6280 transfers and page certificates

[Address contract](../reference/analysis/banked-memory.md#blocks-after-tam) · [Page arithmetic and fetches](banked-memory.md) · [Analysis comparisons](analysis.md)

## Transfer events

[PageTransfers](lean/Proofs/PageTransfers.lean) uses the
[hardware manual](https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Hardware%20Manual.pdf)
and [temporary register order](https://github.com/pce-devel/huc/wiki/HuC6280-Instruction-Set).
The model enumerates source and destination positions and stack bytes
by ordinal, then projects incoming maps to CPU bus addresses. Theorems
cover transfer length including zero, wrapping motion, stack pairing,
event membership and permission on every admitted incoming path.

The [90 inputs](lean/AnalysisInputs/PageTransfers.lean) cross five
instructions with 18 placements and entry conditions. The
[Rust receiver](compare/analysis/page_transfers.rs) checks the event
ordinal, logical byte, bus byte and direction, then removes individual
grants. Both reporting and streaming APIs face the same 810 policies.
Recheck the exported certificate for each of the 228 successes. A
[stack harness](../crates/program-analysis/src/memory/image/storage/pages/transfer.rs)
uses arbitrary S values, stack slot and bank. The [integration tests](../crates/program-analysis/tests/huc6280_transfers.rs)
exercise the report limit separately from permission failures.

## Arrival claims

[PageCertificates](lean/Proofs/PageCertificates.lean) starts from
concrete arrivals on a supplied scalar graph with T clear. It establishes
entry coverage, one-step preservation and fetch and data safety along
finite paths. The model uses independent register cells. A TAM still
selects the same incoming A for every selected MPR. The proof assumes
the correct graph, fetch bytes and scalar effects. Block event coverage
uses the separate model above. The Rust checker shares the local access
and mapping rules with the solver.

The [proposals](lean/AnalysisInputs/PageCertificates.lean) give register
sets at named PCs. The [receiver](compare/analysis/page_certificates.rs)
places the instructions in reverse address order and builds the
proposals in discovery order. Of 114 proposals under five policies,
65 of the 570 checks admit the claim. An omitted alternative on a
backedge must fail even when another incoming value is still present.
Two proposals change A on only one BNE successor. The next LDA
overwrites it, so the edge itself is the only way to catch the error.

[Kani](../crates/program-analysis/src/memory/image/storage/pages/certificate/proofs.rs)
checks canonical three-byte sets, coverage of a pair of arrivals, unknown
values and every TAM/TMA mask and page index. [Public tests](../crates/program-analysis/tests/huc6280_certificates.rs)
cover invalid shapes, widened indices, the final pull and protected aliases.
No run establishes device behavior, saved data values or interrupt safety.

## Guarded pages

[GuardedPages](lean/Proofs/GuardedPages.lean) connects a path invariant
to the full tuple of flags, registers and banks required on each edge.
It includes fetch identity and the transfer events through the last
temporary pull. The theorem assumes the stated graph, instruction effects
and stable bus backing. See [Hudson's software manual](https://github.com/MiSTer-devel/TurboGrafx16_MiSTer/blob/master/docs/HuC6280%20-%20CMOS%208-bit%20Microprocessor%20Software%20Manual.pdf),
tables 2-3-1 through 2-3-3 for flag effects.

The [52 rows](lean/AnalysisInputs/GuardedPages.lean) and
[Rust receiver](compare/analysis/guarded_pages.rs) compare 740 incoming
states and 255 accesses. The five transfer types follow BNE or BCS.
Other programs change a page inside a fetch or direct ORA to memory
using SET. The solver passes 89 of 166 permission checks. The checker
admits 18 of 52 manual proposal and policy pairs. Swapping S between two
rows can leave every individual register set unchanged and still break
a successor obligation.

[Kani](../crates/program-analysis/src/memory/image/storage/pages/guarded/proofs.rs)
checks inclusion and the least row covering two byte tuples.
[Rust tests](../crates/program-analysis/tests/huc6280_guarded_pages.rs)
exercise a 257-row join and a full-count transfer. The comparison stream
does not enumerate convergence or all transfer lengths.
