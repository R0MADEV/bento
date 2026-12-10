import { invoke } from '@tauri-apps/api/core'
import { reviewT } from './i18n'
import { renderReviewPrStateBadge, filterReviewPrs, type GhPr, type SidebarMode } from './reviewFormat'

// The branch to compare for a PR's head or base, out of the ones listed: the
// core's rule (`bento_review::branches::branch_for`), the CLI's too.
const branchFor = (branches: string[], reference: string): Promise<string> =>
  invoke<string>('review_branch_for', { branches, reference })

export interface ReviewSidebarRefs {
  branchSearch: HTMLInputElement
  branchList: HTMLElement
  prList: HTMLElement
  branchesTab: HTMLButtonElement
  prsTab: HTMLButtonElement
  branchInput: HTMLInputElement
  branchDropdown: HTMLElement
}

export interface ReviewSidebarState {
  repoPath: () => string
  allBranches: () => string[]
  selectedBranch: () => string
  baseBranch: () => string
  setBaseBranch: (value: string) => void
  sidebarMode: () => SidebarMode
  setSidebarModeState: (mode: SidebarMode) => void
  openPrs: () => GhPr[]
  setOpenPrs: (prs: GhPr[]) => void
  currentPrNumber: () => number | null
  selectBranch: (branch: string) => void
  loadDiff: () => void
}

export interface ReviewSidebarLists {
  renderBranchList: () => void
  renderPrList: () => void
  loadPrList: () => Promise<void>
  setSidebarMode: (mode: SidebarMode) => void
  renderBaseDropdown: () => void
}

// An empty query lets every branch through; otherwise a case-insensitive substring match.
function matchesQuery(branch: string, lowerQuery: string): boolean {
  if (!lowerQuery) return true
  return branch.toLowerCase().includes(lowerQuery)
}

export function buildReviewSidebarLists(refs: ReviewSidebarRefs, state: ReviewSidebarState): ReviewSidebarLists {
  const { branchSearch, branchList, prList, branchesTab, prsTab, branchInput, branchDropdown } = refs

  // ── Sidebar: branches ─────────────────────────────────────────────────────
  const renderBranchList = (): void => {
    const q = branchSearch.value.toLowerCase()
    const items: HTMLElement[] = []
    for (const b of state.allBranches()) {
      if (items.length === 50) break
      if (!matchesQuery(b, q)) continue
      const item = Object.assign(document.createElement('div'), {
        className: `review-branch-item${b === state.selectedBranch() ? ' review-branch-item--active' : ''}`,
        textContent: b, title: b,
      })
      item.addEventListener('click', () => { state.selectBranch(b) })
      items.push(item)
    }
    branchList.replaceChildren(...items)
  }

  // ── Sidebar: PR list ──────────────────────────────────────────────────────
  // Opening a PR compares its head against its base, both as the core names them.
  const openPr = async (pr: GhPr): Promise<void> => {
    const branches = state.allBranches()
    const [branch, prBase] = await Promise.all([branchFor(branches, pr.headRefName), branchFor(branches, pr.baseRefName)])
    state.setBaseBranch(prBase)
    branchInput.value = prBase
    state.selectBranch(branch)
  }

  const renderPrList = (): void => {
    const openPrsList = state.openPrs()
    const visiblePrs = filterReviewPrs(openPrsList, branchSearch.value)
    if (!openPrsList.length) {
      prList.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-pr-list-empty', textContent: reviewT('noPrs') }))
      return
    }
    if (!visiblePrs.length) {
      prList.replaceChildren(Object.assign(document.createElement('div'), { className: 'review-pr-list-empty', textContent: reviewT('noMatchingPrs') }))
      return
    }
    const items: HTMLElement[] = []
    for (const pr of visiblePrs) {
      const item = document.createElement('div')
      item.className = `review-pr-item${state.currentPrNumber() === pr.number ? ' review-pr-item--active' : ''}`
      item.append(
        Object.assign(document.createElement('div'), { className: 'review-pr-item-title', textContent: `#${pr.number} ${pr.title}` }),
        Object.assign(document.createElement('div'), { className: 'review-pr-item-author', textContent: pr.author.login }),
      )
      const stateBadge = renderReviewPrStateBadge(pr.state, pr.mergedAt, 'review-pr-item-state')
      if (stateBadge) item.append(stateBadge)
      item.addEventListener('click', () => { void openPr(pr) })
      items.push(item)
    }
    prList.replaceChildren(...items)
  }

  const loadPrList = async (): Promise<void> => {
    if (!state.repoPath()) return
    try {
      const prs = await invoke<GhPr[]>('gh_pr_list_open', { path: state.repoPath() })
      state.setOpenPrs(prs)
      if (state.sidebarMode() === 'prs') renderPrList()
    } catch { state.setOpenPrs([]) }
  }

  const setSidebarMode = (mode: SidebarMode): void => {
    state.setSidebarModeState(mode)
    branchesTab.classList.toggle('review-tab--active', mode === 'branches')
    prsTab.classList.toggle('review-tab--active', mode === 'prs')
    branchList.classList.toggle('hidden', mode === 'prs')
    prList.classList.toggle('hidden', mode === 'branches')
    if (mode === 'prs') { renderPrList(); if (!state.openPrs().length) loadPrList() }
  }

  // ── Base dropdown ─────────────────────────────────────────────────────────
  const renderBaseDropdown = (): void => {
    const q = branchInput.value.toLowerCase()
    const items: HTMLElement[] = []
    for (const b of state.allBranches()) {
      if (items.length === 20) break
      if (!matchesQuery(b, q)) continue
      const item = Object.assign(document.createElement('div'), {
        className: `review-branch-option${b === state.baseBranch() ? ' review-branch-option--active' : ''}`, textContent: b,
      })
      item.addEventListener('mousedown', e => {
        e.preventDefault()
        state.setBaseBranch(b)
        branchInput.value = b
        branchDropdown.classList.add('hidden')
        if (state.selectedBranch()) state.loadDiff()
      })
      items.push(item)
    }
    branchDropdown.replaceChildren(...items)
    branchDropdown.classList.toggle('hidden', items.length === 0)
  }

  branchSearch.addEventListener('input', () => {
    if (state.sidebarMode() === 'prs') { renderPrList(); return }
    renderBranchList()
  })
  branchesTab.addEventListener('click', () => setSidebarMode('branches'))
  prsTab.addEventListener('click', () => setSidebarMode('prs'))
  branchInput.addEventListener('focus', renderBaseDropdown)
  branchInput.addEventListener('input', renderBaseDropdown)
  branchInput.addEventListener('blur', () => setTimeout(() => branchDropdown.classList.add('hidden'), 150))
  branchInput.addEventListener('keydown', e => {
    if (e.key === 'Escape') { branchDropdown.classList.add('hidden'); return }
    if (e.key === 'Enter') {
      branchDropdown.classList.add('hidden')
      const next = branchInput.value.trim().replace(':', '/')
      branchInput.value = next
      if (next && next !== state.baseBranch()) {
        state.setBaseBranch(next)
        if (state.selectedBranch()) state.loadDiff()
      }
    }
  })

  return { renderBranchList, renderPrList, loadPrList, setSidebarMode, renderBaseDropdown }
}
