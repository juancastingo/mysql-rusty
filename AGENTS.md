# Project Agent Guidelines

## Pull Requests Workflow

Whenever the user requests a code or repository change and you implement it:

1. **Always branch cleanly off `origin/main`** using a descriptive branch name (e.g., `feat/<topic>`, `fix/<topic>`, `perf/<topic>`, `chore/<topic>`). Do not bundle unrelated changes onto an existing feature branch.
2. **Verify before pushing**: run `cargo test --bin sql-rusty` and `cargo check --all-targets` when code changes are made, ensuring tests pass without new warnings.
3. **Commit, push, and open a Pull Request automatically**: once the change is implemented and verified, commit with a conventional commit message, push the branch to `origin`, and open a PR against `main` via `gh pr create` without waiting to be asked — unless the user explicitly asks not to create a PR.
4. **Report the PR URL** in your final response along with the verification summary.
