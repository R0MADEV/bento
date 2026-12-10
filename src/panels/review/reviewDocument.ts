import { invoke } from '@tauri-apps/api/core'
import type { ChangedFile } from '../../generated/bindings/ChangedFile'
import type { FollowUpSession } from '../../generated/bindings/FollowUpSession'
import type { OverviewInput } from '../../generated/bindings/OverviewInput'
import type { ReviewDocumentMeta } from '../../generated/bindings/ReviewDocumentMeta'
import type { MultiAgentReviewRun } from '../../core/ai/techReview'

// The review format lives in Rust (`bento_review::report`), shared with
// the daemon and the CLI. These functions are the frontend's entry point;
// they live here, in the panel, and not in `core/`, which doesn't talk to Tauri.

export type { ChangedFile, FollowUpSession, OverviewInput, ReviewDocumentMeta }

/// The full markdown: header plus each agent's report.
export function buildReviewDocument(meta: ReviewDocumentMeta, runs: MultiAgentReviewRun[]): Promise<string> {
  return invoke<string>('review_build_document', { meta, runs })
}

// Which session the conversation carries on in: the last agent that actually analysed.
export function resolveReviewFollowUpSession(runs: MultiAgentReviewRun[], count: number): Promise<FollowUpSession> {
  return invoke<FollowUpSession>('review_follow_up_session', { runs, count })
}

// The first thing the agent reads: where the change comes from and which files it touches.
export function buildReviewOverview(input: OverviewInput): Promise<string> {
  return invoke<string>('review_build_overview', { input })
}

// A transient failure (rate limit, network) deserves a retry; a timeout
// doesn't. The list is in Rust, which is where the daemon and the CLI use it too.
export function isRetryableReviewError(message: string): Promise<boolean> {
  return invoke<boolean>('review_is_retryable', { message })
}
