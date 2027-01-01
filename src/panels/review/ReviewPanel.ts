import { noticeIn, wireBranchViews } from './reviewBranchViews'
import { buildReviewWorktrees, reviewProjects } from './reviewWorktrees'
import { invoke } from '@tauri-apps/api/core'
import { open as openUrl } from '@tauri-apps/plugin-shell'
import { icon } from '../../ui/helpers/icons'
import { reviewT } from './i18n'
import { createCollapsibleSidebar } from '../../ui/collapsibleSidebar'
import { buildReviewAgentControls } from './ReviewAgentControls'
import { buildReviewCommentBubble, buildReviewLineForm } from './ReviewCommentBubble'
import { buildReviewTargetPicker } from './reviewTargetPicker'
import { buildReviewFoot, buildReviewSettings } from './reviewSidebar'
import { renderReviewSummary } from './reviewSummary'
import { buildCommentBar, buildEmptyState, buildReviewDrawer } from './ReviewPanelViews'
import { buildReviewLocalState } from './reviewLocalState'
import { buildReviewNavigation } from './reviewNavigation'
import { showReviewCiPopover, type CiChecks } from './reviewCiPopover'
import { buildReviewDiffView } from './ReviewDiffView'
import { buildReviewDataLoader } from './reviewDataLoader'
import { buildReviewAiRun } from './reviewAiRun'
import { buildReviewRunsController } from './reviewRunsController'
import { buildReviewProjectSelect, REPO_KEY } from './reviewProject'
import { createReviewTerminalDock } from './reviewTerminalDock'
import { buildReviewDrawerActions } from './reviewDrawerActions'
import { markZoomRegion } from '../../ui/helpers/zoomRegions'
import type { GhComment, GhPr, FileTypeFilter, ReviewChangeFile } from './reviewFormat'
import {
  describeReviewPrState,
  describeReviewNoBranchChanges,
  filterReviewPrs,
} from './reviewFormat'

export {
  describeReviewPrState,
  describeReviewNoBranchChanges,
  filterReviewPrs,
}

const BASE_KEY = 'bento.review.base'

export function createReviewPanel(sessionPath?: string): { element: HTMLElement; dispose?: () => void; onVisibilityChange?: (visible: boolean) => void } {
  const root = document.createElement('div')
  root.className = 'review-panel'

  // Bug fix: use || so empty string from ctx.projectPath falls through to localStorage
  let repoPath: string = (sessionPath || localStorage.getItem(REPO_KEY)) ?? ''
  let baseBranch = localStorage.getItem(BASE_KEY) ?? ''
  let selectedBranch = ''
  let activeLocalBranch = ''
  let allBranches: string[] = []
  let currentPrNumber: number | null = null
  let intervalId: ReturnType<typeof setInterval> | null = null
  let autoRefresh = false
  let panelVisible = true
  let existingComments: GhComment[] = []
  let loadingBranch = ''
  let openPrs: GhPr[] = []
  let fileTypeFilter: FileTypeFilter = 'all'
  let totalFiles = 0
  let treeView = false
  let splitView = false
  let lastFiles: ReviewChangeFile[] = []
  let lastChecks: CiChecks | null = null
  let resolvedComments: Set<number> = new Set()
  let discSeq = 0
  let prInfoSeq = 0
  let currentPrTitle = ''
  let currentPrBody = ''
  let currentPrState: string | null = null

  // ── Controls (mounted inside the collapsible sidebar below) ─────────────────
  const baseLabel = Object.assign(document.createElement('span'), { className: 'review-base-label', textContent: reviewT('baseBranch') })
  const branchWrap = document.createElement('div')
  branchWrap.className = 'review-branch-wrap'
  const branchInput = Object.assign(document.createElement('input'), {
    className: 'review-branch-input', type: 'text', value: baseBranch, placeholder: 'origin/main',
  })
  const branchDropdown = document.createElement('div')
  branchDropdown.className = 'review-branch-dropdown hidden'
  branchWrap.append(branchInput, branchDropdown)

  const mkIconBtn = (cls: string, title: string, ic: string): HTMLButtonElement =>
    Object.assign(document.createElement('button'), { className: `review-icon-btn ${cls}`.trim(), title, innerHTML: icon(ic) })

  const refreshBtn = mkIconBtn('review-refresh-btn', reviewT('refresh'), 'refresh')
  const openPageBtn = mkIconBtn('', reviewT('openPage'), 'globe')
  const prepareEnvBtn = mkIconBtn('', reviewT('prepareEnvironment'), 'docker')
  const autoBtn = mkIconBtn('', reviewT('autoRefresh'), 'eye')
  const expandAllBtn = mkIconBtn('', reviewT('expandAll'), 'chevron-down')
  const collapseAllBtn = mkIconBtn('', reviewT('collapseAll'), 'chevron-up')
  const treeViewBtn = mkIconBtn('', reviewT('treeView'), 'list')
  const splitViewBtn = mkIconBtn('', 'Split view', 'diff')
  const copyDiffBtn = mkIconBtn('', reviewT('copyDiff'), 'copy')
  // Re-open the last saved review for the selected branch (survives crash/reload).
  const reviewLastBtn = mkIconBtn('', 'Open last saved review', 'bookmark')

  const commentNavWrap = document.createElement('div')
  commentNavWrap.className = 'review-comment-nav hidden'
  const prevCommentBtn = mkIconBtn('', reviewT('prevComment'), 'arrow-left')
  const nextCommentBtn = mkIconBtn('', reviewT('nextComment'), 'arrow-right')
  commentNavWrap.append(prevCommentBtn, nextCommentBtn)

  const viewedCounterEl = Object.assign(document.createElement('span'), { className: 'review-viewed-counter hidden' })

  const {
    reviewAgentSelect,
    reviewCompareAgentsToggle,
    reviewCompareAgentsLabel,
    reviewAgentHint,
    reviewSecondaryRow,
    reviewTertiaryRow,
    reviewAgentBadge,
    selectedReviewAgents,
  } = buildReviewAgentControls()

  // ── Body: collapsible sidebar (all controls + lists) + free detail ──────────
  const body = document.createElement('div')
  body.className = 'review-body'

  const cs = createCollapsibleSidebar({
    storageKey: 'bento.review.sidebar',
    title: reviewT('title'),
    defaultWidth: 240,
    minWidth: 180,
    minRemaining: 420,
    container: body,
  })
  // Fixed controls/tabs on top, scrolling branch/PR list below.
  Object.assign(cs.list.style, { overflow: 'hidden', display: 'flex', flexDirection: 'column', minHeight: '0' })

  // The review's settings, behind the gear as Tasks keeps its own: the base,
  // the agents, refreshing on its own and the last review saved.
  const baseRow = document.createElement('div')
  baseRow.className = 'review-base-row'
  baseRow.append(baseLabel, branchWrap)
  const tools = Object.assign(document.createElement('div'), { className: 'review-settings-tools' })
  tools.append(autoBtn, reviewLastBtn, reviewAgentBadge)
  const settings = buildReviewSettings([baseRow, reviewAgentSelect, reviewCompareAgentsLabel, reviewAgentHint, reviewSecondaryRow, reviewTertiaryRow, tools])
  cs.actions.append(settings.button, openPageBtn, prepareEnvBtn, refreshBtn)

  // Every project's reviews, as Tasks lists the tasks: several at once, each
  // shown (its project opened, its report, its terminal) when picked.
  const runsController = buildReviewRunsController({
    getRepoPath: () => repoPath,
    showRun: run => aiRun.showRun(run),
    showTerminal: (task, ptyId) => { void terminalDock.show(task, ptyId) },
    openProject: project => { void openRepo(project) },
    onSummary: summary => { foot.progress.replaceChildren(...renderReviewSummary(summary)); void reviewWorktrees.refresh() },
  })
  // The worktrees its reviews made: listed here, never in Tasks.
  const reviewWorktrees = buildReviewWorktrees({
    projects: () => reviewProjects(repoPath),
    openPage: (worktree, label) => { reviewEnvironment.close(); void reviewPage.openWorktree(worktree, label) },
    openEnvironment: (worktree, label) => { reviewPage.close(); void reviewEnvironment.open(worktree, label) },
    pick: (project, branch) => { void (project === repoPath ? Promise.resolve() : openRepo(project)).then(() => pickBranch(branch)) },
  })
  cs.list.append(settings.panel, runsController.element, reviewWorktrees.element)
  void reviewWorktrees.refresh()

  // At the foot, as Tasks: the project, what to review and the ★ that
  // launches it, the bars; the diff's tools under them keep the detail free.
  const projectSelect = buildReviewProjectSelect({ getRepoPath: () => repoPath, openRepo: repo => { void openRepo(repo) } })
  const foot = buildReviewFoot({ getRepoPath: () => repoPath, pickRepo: () => { void pickRepo() }, projectSelect: projectSelect.element })
  const aiReviewBtn = foot.launchBtn
  const viewTools = document.createElement('div')
  viewTools.className = 'review-view-tools'
  viewTools.append(expandAllBtn, collapseAllBtn, treeViewBtn, splitViewBtn, copyDiffBtn, commentNavWrap, viewedCounterEl)
  cs.footer.append(...foot.rows, viewTools)

  const detail = document.createElement('div')
  detail.className = 'review-detail'

  const diffSearchInput = Object.assign(document.createElement('input'), {
    className: 'review-diff-search hidden', type: 'search', placeholder: reviewT('searchDiff'),
  })
  const filterBar = document.createElement('div')
  filterBar.className = 'review-filter-bar hidden'
  const diffView = document.createElement('div')
  diffView.className = 'review-diff-view'
  const { commentBar, prMetaEl, prBodyEl, discussionEl, commentInput, commentBtn, approveBtn, requestChangesBtn, commentStatus } = buildCommentBar()
  const { reviewDrawer, reviewDrawerMeta, reviewDrawerBody, reviewDrawerCloseBtn, reviewHistoryBtn } = buildReviewDrawer()
  const { emptyState, emptyOpenBtn } = buildEmptyState()

  detail.append(diffSearchInput, filterBar, diffView, commentBar)
  // Third column, not an overlay: the report is read against the code it is
  // about, and covering that code to show it defeats the point.
  // The terminals of the task a review is done in, as the Tasks panel docks them.
  const terminalDock = createReviewTerminalDock(body)
  body.append(cs.element, cs.resizer, detail, reviewDrawer, terminalDock.resizer, terminalDock.element)
  // Each column zooms on its own with Cmd + / - / 0.
  markZoomRegion(cs.element, 'review.sidebar')
  markZoomRegion(detail, 'review.center')
  markZoomRegion(reviewDrawer, 'review.report')
  markZoomRegion(terminalDock.element, 'review.dock')
  root.append(body)

  // ── Helpers ───────────────────────────────────────────────────────────────
  const showNoRepo = (): void => { diffView.replaceChildren(emptyState) }

  const showSentLink = (el: HTMLElement, url: string): void => {
    el.replaceChildren()
    el.className = 'review-comment-status review-comment-ok'
    if (url) {
      const a = Object.assign(document.createElement('a'), { className: 'review-pr-link', textContent: reviewT('commentSent') + ' →', href: '#' })
      a.addEventListener('click', e => { e.preventDefault(); openUrl(url).catch(() => {}) })
      el.append(a)
    } else {
      el.textContent = reviewT('commentSent')
    }
  }

  const { showReviewDrawer, hideReviewDrawer, openSavedReview, showReviewHistory } = buildReviewDrawerActions(
    { reviewDrawer, reviewDrawerMeta, reviewDrawerBody, diffView },
    { getRepoPath: () => repoPath, getSelectedBranch: () => selectedBranch },
  )
  reviewDrawerCloseBtn.addEventListener('click', hideReviewDrawer)
  reviewLastBtn.addEventListener('click', () => { void openSavedReview() })
  reviewHistoryBtn.addEventListener('click', () => { void showReviewHistory() })

  const showCommentStatus = (text: string, isError = false): void => {
    commentStatus.textContent = text
    commentStatus.className = `review-comment-status ${isError ? 'review-comment-err' : 'review-comment-ok'}`
    setTimeout(() => { commentStatus.textContent = ''; commentStatus.className = 'review-comment-status' }, isError ? 5000 : 3000)
  }
  // ── Local state, navigation and checks ────────────────────────────────────
  const { getViewedFiles, loadViewedFiles, setFileViewed, updateViewedCounter } =
    buildReviewLocalState({
      repoPath: () => repoPath,
      selectedBranch: () => selectedBranch,
      currentPrNumber: () => currentPrNumber,
      totalFiles: () => totalFiles,
      viewedCounterEl,
    })

  const { updateCommentNav, resetFocusedFile, navigateComment, handleKeydown } =
    buildReviewNavigation({ diffView, commentNavWrap, getViewedFiles })

  const onKeydown = (e: KeyboardEvent): void => handleKeydown(e, root.isConnected)
  document.addEventListener('keydown', onKeydown)

  const showCiPopover = (anchor: HTMLElement): void => { if (lastChecks) showReviewCiPopover(root, lastChecks, anchor) }

  // ── Comment bubble (edit/delete/reply) ────────────────────────────────────
  const commentActions = {
    repoPath: () => repoPath,
    currentPrNumber: () => currentPrNumber,
    isResolved: (id: number) => resolvedComments.has(id),
    // To GitHub: resolving a conversation is its own mark, which the whole
    // team sees, and not a note each client keeps on its own.
    setResolved: (id: number, resolved: boolean) => {
      void invoke('review_pr_thread_resolve', {
        cwd: repoPath, pr: currentPrNumber, commentId: id, resolved,
      })
        .then(async () => { await loadExistingComments(); injectExistingComments() })
        .catch((e: unknown) => { console.error(e) })
    },
    refresh: async () => { await loadExistingComments(); injectExistingComments() },
  }
  const buildCommentBubble = (c: GhComment): HTMLElement => buildReviewCommentBubble(c, commentActions)

  const { refreshSuggestions, loadPrList, pickBranch } = buildReviewTargetPicker(
    { targetInput: foot.targetInput, suggestions: foot.suggestions, branchInput, branchDropdown },
    {
      repoPath: () => repoPath,
      allBranches: () => allBranches,
      selectedBranch: () => selectedBranch,
      baseBranch: () => baseBranch,
      setBaseBranch: value => { baseBranch = value; localStorage.setItem(BASE_KEY, baseBranch) },
      openPrs: () => openPrs,
      setOpenPrs: prs => { openPrs = prs },
      currentPrNumber: () => currentPrNumber,
      selectBranch: branch => { reviewPage.close(); reviewEnvironment.close(); return selectBranch(branch) },
      loadDiff: () => loadDiff(),
    },
  )

  // ── Inline comment form (with draft) ─────────────────────────────────────
  const lineFormActions = {
    repoPath: () => repoPath,
    selectedBranch: () => selectedBranch,
    currentPrNumber: () => currentPrNumber,
    refresh: async () => { await loadExistingComments(); injectExistingComments() },
    showSentLink,
  }
  const makeLineForm = (filePath: string, line: number, startLine?: number): HTMLElement =>
    buildReviewLineForm(filePath, line, startLine, lineFormActions)

  const { renderFiles, injectExistingComments } = buildReviewDiffView(
    { diffView, diffSearchInput, filterBar },
    {
      getLastFiles: () => lastFiles,
      getTreeView: () => treeView,
      getSplitView: () => splitView,
      getExistingComments: () => existingComments,
      getFileTypeFilter: () => fileTypeFilter,
      setFileTypeFilter: value => { fileTypeFilter = value },
      resetFocusedFileIdx: resetFocusedFile,
      getViewedFiles,
      setFileViewed,
      repoPath: () => repoPath,
      getCurrentPrNumber: () => currentPrNumber,
      getPrIdentifier: () => prIdentifier(),
      buildCommentBubble,
      makeLineForm,
      updateCommentNav,
      showSentLink,
    },
  )

  const { loadDiff, refreshDiff, loadExistingComments, selectBranch, submitReview, loadBranches, pickRepo, openRepo, prIdentifier } = buildReviewDataLoader(
    { filterBar, diffSearchInput, diffView, prMetaEl, prBodyEl, discussionEl, commentBar, branchInput, viewedCounterEl, commentNavWrap, commentInput, approveBtn, requestChangesBtn },
    {
      getRepoPath: () => repoPath,
      setRepoPath: v => { repoPath = v; foot.updateRepo(); void runsController.refresh(); void projectSelect.refresh() },
      getBaseBranch: () => baseBranch,
      setBaseBranch: v => { baseBranch = v },
      getSelectedBranch: () => selectedBranch,
      setSelectedBranch: v => { selectedBranch = v },
      getActiveLocalBranch: () => activeLocalBranch,
      setActiveLocalBranch: v => { activeLocalBranch = v },
      setAllBranches: v => { allBranches = v },
      getCurrentPrNumber: () => currentPrNumber,
      setCurrentPrNumber: v => { currentPrNumber = v },
      getExistingComments: () => existingComments,
      setExistingComments: v => { existingComments = v },
      getLoadingBranch: () => loadingBranch,
      setLoadingBranch: v => { loadingBranch = v },
      setOpenPrs: v => { openPrs = v },
      setFileTypeFilter: v => { fileTypeFilter = v },
      getTotalFiles: () => totalFiles,
      setTotalFiles: v => { totalFiles = v },
      setLastFiles: v => { lastFiles = v },
      setLastChecks: checks => { lastChecks = checks },
      setResolvedComments: v => { resolvedComments = v },
      nextDiscSeq: () => ++discSeq,
      getDiscSeq: () => discSeq,
      nextPrInfoSeq: () => ++prInfoSeq,
      getPrInfoSeq: () => prInfoSeq,
      setCurrentPrTitle: v => { currentPrTitle = v },
      setCurrentPrBody: v => { currentPrBody = v },
      getCurrentPrState: () => currentPrState,
      setCurrentPrState: v => { currentPrState = v },
      getViewedFiles,
      loadViewedFiles,
      refreshSuggestions,
      loadPrList,
      renderFiles,
      injectExistingComments,
      updateViewedCounter,
      showCommentStatus,
      showCiPopover,
    },
  )

  // ── Event handlers ────────────────────────────────────────────────────────
  commentBtn.addEventListener('click', async () => {
    const body = commentInput.value.trim()
    if (!body) { commentInput.focus(); return }
    commentBtn.disabled = true
    try {
      const url = await invoke<string>('gh_pr_comment', { path: repoPath, branch: prIdentifier(), body })
      commentInput.value = ''; showSentLink(commentStatus, url)
    } catch (e) { showCommentStatus(String(e), true) }
    finally { commentBtn.disabled = false }
  })

  approveBtn.addEventListener('click', () => { submitReview('APPROVE') })
  requestChangesBtn.addEventListener('click', () => { submitReview('REQUEST_CHANGES') })
  expandAllBtn.addEventListener('click', () =>
    diffView.querySelectorAll<HTMLDetailsElement>('.review-file-detail').forEach(d => { d.open = true })
  )
  collapseAllBtn.addEventListener('click', () =>
    diffView.querySelectorAll<HTMLDetailsElement>('.review-file-detail').forEach(d => { d.open = false })
  )
  prevCommentBtn.addEventListener('click', () => navigateComment(-1))
  nextCommentBtn.addEventListener('click', () => navigateComment(1))
  treeViewBtn.addEventListener('click', () => {
    treeView = !treeView
    treeViewBtn.classList.toggle('review-icon-btn--active', treeView)
    treeViewBtn.title = treeView ? reviewT('listView') : reviewT('treeView')
    if (lastFiles.length) { renderFiles(); injectExistingComments() }
  })
  splitViewBtn.addEventListener('click', () => {
    splitView = !splitView
    splitViewBtn.classList.toggle('review-icon-btn--active', splitView)
    splitViewBtn.title = reviewT(splitView ? 'unifiedView' : 'splitView')
    if (lastFiles.length) { renderFiles(); injectExistingComments() }
  })
  copyDiffBtn.addEventListener('click', () => {
    if (!lastFiles.length) return
    const text = lastFiles.map(f => f.chunk).join('\n')
    navigator.clipboard.writeText(text).then(() => {
      copyDiffBtn.title = reviewT('copiedExclaim')
      setTimeout(() => { copyDiffBtn.title = reviewT('copyDiff') }, 2000)
    }).catch(() => {})
  })

  const setAutoRefresh = (on: boolean): void => {
    autoRefresh = on
    autoBtn.classList.toggle('review-icon-btn--active', on)
    if (intervalId) { clearInterval(intervalId); intervalId = null }
    // Quietly: redrawn only when the diff changed (`refreshDiff`).
    if (on && panelVisible) intervalId = setInterval(() => { if (selectedBranch) void refreshDiff() }, 5000)
  }

  emptyOpenBtn.addEventListener('click', pickRepo)
  refreshBtn.addEventListener('click', () => { loadBranches(); void reviewWorktrees.refresh(); if (selectedBranch) loadDiff() })
  autoBtn.addEventListener('click', () => setAutoRefresh(!autoRefresh))
  const { page: reviewPage, environment: reviewEnvironment } = wireBranchViews({
    selection: {
      getRepoPath: () => repoPath, getSelectedBranch: () => selectedBranch, tell: noticeIn(diffView),
    },
    detail, openPageBtn, prepareEnvBtn, onWorktree: () => { void reviewWorktrees.refresh() },
  })

  const aiRun = buildReviewAiRun(
    { aiReviewBtn, reviewCompareAgentsToggle, reviewDrawer, reviewDrawerMeta, reviewDrawerBody, diffView },
    {
      getRepoPath: () => repoPath,
      getSelectedBranch: () => selectedBranch,
      getBaseBranch: () => baseBranch,
      getLastFiles: () => lastFiles,
      getCurrentPrNumber: () => currentPrNumber,
      getCurrentPrTitle: () => currentPrTitle,
      getCurrentPrBody: () => currentPrBody,
      selectedReviewAgents,
      showReviewDrawer,
      onStarted: runId => { void runsController.select(runId) },
      showTerminal: (task, ptyId) => { void terminalDock.show(task, ptyId) },
      showTerminalReport: report => terminalDock.showReport(report),
      mkIconBtn,
    },
  )
  aiReviewBtn.addEventListener('click', () => { void aiRun.handleAiReviewClick() })

  // ── Init ──────────────────────────────────────────────────────────────────
  // Outside a repository (the home folder, say) Review starts on the project
  // picked last, or the first registered, as Tasks does.
  const openedOn = repoPath
  if (!openedOn) showNoRepo()
  void projectSelect.start().then(repo => {
    if (!repo || repo !== openedOn) return
    diffView.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-no-changes', textContent: reviewT('selectBranch') }))
    void loadBranches()
  })

  return {
    element: root,
    dispose: () => {
      if (intervalId) clearInterval(intervalId)
      // Leaving the panel leaves the reviews running in the daemon.
      aiRun.dispose()
      runsController.dispose()
      projectSelect.dispose()
      terminalDock.dispose()
      reviewPage.dispose()
      reviewEnvironment.close()
      document.removeEventListener('keydown', onKeydown)
    },
    onVisibilityChange: (visible: boolean) => {
      panelVisible = visible
      if (!visible && intervalId) { clearInterval(intervalId); intervalId = null }
      else if (visible && autoRefresh && !intervalId) intervalId = setInterval(() => { if (selectedBranch) void refreshDiff() }, 5000)
    },
  }
}
