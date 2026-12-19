
const vscode = require("vscode");
const { execFile } = require("child_process");
const path = require("path");
let diagnostics;
function compiler() { return vscode.workspace.getConfiguration("laghu").get("compilerPath") || "laghu"; }
function runCheck(doc) {
  if (!doc || doc.languageId !== "laghu") return;
  execFile(compiler(), ["check", "--json", doc.fileName], { cwd: path.dirname(doc.fileName) }, (err, stdout) => {
    const items = [];
    try {
      const parsed = JSON.parse(stdout || "[]");
      const list = Array.isArray(parsed) ? parsed : (parsed.diagnostics || []);
      for (const d of list) {
        const line = Math.max(0, (d.line || 1) - 1), col = Math.max(0, (d.col || d.column || 1) - 1);
        const range = new vscode.Range(line, col, line, col + 1);
        const msg = d.fix ? `${d.message} Fix: ${d.fix}` : d.message;
        const diag = new vscode.Diagnostic(range, msg, vscode.DiagnosticSeverity.Error);
        diag.code = d.code; diag.source = "laghu";
        items.push(diag);
      }
    } catch (e) { /* compiler output not JSON; leave diagnostics empty */ }
    diagnostics.set(doc.uri, items);
  });
}
function activate(context) {
  diagnostics = vscode.languages.createDiagnosticCollection("laghu");
  context.subscriptions.push(diagnostics);
  vscode.workspace.textDocuments.forEach(runCheck);
  context.subscriptions.push(vscode.workspace.onDidOpenTextDocument(runCheck));
  context.subscriptions.push(vscode.workspace.onDidSaveTextDocument(runCheck));
  context.subscriptions.push(vscode.commands.registerCommand("laghu.check", () => runCheck(vscode.window.activeTextEditor && vscode.window.activeTextEditor.document)));
  context.subscriptions.push(vscode.commands.registerCommand("laghu.preview", () => {
    const ed = vscode.window.activeTextEditor;
    if (!ed) return;
    const file = ed.document.fileName;
    execFile(compiler(), ["preview", file], { cwd: path.dirname(file) }, (err, stdout, stderr) => {
      const panel = vscode.window.createWebviewPanel("laghuPreview", "Laghu Preview", vscode.ViewColumn.Beside, {});
      const text = (stdout || "") + (stderr || "");
      panel.webview.html = "<pre>" + text.replace(/&/g,"&amp;").replace(/</g,"&lt;") + "</pre>";
    });
  }));
  // Code actions: surface repair suggestion from diagnostic message.
  context.subscriptions.push(vscode.languages.registerCodeActionsProvider("laghu", {
    provideCodeActions(doc, range, ctx) {
      return ctx.diagnostics.filter(d => d.source === "laghu").map(d => {
        const a = new vscode.CodeAction("Laghu repair: " + d.message, vscode.CodeActionKind.QuickFix);
        a.diagnostics = [d]; return a;
      });
    }
  }));
}
function deactivate() {}
module.exports = { activate, deactivate };
