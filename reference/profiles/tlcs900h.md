# TLCS-900/H

[Profile matrix](../../PROFILE_SEMANTICS.md#profile-matrix) · [Rust types](../../guides/setup.md#choose-a-profile-type) · [Static semantics](../../SEMANTICS.md)

Crate source for [`tlcs900h`](../../crates/tlcs900h/src/lib.rs)

**Profile boundary and state.** `Tlcs900H` covers the exact TLCS-900/H primary,
register, source-memory, and destination-memory maps. A direct code location uses
the architecture's 24-bit program address rather than an unconstrained host integer.

**Locations and flow.** Locations cover current-bank and general registers, status
and control fields, stack state, symbolic memory, and architecture-defined register
views without double-counting aliases. The current register bank is explicit
semantic context; unknown bank state is represented conservatively rather than
mapped to an arbitrary bank. Auto-increment, auto-decrement, stack, multiply/divide,
and block operations expose implicit accesses. Flow covers relative and absolute
branches, calls, dedicated returns, software-interrupt traps, and HALT as a wait.

**References and classification.** Fully determined code destinations become direct
control targets. Immediate and PC-relative non-control addresses become static
references. Map prefixes and variable operand extensions make recovery after a
rejected sequence ambiguous, so the profile remains strict-decode-only even though
each selector map has an independent census.

**Semantic gate.** Each manual map is an independent denominator. Semantic entries
cover every size variant, current-register selection, memory extension, condition,
implicit stack access, and dummy or reserved selector boundary.
