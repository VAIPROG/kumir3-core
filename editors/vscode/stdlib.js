const { builtins, libraries } = require('./dist/catalog.json')
const { CompletionItemKind } = require('vscode-languageserver/node')
const modules = new Map()
for (const lib of libraries) {
  for (const alias of lib.aliases) modules.set(alias, lib)
}

function visible(text, identifiers, words) {
  const namespaces = new Map()
  const functions = new Map(Object.entries(builtins))
  for (const { name, i } of identifiers) {
    if (!['Use', 'Import'].includes(words[name])) continue
    const line = text.slice(i + name.length).split(/\r?\n/, 1)[0]
    const match = line.match(
      /^\s+(?:"([^"]+)"|([\p{L}_\d]+))(?:\s*:\s*([\p{L}_\d]+(?:\s*,\s*[\p{L}_\d]+)*))?(?:\s+как\s+([\p{L}_][\p{L}_\d]*))?(?=\s*(?:$|\||\/\/))/u,
    )
    if (!match) continue
    const lib = modules.get((match[1] ?? match[2]).toLowerCase())
    if (!lib) continue
    const selected = match[3]?.split(',').map((s) => s.trim())
    const members = new Map()
    for (const alias of lib.aliases) namespaces.set(alias, members)
    if (match[4]) namespaces.set(match[4], members)
    for (const fn of lib.functions) {
      for (const label of fn.names) {
        if (!selected || selected.includes(label)) {
          functions.set(label, [fn])
          members.set(label, [fn])
        }
      }
    }
  }
  return { functions, namespaces }
}

function signature(name, fn) {
  return (
    name +
    '(' +
    fn.params.join(', ') +
    ')' +
    (fn.result ? ' → ' + fn.result : '')
  )
}

function completions(functions) {
  return Array.from(functions, ([label, variants]) => ({
    label,
    kind: CompletionItemKind.Function,
    detail: variants.map((fn) => signature(label, fn)).join('\n'),
    documentation: variants[0].description,
  }))
}

// Only structural tokens are recorded. A comma belongs to the innermost
// delimiter, including when that delimiter starts an array or grouping.
function help(state, offset) {
  const stack = []
  for (const { i, t, name, namespace } of state.events) {
    if (i >= offset) break
    if ('([{'.includes(t)) stack.push({ name, namespace, arg: 0 })
    else if (t === ',') {
      if (stack.length) stack.at(-1).arg++
    } else stack.pop()
  }
  const call = stack.at(-1)
  if (!call?.name) return null
  const variants = resolve(state, call)
  if (!variants) return null
  const activeSignature = variants.findIndex(
    (fn) => fn.params.length > call.arg,
  )
  const selected = activeSignature < 0 ? variants.length - 1 : activeSignature
  return {
    signatures: variants.map((fn) => ({
      label: signature(call.name, fn),
      documentation: fn.description,
      parameters: fn.params.map((label) => ({ label })),
    })),
    activeSignature: selected,
    activeParameter: Math.max(
      0,
      Math.min(call.arg, variants[selected].params.length - 1),
    ),
  }
}

function resolve(state, { name, namespace }) {
  if (namespace !== undefined) return state.namespaces.get(namespace)?.get(name)
  if (state.symbols.some((s) => s.name === name)) return undefined
  return state.functions.get(name)
}

module.exports = { resolve, visible, completions, signature, help }
