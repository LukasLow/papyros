# papyros for VS Code

Syntax highlighting, Language Server (LSP), formatting, and file icons for [papyros](https://github.com/LukasLow/papyros).

## Features

- **Syntax highlighting (`.ppr`)**: YAML frontmatter, Markdown, `<comp>` and custom components, Python-style `{expressions | filter}`, `{#if}` / `{#each}` / `{@let}`, `<style>` CSS, math, citations, and references.
- **Language Server (`papyros lsp`)**:
  - **Live diagnostics** as you type (frontmatter, CSS, unknown components, props, expressions).
  - **Autocomplete** for frontmatter props (including nested object fields), `std/` modules, local project files, component tags & attributes, CSS classes, prop types, and filters.
  - **Hover** docs for components, props, `std/` imports, and filters.
  - **Go to Definition** for local components, `use:` imports, and frontmatter props.
  - **Document formatting** via `papyros::fmt`.
- **`<typst>` blocks** receive syntax highlighting when a Typst extension (such as Tinymist) is installed.
- **File icons**: Command Palette -> *Preferences: File Icon Theme* -> **papyros**.

## Settings

- `papyros.enableLsp` (default `true`): enable or disable the language server.
- `papyros.serverPath` (default `"papyros"`): path to the `papyros` binary.

## Build & Install

```sh
cd editors/vscode
npm ci                      # installs vscode-languageclient (official LSP client)
npx @vscode/vsce package
code --install-extension papyros-0.0.3.vsix
```

The extension uses Microsoft's `vscode-languageclient`; the server debounces typing
(200 ms) so bursts of edits compile once with the latest text.
