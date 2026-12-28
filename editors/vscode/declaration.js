// Read a single algorithm header using the same tokens as the document scan.
// A parenthesized result type precedes the name. Its commas are not parameters.
function declaration(line, tokens, words) {
  const parts = [...line.matchAll(tokens)]
  let depth = 0
  let name, start, open
  const params = []
  for (const { 0: t, index: i } of parts.slice(1)) {
    if (t.startsWith('|') || t.startsWith('//')) {
      line = line.slice(0, i)
      break
    }
    if (!name && !depth && /^[\p{L}_]/u.test(t)) {
      if (words[t] === 'Async' || words[t]?.endsWith?.('Type')) continue
      if (Object.hasOwn(words, t)) return
      name = { label: t, index: i }
      continue
    }
    if ('([{'.includes(t)) {
      if (!depth && name) {
        if (t !== '(' || open !== undefined) break
        open = i
        start = i + 1
      }
      depth++
      continue
    }
    if (depth === 1 && name && (t === ',' || t === ')')) {
      const param = line.slice(start, i).trim()
      if (param) params.push(param)
      start = i + 1
    }
    if (')]}'.includes(t)) {
      if (!depth) return
      depth--
      if (!depth && !name && t === ')' && !/^\s*->/.test(line.slice(i + 1)))
        return
    }
  }
  if (name) return { ...name, detail: line.trimEnd(), params, open }
}

module.exports = declaration
