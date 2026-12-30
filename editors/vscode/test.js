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
    let version = 2
    const query = async (method, marked) => {
      const [before, after] = marked.split('§')
      const lines = before.split('\n')
      await c.sendNotification('textDocument/didChange', {
        textDocument: { ...textDocument, version: ++version },
        contentChanges: [{ text: before + after }],
      })
      return c.sendRequest('textDocument/' + method, {
        textDocument,
        position: { line: lines.length - 1, character: lines.at(-1).length },
      })
    }
    const labels = async (text) =>
      (await query('completion', text)).map((i) => i.label)
    assert.deepEqual(
      init.capabilities.signatureHelpProvider.triggerCharacters,
      ['(', ','],
    )
    const factory =
      'алг (цел) -> (лит) -> цел выбрать(лог флаг, (цел, цел) -> цел f)'
    const source = factory + ' | подпись\r\nнач\r\nкон\r\n'
    assert.ok((await labels(source + '§')).includes('выбрать'))
    const definition = await query('definition', source + 'выб§рать()')
    assert.equal(definition.range.start.character, factory.indexOf('выбрать'))
    const info = await query('signatureHelp', source + 'выбрать(да, §')
    assert.equal(info.signatures[0].label, factory)
    assert.equal(info.activeParameter, 1)
    assert.deepEqual(
      info.signatures[0].parameters.map((p) => p.label),
      ['лог флаг', '(цел, цел) -> цел f'],
    )
    assert.equal(
      await query('signatureHelp', factory.replace('лог', '§лог')),
      null,
    )
    const postfix = 'alg async apply(f: (int, int) -> int, x: int): int\n'
    const applied = await query('signatureHelp', postfix + 'apply(sum, §')
    assert.equal(applied.activeParameter, 1)
    assert.equal(applied.signatures[0].parameters[1].label, 'x: int')
    assert.equal(await query('signatureHelp', 'выбрать(да, §'), null)
    assert.ok(!(await labels('алг (цел число)\n§')).includes('число'))
    const core = await labels('| использовать сеть\n§')
    assert.ok(core.includes('abs') && core.includes('отобразить'))
    assert.ok(!core.includes('json_int'))
    const net = await labels('use net\n§')
    assert.ok(net.includes('json_int') && net.includes('json_цел'))
    const qualified = 'использовать сеть как веб\n'
    const members = await labels(qualified + 'веб.§')
    assert.ok(members.includes('json_int') && !members.includes('abs'))
    assert.ok((await labels(qualified + 'net.json_§')).includes('json_цел'))
    assert.deepEqual(await labels(qualified + 'объект.§'), [])
    assert.equal(await query('hover', qualified + 'чужой.json_ц§ел()'), null)
    assert.equal(
      await query('signatureHelp', qualified + 'чужой.json_цел(§'),
      null,
    )
    assert.match(
      (await query('hover', qualified + 'веб.json_ц§ел()')).contents.value,
      /^json_цел/,
    )
    assert.equal(
      (await query('signatureHelp', qualified + 'веб.json_цел("{}", §'))
        .activeParameter,
      1,
    )
    assert.deepEqual(await labels('веб.§'), [])
    const selected = await labels('использовать сеть: json_цел\n§')
    assert.ok(selected.includes('json_цел') && !selected.includes('json_int'))
    const hover = await query('hover', 'использовать сеть\njson_ц§ел()')
    assert.match(hover.contents.value, /json_цел\(.+\) → .+\n.+/)
    const help = (text) => query('signatureHelp', 'использовать сеть\n' + text)
    const nested = await help('json_цел("😀,(", json_text("{}", §')
    assert.equal(nested.activeParameter, 1)
    assert.match(nested.signatures[0].label, /^json_text/)
    const outer = await help('json_цел("😀,(", json_text("{}", "/x", ""), §')
    assert.equal(outer.activeParameter, 2)
    assert.equal(outer.signatures[0].parameters.length, 3)
    assert.equal((await help('map([1,2], §')).activeParameter, 1)
    assert.equal(await help('abs(1)§'), null)
    for (const text of [
      'abs("x§")',
      "abs('§')",
      'abs("""\nx§""")',
      'abs(// §',
      'abs(| §',
    ]) {
      assert.equal(await help(text), null)
      assert.deepEqual(await labels(text), [])
    }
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

test('KITE 16: collections, overloads and system library documentation', () => {
  const { builtins, libraries } = require('./dist/catalog.json')
  assert.deepEqual(builtins.первая, builtins.first)
  assert.ok(builtins.уникальные)
  assert.deepEqual(
    builtins.round.map((f) => f.params.length),
    [1, 2],
  )
  for (const lib of libraries) {
    for (const fn of lib.functions) assert.ok(fn.description, fn.names[0])
  }
})

test('catalog extracts text nodes and decodes entities only once', () => {
  const { plain } = require('./catalog')
  assert.equal(plain('<b title="a > b">цел</b>&nbsp;<i>число</i>'), 'цел число')
  assert.equal(plain('&amp;lt; &lt;цел&gt; <!-- note -->'), '&lt; <цел>')
  assert.equal(plain('до<script>ignored</script><style>ignored</style>после'), 'допосле')
})
