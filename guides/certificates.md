# Recheck an analysis certificate

[API index](../API.md) · [Image contracts](image.md) · [Proof scope](../verification/graph-certificates.md)

Keep the original typed instructions, entries, tracked-location order,
storage map and permissions on the checking side. Send the proposed
values separately. A certificate is an untrusted Rust value. It carries
no authority to choose the inputs or grant an access.

| Producer | Independent check | Example |
| --- | --- | --- |
| `analysis.guarded().certificate()` | `cert.check(&analysis, &policy)?` | [ARM conditional store](../crates/program-analysis/examples/checked_guarded.rs) |
| `repeats.certificate()` | `cert.check(repeats.ordinary(), &policy)?` | [Z80 copy and final store](../crates/program-analysis/examples/checked_repeat.rs) |
| `let r = analysis.with_guarded_repeats()?;` then `r.certificate()` | `cert.check(r.ordinary(), &policy)?` | [Z80 early search exit](../crates/program-analysis/examples/checked_guarded_repeat.rs) |
| `let s = analysis.with_strings(direction)?;` then `s.certificate()` | `cert.check(s.ordinary(), direction, &policy)?` | [V30 copy across an offset wrap](../crates/program-analysis/examples/checked_v30_string_certificate.rs) |
| `verify_calls(&routines)?.certificate()` | `cert.check(&routines)?` returns checked `StackBounds` | [Z80 nested call](../crates/program-analysis/examples/checked_nested.rs) |

The four graph checks use logical permissions. They derive local
obligations from the structural graph and the proposed arrivals without
running the specialized solver. The [guarded](../reference/analysis/guarded.md#check-the-arrival-states-independently),
[repeat](../reference/analysis/repeats.md#check-a-proposed-invariant)
and [guarded repeat](../reference/analysis/guarded-repeats.md) formats
permit conservative supersets. The [call checker](../reference/analysis/frames.md#check-a-proposed-bound)
requires an exact structural maximum, including the cost of every suspended call.

For [V30 and V30MZ](../reference/analysis/segmented-strings.md#arrival-certificates)
pass the trusted direction separately to `check_string_certificate` or
`check_string_certified_complete`. A proposal cannot restrict an unknown DF.

For HuC6280, [page certificates](banked-memory.md#blocks-and-page-certificates)
are checked directly against a prepared image, independent entry values,
the initial page map and separate logical and bus policies. Use
[guarded page rows](banked-memory.md#keep-stack-and-page-values-together)
to check a branch-dependent selection without mixing incompatible banks.

## Check one image entry

Call `image.check_certificate(&entry, &cert, &policy)?` on a
`PreparedImage`. Use `mapped.check_certificate(&entry, &cert)?` with
a policy and storage map already bound. Both rebuild the ordinary graph,
check each obligation, protect the complete fixed inventory and return
the ordinary `RegisterAnalysis`. The mapped form also checks every write
for storage aliases. A memory failure appears as
`CertificateError::Obligation`. The error names an original instruction
index. For an uncovered edge inspect `MissingSuccessor { input, successor }`.

## Require complete coverage

Use the same [entry and exit declarations](image.md#require-complete-coverage)
as for ordinary verification. Submit one certificate for each declared
start, in declaration order, including repeated PCs. For example, the
producer can export the repeat tables of a successful entry report.

```rust
let report = image.verify_repeat_entries(&entries, &policy)?;
let claims = report.analyses().iter().map(|a| a.certificate()).collect::<Vec<_>>();
let checked = mapped.check_certified_complete(&entries, &claims, &contract)?;
```

A guarded report uses `a.guarded().certificate()`. For logical
permissions alone call
`image.check_certified_complete(&entries, &claims, &policy, &contract)?`.
The two methods take one certificate type per batch. They reject missing
and extra tables, report all failing entries and enforce the full
structural coverage, boundary, readiness and exit requirements. The
returned report contains ordinary analyses. It does not elevate a
proposed arrival to an exact runtime observation.

A successful check depends on correct local CPU semantics, the selected
profile and the caller's mapping and immutability assumptions. It gives
no information about undeclared starts, interrupts, timing, device
behavior, data contents or the code beyond a boundary. See the
[image tests](../crates/program-analysis/tests/image_certificates.rs)
for swapped proposals, protected code and changes to a mapped view.
