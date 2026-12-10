function escapeHtml(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

// Inline formatting on already-escaped text. Split out code spans and format only
// the parts outside them, so their content isn't reformatted (collision-proof).
function inline(text: string): string {
  let html = ''
  for (const part of text.split(/(`[^`]+`)/g)) html += inlinePart(part)
  return html
}

function inlinePart(part: string): string {
  const isCodeSpan = part.length >= 2 && part.startsWith('`') && part.endsWith('`')
  if (isCodeSpan) return `<code>${part.slice(1, -1)}</code>`
  return part
    .replace(/\[([^\]]+)\]\(([^)]+)\)/g, (m, label, url) =>
      /^(https?:\/\/|mailto:|\/|#)/.test(url) ? `<a href="${url}">${label}</a>` : m)
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/\*([^*]+)\*/g, '<em>$1</em>')
}

// Minimal, safe Markdown → HTML: fenced code blocks (```), headings (1-3),
// unordered lists, paragraphs + inline (bold/italic/code/links). Input is escaped
// first, so it can't inject HTML.
export function renderMarkdown(md: string): string {
  const lines = escapeHtml(md).split('\n')
  const out: string[] = []
  let inList = false
  let inCode = false
  let codeIndent = 0
  let codeBuffer: string[] = []
  const closeList = (): void => { if (inList) { out.push('</ul>'); inList = false } }
  const flushCode = (): void => {
    out.push(`<pre><code>${codeBuffer.join('\n')}</code></pre>`)
    codeBuffer = []
    inCode = false
  }

  for (const line of lines) {
    // The fence may come indented (e.g. inside a numbered list).
    const trimmed = line.trimStart()
    if (trimmed.startsWith('```')) {
      if (inCode) flushCode()
      else { closeList(); inCode = true; codeIndent = line.length - trimmed.length }
      continue
    }
    if (inCode) { codeBuffer.push(line.slice(codeIndent)); continue }

    const heading = line.match(/^(#{1,3})\s+(.*)$/)
    if (heading) {
      closeList()
      out.push(`<h${heading[1].length}>${inline(heading[2])}</h${heading[1].length}>`)
      continue
    }
    const item = line.match(/^[-*]\s+(.*)$/)
    if (item) {
      if (!inList) { out.push('<ul>'); inList = true }
      out.push(`<li>${inline(item[1])}</li>`)
      continue
    }
    closeList()
    if (line.trim() !== '') out.push(`<p>${inline(line)}</p>`)
  }
  if (inCode) flushCode() // unclosed fence (AI response still mid-stream)
  closeList()
  return out.join('\n')
}
