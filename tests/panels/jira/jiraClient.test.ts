import { describe, expect, it, vi, beforeEach } from 'vitest'

const mocks = vi.hoisted(() => ({
  invoke: vi.fn(async () => undefined as unknown),
}))

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))

import { assigneesOf, boardView, chosenBoard, choose, createJiraClient, openingAccount } from '../../../src/panels/jira/jiraClient'
import type { JiraIssue } from '../../../src/generated/bindings/JiraIssue'
import type { NewIssue } from '../../../src/generated/bindings/NewIssue'

function client(accountId: string | null = 'a1') {
  return createJiraClient(() => accountId)
}

const lastCall = (): [string, Record<string, unknown>] => mocks.invoke.mock.calls.at(-1) as never

const issue: JiraIssue = {
  key: 'K-1', summary: 'S', status: 'To Do', statusId: '1', statusCategory: 'new', type: 'Task',
  assignee: '', assigneeId: '', assigneeAvatar: '',
}

const newIssue: NewIssue = { project: 'KAN', kind: 'Task', summary: 'S', description: 'D', assigneeEmail: '' }

beforeEach(() => {
  mocks.invoke.mockReset()
  mocks.invoke.mockResolvedValue(undefined)
})

describe('the account binding', () => {
  it('refuses to call anything without an account', async () => {
    await expect(client(null).searchIssues('x')).rejects.toThrow()
    await expect(client(null).fetchAsDataUrl('/a.png')).rejects.toThrow()
    expect(mocks.invoke).not.toHaveBeenCalled()
  })
})

describe('each call goes to its core command with the active account', () => {
  const cases: Array<[string, (c: ReturnType<typeof client>) => Promise<unknown>, string, Record<string, unknown>]> = [
    ['search', c => c.searchIssues('jql'), 'jira_search', { jql: 'jql' }],
    // No query is the core's own (`bento_jira::client::MY_OPEN_ISSUES`).
    ['my open issues', c => c.searchIssues(null), 'jira_search', { jql: null }],
    ['detail', c => c.fetchIssueDetail('K-1'), 'jira_issue_detail', { key: 'K-1' }],
    ['comments', c => c.fetchComments('K-1'), 'jira_comments', { key: 'K-1' }],
    ['add comment', c => c.addComment('K-1', 'hi'), 'jira_add_comment', { key: 'K-1', body: 'hi' }],
    ['description', c => c.setDescription('K-1', 'd'), 'jira_set_description', { key: 'K-1', description: 'd' }],
    ['estimate', c => c.setEstimate('K-1', '2h'), 'jira_set_estimate', { key: 'K-1', estimate: '2h' }],
    ['transitions', c => c.fetchTransitions('K-1', 'To Do'), 'jira_transitions', { key: 'K-1', currentStatus: 'To Do' }],
    ['apply', c => c.applyTransition('K-1', '7'), 'jira_apply_transition', { key: 'K-1', transitionId: '7' }],
    ['move', c => c.moveToLane('K-1', { name: '', category: 'done' }, []), 'jira_move_to_lane', { key: 'K-1', lane: { name: '', category: 'done' }, columns: [] }],
    ['create', c => c.createIssue(newIssue), 'jira_create', { issue: newIssue }],
    ['bulk', c => c.createBulk(newIssue, 'a\nb'), 'jira_create_bulk', { issue: newIssue, lines: 'a\nb' }],
    ['boards', c => c.fetchAgileBoards(), 'jira_boards', { filter: '' }],
    ['filtered boards', c => c.fetchAgileBoards('My'), 'jira_boards', { filter: 'My' }],
    ['columns', c => c.fetchBoardColumns(7), 'jira_board_columns', { boardId: 7 }],
    ['board issues', c => c.fetchBoardIssues(7), 'jira_board_issues', { boardId: 7 }],
    ['data url', c => c.fetchAsDataUrl('/a.png'), 'jira_data_url', { url: '/a.png' }],
    ['browse url', c => c.browseUrl('K-1'), 'jira_browse_url', { key: 'K-1' }],
  ]

  for (const [name, call, command, args] of cases) {
    it(name, async () => {
      await call(client())
      expect(lastCall()).toEqual([command, { accountId: 'a1', ...args }])
    })
  }

  it('returns what the core answers', async () => {
    mocks.invoke.mockResolvedValue([issue])
    expect(await client().searchIssues('x')).toEqual([issue])
  })
})

describe('the board as the core lays it out', () => {
  it('asks for the lanes of an assignee', async () => {
    mocks.invoke.mockResolvedValue([{ name: 'To Do', category: null, issues: [issue] }])
    const lanes = await boardView([issue], [], 'u1')
    expect(lastCall()).toEqual(['jira_board_view', { issues: [issue], columns: [], assignee: 'u1' }])
    expect(lanes[0]!.issues).toEqual([issue])
  })

  it('asks for the people on the board', async () => {
    await assigneesOf([issue])
    expect(lastCall()).toEqual(['jira_assignees', { issues: [issue] }])
  })
})

// The account in use and each account's board are kept in the core
// (`bento_jira::choice`), shared with the CLI and the phone.
describe('what was chosen last, shared with the other clients', () => {
  it('reads the account every client opens on and an account\'s board', async () => {
    mocks.invoke.mockResolvedValueOnce('a1')
    expect(await openingAccount(['a0', 'a1'])).toBe('a1')
    expect(lastCall()).toEqual(['jira_opening_account', { accounts: ['a0', 'a1'] }])

    const board = { id: 12, name: 'COMMS DEV open sprints' }
    mocks.invoke.mockResolvedValueOnce(board)
    expect(await chosenBoard('a1')).toEqual(board)
    expect(lastCall()).toEqual(['jira_chosen_board', { accountId: 'a1' }])
  })

  it('keeps a board, or none for the open issues', async () => {
    await choose('a1', { id: 12, name: 'COMMS DEV open sprints' })
    expect(lastCall()).toEqual(['jira_choose', { accountId: 'a1', board: { id: 12, name: 'COMMS DEV open sprints' } }])

    await choose('a1', null)
    expect(lastCall()).toEqual(['jira_choose', { accountId: 'a1', board: null }])
  })
})

// Opening a board asked for its columns and only then for its issues: one
// REST round trip more than needed.
describe('opening a board', () => {
  beforeEach(() => { mocks.invoke.mockReset() })

  it('asks for its columns and its issues at once', async () => {
    const asked: string[] = []
    mocks.invoke.mockImplementation(((command: string) => { asked.push(command); return new Promise(() => {}) }) as never)
    void client().fetchBoard(7)
    await Promise.resolve()
    expect(asked.sort()).toEqual(['jira_board_columns', 'jira_board_issues'])
  })

  it('gives both together', async () => {
    mocks.invoke.mockImplementation((async (command: string) => (command === 'jira_board_columns' ? [{ name: 'To Do' }] : [issue])) as never)
    const board = await client().fetchBoard(7)
    expect(board.columns).toEqual([{ name: 'To Do' }])
    expect(board.issues).toEqual([issue])
  })
})
