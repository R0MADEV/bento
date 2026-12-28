import type { ReviewGroup, ReviewGroupRow } from '../../src/panels/review/reviewGroups'

/** A row as the daemon sends it: a running review, shown as its report. */
export function reviewRow(id: string, overrides: Partial<ReviewGroupRow> = {}): ReviewGroupRow {
  return {
    id, cwd: '/r/deitu', base: 'main', branch: `feat/${id}`, agents: 'claude', state: 'running',
    stage: null, synthesis: false, error: null, started_at: 1, ended_at: null, activity: null,
    live: true, actions: ['stop'], opens: 'report', focus_terminal: null, folder: null, agent_list: ['claude'],
    ...overrides,
  }
}

export function reviewGroup(name: string, rows: ReviewGroupRow[]): ReviewGroup {
  return { project: `/r/${name}`, name, rows }
}
