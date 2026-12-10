import { beforeEach, describe, expect, it, vi } from 'vitest'

const invoke = vi.hoisted(() => vi.fn())
vi.mock('@tauri-apps/api/core', () => ({ invoke }))

import { jiraWikiToHtml } from '../../../src/core/jira/wikiMarkup'

// Jira's wiki markup is read by the core (`bento_jira::wiki`), as the CLI and
// the phone read it: here its markdown is only drawn.
describe('jiraWikiToHtml', () => {
  beforeEach(() => { invoke.mockReset() })

  it('asks the core for the markdown and draws it', async () => {
    invoke.mockResolvedValue('## Title\n\n- **one**')
    const html = await jiraWikiToHtml('h2. Title\n\n* *one*')
    expect(invoke).toHaveBeenCalledWith('jira_wiki_markdown', { wiki: 'h2. Title\n\n* *one*' })
    expect(html).toContain('<h2>Title</h2>')
    expect(html).toContain('<li><strong>one</strong></li>')
  })

  it('draws the markup as text when the core cannot read it', async () => {
    invoke.mockRejectedValue(new Error('down'))
    expect(await jiraWikiToHtml('<b>x</b>')).toContain('&lt;b&gt;x&lt;/b&gt;')
  })
})
