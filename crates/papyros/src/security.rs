//! Security policy and resource limits for untrusted / multi-tenant rendering.

/// Controls whether raw `<typst>` escape-hatch blocks are permitted.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum TypstPolicy {
    /// Allow `<typst>` blocks in all files (default for local authoring).
    #[default]
    AllowAll,
    /// Allow `<typst>` inside the built-in `std/` library only; reject in user files.
    StdOnly,
    /// Reject `<typst>` blocks everywhere, including inside `std/`.
    DenyAll,
}

/// Fine-grained security policy and resource limits for compiling documents.
///
/// Use [`SecurityPolicy::sandbox()`] (or [`crate::Options::safe()`]) for an easy
/// one-switch multi-tenant default, or customize individual fields via the
/// `with_*` builder methods.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SecurityPolicy {
    /// Whether `<typst>` escape-hatch blocks are permitted.
    pub typst: TypstPolicy,
    /// Whether `#...` Typst code execution is permitted inside `$...$` / `$$...$$` math blocks.
    pub allow_math_code: bool,
    /// Maximum allowed rendered page count (`None` = unlimited).
    pub max_pages: Option<usize>,
    /// Maximum iterations per loop (`{#each}`, `range()`, comprehensions; `None` = unlimited).
    pub max_loop_iterations: Option<usize>,
    /// Total iteration budget across **nested** loops, comprehensions and component calls
    /// (product of the nested sequence lengths), also the maximum size of string/list
    /// repetition (`"x" * n`). `None` = unlimited.
    pub max_total_iterations: Option<usize>,
    /// Block Typst `World` reads of `.ppr`, `.json`, `.jsonl`, and `.ndjson` files
    /// so `std.read` cannot exfiltrate templates or raw data.
    pub block_source_reads: bool,
}

impl Default for SecurityPolicy {
    fn default() -> Self {
        Self::permissive()
    }
}

impl SecurityPolicy {
    /// Default page limit in [`SecurityPolicy::sandbox()`].
    pub const DEFAULT_SANDBOX_MAX_PAGES: usize = 100;
    /// Default loop iteration limit in [`SecurityPolicy::sandbox()`].
    pub const DEFAULT_SANDBOX_MAX_LOOP_ITERATIONS: usize = 10_000;
    /// Default total iteration budget (nested loops, repetition) in [`SecurityPolicy::sandbox()`].
    pub const DEFAULT_SANDBOX_MAX_TOTAL_ITERATIONS: usize = 1_000_000;

    /// Permissive policy: all features enabled, no artificial limits (default).
    pub const fn permissive() -> Self {
        Self {
            typst: TypstPolicy::AllowAll,
            allow_math_code: true,
            max_pages: None,
            max_loop_iterations: None,
            max_total_iterations: None,
            block_source_reads: false,
        }
    }

    /// Sensible safe-mode defaults for untrusted templates / multi-tenant servers:
    /// - `<typst>` disabled in user files (built-in `std/` components keep working)
    /// - `#...` code execution disabled inside user math blocks
    /// - `std.read` of `.ppr` / `.json` / `.jsonl` files blocked
    /// - `max_pages = 100`, `max_loop_iterations = 10_000`, `max_total_iterations = 1_000_000`
    pub const fn sandbox() -> Self {
        Self {
            typst: TypstPolicy::StdOnly,
            allow_math_code: false,
            max_pages: Some(Self::DEFAULT_SANDBOX_MAX_PAGES),
            max_loop_iterations: Some(Self::DEFAULT_SANDBOX_MAX_LOOP_ITERATIONS),
            max_total_iterations: Some(Self::DEFAULT_SANDBOX_MAX_TOTAL_ITERATIONS),
            block_source_reads: true,
        }
    }

    /// Strict policy: same as [`SecurityPolicy::sandbox()`], but also disables `<typst>` inside `std/`.
    pub const fn strict() -> Self {
        Self { typst: TypstPolicy::DenyAll, ..Self::sandbox() }
    }

    pub const fn with_typst(mut self, typst: TypstPolicy) -> Self {
        self.typst = typst;
        self
    }

    pub const fn with_allow_math_code(mut self, allow: bool) -> Self {
        self.allow_math_code = allow;
        self
    }

    pub const fn with_max_pages(mut self, max_pages: Option<usize>) -> Self {
        self.max_pages = max_pages;
        self
    }

    pub const fn with_max_loop_iterations(mut self, max_loop_iterations: Option<usize>) -> Self {
        self.max_loop_iterations = max_loop_iterations;
        self
    }

    pub const fn with_max_total_iterations(mut self, max_total_iterations: Option<usize>) -> Self {
        self.max_total_iterations = max_total_iterations;
        self
    }

    pub const fn with_block_source_reads(mut self, block: bool) -> Self {
        self.block_source_reads = block;
        self
    }

    /// True if a `<typst>` block in `file_path` is permitted under this policy.
    pub fn allows_typst_in(&self, file_path: &str) -> bool {
        match self.typst {
            TypstPolicy::AllowAll => true,
            TypstPolicy::StdOnly => is_std_path(file_path),
            TypstPolicy::DenyAll => false,
        }
    }
}

pub(crate) fn is_std_path(file_path: &str) -> bool {
    file_path.starts_with("std/")
}

/// Detect unescaped `#` (Typst code mode entry) inside a math expression,
/// ignoring escaped `\#`, quoted strings `"..."`, and `//` / `/*...*/` comments.
pub(crate) fn math_has_code(tex: &str) -> bool {
    let b = tex.as_bytes();
    let mut i = 0usize;
    let mut in_string = false;
    while i < b.len() {
        if in_string {
            if b[i] == b'\\' && i + 1 < b.len() {
                i += 2;
                continue;
            }
            if b[i] == b'"' {
                in_string = false;
            }
            i += 1;
            continue;
        }
        if b[i] == b'\\' && i + 1 < b.len() {
            i += 2;
            continue;
        }
        if b[i] == b'"' {
            in_string = true;
            i += 1;
            continue;
        }
        if b[i..].starts_with(b"//") {
            while i < b.len() && b[i] != b'\n' {
                i += 1;
            }
            continue;
        }
        if b[i..].starts_with(b"/*") {
            i += 2;
            while i + 1 < b.len() && !(b[i] == b'*' && b[i + 1] == b'/') {
                i += 1;
            }
            i = (i + 2).min(b.len());
            continue;
        }
        if b[i] == b'#' {
            return true;
        }
        i += 1;
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn math_has_code_detects_unescaped_hash_and_ignores_escapes_and_strings() {
        assert!(!math_has_code("E = m c^2"));
        assert!(!math_has_code(r"a \# b + c"));
        assert!(!math_has_code(r##"a + "#not_code" + b"##));
        assert!(!math_has_code("a + b // #comment\n + c"));
        assert!(!math_has_code("a /* #comment */ + b"));

        assert!(math_has_code("#read(\"secret\")"));
        assert!(math_has_code("x + #let a = 1"));
        assert!(math_has_code("x + #{ 1 + 1 }"));
    }
}
