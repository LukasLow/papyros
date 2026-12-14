//! Security policy, Typst injection, and resource DoS protection tests.

use papyros::{Options, Project, SecurityPolicy, TypstPolicy};

fn err_text(project: &Project, opts: &Options) -> String {
    project
        .render(opts)
        .err()
        .expect("expected compilation/render error")
        .iter()
        .map(ToString::to_string)
        .collect::<Vec<_>>()
        .join("\n")
}

#[test]
fn sandbox_blocks_user_typst_but_allows_stdlib_typst() {
    let user_typst = Project::from_source("# Hello\n\n<typst>\n#std.text[Raw]\n</typst>\n");
    // Permissive default allows <typst>
    assert!(user_typst.render(&Options::default()).is_ok());

    // Easy sandbox preset blocks user <typst>
    let err = err_text(&user_typst, &Options::safe());
    assert!(err.contains("<typst>") && err.contains("security policy"), "{err}");

    // Migrated stdlib components (like Report) need no <typst> and work even in strict()
    let report = Project::from_source("---\nuse: std/norm/report\n---\n<Report title=\"Safe\">\n# Heading\n\nBody.\n</Report>\n");
    let pdf = report.render(&Options::strict()).expect("Report works even in strict mode").pdf;
    assert!(pdf.starts_with(b"%PDF"));

    // Built-in stdlib components that still use <typst> (e.g. std/comp/toc) work in sandbox(),
    // while strict() (DenyAll) blocks <typst> even inside std/.
    let with_std_typst = Project::from_source("---\nuse: std/comp/toc\n---\n<toc/>\n\n# Heading\n");
    let pdf = with_std_typst.render(&Options::safe()).expect("std/ works in sandbox").pdf;
    assert!(pdf.starts_with(b"%PDF"));

    let strict_err = err_text(&with_std_typst, &Options::strict());
    assert!(strict_err.contains("<typst>"), "{strict_err}");
}

#[test]
fn sandbox_blocks_code_execution_in_inline_and_display_math() {
    let inline_attack = Project::from_source("Value: $#std.read(\"/+document.ppr\")$\n");
    let err = err_text(&inline_attack, &Options::safe());
    assert!(err.contains("math") && err.contains("security policy"), "{err}");

    let block_attack = Project::from_source("$$\n#let x = 1\nx + 1\n$$\n");
    let err = err_text(&block_attack, &Options::safe());
    assert!(err.contains("math") && err.contains("security policy"), "{err}");

    // Normal math, escaped \#, and `#` inside math strings remain allowed in safe mode
    let safe_math = Project::from_source(r##"Inline $E = m c^2$ and $a \# b$ and $x + "#tag"$.

$$ sum_(i=1)^n i = (n (n + 1)) / 2 $$
"##);
    assert!(safe_math.render(&Options::safe()).is_ok());
}

#[test]
fn max_pages_enforces_page_limit() {
    let three_pages = Project::from_source("---\nuse: std/comp/page-break\n---\nOne\n<page-break/>\nTwo\n<page-break/>\nThree\n");
    assert_eq!(three_pages.render(&Options::default()).unwrap().pages, 3);

    let err = err_text(&three_pages, &Options::new().with_max_pages(2));
    assert!(err.contains("3 pages") && err.contains("max 2"), "{err}");

    assert!(three_pages.render(&Options::new().with_max_pages(3)).is_ok());
}

#[test]
fn max_loop_iterations_blocks_large_each_range_and_comprehension() {
    let big_range = Project::from_source("{#each range(500) as i}\n- {i}\n{/each}\n");
    let low_limit = Options::new().with_security(SecurityPolicy::permissive().with_max_loop_iterations(Some(50)));
    let err = err_text(&big_range, &low_limit);
    assert!(err.contains("iteration limit"), "{err}");

    // Huge range fails immediately before allocating
    let giant_range = Project::from_source("{len(range(1000000000))}\n");
    let err = err_text(&giant_range, &Options::safe());
    assert!(err.contains("iteration limit"), "{err}");

    // List comprehension over large input list also trips __pp_iter limit
    let comp = Project::from_source("{len([x * 2 for x in range(200)])}\n");
    let err = err_text(&comp, &low_limit);
    assert!(err.contains("iteration limit"), "{err}");

    // Within limit succeeds
    let small = Project::from_source("{#each range(10) as i}\n- {i}\n{/each}\n");
    assert!(small.render(&low_limit).is_ok());
}

#[test]
fn total_iteration_budget_covers_nested_loops_components_and_repetition() {
    // Each loop alone stays under the per-loop limit, but 1000 × 1000 × 1000 nested would run 10⁹ times.
    let opts = Options::new().with_security(
        SecurityPolicy::permissive().with_max_loop_iterations(Some(1000)).with_max_total_iterations(Some(100_000)),
    );
    let nested = Project::from_source(
        "{#each range(1000) as a}\n{#each range(1000) as b}\n{#each range(1000) as c}\n.\n{/each}\n{/each}\n{/each}\n",
    );
    let err = err_text(&nested, &opts);
    assert!(err.contains("budget"), "{err}");

    // Nested comprehensions
    let comp = Project::from_source("{len([[y for y in range(1000)] for x in range(1000)])}\n");
    assert!(err_text(&comp, &opts).contains("budget"));

    // A loop inside a component called from a loop counts against the caller's budget.
    let files = vec![
        (
            "+document.ppr".to_string(),
            b"---\nuse: inner\n---\n{#each range(1000) as a}\n<inner/>\n{/each}\n".to_vec(),
        ),
        ("inner.ppr".to_string(), b"{#each range(1000) as b}\n.\n{/each}\n".to_vec()),
    ];
    let via_comp = Project::from_files(files).unwrap();
    assert!(err_text(&via_comp, &opts).contains("budget"));

    // String / list repetition
    let rep = Project::from_source("{len(\"x\" * 1000000000)}\n");
    assert!(err_text(&rep, &Options::safe()).contains("repetition too large"));
    let rep_list = Project::from_source("{len([1] * 1000000000)}\n");
    assert!(err_text(&rep_list, &Options::safe()).contains("repetition too large"));

    // Normal nested usage stays fine
    let ok = Project::from_source("{#each range(20) as a}\n{#each range(20) as b}\n{a * b} \n{/each}\n{/each}\n{\"-\" * 20}\n");
    assert!(ok.render(&Options::safe()).is_ok());
}

#[test]
fn block_source_reads_prevents_std_read_of_prs_and_json_files() {
    let files = vec![
        ("+document.ppr".to_string(), "<typst>\n#std.read(\"/secret.json\")\n</typst>\n".as_bytes().to_vec()),
        ("secret.json".to_string(), br#"{"token":"top-secret"}"#.to_vec()),
    ];
    let project = Project::from_files(files).unwrap();

    // Permissive allows std.read inside the in-memory bundle
    assert!(project.render(&Options::default()).is_ok());

    // Custom policy: allow <typst> but block source/data reads
    let policy = SecurityPolicy::permissive()
        .with_typst(TypstPolicy::AllowAll)
        .with_block_source_reads(true);
    let err = err_text(&project, &Options::new().with_security(policy));
    assert!(err.to_lowercase().contains("access denied"), "{err}");

    // Also blocks reading `.ppr` files
    let read_prs = Project::from_source("<typst>\n#std.read(\"/+document.ppr\")\n</typst>\n");
    let err2 = err_text(&read_prs, &Options::new().with_security(policy));
    assert!(err2.to_lowercase().contains("access denied"), "{err2}");
}
