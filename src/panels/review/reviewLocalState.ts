import { invoke } from '@tauri-apps/api/core'
import { reviewT } from './i18n'

// Which files you've looked at and which comments you consider resolved.
//
// Viewed files live in the store shared with the daemon and the CLI:
// marking one here and carrying on from the phone is half the reason there's a
// single store, and this used to stay in the browser. Resolved comments do
// stay here — they belong to a GitHub PR, not to the repo, and no other client
// looks at them.

export interface ReviewLocalStateDeps {
  repoPath: () => string
  selectedBranch: () => string
  currentPrNumber: () => number | null
  totalFiles: () => number
  viewedCounterEl: HTMLElement
}

export interface ReviewLocalState {
  getViewedFiles: () => Set<string>
  /** Fetches from the store what's marked for the current repo and branch. */
  loadViewedFiles: () => Promise<void>
  setFileViewed: (file: string, viewed: boolean) => void
  updateViewedCounter: () => void
}

export function buildReviewLocalState(deps: ReviewLocalStateDeps): ReviewLocalState {
  // ── Viewed files ──────────────────────────────────────────────────────────
  // What's marked for the branch being viewed. In memory because the diff is
  // painted with it and the store is on the other side of a command: reading it
  // for every checkbox would paint the diff in fits and starts.
  let viewed = new Set<string>()
  const legacyKey = (): string => `bento.review.viewed.${deps.repoPath()}.${deps.selectedBranch()}`
  const getViewedFiles = (): Set<string> => viewed

  const loadViewedFiles = async (): Promise<void> => {
    const repoPath = deps.repoPath()
    const branch = deps.selectedBranch()
    if (!repoPath || !branch) { viewed = new Set(); return }
    const stored = await invoke<string[]>('review_viewed_get', { cwd: repoPath, base: branch }).catch(() => [])
    viewed = new Set(stored)
    // What the browser kept before there was a store: moved once and
    // deleted from here, so unmarking a file doesn't resurrect it.
    if (!viewed.size) {
      const legacy = readLegacy()
      if (legacy.size) {
        viewed = legacy
        await persistViewed()
        localStorage.removeItem(legacyKey())
      }
    }
    updateViewedCounter()
  }

  const readLegacy = (): Set<string> => {
    try { return new Set(JSON.parse(localStorage.getItem(legacyKey()) ?? '[]') as string[]) }
    catch { return new Set() }
  }

  const persistViewed = async (): Promise<void> => {
    await invoke('review_viewed_set', {
      cwd: deps.repoPath(), base: deps.selectedBranch(), paths: [...viewed],
    }).catch(() => {})
  }

  const setFileViewed = (file: string, viewed_: boolean): void => {
    if (viewed_) viewed.add(file); else viewed.delete(file)
    updateViewedCounter()
    void persistViewed()
  }
  const updateViewedCounter = (): void => {
    if (deps.totalFiles() === 0) { deps.viewedCounterEl.classList.add('hidden'); return }
    const done = getViewedFiles().size
    deps.viewedCounterEl.textContent = reviewT('reviewedCount', { done, total: deps.totalFiles() })
    deps.viewedCounterEl.classList.remove('hidden')
  }

  return { getViewedFiles, loadViewedFiles, setFileViewed, updateViewedCounter }
}
