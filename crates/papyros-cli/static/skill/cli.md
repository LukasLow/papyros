# CLI reference

```sh
papyros init                                   # list project templates
papyros init <template> [target]               # create a project (default target: <template>.papyros)
papyros build <project>                        # PDF to <project>/.out/
papyros build <project> -o out.pdf             # explicit file, `-o dir/` for batches, `-o -` for stdout
papyros build <project> --format svg           # one SVG per page
papyros build <project> --data rows.jsonl      # one document per record (.json array, .jsonl, `-` for stdin)
papyros build <project> --pdf-standard a-3b,ua-1
papyros build <project> --tagged | --no-tagged
papyros build <project> --attach raw.csv,notes.txt
papyros build <project> --emit-typst           # also write the generated Typst source
papyros build <project> --safe --strict        # sandbox + warnings fail (see `papyros skill security`)
papyros check <project> [--data …] [--strict]  # validate without writing files
papyros watch <project> [--port 4242]          # live preview in the browser
papyros fmt <path> [--check]                   # format .ppr files
papyros schema <project>                       # JSON Schema for the declared props
papyros pack <dir> / papyros unpack <file>     # .papyros archives
papyros std                                    # list std/ components and props
papyros skill [topic] [--install DIR]          # this guide; --install writes DIR/papyros/SKILL.md + topics
papyros lsp                                    # language server over stdio
```

- `<project>` can be a `name.papyros/` folder, a `.papyros`/`.zip` archive, or a single `.ppr` file.
- Exit codes:
  - `0` success
  - `1` errors (or warnings with `--strict`)
  - `124` timeout
- Colors follow `NO_COLOR` and switch off automatically when the output is not a terminal.
