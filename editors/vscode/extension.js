"use strict";

// papyros VS Code extension: starts `papyros lsp` via the official
// `vscode-languageclient` (full LSP protocol support: diagnostics, completion,
// hover, go-to-definition, formatting, request cancellation, restarts).

const vscode = require("vscode");
const { LanguageClient, TransportKind } = require("vscode-languageclient/node");

let client = null;
let output = null;

function serverOptions() {
  const cfg = vscode.workspace.getConfiguration("papyros");
  const command = cfg.get("serverPath", "papyros");
  return {
    run: { command, args: ["lsp"], transport: TransportKind.stdio },
    debug: { command, args: ["lsp"], transport: TransportKind.stdio },
  };
}

async function startClient() {
  const cfg = vscode.workspace.getConfiguration("papyros");
  if (!cfg.get("enableLsp", true)) {
    return;
  }
  client = new LanguageClient("papyros", "papyros", serverOptions(), {
    documentSelector: [{ language: "papyros" }],
    outputChannel: output,
    synchronize: {
      fileEvents: vscode.workspace.createFileSystemWatcher("**/*.{ppr,css,json}"),
    },
  });
  try {
    await client.start();
  } catch (err) {
    output.appendLine(`papyros lsp could not be started (${cfg.get("serverPath", "papyros")}): ${err.message}`);
    vscode.window.showWarningMessage(
      "papyros: language server not available. Install the `papyros` CLI or set `papyros.serverPath`.",
    );
    client = null;
  }
}

async function stopClient() {
  if (client) {
    const c = client;
    client = null;
    try {
      await c.stop();
    } catch (_) {
      // already stopped
    }
  }
}

async function activate(context) {
  output = vscode.window.createOutputChannel("papyros");
  context.subscriptions.push(output);
  context.subscriptions.push(
    vscode.commands.registerCommand("papyros.restartServer", async () => {
      await stopClient();
      await startClient();
    }),
    vscode.workspace.onDidChangeConfiguration(async (e) => {
      if (e.affectsConfiguration("papyros.enableLsp") || e.affectsConfiguration("papyros.serverPath")) {
        await stopClient();
        await startClient();
      }
    }),
  );
  await startClient();
}

function deactivate() {
  return stopClient();
}

module.exports = { activate, deactivate };
