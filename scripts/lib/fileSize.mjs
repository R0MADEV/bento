// A large file is not noticed on its own: it grows a little with each change
// and nobody sees it. This measures it and only lets through what was already
// there (and only if it does not grow), so existing debt does not block
// while it is paid off.

const COMMENT = /^\s*(\/\/|\/\*|\*|#\s|--)/

// The lines that count: no blanks, no comments, and in Rust without the
// inline tests module, which lives in the same file by convention.
export function implementationLines(path, source) {
  const lines = source.split('\n')
  const end = path.endsWith('.rs')
    ? lines.findIndex(l => l.trim().startsWith('#[cfg(test)]'))
    : -1
  return lines
    .slice(0, end === -1 ? lines.length : end)
    .filter(l => l.trim() !== '' && !COMMENT.test(l))
    .length
}

// `baseline` maps path -> tolerated size. Returns only what needs
// fixing: new files over budget, or known ones that grow.
export function overBudget(files, baseline, budget) {
  return files.flatMap(({ path, lines }) => {
    const allowed = baseline[path] ?? 0
    if (lines <= budget && !allowed) return []
    if (allowed && lines <= allowed) return []
    return [{ path, lines, allowed, reason: allowed ? 'ha crecido' : 'nuevo' }]
  })
}
