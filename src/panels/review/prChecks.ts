import { invoke } from '@tauri-apps/api/core'
import type { ChecksReport } from '../../generated/bindings/ChecksReport'
import type { PrCheck } from '../../generated/bindings/PrCheck'

// What counts as failed or pending lives in Rust (`bento_review::pr`),
// shared with the TUI and the daemon: there were three different criteria and the same
// PR looked three different ways.

export type { ChecksReport }

/** What this criterion reads from a check; the rest of GitHub's payload is unneeded. */
export type PrCheckSignals = Partial<Pick<PrCheck, 'conclusion' | 'state' | 'status'>>

export const prCheckReport = (checks: PrCheckSignals[]): Promise<ChecksReport> =>
  invoke<ChecksReport>('gh_pr_check_report', { checks })
