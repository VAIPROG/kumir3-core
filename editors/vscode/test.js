const { test } = require('node:test')
const assert = require('node:assert/strict')
const fs = require('node:fs')
const rpc = require('vscode-jsonrpc/node')
const { spawn } = require('node:child_process')

test(
  'stdio: UTF-16, changes, symbols, hover and navigation',
  { timeout: 10000 },
  async (t) => {
    const child = spawn(process.execPath, ['dist/server.js', '--stdio'], {
      stdio: ['pipe', 'pipe', 'inherit'],
    })
    const c = rpc.createMessageConnection(
      new rpc.StreamMessageReader(child.stdout),
      new rpc.StreamMessageWriter(child.stdin),
    )
    t.after(() => {
      c.dispose()
      child.kill()
    })
    c.listen()
    const init = await c.sendRequest('initialize', {
      processId: null,
      rootUri: null,
      capabilities: {},
    })
    assert.equal(init.capabilities.textDocumentSync, 1)
    await c.sendNotification('initialized', {})
    const textDocument = { uri: 'file:///order.kum' }
    const text = 'алг цел цена(цел x)\r\nнач\r\nвывод цена(2) | ]\r\nкон'
    const next = () =>
      new Promise((resolve) =>
        c.onNotification('textDocument/publishDiagnostics', resolve),
      )
    let response = next()
    await c.sendNotification('textDocument/didOpen', {
      textDocument: { ...textDocument, languageId: 'kumir', version: 1, text },
    })
    assert.deepEqual((await response).diagnostics, [])
    const ask = (method) =>
      c.sendRequest('textDocument/' + method, {
        textDocument,
        position: { line: 2, character: 7 },
      })
    assert.equal((await ask('documentSymbol'))[0].name, 'цена')
    assert.equal((await ask('definition')).range.start.character, 8)
    assert.match((await ask('hover')).contents.value, /цена/)
    assert.ok((await ask('completion')).some((v) => v.label === 'вывод'))
    response = next()
    await c.sendNotification('textDocument/didChange', {
      textDocument: { ...textDocument, version: 2 },
      contentChanges: [{ text: '"😀" ]' }],
    })
    assert.equal((await response).diagnostics[0].range.start.character, 5)
    response = next()
    await c.sendNotification('textDocument/didClose', { textDocument })
    assert.deepEqual((await response).diagnostics, [])
    await c.sendRequest('shutdown')
    await c.sendNotification('exit')
  },
)

test('TextMate: Cyrillic, strings, comments, pipeline', async () => {
  const onig = require('vscode-oniguruma')
  const tm = require('vscode-textmate')
  await onig.loadWASM(
    fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm')),
  )
  const registry = new tm.Registry({
    onigLib: Promise.resolve(onig),
    loadGrammar: async () => require('./dist/kumir.tmLanguage.json'),
  })
  const grammar = await registry.loadGrammar('source.kumir')
  const line = 'вывод "да" |> имя(1) | нет'
  const tokens = grammar.tokenizeLine(line, tm.INITIAL).tokens
  for (const [word, scope] of [
    ['вывод', 'keyword.control'],
    ['да', 'string.quoted'],
    ['|>', 'keyword.operator'],
    ['нет', 'comment.line'],
  ]) {
    assert.ok(
      tokens
        .find((v) => v.endIndex > line.indexOf(word))
        .scopes.includes(scope + '.kumir'),
    )
  }
  registry.dispose()
})
