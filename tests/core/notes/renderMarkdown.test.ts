import { describe, it, expect } from 'vitest'
import { renderMarkdown } from '../../../src/core/notes/renderMarkdown'

describe('renderMarkdown', () => {
  it('renders ATX headings (levels 1-3)', () => {
    expect(renderMarkdown('# Uno')).toContain('<h1>Uno</h1>')
    expect(renderMarkdown('## Dos')).toContain('<h2>Dos</h2>')
    expect(renderMarkdown('### Tres')).toContain('<h3>Tres</h3>')
  })

  it('renders bold, italic and inline code', () => {
    expect(renderMarkdown('un **fuerte** y *suave* y `cod`')).toContain('<strong>fuerte</strong>')
    expect(renderMarkdown('*suave*')).toContain('<em>suave</em>')
    expect(renderMarkdown('`cod`')).toContain('<code>cod</code>')
  })

  it('renders unordered lists', () => {
    const html = renderMarkdown('- uno\n- dos')
    expect(html).toContain('<ul>')
    expect(html).toContain('<li>uno</li>')
    expect(html).toContain('<li>dos</li>')
  })

  it('renders links', () => {
    expect(renderMarkdown('[bento](https://x.com)')).toContain('<a href="https://x.com">bento</a>')
  })

  it('wraps plain lines in paragraphs', () => {
    expect(renderMarkdown('hola mundo')).toContain('<p>hola mundo</p>')
  })

  it('escapes HTML to prevent injection', () => {
    const html = renderMarkdown('<script>alert(1)</script>')
    expect(html).not.toContain('<script>')
    expect(html).toContain('&lt;script&gt;')
  })

  it('does not format inside inline code', () => {
    expect(renderMarkdown('`**no**`')).toContain('<code>**no**</code>')
  })

  it('renders fenced code blocks without inline formatting inside', () => {
    const html = renderMarkdown('```js\nconst x = **1**\n```')
    expect(html).toContain('<pre><code>const x = **1**</code></pre>')
    expect(html).not.toContain('<strong>')
  })

  it('preserves newlines inside a code block', () => {
    expect(renderMarkdown('```\na\nb\n```')).toContain('<pre><code>a\nb</code></pre>')
  })

  it('escapes HTML inside code blocks', () => {
    const html = renderMarkdown('```\n<script>alert(1)</script>\n```')
    expect(html).not.toContain('<script>')
    expect(html).toContain('&lt;script&gt;')
  })

  it('closes an unterminated code fence (partial streaming)', () => {
    expect(renderMarkdown('```\nhalf')).toContain('<pre><code>half</code></pre>')
  })

  it('detects indented code fences (e.g. inside a numbered list) and dedents', () => {
    const md = '9. tabla:\n\n   ```sql\n   SELECT 1;\n   ```'
    const html = renderMarkdown(md)
    expect(html).toContain('<pre><code>SELECT 1;</code></pre>')
  })
  it('hides HTML comments, as GitHub does, but keeps them inside code blocks', () => {
    const html = renderMarkdown('hola\n<!-- argocd-notifications preview-ready -->\n<!--\nvarias\nlíneas\n-->\nadiós\n```\n<!-- en código -->\n```')
    expect(html).not.toContain('argocd-notifications')
    expect(html).not.toContain('varias')
    expect(html).toContain('<p>hola</p>')
    expect(html).toContain('<p>adiós</p>')
    expect(html).toContain('&lt;!-- en código --&gt;')
  })

  it('turns GitHub emoji shortcodes into emoji and leaves unknown ones as they are', () => {
    const html = renderMarkdown(':white_check_mark: listo :link: :no_existe: 10:30:00')
    expect(html).toContain('✅ listo 🔗 :no_existe: 10:30:00')
  })

  it('does not turn shortcodes inside inline code into emoji', () => {
    expect(renderMarkdown('`:link:`')).toContain('<code>:link:</code>')
  })

  it('renders a link whose label is inline code', () => {
    const html = renderMarkdown('[`8a4e630`](https://github.com/o/r/commit/8a4e630)')
    expect(html).toContain('<a href="https://github.com/o/r/commit/8a4e630"><code>8a4e630</code></a>')
  })

  it('keeps bold around a link', () => {
    expect(renderMarkdown('**[bento](https://x.com)**')).toContain('<strong><a href="https://x.com">bento</a></strong>')
  })

  it('makes bare URLs clickable without swallowing the punctuation after them', () => {
    const html = renderMarkdown(':link: https://pr-174.aps.irontec.dev y (https://x.com/a).')
    expect(html).toContain('<a href="https://pr-174.aps.irontec.dev">https://pr-174.aps.irontec.dev</a>')
    expect(html).toContain('(<a href="https://x.com/a">https://x.com/a</a>).')
  })

  it('makes URLs in angle brackets clickable', () => {
    expect(renderMarkdown('<https://x.com>')).toContain('&lt;<a href="https://x.com">https://x.com</a>&gt;')
  })

  it('does not link URLs inside inline code', () => {
    expect(renderMarkdown('`https://x.com`')).toContain('<code>https://x.com</code>')
  })

  it('never lets a quote in a link break out of its href', () => {
    const html = renderMarkdown('[x](https://a"onmouseover="alert(1))')
    expect(html).not.toContain('" onmouseover')
    expect(html).not.toContain('"onmouseover="')
  })
})
