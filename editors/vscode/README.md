# papyros für VS Code

Syntaxhervorhebung und Datei-Icons für [papyros](https://github.com/LukasLow/papyros).

- **`.prs`-Dateien:** Kopf (YAML), Markdown, `<cmp>` und Komponenten, `{Ausdrücke | filter}`, `{#if}`/`{#each}`, `<style>` (CSS), Formeln, Zitate und Verweise.
- **`<typst>`-Blöcke** werden farbig, wenn zusätzlich eine Typst-Erweiterung installiert ist, zum Beispiel Tinymist.
- **Icons:** Befehlspalette → „Einstellungen: Dateisymboldesign“ → **papyros**.

## Bauen und installieren

```sh
cd editors/vscode
npx @vscode/vsce package --skip-license
code --install-extension papyros-0.1.0.vsix
```
