// @vitest-environment happy-dom
import { describe, expect, it, vi, beforeEach } from 'vitest'

const mocks = vi.hoisted(() => ({ openUrl: vi.fn(async () => {}) }))
vi.mock('@tauri-apps/plugin-shell', () => ({ open: mocks.openUrl }))
// The core's reading of the wiki markup (`bento_jira::wiki`), for the headings
// these tests write.
vi.mock('@tauri-apps/api/core', () => ({
  invoke: vi.fn(async (command: string, args: { wiki: string }) =>
    command === 'jira_wiki_markdown' ? args.wiki.replace(/^h1\. /gm, '# ') : undefined),
}))

import { showIssueDetail } from '../../../src/panels/jira/jiraIssueDrawer'
// The panel draws in the active language: looking up a button by its Spanish text
// only worked while the panel was untranslated.
import { t as i18nT } from '../../../src/i18n'
import type { IssueDetail, JiraClient, JiraIssue } from '../../../src/panels/jira/jiraClient'

const flush = (): Promise<void> => new Promise(r => setTimeout(r, 0))

const issue = (over: Partial<JiraIssue> = {}): JiraIssue => ({
  key: 'K-1', summary: 'A summary', status: 'To Do', statusId: '1', statusCategory: 'new', type: 'Task',
  assignee: '', assigneeId: '', assigneeAvatar: '', ...over,
})

const detail = (over: Partial<IssueDetail> = {}): IssueDetail => ({
  description: 'a description', isRenderedHtml: false, rawDescription: 'a description', attachments: [], pullRequests: [],
  assignee: '', assigneeAvatar: '', reporter: '', reporterAvatar: '',
  priority: '', sprint: '', fixVersions: [], estimate: '',
  relations: { parent: null, subtasks: [], links: [], children: [], isEpic: false }, ...over,
})

const done = { id: '2', name: 'x', toId: '3', toName: 'Done', toCategory: 'done' }

function jiraClient(over: Partial<JiraClient> = {}): JiraClient {
  return {
    searchIssues: vi.fn(async () => []),
    fetchIssueDetail: vi.fn(async () => detail()),
    fetchComments: vi.fn(async () => []),
    addComment: vi.fn(async () => {}),
    setDescription: vi.fn(async () => {}),
    setEstimate: vi.fn(async () => {}),
    fetchTransitions: vi.fn(async () => []),
    applyTransition: vi.fn(async () => {}),
    moveToLane: vi.fn(async () => {}),
    createIssue: vi.fn(async () => 'K-1'),
    createBulk: vi.fn(async () => ({ created: [], total: 0, errors: [] })),
    fetchAgileBoards: vi.fn(async () => []),
    fetchBoardColumns: vi.fn(async () => []),
    fetchBoardIssues: vi.fn(async () => []),
    fetchAsDataUrl: vi.fn(async () => 'data:image/png;base64,AAA'),
    browseUrl: vi.fn(async (key: string) => `https://acme.atlassian.net/browse/${key}`),
    ...over,
  }
}

function setup(over: { jira?: Partial<JiraClient>; issue?: JiraIssue } = {}) {
  const detailPane = document.createElement('div')
  document.body.replaceChildren(detailPane)
  const jira = jiraClient(over.jira)
  const state = {
    viewMode: 'board' as 'board' | 'list',
    selectedBoardId: null as number | null,
    agileColumns: [] as Awaited<ReturnType<JiraClient['fetchBoardColumns']>>,
    cachedIssues: [] as JiraIssue[],
    assigneeResets: 0,
  }
  const promise = showIssueDetail({
    jira,
    detailPane,
    getViewMode: () => state.viewMode,
    getSelectedBoardId: () => state.selectedBoardId,
    getAgileColumns: () => state.agileColumns,
    setAgileColumns: cols => { state.agileColumns = cols },
    getCachedIssues: () => state.cachedIssues,
    setCachedIssues: issues => { state.cachedIssues = issues },
    resetAssigneeFilter: () => { state.assigneeResets++ },
  }, over.issue ?? issue())
  return { detailPane, jira, state, promise }
}

const q = <T extends Element>(sel: string): T => document.querySelector(sel) as T
const qa = (sel: string): Element[] => [...document.querySelectorAll(sel)]

beforeEach(() => {
  document.body.replaceChildren()
  mocks.openUrl.mockReset()
  mocks.openUrl.mockResolvedValue(undefined)
})

describe('the drawer shell', () => {
  it('shows the key, status and type before the detail loads', async () => {
    setup({ issue: issue({ key: 'K-9', status: 'Doing', type: 'Bug' }) })
    expect(q('.jira-key').textContent).toBe('K-9')
    expect(q('.jira-status').textContent).toBe('Doing')
    expect(q('.jira-type').textContent).toBe('Bug')
  })

  it('closes on a click outside the drawer, not inside it', async () => {
    const { detailPane, promise } = setup()
    await promise
    await flush()
    q<HTMLElement>('.jira-drawer-overlay').dispatchEvent(new MouseEvent('click', { bubbles: true }))
    expect(detailPane.querySelector('.jira-drawer-overlay')).toBeNull()
  })

  it('opens the issue in the browser', async () => {
    const { promise } = setup({ issue: issue({ key: 'K-1' }) })
    await promise
    await flush()
    ;(qa('.jira-header button')[0] as HTMLButtonElement).click()
    await flush()
    expect(mocks.openUrl).toHaveBeenCalledWith('https://acme.atlassian.net/browse/K-1')
  })
})

describe('the description', () => {
  it('renders Jira-provided HTML as-is', async () => {
    const { promise } = setup({ jira: { fetchIssueDetail: async () => detail({ isRenderedHtml: true, description: '<p>hi</p>' }) } })
    await promise
    await flush()
    expect(q('.jira-detail-desc').innerHTML).toBe('<p>hi</p>')
  })

  it('parses wiki markup when there is no rendered HTML', async () => {
    const { promise } = setup({ jira: { fetchIssueDetail: async () => detail({ description: 'h1. Title' }) } })
    await promise
    await flush()
    expect(q('.jira-detail-desc h1')).not.toBeNull()
  })

  it('shows a placeholder for an empty description', async () => {
    const { promise } = setup({ jira: { fetchIssueDetail: async () => detail({ description: '' }) } })
    await promise
    await flush()
    expect(q('.jira-detail-desc em')).not.toBeNull()
  })

  it('reports an error instead of hanging when the detail fetch fails', async () => {
    const { promise } = setup({ jira: { fetchIssueDetail: async () => { throw new Error('down') } } })
    await promise
    await flush()
    expect(q('.jira-detail-desc').textContent).toBe(i18nT('jira.errorLoadingDescription'))
  })
})

describe('metadata', () => {
  it('lists only the fields that have a value', async () => {
    const { promise } = setup({ jira: { fetchIssueDetail: async () => detail({ assignee: 'Ana', priority: '', sprint: '' }) } })
    await promise
    await flush()
    const labels = qa('.jira-meta-label').map(e => e.textContent)
    expect(labels.some(l => l?.includes('ASIGN'))).toBe(true)
    expect(labels.some(l => l?.includes('PRIOR'))).toBe(false)
  })

  it('shows the fix versions joined when there are any', async () => {
    const { promise } = setup({ jira: { fetchIssueDetail: async () => detail({ fixVersions: ['1.0', '1.1'] }) } })
    await promise
    await flush()
    const row = qa('.jira-meta-row').find(r => r.textContent?.includes('1.0'))
    expect(row?.textContent).toContain('1.1')
  })
})

describe('relations', () => {
  it('opens a sub-task in the drawer when clicked', async () => {
    const sub = { key: 'SUB-1', summary: 'a sub-task', status: 'Por hacer', statusCategory: 'new', type: 'Subtarea' }
    const relations = { parent: null, subtasks: [sub], links: [], children: [], isEpic: false }
    const fetchIssueDetail = vi.fn(async (key: string) => detail(key === 'SUB-1' ? {} : { relations }))
    const { promise } = setup({ jira: { fetchIssueDetail } })
    await promise
    await flush()

    document.querySelector<HTMLElement>('.jira-related-row[data-key="SUB-1"]')!.click()
    await flush()

    expect(fetchIssueDetail).toHaveBeenLastCalledWith('SUB-1')
    expect(document.querySelectorAll('.jira-drawer')).toHaveLength(1)
  })
})

describe('attachments', () => {
  it('shows a thumbnail for image attachments', async () => {
    const { promise } = setup({
      jira: { fetchIssueDetail: async () => detail({ attachments: [{ id: '1', filename: 'a.png', content: '/a.png', thumbnail: '', mimeType: 'image/png' }] }) },
    })
    await promise
    await flush()
    expect(q('.jira-att-thumb')).not.toBeNull()
  })

  it('shows a plain icon for a non-image attachment', async () => {
    const { promise } = setup({
      jira: { fetchIssueDetail: async () => detail({ attachments: [{ id: '1', filename: 'a.pdf', content: '/a.pdf', thumbnail: '', mimeType: 'application/pdf' }] }) },
    })
    await promise
    await flush()
    expect(q('.jira-att-icon')).not.toBeNull()
    expect(q('.jira-att-thumb')).toBeNull()
  })
})

describe('transitions', () => {
  it('offers what the core offers for the current status, by target status', async () => {
    const fetchTransitions = vi.fn(async () => [done])
    const { promise } = setup({ jira: { fetchTransitions }, issue: issue({ status: 'To Do' }) })
    await promise
    await flush()
    expect(fetchTransitions).toHaveBeenCalledWith('K-1', 'To Do')
    expect(qa('.jira-transition-btn').map(b => b.textContent)).toEqual(['Done'])
  })

  it('applies the clicked transition and closes the drawer', async () => {
    const applyTransition = vi.fn(async () => {})
    const { detailPane, promise } = setup({ jira: { fetchTransitions: async () => [done], applyTransition } })
    await promise
    await flush()
    q<HTMLButtonElement>('.jira-transition-btn').click()
    await flush()
    expect(applyTransition).toHaveBeenCalledWith('K-1', '2')
    expect(detailPane.querySelector('.jira-drawer-overlay')).toBeNull()
  })

  it('refreshes the board issues after a transition when viewing the board', async () => {
    const fetchBoardIssues = vi.fn(async () => [issue({ key: 'K-2' })])
    const { state, promise } = setup({ jira: { fetchTransitions: async () => [done], fetchBoardIssues } })
    state.viewMode = 'board'
    state.selectedBoardId = 7
    await promise
    await flush()
    q<HTMLButtonElement>('.jira-transition-btn').click()
    await flush()
    expect(fetchBoardIssues).toHaveBeenCalledWith(7)
    expect(state.cachedIssues.map(i => i.key)).toEqual(['K-2'])
    expect(state.assigneeResets).toBe(1)
  })

  it('re-enables the button when the transition fails', async () => {
    const applyTransition = vi.fn(async () => { throw new Error('locked') })
    const { promise } = setup({ jira: { fetchTransitions: async () => [done], applyTransition } })
    await promise
    await flush()
    const btn = q<HTMLButtonElement>('.jira-transition-btn')
    btn.click()
    await flush()
    expect(btn.disabled).toBe(false)
    expect(btn.textContent).toBe('Done')
  })
})

describe('pull requests', () => {
  it('lists each pull request by title', async () => {
    const { promise } = setup({
      jira: { fetchIssueDetail: async () => detail({ pullRequests: [{ title: 'Fix bug', url: '/pr/1', status: 'OPEN' }] }) },
    })
    await promise
    await flush()
    expect(q('.jira-pr-row').textContent).toBe('Fix bug')
  })

  it('opens the pull request in the browser', async () => {
    const { promise } = setup({
      jira: { fetchIssueDetail: async () => detail({ pullRequests: [{ title: 'Fix bug', url: '/pr/1', status: 'OPEN' }] }) },
    })
    await promise
    await flush()
    q<HTMLElement>('.jira-pr-row').click()
    expect(mocks.openUrl).toHaveBeenCalledWith('/pr/1')
  })
})

describe('editing the estimate', () => {
  it('opens an editor on click and saves it through the core', async () => {
    const setEstimate = vi.fn(async () => {})
    const { promise } = setup({ jira: { setEstimate, fetchIssueDetail: async () => detail({ estimate: '2h' }) } })
    await promise
    await flush()
    q<HTMLElement>('.jira-meta-row[data-field="estimate"] .jira-meta-value').click()
    const input = q<HTMLInputElement>('.jira-meta-row[data-field="estimate"] input')
    input.value = '3h'
    q<HTMLButtonElement>('.jira-meta-row[data-field="estimate"] .jira-primary').click()
    await flush()
    expect(setEstimate).toHaveBeenCalledWith('K-1', '3h')
  })
})

describe('editing the description', () => {
  it('edits the raw wiki markup, saves it and re-renders it', async () => {
    const setDescription = vi.fn(async () => {})
    const { promise } = setup({
      jira: { setDescription, fetchIssueDetail: async () => detail({ isRenderedHtml: true, description: '<p>old</p>', rawDescription: 'old' }) },
    })
    await promise
    await flush()
    q<HTMLButtonElement>('.jira-header button:last-child').click()
    const ta = q<HTMLTextAreaElement>('.jira-detail-desc textarea')
    expect(ta.value).toBe('old')
    ta.value = 'h1. New'
    ;[...document.querySelectorAll('.jira-primary')].find(b => b.textContent === i18nT('common.save'))?.dispatchEvent(new MouseEvent('click', { bubbles: true }))
    await flush()
    expect(setDescription).toHaveBeenCalledWith('K-1', 'h1. New')
    expect(q('.jira-detail-desc h1')).not.toBeNull()
  })
})

describe('comments', () => {
  it('loads and renders existing comments', async () => {
    const fetchComments = vi.fn(async () => [{ author: 'Ana', created: '', body: 'Hi' }])
    const { promise } = setup({ jira: { fetchComments } })
    await promise
    await flush()
    expect(q('.jira-comment-body').textContent).toBe('Hi')
    expect(q('.jira-comment-meta').textContent).toContain('Ana')
  })

  it("opens a comment's link in the browser, not inside the app", async () => {
    const fetchComments = vi.fn(async () => [{ author: 'Ana', created: '', body: '[the doc](https://docs.example/a)' }])
    const { promise } = setup({ jira: { fetchComments } })
    await promise
    await flush()
    await flush()
    const link = q<HTMLAnchorElement>('.jira-comment-body a')
    const click = new MouseEvent('click', { bubbles: true, cancelable: true })
    link.dispatchEvent(click)
    expect(click.defaultPrevented).toBe(true)
    expect(mocks.openUrl).toHaveBeenCalledWith('https://docs.example/a')
  })

  it('says so when there are none', async () => {
    const { promise } = setup()
    await promise
    await flush()
    expect(q('.jira-comment-list').textContent).toBe(i18nT('jira.noComments'))
  })

  it('posts a new comment and reloads the list', async () => {
    let posted = false
    const addComment = vi.fn(async () => { posted = true })
    const fetchComments = vi.fn(async () => (posted ? [{ author: 'Ana', created: '', body: 'New one' }] : []))
    const { promise } = setup({ jira: { addComment, fetchComments } })
    await promise
    await flush()
    const commentInput = [...document.querySelectorAll('textarea')].find(t => t.placeholder === i18nT('jira.writeAComment')) as HTMLTextAreaElement
    commentInput.value = 'New one'
    const submit = [...document.querySelectorAll('button')].find(b => b.textContent === i18nT('jira.comment')) as HTMLButtonElement
    submit.click()
    await flush()
    expect(addComment).toHaveBeenCalledWith('K-1', 'New one')
    expect(commentInput.value).toBe('')
    expect(q('.jira-comment-body').textContent).toBe('New one')
  })
})
