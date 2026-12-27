const fs = require('node:fs')
const { buildSync } = require('esbuild')
const words = Object.fromEntries(
  fs
    .readFileSync('../../shared/tests/golden/keywords.snapshot', 'utf8')
    .trim()
    .split(/\r?\n/)
    .map((line) => line.split('\t')),
)
for (const base of ['цел', 'нат', 'вещ']) {
  for (const size of base === 'вещ' ? [32, 64, 128] : [8, 16, 32, 64, 128])
    words[base + '_' + size] = 'SizedType'
}
fs.mkdirSync('dist', { recursive: true })
const write = (name, data) =>
  fs.writeFileSync('dist/' + name, JSON.stringify(data, null, 2))
write('words.json', words)
write('catalog.json', require('./catalog').catalog())
function group(name, kind) {
  const names = Object.keys(words).filter((w) => kind.test(words[w]))
  return { name: name + '.kumir', match: '\\b(?:' + names.join('|') + ')\\b' }
}
const escape = { name: 'constant.character.escape.kumir', match: '\\\\.' }
write('kumir.tmLanguage.json', {
  scopeName: 'source.kumir',
  patterns: [
    { name: 'comment.line.kumir', match: '(?:\\|(?!>)|//).*' },
    {
      name: 'string.quoted.triple.kumir',
      begin: '"""',
      end: '"""',
      patterns: [escape],
    },
    ...['"', "'"].map((q) => ({
      name: 'string.quoted.kumir',
      begin: q,
      end: q + '|$',
      patterns: [escape],
    })),
    group('storage.type', /Type$/),
    group('constant.language', /^(True|False|None)$/),
    group('keyword.control', /.*/),
    {
      name: 'constant.numeric.kumir',
      match:
        '\\b(?:0[xX][\\da-fA-F_]+|0[bB][01_]+|\\d[\\d_]*(?:\\.\\d+)?(?:[eE][-+]?\\d+)?)\\b',
    },
    {
      name: 'entity.name.function.kumir',
      match: '[\\p{L}_][\\p{L}\\d_]*(?=\\s*\\()',
    },
    { name: 'keyword.operator.kumir', match: '\\|>|:=|=>|[+*/=<>%-]' },
  ],
})
buildSync({
  entryPoints: ['client.js', 'server.js'],
  platform: 'node',
  target: 'node18',
  external: ['vscode'],
  bundle: true,
  outdir: 'dist',
  legalComments: 'external',
})

const notices = [
  'vscode-languageclient',
  'vscode-languageserver',
  'vscode-languageserver-textdocument',
  'vscode-jsonrpc',
  'vscode-languageserver-protocol',
  'vscode-languageserver-types',
  'minimatch',
  'brace-expansion',
  'balanced-match',
  'semver',
].map((name) => {
  const dir = 'node_modules/' + name
  const license = fs.readdirSync(dir).find((s) => /^license(\..*)?$/i.test(s))
  return name + '\n' + fs.readFileSync(dir + '/' + license, 'utf8')
})
fs.writeFileSync('dist/ThirdPartyNotices.txt', notices.join('\n\n'))
