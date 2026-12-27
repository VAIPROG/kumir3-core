const vscode = require('vscode')
const assert = require('node:assert/strict')

exports.run = async () => {
  const doc = await vscode.workspace.openTextDocument({
    language: 'kumir',
    content: 'использовать сеть как веб\nалг главный\nнач\nвывод веб.json_цел("{}", "/x", 0)\nкон',
  })
  await vscode.window.showTextDocument(doc)
  for (let i = 0; i < 50; i++) {
    const symbols = await vscode.commands.executeCommand(
      'vscode.executeDocumentSymbolProvider',
      doc.uri,
    )
    if (symbols?.length) {
      assert.equal(symbols[0].name, 'главный')
      const help = await vscode.commands.executeCommand(
        'vscode.executeSignatureHelpProvider',
        doc.uri,
        doc.positionAt(doc.getText().indexOf('0)')),
        ',',
      )
      assert.equal(help.activeParameter, 2)
      assert.match(help.signatures[0].label, /^json_цел/)
      console.log('KUMIR_HOST_OK')
      return
    }
    await new Promise((resolve) => setTimeout(resolve, 200))
  }
  assert.fail('Kumir LSP did not return symbols')
}
