const {
  createConnection,
  TextDocuments,
  TextDocumentSyncKind,
  CompletionItemKind,
  SymbolKind,
} = require('vscode-languageserver/node')
const { TextDocument } = require('vscode-languageserver-textdocument')
const stdlib = require('./stdlib')
const words = require('./dist/words.json')
const connection = createConnection(process.stdin, process.stdout)
const docs = new TextDocuments(TextDocument)
const index = new Map()
const keywords = Object.keys(words).map((label) => ({
  label,
  kind: CompletionItemKind.Keyword,
}))
connection.onInitialize(() => ({
  capabilities: {
    textDocumentSync: TextDocumentSyncKind.Full,
    completionProvider: {},
    signatureHelpProvider: {
      triggerCharacters: ['(', ','],
      retriggerCharacters: [')'],
    },
    documentSymbolProvider: true,
    definitionProvider: true,
    hoverProvider: true,
  },
}))

function analyze(doc) {
  const text = doc.getText()
  const range = (i, n) => ({
    start: doc.positionAt(i),
    end: doc.positionAt(i + n),
  })
  const diagnostics = [],
    symbols = [],
    stack = [],
    identifiers = [],
    events = [],
    ignored = []
  const error = (i, message) =>
    diagnostics.push({
      range: range(i, 1),
      severity: 1,
      source: 'kumir3',
      message,
    })
  const pairs = { '(': ')', '[': ']', '{': '}' }
  // JS indices and LSP positions both count UTF-16 units.
  const tokens =
    /"""[\s\S]*?(?:"""|$)|"(?:\\[^\r\n]|[^"\\\r\n])*"?|'(?:\\[^\r\n]|[^'\\\r\n])*'?|(?:\|(?!>)|\/\/)[^\r\n]*|[\p{L}_][\p{L}\d_]*|[,()[\]{}]/gu
  let declaration = false
  for (const { 0: t, index: i } of text.matchAll(tokens)) {
    if (t.startsWith('|') || t.startsWith('//')) {
      ignored.push([i, i + t.length])
      continue
    }
    if (t.startsWith('"') || t.startsWith("'")) {
      const quote = t.startsWith('"""') ? '"""' : t[0]
      const unclosed =
        t.length < quote.length * 2 ||
        !t.endsWith(quote) ||
        t.slice(0, -1).match(/\\+$/)?.[0].length % 2 === 1
      ignored.push([i, i + t.length - (unclosed ? 0 : 1)])
      if (unclosed) error(i, 'Незакрытая строка')
      continue
    }
    if ('()[]{},'.includes(t)) {
      const prev = identifiers.at(-1)
      const name =
        t === '(' && prev && !text.slice(prev.i + prev.name.length, i).trim()
          ? prev.name
          : undefined
      events.push({ i, t, name })
      if (t === ',') continue
    }
    if (Object.hasOwn(pairs, t)) stack.push({ i, close: pairs[t] })
    else if (')]}'.includes(t)) {
      if (stack.at(-1)?.close === t) stack.pop()
      else error(i, 'Лишняя скобка ' + t)
    } else {
      identifiers.push({ name: t, i })
      if (words[t] === 'Alg') {
        declaration = true
        continue
      }
      if (declaration && words[t]?.endsWith?.('Type')) continue
      if (declaration && !Object.hasOwn(words, t)) {
        const selectionRange = range(i, t.length)
        const signature = text
          .slice(
            text.lastIndexOf('\n', i) + 1,
            text.indexOf('\n', i) < 0 ? text.length : text.indexOf('\n', i),
          )
          .trim()
        symbols.push({
          name: t,
          detail: signature,
          kind: SymbolKind.Function,
          range: selectionRange,
          selectionRange,
        })
      }
    }
    declaration = false
  }
  for (const { i, close } of stack) error(i, 'Ожидается ' + close)
  index.set(doc.uri, {
    symbols,
    identifiers,
    events,
    ignored,
    functions: stdlib.visible(text, identifiers, words),
  })
  connection.sendDiagnostics({
    uri: doc.uri,
    version: doc.version,
    diagnostics,
  })
}
docs.onDidChangeContent(({ document }) => analyze(document))
docs.onDidClose(({ document }) => {
  index.delete(document.uri)
  connection.sendDiagnostics({ uri: document.uri, diagnostics: [] })
})
const symbols = (p) => index.get(p.textDocument.uri)?.symbols ?? []
function tokenAt(p) {
  const uri = p.textDocument.uri
  const offset = docs.get(uri)?.offsetAt(p.position)
  const token = index
    .get(uri)
    ?.identifiers.find(
      ({ name, i }) => i <= offset && offset <= i + name.length,
    )
  return token
}
function lookup(p) {
  const token = tokenAt(p)
  return symbols(p).find((s) => s.name === token?.name)
}
connection.onDocumentSymbol(symbols)
function context(p) {
  const uri = p.textDocument.uri
  const state = index.get(uri)
  const offset = docs.get(uri)?.offsetAt(p.position)
  if (
    !state ||
    state.ignored.some(([start, end]) => start < offset && offset <= end)
  )
    return null
  return { state, offset }
}
connection.onSignatureHelp((p) => {
  const ctx = context(p)
  return ctx ? stdlib.help(ctx.state, ctx.offset) : null
})
connection.onCompletion((p) => {
  const ctx = context(p)
  if (!ctx) return []
  const local = symbols(p).map((s) => ({
    label: s.name,
    detail: s.detail,
    kind: CompletionItemKind.Function,
  }))
  const items = [
    ...keywords,
    ...stdlib.completions(ctx.state.functions),
    ...local,
  ]
  return Array.from(new Map(items.map((item) => [item.label, item])).values())
})
connection.onDefinition((p) => {
  const sym = lookup(p)
  return sym ? { uri: p.textDocument.uri, range: sym.selectionRange } : null
})
connection.onHover((p) => {
  const sym = lookup(p)
  const name = tokenAt(p)?.name
  const variants = context(p)?.state.functions.get(name)
  const value =
    sym?.detail ??
    variants
      ?.map((fn) => stdlib.signature(name, fn) + '\n' + fn.description)
      .join('\n')
  return value ? { contents: { kind: 'plaintext', value } } : null
})
docs.listen(connection)
connection.listen()
