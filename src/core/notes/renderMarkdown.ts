import { emojify } from './emojiShortcodes'

function escapeHtml(s: string): string {
  return s.replace(/&/g, '&amp;').replace(/</g, '&lt;').replace(/>/g, '&gt;')
}

// Code spans, links and bare URLs, found before any other formatting so
// nothing formats inside them. A link's label may itself be inline code, and a
// bare URL stops before the punctuation or the `>` that closes it.
const TOKEN = /(`[^`]+`)|\[((?:`[^`]+`|[^\]])+)\]\(([^)\s]+)\)|(https?:\/\/\S+?)(?=&gt;|&lt;|[.,;:!?)]*(?:\s|$))/g
const SAFE_URL = /^(https?:\/\/|mailto:|\/|#)/
// Marks where a token was set aside: a private-use character, which typed
// text does not carry.
const HOLE = '\uE000'
const HELD = /\uE000(\d+)\uE000/g

// The input is already escaped, except for quotes: an href must never be
// able to close its own attribute.
function attr(url: string): string {
  return url.replace(/"/g, '&quot;')
}

function tokenHtml(code: string | undefined, label: string | undefined, url: string | undefined, bare: string | undefined): string {
  if (code) return `<code>${code.slice(1, -1)}</code>`
  if (bare) return `<a href="${attr(bare)}">${bare}</a>`
  const shownLabel = inline(label ?? '')
  if (!url || !SAFE_URL.test(url)) return `[${shownLabel}](${url ?? ''})`
  return `<a href="${attr(url)}">${shownLabel}</a>`
}

function emphasis(text: string): string {
  return text
    .replace(/\*\*([^*]+)\*\*/g, '<strong>$1</strong>')
    .replace(/\*([^*]+)\*/g, '<em>$1</em>')
}

// Inline formatting on already-escaped text: the tokens are set aside, the
// rest gets bold, italics and emoji, and the tokens go back in their place.
function inline(text: string): string {
  const held: string[] = []
  const marked = text.replace(TOKEN, (_match: string, code?: string, label?: string, url?: string, bare?: string) => {
    held.push(tokenHtml(code, label, url, bare))
    return `${HOLE}${held.length - 1}${HOLE}`
  })
  return emphasis(emojify(marked)).replace(HELD, (_match: string, index: string) => held[Number(index)])
}

// HTML comments are hidden, as GitHub hides them (bots leave markers in
// theirs), except inside fenced code, where they are what is being shown.
const FENCED = /(```[\s\S]*?(?:```|$))/
const HTML_COMMENT = /<!--[\s\S]*?-->/g

function withoutComments(md: string): string {
  let out = ''
  for (const part of md.split(FENCED)) {
    out += part.startsWith('```') ? part : part.replace(HTML_COMMENT, '')
  }
  return out
}

// Minimal, safe Markdown → HTML: fenced code blocks (```), headings (1-3),
// unordered lists, paragraphs + inline (bold/italic/code/links). Input is escaped
// first, so it can't inject HTML.
export function renderMarkdown(md: string): string {
  const lines = escapeHtml(withoutComments(md)).split('\n')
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
