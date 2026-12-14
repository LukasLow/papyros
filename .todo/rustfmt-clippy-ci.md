# rustfmt and clippy in CI

**Status:** deferred.

## Context
- The repo has never been formatted with `cargo fmt`: there are about 1,700 diff hunks. A formatting commit would break every open branch and worktree.
- clippy is not installed in the conix container (`conix.toml`).

## Approach for later
1. When no branches are open: commit `cargo fmt --all` once, separately.
2. Add `clippy` to `conix.toml`, fix the warnings, then add `cargo fmt --check` and `cargo clippy -- -D warnings` jobs to `.github/workflows/ci.yml`.
