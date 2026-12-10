import { invoke } from '@tauri-apps/api/core'
import { listen, type UnlistenFn } from '@tauri-apps/api/event'
import type { AgentType } from '../../core/ai/config'

// A follow-up question about a saved review goes to the daemon (`review.ask`),
// as from the phone and the CLI: it resumes the review's session or starts a
// fresh agent on the reviewed branch, falls over to another agent when one runs
// out of capacity, and files the answer under the review for every client.
// Here the answer is only shown as it comes.

export interface ReviewQuestion {
  id: string
  cwd: string
  /** The reviewed branch; null for a review of the working tree. */
  branch: string | null
  /** The review asked about; null asks the newest of `branch`. */
  runId: string | null
  agent: AgentType
  question: string
}

/** Asks a saved review a follow-up question; resolves with why it failed, or null. */
export async function askReview(args: ReviewQuestion, onChunk: (text: string) => void): Promise<string | null> {
  const unlisteners: UnlistenFn[] = []
  let failure: string | null = null
  const stop = (): void => { for (const unlisten of unlisteners) unlisten() }
  try {
    const finished = new Promise<void>(resolve => {
      void (async () => {
        unlisteners.push(await listen<{ text: string }>(`review://chunk:${args.id}`, event => onChunk(event.payload.text)))
        unlisteners.push(await listen<{ message: string }>(`review://error:${args.id}`, event => { failure = event.payload.message }))
        unlisteners.push(await listen(`review://done:${args.id}`, () => resolve()))
        await invoke('review_ask', { ...args })
      })().catch((error: unknown) => {
        failure = error instanceof Error ? error.message : String(error)
        resolve()
      })
    })
    await finished
    return failure
  } finally {
    stop()
  }
}
