"use strict";

const vscode = require("vscode");
const { spawn } = require("child_process");

const LANGUAGE_ID = "papyros";
const TRIGGER_CHARS = ["<", ".", ":", "{", "|", "\"", "/", " "];

class PapyrosLspClient {
  constructor(output, diagnostics) {
    this.output = output;
    this.diagnostics = diagnostics;
    this.proc = null;
    this.nextId = 1;
    this.pending = new Map();
    this.buffer = Buffer.alloc(0);
    this.ready = false;
  }

  async start() {
    const cfg = vscode.workspace.getConfiguration("papyros");
    if (!cfg.get("enableLsp", true)) {
      return;
    }
    const bin = cfg.get("serverPath", "papyros");
    this.stop();

    try {
      this.proc = spawn(bin, ["lsp"], { stdio: ["pipe", "pipe", "pipe"] });
    } catch (err) {
      this.output.appendLine(`Failed to spawn ${bin} lsp: ${err.message}`);
      return;
    }

    this.proc.on("error", (err) => {
      this.output.appendLine(`papyros lsp error (${bin}): ${err.message}`);
      this.ready = false;
      this.rejectAll(err);
    });

    this.proc.on("exit", (code) => {
      this.output.appendLine(`papyros lsp exited with code ${code}`);
      this.ready = false;
      this.rejectAll(new Error(`papyros lsp exited (${code})`));
    });

    this.proc.stderr.on("data", (chunk) => {
      this.output.append(chunk.toString("utf8"));
    });

    this.proc.stdout.on("data", (chunk) => {
      this.buffer = Buffer.concat([this.buffer, chunk]);
      this.drainBuffer();
    });

    try {
      await this.request("initialize", {
        processId: process.pid,
        rootUri: vscode.workspace.workspaceFolders?.[0]?.uri.toString() ?? null,
        capabilities: {},
      });
      this.notify("initialized", {});
      this.ready = true;

      for (const doc of vscode.workspace.textDocuments) {
        if (doc.languageId === LANGUAGE_ID) {
          this.didOpen(doc);
        }
      }
    } catch (err) {
      this.output.appendLine(`papyros lsp initialize failed: ${err.message}`);
      this.stop();
    }
  }

  stop() {
    this.ready = false;
    this.rejectAll(new Error("LSP client stopped"));
    if (this.proc) {
      try {
        this.notify("exit", {});
        this.proc.kill();
      } catch (_) {
        // ignore shutdown errors
      }
      this.proc = null;
    }
    this.buffer = Buffer.alloc(0);
  }

  rejectAll(err) {
    for (const { reject } of this.pending.values()) {
      reject(err);
    }
    this.pending.clear();
  }

  sendRaw(payload) {
    if (!this.proc || !this.proc.stdin.writable) {
      return false;
    }
    const body = Buffer.from(JSON.stringify(payload), "utf8");
    const header = Buffer.from(`Content-Length: ${body.length}\r\n\r\n`, "ascii");
    this.proc.stdin.write(Buffer.concat([header, body]));
    return true;
  }

  notify(method, params) {
    this.sendRaw({ jsonrpc: "2.0", method, params });
  }

  request(method, params) {
    return new Promise((resolve, reject) => {
      const id = this.nextId++;
      if (!this.sendRaw({ jsonrpc: "2.0", id, method, params })) {
        reject(new Error("papyros lsp is not running"));
        return;
      }
      this.pending.set(id, { resolve, reject });
    });
  }

  drainBuffer() {
    while (true) {
      const headerEnd = this.buffer.indexOf("\r\n\r\n");
      if (headerEnd === -1) return;
      const headerText = this.buffer.slice(0, headerEnd).toString("ascii");
      const match = /content-length:\s*(\d+)/i.exec(headerText);
      if (!match) {
        this.buffer = this.buffer.slice(headerEnd + 4);
        continue;
      }
      const len = Number(match[1]);
      const total = headerEnd + 4 + len;
      if (this.buffer.length < total) return;

      const body = this.buffer.slice(headerEnd + 4, total).toString("utf8");
      this.buffer = this.buffer.slice(total);

      try {
        this.handleMessage(JSON.parse(body));
      } catch (err) {
        this.output.appendLine(`Invalid JSON-RPC payload: ${err.message}`);
      }
    }
  }

  handleMessage(msg) {
    if (msg.id !== undefined && this.pending.has(msg.id)) {
      const { resolve, reject } = this.pending.get(msg.id);
      this.pending.delete(msg.id);
      if (msg.error) {
        reject(new Error(msg.error.message || "LSP error"));
      } else {
        resolve(msg.result);
      }
      return;
    }

    if (msg.method === "textDocument/publishDiagnostics" && msg.params) {
      const uri = vscode.Uri.parse(msg.params.uri);
      const list = (msg.params.diagnostics || []).map((d) => {
        const range = toVsRange(d.range);
        const sev =
          d.severity === 2
            ? vscode.DiagnosticSeverity.Warning
            : vscode.DiagnosticSeverity.Error;
        const diag = new vscode.Diagnostic(range, d.message, sev);
        diag.source = d.source || "papyros";
        return diag;
      });
      this.diagnostics.set(uri, list);
    }
  }

  didOpen(doc) {
    if (!this.ready) return;
    this.notify("textDocument/didOpen", {
      textDocument: {
        uri: doc.uri.toString(),
        languageId: LANGUAGE_ID,
        version: doc.version,
        text: doc.getText(),
      },
    });
  }

  didChange(doc) {
    if (!this.ready) return;
    this.notify("textDocument/didChange", {
      textDocument: { uri: doc.uri.toString(), version: doc.version },
      contentChanges: [{ text: doc.getText() }],
    });
  }

  didSave(doc) {
    if (!this.ready) return;
    this.notify("textDocument/didSave", {
      textDocument: { uri: doc.uri.toString() },
      text: doc.getText(),
    });
  }

  didClose(doc) {
    if (!this.ready) return;
    this.notify("textDocument/didClose", {
      textDocument: { uri: doc.uri.toString() },
    });
    this.diagnostics.delete(doc.uri);
  }
}

function toVsRange(r) {
  return new vscode.Range(
    new vscode.Position(r.start.line, r.start.character),
    new vscode.Position(r.end.line, r.end.character)
  );
}

function toCompletionKind(kind) {
  const map = {
    3: vscode.CompletionItemKind.Function,
    5: vscode.CompletionItemKind.Field,
    6: vscode.CompletionItemKind.Variable,
    7: vscode.CompletionItemKind.Class,
    9: vscode.CompletionItemKind.Module,
    14: vscode.CompletionItemKind.Keyword,
    17: vscode.CompletionItemKind.File,
    18: vscode.CompletionItemKind.Reference,
    25: vscode.CompletionItemKind.TypeParameter,
  };
  return map[kind] ?? vscode.CompletionItemKind.Text;
}

let client = null;

function activate(context) {
  const output = vscode.window.createOutputChannel("papyros");
  const diagnostics = vscode.languages.createDiagnosticCollection("papyros");
  client = new PapyrosLspClient(output, diagnostics);

  context.subscriptions.push(output, diagnostics);

  const selector = { language: LANGUAGE_ID };

  context.subscriptions.push(
    vscode.workspace.onDidOpenTextDocument((doc) => {
      if (doc.languageId === LANGUAGE_ID) client.didOpen(doc);
    }),
    vscode.workspace.onDidChangeTextDocument((ev) => {
      if (ev.document.languageId === LANGUAGE_ID) client.didChange(ev.document);
    }),
    vscode.workspace.onDidSaveTextDocument((doc) => {
      if (doc.languageId === LANGUAGE_ID) client.didSave(doc);
    }),
    vscode.workspace.onDidCloseTextDocument((doc) => {
      if (doc.languageId === LANGUAGE_ID) client.didClose(doc);
    }),
    vscode.languages.registerCompletionItemProvider(
      selector,
      {
        async provideCompletionItems(doc, pos) {
          if (!client.ready) return [];
          try {
            const items = await client.request("textDocument/completion", {
              textDocument: { uri: doc.uri.toString() },
              position: { line: pos.line, character: pos.character },
            });
            return (items || []).map((item) => {
              const ci = new vscode.CompletionItem(item.label, toCompletionKind(item.kind));
              if (item.detail) ci.detail = item.detail;
              if (item.documentation?.value) {
                ci.documentation = new vscode.MarkdownString(item.documentation.value);
              }
              if (item.insertText) ci.insertText = item.insertText;
              return ci;
            });
          } catch (_) {
            return [];
          }
        },
      },
      ...TRIGGER_CHARS
    ),
    vscode.languages.registerHoverProvider(selector, {
      async provideHover(doc, pos) {
        if (!client.ready) return null;
        try {
          const res = await client.request("textDocument/hover", {
            textDocument: { uri: doc.uri.toString() },
            position: { line: pos.line, character: pos.character },
          });
          if (!res?.contents?.value) return null;
          return new vscode.Hover(new vscode.MarkdownString(res.contents.value));
        } catch (_) {
          return null;
        }
      },
    }),
    vscode.languages.registerDefinitionProvider(selector, {
      async provideDefinition(doc, pos) {
        if (!client.ready) return null;
        try {
          const res = await client.request("textDocument/definition", {
            textDocument: { uri: doc.uri.toString() },
            position: { line: pos.line, character: pos.character },
          });
          if (!res?.uri || !res?.range) return null;
          return new vscode.Location(vscode.Uri.parse(res.uri), toVsRange(res.range));
        } catch (_) {
          return null;
        }
      },
    }),
    vscode.languages.registerDocumentFormattingEditProvider(selector, {
      async provideDocumentFormattingEdits(doc) {
        if (!client.ready) return [];
        try {
          const edits = await client.request("textDocument/formatting", {
            textDocument: { uri: doc.uri.toString() },
          });
          return (edits || []).map((e) => vscode.TextEdit.replace(toVsRange(e.range), e.newText));
        } catch (_) {
          return [];
        }
      },
    }),
    vscode.commands.registerCommand("papyros.restartServer", async () => {
      await client.start();
      vscode.window.showInformationMessage("papyros language server restarted.");
    })
  );

  client.start();
}

function deactivate() {
  if (client) {
    client.stop();
    client = null;
  }
}

module.exports = { activate, deactivate };
