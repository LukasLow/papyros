# Security and limits

Papyros compiles in an in-memory sandbox. The compiler never touches the host file system, a shell or the network, and all inputs live in the project bundle.

## Policies

| Policy | `<typst>` | `#code` in math | Source reads (`.ppr`, `.json`) | Pages | Items per loop | Total iterations |
|---|---|---|---|---|---|---|
| permissive (default) | yes | yes | yes | ∞ | ∞ | ∞ |
| sandbox (`--safe`) | only in `std/` | no | blocked | 100 | 10 000 | 1 000 000 |
| strict (API) | no | no | blocked | 100 | 10 000 | 1 000 000 |

The total iteration budget covers nested loops, comprehensions, component calls inside loops and string/list repetition (`"x" * n`).

## CLI

```sh
papyros build untrusted.papyros --safe --strict
papyros build x.papyros --safe --max-pages 20 --max-loop-iterations 500 --max-total-iterations 50000
papyros build x.papyros --timeout 30   # kills the process with exit code 124
```

`--safe` sets a 60 s timeout by default (`--timeout 0` disables it).

## Archives

`.papyros` archives (ZIP) are loaded in memory with limits on single-file size (200 MB) and total size (256 MB). Entry paths are normalized, and macOS metadata (`__MACOSX/`, `._*`) is ignored. A project folder loads at most 500 files or 300 MB, and the build warns when it hits the limit.

## Servers

For multi-tenant services, also enforce process-level memory and CPU limits. Typst cannot interrupt a running compile, which is why the CLI timeout terminates the whole process.
