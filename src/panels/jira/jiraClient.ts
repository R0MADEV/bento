import { invoke } from '@tauri-apps/api/core'
import type { JiraAccount } from '../../generated/bindings/JiraAccount'
import type { JiraIssue } from '../../generated/bindings/JiraIssue'
import type { IssueDetail } from '../../generated/bindings/IssueDetail'
import type { JiraComment } from '../../generated/bindings/JiraComment'
import type { JiraTransition } from '../../generated/bindings/JiraTransition'
import type { AgileBoard } from '../../generated/bindings/AgileBoard'
import type { AgileColumn } from '../../generated/bindings/AgileColumn'
import type { BoardLane } from '../../generated/bindings/BoardLane'
import type { LaneTarget } from '../../generated/bindings/LaneTarget'
import type { JiraAssignee } from '../../generated/bindings/JiraAssignee'
import type { NewIssue } from '../../generated/bindings/NewIssue'
import type { BulkReport } from '../../generated/bindings/BulkReport'

export type { JiraAccount, JiraIssue, IssueDetail, JiraComment, JiraTransition, AgileBoard, AgileColumn, BoardLane, LaneTarget, JiraAssignee, NewIssue, BulkReport }

/** No query: the account's open issues, as the core words that search
 * (`bento_jira::client::MY_OPEN_ISSUES`). */
export const MY_OPEN_ISSUES = null

/** The Jira calls the panel makes, bound to whichever account is active. The
 * shared core (`bento_jira`) does the talking to Jira; this only forwards. */
export interface JiraClient {
  searchIssues: (jql: string | null) => Promise<JiraIssue[]>
  fetchIssueDetail: (key: string) => Promise<IssueDetail>
  fetchComments: (key: string) => Promise<JiraComment[]>
  addComment: (key: string, body: string) => Promise<void>
  setDescription: (key: string, description: string) => Promise<void>
  setEstimate: (key: string, estimate: string) => Promise<void>
  /** Only the transitions leading away from `currentStatus`. */
  fetchTransitions: (key: string, currentStatus: string) => Promise<JiraTransition[]>
  applyTransition: (key: string, transitionId: string) => Promise<void>
  moveToLane: (key: string, lane: LaneTarget, columns: AgileColumn[]) => Promise<void>
  /** The new issue's key. */
  createIssue: (issue: NewIssue) => Promise<string>
  createBulk: (issue: NewIssue, lines: string) => Promise<BulkReport>
  fetchAgileBoards: (filter?: string) => Promise<AgileBoard[]>
  fetchBoardColumns: (boardId: number) => Promise<AgileColumn[]>
  fetchBoardIssues: (boardId: number) => Promise<JiraIssue[]>
  /** A board's columns and issues, asked for at once. */
  fetchBoard: (boardId: number) => Promise<{ columns: AgileColumn[]; issues: JiraIssue[] }>
  /** An image of the account's site (attachment, avatar) as a data URL. */
  fetchAsDataUrl: (url: string) => Promise<string>
  browseUrl: (key: string) => Promise<string>
}

export function createJiraClient(getAccountId: () => string | null): JiraClient {
  const call = <T>(command: string, args: Record<string, unknown> = {}): Promise<T> => {
    const accountId = getAccountId()
    if (!accountId) return Promise.reject(new Error('No account selected'))
    return invoke<T>(command, { accountId, ...args })
  }

  const fetchBoardColumns = (boardId: number): Promise<AgileColumn[]> => call('jira_board_columns', { boardId })
  const fetchBoardIssues = (boardId: number): Promise<JiraIssue[]> => call('jira_board_issues', { boardId })
  return {
    searchIssues: jql => call('jira_search', { jql }),
    fetchIssueDetail: key => call('jira_issue_detail', { key }),
    fetchComments: key => call('jira_comments', { key }),
    addComment: (key, body) => call('jira_add_comment', { key, body }),
    setDescription: (key, description) => call('jira_set_description', { key, description }),
    setEstimate: (key, estimate) => call('jira_set_estimate', { key, estimate }),
    fetchTransitions: (key, currentStatus) => call('jira_transitions', { key, currentStatus }),
    applyTransition: (key, transitionId) => call('jira_apply_transition', { key, transitionId }),
    moveToLane: (key, lane, columns) => call('jira_move_to_lane', { key, lane, columns }),
    createIssue: issue => call('jira_create', { issue }),
    createBulk: (issue, lines) => call('jira_create_bulk', { issue, lines }),
    fetchAgileBoards: (filter = '') => call('jira_boards', { filter }),
    fetchBoardColumns,
    fetchBoardIssues,
    fetchBoard: async boardId => {
      const [columns, issues] = await Promise.all([fetchBoardColumns(boardId), fetchBoardIssues(boardId)])
      return { columns, issues }
    },
    fetchAsDataUrl: url => call('jira_data_url', { url }),
    browseUrl: key => call('jira_browse_url', { key }),
  }
}

/** The board's lanes with the issues of `assignee` (all when empty), as the core lays them out. */
export const boardView = (issues: JiraIssue[], columns: AgileColumn[], assignee: string): Promise<BoardLane[]> =>
  invoke('jira_board_view', { issues, columns, assignee })

/** The people with issues on the board, each once. */
export const assigneesOf = (issues: JiraIssue[]): Promise<JiraAssignee[]> => invoke('jira_assignees', { issues })

// What was chosen last, kept in the core (`bento_jira::choice`) and shared with
// the CLI and the phone: the account in use and each account's board.

/** The account used last, if any was. */
// The account every client opens on, out of `accounts` (their ids): the one
// used last while it is saved, else the first (`bento_jira::choice::opening`).
export const openingAccount = (accounts: string[]): Promise<string | null> => invoke('jira_opening_account', { accounts })

/** The board the account was showing; null is its own open issues. */
export const chosenBoard = (accountId: string): Promise<AgileBoard | null> => invoke('jira_chosen_board', { accountId })

/** The account is now the one in use, showing `board` (null: its open issues). */
export const choose = (accountId: string, board: AgileBoard | null): Promise<void> => invoke('jira_choose', { accountId, board })
