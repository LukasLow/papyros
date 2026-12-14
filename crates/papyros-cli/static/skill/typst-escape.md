# The `<typst>` escape hatch

Papyros compiles to Typst internally. `<typst>…</typst>` inserts raw Typst markup and code at that position:

```html
<typst>
#set std.math.equation(numbering: "(1)")
</typst>
```

## When to use it

- Use it for one-off Typst features without a Papyros equivalent: custom figures or drawings, global `#set`/`#show` rules.
- Prefix Typst functions with `std.` (`std.block`, `std.place`, `std.figure`). Papyros defines its own names, and the prefix avoids collisions.
- Expressions, props and `{@let}` values are **not** interpolated inside `<typst>`. Compute values in Papyros and pass them through components or attributes instead.

## When not to use it

- Not for layout that CSS or the built-in tags can express (`<comp>`, tables, `<img>`, `<svg>`, `<Header>`, …).
- Not in templates from untrusted sources. In sandbox mode (`--safe`, `SecurityPolicy::sandbox()`) `<typst>` is rejected in user files, and math blocks cannot execute `#code`. `SecurityPolicy::strict()` also blocks it inside `std/`.
- Not as a stable API: the Typst output may change between Papyros versions. `papyros build --emit-typst` shows the generated source for debugging.
