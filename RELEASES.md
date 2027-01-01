# Releases

The [workspace](Cargo.toml) ships as one Git revision. Each annotated
`vMAJOR.MINOR.PATCH` tag names the matching Cargo version of all member
crates. Use [one tag for the entire dependency graph](guides/setup.md#git-tag).
Published tags stay at their original commits. The separate verification
workspace and Lean project are development tools with independent metadata.

Development goes to `next`. The stable branch `main` advances to verified
commits and may include maintenance changes since the last tag. Use
[GitHub Releases](https://github.com/mcpads/retro-typed-isa/releases) to
choose a published version. See [the release guide](guides/releasing.md)
for promotion and tag checks.

## Compatibility

We follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html)
and the [Cargo compatibility guidelines](https://doc.rust-lang.org/cargo/reference/semver.html).
The public surface includes the exported Rust API of each member crate,
its supported Cargo features and the documented contracts of the selected
CPU profiles. Check changes with the same feature selection on both sides.

- A major release may break callers. Examples include changing a required
  trait method, adding a variant to an exhaustive enum, removing a feature
  or weakening a documented guarantee.
- A minor release may add compatible APIs and profiles. Changes to the
  minimum Rust version are called out here and require at least a minor release.
- A patch release may fix an encoding, effect or unsound acceptance to
  match the documented ISA or contract. Such a fix can change bytes or
  reject an input that used to pass. Review the affected profile and
  recheck generated output when upgrading.

An analysis can gain precision while keeping its contract. A previous
`Unknown` result alone does not guarantee that the value stays unknown.
Diagnostic prose, debug formatting, verifier case counts and internal
proof files are outside the compatibility promise.

## 1.0.0

The first tagged baseline includes the [typed instruction and assembly
APIs](API.md), [profile-specific static semantics](PROFILE_SEMANTICS.md),
[program analysis](SEMANTICS.md) and the checked patch and write crates.
See [verification](verification/README.md) for the scope of each check.
The minimum Rust version is 1.88.

For users moving from a Git revision, update all related dependencies
together and commit the resulting lockfile. Existing revision pins stay
on their original commits. Cargo registry publishing remains disabled.

[Checked caller regions](reference/analysis/call-regions.md) can reuse
proved callees on SH-2, SH-4, PSX R3000A and Allegrex. The caller can
inspect post-slot stack arguments and [bits shared by every
arrival](reference/analysis/registers.md#bits-shared-by-every-alternative).
Ordinary register analysis continues to treat unverified calls as opaque.
