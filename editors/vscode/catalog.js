// Build-time only. Core builtins have names in Rust but signatures in KITE 16.
const fs = require('node:fs')
const { execFileSync } = require('node:child_process')

const { parseFragment } = require('parse5')

function plain(html) {
  const parts = []
  const stack = [parseFragment(html)]
  while (stack.length) {
    const node = stack.pop()
    if (node.nodeName === '#text') parts.push(node.value)
    if (node.childNodes && !['script', 'style'].includes(node.nodeName)) {
      for (let i = node.childNodes.length - 1; i >= 0; i--) {
        stack.push(node.childNodes[i])
      }
    }
  }
  return parts.join('').replaceAll('\u00a0', ' ').trim()
}

function builtinDocs(names, libraries) {
  const html = fs.readFileSync('../../arch/kite/KITE-0016-stdlib.html', 'utf8')
  const docs = new Map()
  const descriptions = new Map()
  for (const section of html.matchAll(
    /<section[^>]*id="(builtins|biblioteka)-[^"]+"[^>]*>([\s\S]*?)<\/section>/g,
  )) {
    for (const row of section[2].matchAll(/<tr\b[^>]*>(.*?)<\/tr>/gs)) {
      const cells = [...row[1].matchAll(/<td>(.*?)<\/td>/gs)].map((m) =>
        plain(m[1]),
      )
      if (!cells[1]?.startsWith('(')) continue
      const [labels, signature, description] = cells
      if (section[1] === 'biblioteka') {
        descriptions.set(labels.split(/\s/)[0], description)
        continue
      }
      const [args, result] = signature.split(/\s*→\s*/)
      const expanded = args.replace(
        /\(([^()[\]]+)\s*\[,([^\]]+)\]\)/g,
        '($1) / ($1,$2)',
      )
      const variants = [...expanded.matchAll(/\(([^)]*)\)/g)].map((m) => ({
        params: m[1]
          .replace(/[\[\]]/g, '')
          .split(',')
          .map((p) => p.trim())
          .filter(Boolean),
        result,
        description,
      }))
      for (const name of labels.match(/[\p{L}_][\p{L}\d_]*/gu) ?? []) {
        if (names.includes(name)) docs.set(name, variants)
      }
    }
  }
  for (const lib of libraries) {
    for (const fn of lib.functions) {
      fn.description ||= descriptions.get(fn.names[0])
      if (!fn.description) throw Error('Missing description: ' + fn.names[0])
    }
  }
  const missing = names.filter((name) => !docs.get(name)?.length)
  if (missing.length)
    throw Error('Missing KITE 16 signatures: ' + missing.join(', '))
  return Object.fromEntries(docs)
}

function catalog() {
  const { builtins, libraries } = JSON.parse(
    execFileSync(
      'cargo',
      [
        'run',
        '--quiet',
        '--locked',
        '-p',
        'shared',
        '--example',
        'editor_catalog',
      ],
      { encoding: 'utf8' },
    ),
  )
  return { builtins: builtinDocs(builtins, libraries), libraries }
}
module.exports = { catalog, plain }
