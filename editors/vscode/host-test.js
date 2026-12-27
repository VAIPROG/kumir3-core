const vscode = require('vscode')
const assert = require('node:assert/strict')

exports.run = async () => {
  const doc = await vscode.workspace.openTextDocument({
    language: 'kumir',
    content: 'алг главный\nнач\nвывод 1\nкон',
  })
  await vscode.window.showTextDocument(doc)
  for (let i = 0; i < 50; i++) {
    const symbols = await vscode.commands.executeCommand(
      'vscode.executeDocumentSymbolProvider',
      doc.uri,
    )
    if (symbols?.length) {
      assert.equal(symbols[0].name, 'главный')
      console.log('KUMIR_HOST_OK')
      return
    }
    await new Promise((resolve) => setTimeout(resolve, 200))
  }
  assert.fail('Kumir LSP did not return symbols')
}
