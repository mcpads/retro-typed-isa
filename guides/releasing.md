# Branches, tags and releases

[Compatibility policy](../RELEASES.md) · [Cargo setup](setup.md#git-tag) · [Verification](../verification/README.md)

| Ref | Use | Protection |
| --- | --- | --- |
| `next` | Integrate development pushes and pull requests. Pin a commit for a trial in a consumer. | No force pushes or deletion. |
| `main` | Stable history. Fast-forward to a verified commit. | No force pushes or deletion. Require **Development checks** and **Ready for main** from GitHub Actions. |
| `vMAJOR.MINOR.PATCH` | Annotated tag for all workspace members. Publish its release notes on GitHub. | The `v*` ruleset prevents updates and deletion. |

The default branch is `main`. Consumers should pin one published tag
across related dependencies and commit their lockfile. Routine development
and changes to CI or documentation can keep the current workspace version.

## Develop on next

[Development](../.github/workflows/development.yml) runs on pushes to
`next` and `hotfix/**`, and on pull requests targeting `next` or `main`.
It checks formatting, runs Clippy for the selected packages and runs
library tests, selected integration tests and directly edited test targets.
The core is always included. Changes to the core or the workspace manifest
or lockfile select all member packages.

The [selector](../.github/ci/development.py) compares the previous push
tip or the pull request base with the checked commit. A new branch or a
manual run uses `origin/main`. To run this subset locally against a commit,
use `python3 .github/ci/development.py <base>` at the repository root.
It reads the committed diff. Run the specific tests and proofs for your
change as described in [Contributing](../CONTRIBUTING.md).

## Promote an exact commit

1. For a new version, update `workspace.package.version`, both Cargo
   lockfiles and [release notes](../RELEASES.md) together on `next`.
   Include changed bytes or acceptance criteria, affected profiles and
   migration steps. Keep the separate verification package and Lean
   project on their own versions.
2. Push the candidate. Record the exact SHA and run
   [Release verification](../.github/workflows/verification.yml) on it.
   Changes to the full workflow or its release checker already trigger
   this run on a development push. Reuse that run for the same SHA.

   ```sh
   git fetch origin --tags
   candidate=$(git rev-parse origin/next)
   gh workflow run verification.yml --ref next
   gh run list --commit "$candidate"
   ```

3. Confirm **Development checks** and **Ready for main** succeeded on
   that SHA. The latter requires the workspace, Lean comparisons, every
   Kani group and Cargo API compatibility with the latest annotated
   version reachable from `origin/main`. The API tool compares common
   crates with all features and also checks the defaults of
   `program-analysis`. Review behavior changes and feature combinations
   separately. A failed, cancelled or skipped prerequisite blocks promotion.
4. Fast-forward the remote to the verified SHA. If `main` advanced outside
   this history, integrate it into the candidate branch and verify again.
   A squash, rebase or new merge commit needs its own verification.

   ```sh
   git fetch origin
   git merge-base --is-ancestor origin/main "$candidate" &&
     git push origin "${candidate}:refs/heads/main"
   ```

Promotion does not rerun the full suite. For an urgent fix, branch
`hotfix/<topic>` from `origin/main` and use that branch in place of
`next` above. After shipping, merge the updated `main` into `next` to
carry the fix forward.

## Publish a version

Only publish when the workspace version is ready for distribution.
Fetch the stable branch and existing tags. Use an unused version, set
`tag` to its name including the `v` prefix and set `notes` to the release
notes file. The local preflight requires Python 3.12 or newer.

```sh
git fetch origin --tags
git tag -a "$tag" "$candidate" -m "Retro Typed ISA $tag"
python3 .github/ci/release.py verify-tag "$tag" &&
  git push origin "refs/tags/$tag"
```

[Verify release tag](../.github/workflows/release.yml) checks the
annotation, ancestry on `main` and every workspace member's version.
It builds and runs the tagged SH-2 example in an external Cargo project,
checks the resolved Git revisions and runs it again with `--frozen`.
For an existing tag, run `gh workflow run release.yml --ref main -f tag="$tag"`.
Check the **Tagged Cargo consumer** result for the requested tag.

The workflows have read-only repository access. After verification,
publish the reviewed notes against the existing tag.

```sh
gh release create "$tag" --verify-tag --title "Retro Typed ISA $tag" --notes-file "$notes"
gh release view "$tag"
```

If publication fails after pushing a tag, retry publication against
that tag for the same code. Ship any code correction under a new version.
