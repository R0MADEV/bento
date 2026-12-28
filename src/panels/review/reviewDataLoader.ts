import { invoke } from '@tauri-apps/api/core'
import { open as pickFolder } from '@tauri-apps/plugin-dialog'
import { open as openUrl } from '@tauri-apps/plugin-shell'
import { loadPatchFiles, type DiffFiles } from '../../core/git/diffStats'
import { gitClient } from '../../core/git/gitClient'
import { reviewT } from './i18n'
import { renderMarkdown } from '../../core/notes/renderMarkdown'
import type { ReviewChangeFile, GhComment, GhPr, FileTypeFilter } from './reviewFormat'
import { renderReviewPrStateBadge, describeReviewNoBranchChanges, relativeTime } from './reviewFormat'
import { prCheckReport } from './prChecks'
import { REPO_KEY } from './reviewProject'
import type { CiChecks } from './reviewCiPopover'
import type { DiscussionEntry } from '../../generated/bindings/DiscussionEntry'

export type StatusRollupEntry = { name?: string; workflowName?: string; conclusion?: string | null; state?: string; context?: string; targetUrl?: string }

export interface ReviewDataLoaderDom {
  filterBar: HTMLElement
  diffSearchInput: HTMLInputElement
  diffView: HTMLElement
  prMetaEl: HTMLElement
  prBodyEl: HTMLElement
  discussionEl: HTMLElement
  commentBar: HTMLElement
  branchInput: HTMLInputElement
  viewedCounterEl: HTMLElement
  commentNavWrap: HTMLElement
  commentInput: HTMLTextAreaElement
  approveBtn: HTMLButtonElement
  requestChangesBtn: HTMLButtonElement
}

export interface ReviewDataLoaderState {
  getRepoPath: () => string
  setRepoPath: (v: string) => void
  getBaseBranch: () => string
  setBaseBranch: (v: string) => void
  getSelectedBranch: () => string
  setSelectedBranch: (v: string) => void
  getActiveLocalBranch: () => string
  setActiveLocalBranch: (v: string) => void
  setAllBranches: (v: string[]) => void
  getCurrentPrNumber: () => number | null
  setCurrentPrNumber: (v: number | null) => void
  getExistingComments: () => GhComment[]
  setExistingComments: (v: GhComment[]) => void
  getLoadingBranch: () => string
  setLoadingBranch: (v: string) => void
  setOpenPrs: (v: GhPr[]) => void
  setFileTypeFilter: (v: FileTypeFilter) => void
  getTotalFiles: () => number
  setTotalFiles: (v: number) => void
  setLastFiles: (v: ReviewChangeFile[]) => void
  /** The PR's checks with the core's report on them, for the CI popover. */
  setLastChecks: (checks: CiChecks | null) => void
  setResolvedComments: (v: Set<number>) => void
  nextDiscSeq: () => number
  getDiscSeq: () => number
  nextPrInfoSeq: () => number
  getPrInfoSeq: () => number
  setCurrentPrTitle: (v: string) => void
  setCurrentPrBody: (v: string) => void
  getCurrentPrState: () => string | null
  setCurrentPrState: (v: string | null) => void
  getViewedFiles: () => Set<string>
  loadViewedFiles: () => Promise<void>
  /** The branches or the PRs changed: the suggestions follow. */
  refreshSuggestions: () => void
  loadPrList: () => Promise<void>
  renderFiles: () => void
  injectExistingComments: () => void
  updateViewedCounter: () => void
  showCommentStatus: (text: string, isError?: boolean) => void
  showCiPopover: (anchor: HTMLElement) => void
}

export interface ReviewDataLoader {
  loadDiff: () => Promise<void>
  /** Auto-refresh: redraws only a changed diff, one at a time. */
  refreshDiff: () => Promise<void>
  loadPrInfo: () => Promise<void>
  loadExistingComments: () => Promise<void>
  selectBranch: (branch: string) => Promise<void>
  submitReview: (event: 'APPROVE' | 'REQUEST_CHANGES') => Promise<void>
  loadBranches: () => Promise<void>
  pickRepo: () => Promise<void>
  openRepo: (repo: string) => Promise<void>
  prIdentifier: () => string
}

type CiState = 'failure' | 'pending' | 'success'

const CI_LABEL: Record<CiState, 'ciFailing' | 'ciRunning' | 'ciPassing'> = {
  failure: 'ciFailing',
  pending: 'ciRunning',
  success: 'ciPassing',
}

// Which CI badge the core's count paints; none when the PR has no checks.
function ciStateOf(report: { total: number; failed: number; pending: number }): CiState | null {
  if (report.total === 0) return null
  if (report.failed) return 'failure'
  if (report.pending) return 'pending'
  return 'success'
}

const decMap: Record<string, { text: string; cls: string }> = {
  APPROVED: { text: '✓ Approved', cls: 'review-decision--approved' },
  CHANGES_REQUESTED: { text: '✗ Changes requested', cls: 'review-decision--changes' },
  REVIEW_REQUIRED: { text: '? Review required', cls: 'review-decision--required' },
}

interface BranchPr {
  number: number; title: string; url: string; body: string; state?: string; mergedAt?: string | null
  statusCheckRollup: StatusRollupEntry[]
  reviewDecision: string | null
}

// A branch's PR, kept for a few seconds: going back and forth between two
// branches asked GitHub again each time.
const PR_KEPT_MS = 10_000

const BASE_KEY = 'bento.review.base'

export function buildReviewDataLoader(dom: ReviewDataLoaderDom, state: ReviewDataLoaderState): ReviewDataLoader {
  const { filterBar, diffSearchInput, diffView, prMetaEl, prBodyEl, discussionEl, commentBar, branchInput, viewedCounterEl, commentNavWrap, commentInput, approveBtn, requestChangesBtn } = dom

  const ghBranch = (b: string): string => b.replace(/^[^/]+\//, '')

  const prsKept = new Map<string, { at: number; pr: BranchPr | null }>()
  const branchPr = async (repoPath: string, branch: string): Promise<BranchPr | null> => {
    const key = `${repoPath}\0${branch}`
    const kept = prsKept.get(key)
    if (kept && Date.now() - kept.at < PR_KEPT_MS) return kept.pr
    const pr = await invoke<BranchPr | null>('gh_pr_view_branch', { path: repoPath, branch })
    prsKept.set(key, { at: Date.now(), pr })
    return pr
  }

  /// The comments whose thread GitHub considers resolved.
  /// The core says which (`bento_review::threads::resolved_comment_ids`).
  const resolvedCommentIds = async (): Promise<Set<number>> => {
    const ids = await invoke<number[]>('review_resolved_comments', {
      cwd: state.getRepoPath(), pr: state.getCurrentPrNumber(),
    }).catch(() => [] as number[])
    return new Set(Array.isArray(ids) ? ids : [])
  }

  const loadExistingComments = async (): Promise<void> => {
    if (state.getCurrentPrNumber() === null) { state.setExistingComments([]); return }
    try {
      // GitHub says which are resolved, per conversation: it's its mark and
      // the whole team sees it. Asked together with the comments.
      const [raw, resolved] = await Promise.all([
        invoke<GhComment[]>('gh_pr_list_comments', { path: state.getRepoPath(), prNumber: state.getCurrentPrNumber() }),
        resolvedCommentIds(),
      ])
      // Drawn under the line the core anchors them to: one on code that
      // changed since keeps the line it was written on.
      const anchored = raw.map(c => ({ ...c, line: c.anchor ?? c.line }))
      state.setExistingComments(anchored.filter(c => c.line != null))
      state.setResolvedComments(resolved)
    } catch { state.setExistingComments([]) }
  }

  // ── Load diff ─────────────────────────────────────────────────────────────
  // The diff being reviewed, as git (or GitHub, for a merged PR) has it now,
  // already cut into its files by the core: it no longer comes here whole to
  // be sent back to be cut.
  const fetchDiff = async (): Promise<DiffFiles> => {
    const repoPath = state.getRepoPath()
    const baseBranch = state.getBaseBranch()
    const selectedBranch = state.getSelectedBranch()
    const diff = selectedBranch === state.getActiveLocalBranch()
      ? await invoke<DiffFiles>('git_review_worktree_diff_files', { path: repoPath, base: baseBranch })
      : await invoke<DiffFiles>('git_ref_diff_files', { path: repoPath, base: baseBranch, target: selectedBranch })
    const isMergedWithoutDiff = diff.files.length === 0 && state.getCurrentPrState() === 'MERGED' && state.getCurrentPrNumber() !== null
    if (!isMergedWithoutDiff) return diff
    const prDiff = await invoke<string>('gh_pr_diff_number', { path: repoPath, prNumber: state.getCurrentPrNumber() }).catch(() => '')
    if (!prDiff.trim()) return diff
    return { hash: `pr:${prDiff}`, files: await loadPatchFiles(prDiff) }
  }

  const showDiff = async ({ files }: DiffFiles): Promise<void> => {
    if (files.length === 0) {
      state.setTotalFiles(0); state.setLastFiles([]); state.updateViewedCounter()
      diffView.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-no-changes', textContent: describeReviewNoBranchChanges(state.getCurrentPrState(), state.getBaseBranch()) }))
      return
    }
    // Cut, counted and stated by the core, as the CLI lists them.
    const lastFiles = files as ReviewChangeFile[]
    state.setLastFiles(lastFiles)
    state.setTotalFiles(lastFiles.length)
    // Before painting: the "already reviewed" checkboxes come from this, and now
    // they come from the shared store instead of the browser.
    await state.loadViewedFiles()
    state.updateViewedCounter()
    state.renderFiles()
    diffSearchInput.classList.remove('hidden')
  }

  // What is on screen, so a refresh that finds the same diff leaves it be.
  let shownDiff: string | null = null
  const loadDiff = async (): Promise<void> => {
    filterBar.classList.add('hidden')
    diffSearchInput.classList.add('hidden')
    state.setFileTypeFilter('all')
    diffView.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-loading', textContent: reviewT('loading') }))
    try {
      const diff = await fetchDiff()
      shownDiff = diff.hash
      await showDiff(diff)
    } catch (e) {
      shownDiff = null
      diffView.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-error', textContent: String(e) }))
    }
  }

  // Auto-refresh: redrawn only when the diff changed, without the loading
  // placeholder or resetting the filter, and one at a time — a slow git let
  // the next one start on top of it.
  let refreshing = false
  const refreshDiff = async (): Promise<void> => {
    if (refreshing) return
    refreshing = true
    try {
      const diff = await fetchDiff()
      if (diff.hash === shownDiff) return
      shownDiff = diff.hash
      await showDiff(diff)
    } catch { /* the last diff stays on screen */ } finally {
      refreshing = false
    }
  }

  // ── Discussion thread — loaded separately so a failure doesn't break PR info ──
  const loadDiscussion = (repoPath: string, prNumber: number): void => {
    const myDiscSeq = state.nextDiscSeq()
    // Which entries show and in what order is the core's
    // (`bento_review::pr_discussion`), as for the CLI and the phone.
    invoke<DiscussionEntry[]>('gh_pr_conversation', { path: repoPath, prNumber })
      .then(discItems => {
        if (state.getDiscSeq() !== myDiscSeq) return // newer loadPrInfo started
        if (discItems.length === 0) return
        const hdr = Object.assign(document.createElement('div'), {
          className: 'review-discussion-header',
          textContent: reviewT('discussionCount', { count: discItems.length }),
        })
        const messages: HTMLElement[] = []
        for (const item of discItems) {
          const msg = document.createElement('div')
          msg.className = 'review-discussion-item'
          const meta = document.createElement('div')
          meta.className = 'review-discussion-meta'
          meta.append(Object.assign(document.createElement('span'), { className: 'review-comment-author', textContent: item.author }))
          const decision = item.decision ? decMap[item.decision] : undefined
          if (decision) meta.append(Object.assign(document.createElement('span'), { className: `review-decision ${decision.cls} review-decision--sm`, textContent: decision.text }))
          if (item.time) meta.append(Object.assign(document.createElement('span'), { className: 'review-comment-time', textContent: relativeTime(item.time) }))
          const bodyDiv = Object.assign(document.createElement('div'), { className: 'review-discussion-body' })
          bodyDiv.innerHTML = renderMarkdown(item.body)
          msg.append(meta, bodyDiv)
          messages.push(msg)
        }
        discussionEl.replaceChildren(hdr, ...messages)
        discussionEl.classList.remove('hidden')
      })
      .catch(() => { /* discussion unavailable, PR info unaffected */ })
  }

  // ── Load PR info ──────────────────────────────────────────────────────────
  const loadPrInfo = async (): Promise<void> => {
    const myPrSeq = state.nextPrInfoSeq()
    state.setCurrentPrNumber(null); state.setExistingComments([]); state.setCurrentPrTitle(''); state.setCurrentPrBody('')
    prMetaEl.replaceChildren(); prBodyEl.innerHTML = ''; prBodyEl.classList.add('hidden')
    discussionEl.replaceChildren(); discussionEl.classList.add('hidden')
    commentBar.classList.add('hidden')
    state.setLastChecks(null)
    try {
      const repoPath = state.getRepoPath()
      const pr = await branchPr(repoPath, ghBranch(state.getSelectedBranch()))
      if (state.getPrInfoSeq() !== myPrSeq) return
      if (pr) {
        state.setCurrentPrNumber(pr.number)
        state.setCurrentPrTitle(pr.title)
        state.setCurrentPrBody(pr.body ?? '')
        state.setCurrentPrState(pr.state ?? null)
        // The comments, their resolved marks and the conversation are asked
        // now, together with the check report, not one after the other.
        const comments = loadExistingComments()
        loadDiscussion(repoPath, pr.number)
        const statusRollup = pr.statusCheckRollup ?? []
        const link = Object.assign(document.createElement('a'), { className: 'review-pr-link', textContent: reviewT('prTitle', { number: pr.number, title: pr.title }), href: '#' })
        link.addEventListener('click', e => { e.preventDefault(); openUrl(pr.url).catch(() => {}) })
        prMetaEl.append(link)

        const stateBadge = renderReviewPrStateBadge(pr.state, pr.mergedAt, 'review-pr-state')
        if (stateBadge) prMetaEl.append(stateBadge)

        // How the checks are doing is decided by `bento_review::pr`; here we only
        // pick what gets painted with that count.
        const report = await prCheckReport(statusRollup)
        state.setLastChecks({ checks: statusRollup, report })
        const ci = ciStateOf(report)
        if (ci) {
          const ciEl = Object.assign(document.createElement('span'), {
            className: `review-ci review-ci--${ci}`,
            textContent: reviewT(CI_LABEL[ci]),
          })
          ciEl.style.cursor = 'pointer'
          ciEl.addEventListener('click', e => { e.stopPropagation(); state.showCiPopover(ciEl) })
          prMetaEl.append(ciEl)
        }

        const dec = pr.reviewDecision ? decMap[pr.reviewDecision] : null
        if (dec) prMetaEl.append(Object.assign(document.createElement('span'), { className: `review-decision ${dec.cls}`, textContent: dec.text }))

        if (pr.body?.trim()) {
          prBodyEl.innerHTML = `<span class="review-pr-body-label">Description</span>${renderMarkdown(pr.body)}`
          prBodyEl.classList.remove('hidden')
        }
        commentBar.classList.remove('hidden')
        await comments
        // The PR picked is marked among the suggestions, if they are open.
        state.refreshSuggestions()
      }
    } catch { state.setCurrentPrState(null) }
  }

  const prIdentifier = (): string => {
    const currentPrNumber = state.getCurrentPrNumber()
    return currentPrNumber !== null ? String(currentPrNumber) : ghBranch(state.getSelectedBranch())
  }

  // ── Select branch ─────────────────────────────────────────────────────────
  const selectBranch = async (branch: string): Promise<void> => {
    state.setSelectedBranch(branch); state.setLoadingBranch(branch)
    state.refreshSuggestions()
    await Promise.all([loadDiff(), loadPrInfo()])
    if (state.getLoadingBranch() === branch) state.injectExistingComments()
  }

  // ── Submit PR review (with summary confirm) ───────────────────────────────
  const submitReview = async (event: 'APPROVE' | 'REQUEST_CHANGES'): Promise<void> => {
    const currentPrNumber = state.getCurrentPrNumber()
    if (currentPrNumber === null) return
    const body = commentInput.value.trim()
    const viewed = state.getViewedFiles().size
    const key = event === 'APPROVE' ? 'approveConfirm' : 'requestChangesConfirm'
    const msg = reviewT(key, { number: currentPrNumber, viewed, total: state.getTotalFiles(), comments: state.getExistingComments().length })
    if (!confirm(msg)) return
    approveBtn.disabled = true; requestChangesBtn.disabled = true
    try {
      await invoke<string>('gh_pr_submit_review', { path: state.getRepoPath(), prNumber: currentPrNumber, event, body })
      commentInput.value = ''
      state.showCommentStatus(reviewT('reviewSubmitted'))
      // What was just sent changes the PR: it is asked for afresh.
      prsKept.clear()
      await loadPrInfo()
      state.injectExistingComments()
    } catch (e) {
      state.showCommentStatus(String(e), true)
    } finally { approveBtn.disabled = false; requestChangesBtn.disabled = false }
  }

  // ── Load branches ─────────────────────────────────────────────────────────
  const loadBranches = async (): Promise<void> => {
    const repoPath = state.getRepoPath()
    if (!repoPath) return
    const [defaultBranch, branches, currentBranch] = await Promise.all([
      gitClient.defaultBranch(repoPath),
      gitClient.reviewBranches(repoPath),
      gitClient.currentBranch(repoPath),
    ])
    const allBranches = currentBranch
      ? [currentBranch, ...branches.filter(branch => branch !== currentBranch)]
      : branches
    state.setAllBranches(allBranches)
    state.setActiveLocalBranch(currentBranch)
    if (!state.getBaseBranch()) {
      // The core's rule, the one the CLI and the phone start from too.
      const baseBranch = await invoke<string>('review_default_base', { cwd: repoPath }).then(base => base || defaultBranch).catch(() => defaultBranch)
      state.setBaseBranch(baseBranch)
      branchInput.value = baseBranch
      localStorage.setItem(BASE_KEY, baseBranch)
    }
    state.refreshSuggestions()
    state.loadPrList()
    if (!state.getSelectedBranch() && currentBranch && currentBranch !== defaultBranch) {
      void selectBranch(currentBranch)
    }
  }

  // Opens `picked` in Review, from the folder button or the projects' list.
  const openRepo = async (picked: string): Promise<void> => {
    state.setRepoPath(picked); state.setBaseBranch(''); branchInput.value = ''
    state.setSelectedBranch(''); state.setActiveLocalBranch(''); state.setExistingComments([]); state.setTotalFiles(0)
    state.setFileTypeFilter('all'); state.setOpenPrs([]); state.setLastFiles([]); state.setLastChecks(null)
    localStorage.setItem(REPO_KEY, picked)
    diffView.replaceChildren(); filterBar.classList.add('hidden')
    diffSearchInput.classList.add('hidden'); prBodyEl.classList.add('hidden')
    commentBar.classList.add('hidden'); viewedCounterEl.classList.add('hidden')
    commentNavWrap.classList.add('hidden')
    await loadBranches()
  }

  const pickRepo = async (): Promise<void> => {
    const picked = await pickFolder({ directory: true, multiple: false }).catch(() => null)
    if (!picked || typeof picked !== 'string') return
    await openRepo(picked)
  }

  return { loadDiff, refreshDiff, loadPrInfo, loadExistingComments, selectBranch, submitReview, loadBranches, pickRepo, openRepo, prIdentifier }
}
