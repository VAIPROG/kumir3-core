const {
  createConnection,
  TextDocuments,
  TextDocumentSyncKind,
  CompletionItemKind,
  SymbolKind,
} = require('vscode-languageserver/node')
const { TextDocument } = require('vscode-languageserver-textdocument')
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
    identifiers = []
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
    /"""[\s\S]*?(?:"""|$)|"(?:\\[^\r\n]|[^"\\\r\n])*"?|'(?:\\[^\r\n]|[^'\\\r\n])*'?|(?:\|(?!>)|\/\/)[^\r\n]*|[\p{L}_][\p{L}\d_]*|[()[\]{}]/gu
  let declaration = false
  for (const { 0: t, index: i } of text.matchAll(tokens)) {
    if (t.startsWith('|') || t.startsWith('//')) continue
    if (t.startsWith('"') || t.startsWith("'")) {
      const quote = t.startsWith('"""') ? '"""' : t[0]
      if (
        t.length < quote.length * 2 ||
        !t.endsWith(quote) ||
        t.slice(0, -1).match(/\\+$/)?.[0].length % 2 === 1
      )
        error(i, 'Незакрытая строка')
      continue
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
  index.set(doc.uri, { symbols, identifiers })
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
function lookup(p) {
  const uri = p.textDocument.uri
  const offset = docs.get(uri)?.offsetAt(p.position)
  const token = index
    .get(uri)
    ?.identifiers.find(
      ({ name, i }) => i <= offset && offset <= i + name.length,
    )
  return symbols(p).find((s) => s.name === token?.name)
}
connection.onDocumentSymbol(symbols)
connection.onCompletion((p) =>
  keywords.concat(
    symbols(p).map((s) => ({
      label: s.name,
      detail: s.detail,
      kind: CompletionItemKind.Function,
    })),
  ),
)
connection.onDefinition((p) => {
  const sym = lookup(p)
  return sym ? { uri: p.textDocument.uri, range: sym.selectionRange } : null
})
connection.onHover((p) => {
  const sym = lookup(p)
  return sym ? { contents: { kind: 'plaintext', value: sym.detail } } : null
})
docs.listen(connection)
connection.listen()
