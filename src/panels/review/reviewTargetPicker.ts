import { invoke } from '@tauri-apps/api/core'
import { reviewT } from './i18n'
import { filterReviewPrs, type GhPr } from './reviewFormat'

// What to review, picked at the foot of the sidebar as Tasks names a new
// task: one input that suggests the project's open PRs and its branches.
// Picking one opens it in the center, as the lists of branches and PRs did;
// the ★ beside it launches its review. The base branch, a setting of the
// review, keeps its own input with its own suggestions.

// The branch to compare for a PR's head or base, out of the ones listed: the
// core's rule (`bento_review::branches::branch_for`), the CLI's too.
const branchFor = (branches: string[], reference: string): Promise<string> =>
  invoke<string>('review_branch_for', { branches, reference })

/** Branches suggested at most: forty-five branches are not a list to read. */
const MAX_BRANCHES = 50
const MAX_BASES = 20

export interface ReviewTargetRefs {
  targetInput: HTMLInputElement
  suggestions: HTMLElement
  branchInput: HTMLInputElement
  branchDropdown: HTMLElement
}

export interface ReviewTargetState {
  repoPath: () => string
  allBranches: () => string[]
  selectedBranch: () => string
  baseBranch: () => string
  setBaseBranch: (value: string) => void
  openPrs: () => GhPr[]
  setOpenPrs: (prs: GhPr[]) => void
  currentPrNumber: () => number | null
  selectBranch: (branch: string) => void
  loadDiff: () => void
}

export interface ReviewTargetPicker {
  /** The branches or the PRs changed: the suggestions follow while they are open. */
  refreshSuggestions: () => void
  loadPrList: () => Promise<void>
  renderBaseDropdown: () => void
  /** Chooses a branch as picking it from the suggestions does. */
  pickBranch: (branch: string) => void
}

// An empty query lets every branch through; otherwise a case-insensitive substring match.
function matchesQuery(branch: string, lowerQuery: string): boolean {
  if (!lowerQuery) return true
  return branch.toLowerCase().includes(lowerQuery)
}

function suggestion(kind: 'pr' | 'branch', text: string, active: boolean, onPick: () => void): HTMLElement {
  const item = Object.assign(document.createElement('div'), { className: `review-target-item${active ? ' review-target-item--active' : ''}`, textContent: text, title: text })
  item.dataset.kind = kind
  // Picked on mousedown: on click the input's blur has closed the list first.
  item.addEventListener('mousedown', event => { event.preventDefault(); onPick() })
  return item
}

export function buildReviewTargetPicker(refs: ReviewTargetRefs, state: ReviewTargetState): ReviewTargetPicker {
  const { targetInput, suggestions, branchInput, branchDropdown } = refs
  let isOpen = false

  const close = (): void => {
    isOpen = false
    suggestions.classList.add('hidden')
  }

  // Opening a PR compares its head against its base, both as the core names them.
  const openPr = async (pr: GhPr): Promise<void> => {
    const branches = state.allBranches()
    const [branch, prBase] = await Promise.all([branchFor(branches, pr.headRefName), branchFor(branches, pr.baseRefName)])
    state.setBaseBranch(prBase)
    branchInput.value = prBase
    state.selectBranch(branch)
  }

  const pickBranch = (branch: string): void => {
    targetInput.value = branch
    close()
    state.selectBranch(branch)
  }

  const pickPr = (pr: GhPr): void => {
    targetInput.value = `#${pr.number} ${pr.title}`
    close()
    void openPr(pr)
  }

  const render = (): void => {
    const query = targetInput.value.trim()
    const items: HTMLElement[] = []
    for (const pr of filterReviewPrs(state.openPrs(), query)) {
      items.push(suggestion('pr', `#${pr.number} ${pr.title}`, state.currentPrNumber() === pr.number, () => pickPr(pr)))
    }
    let branches = 0
    for (const branch of state.allBranches()) {
      if (branches === MAX_BRANCHES) break
      if (!matchesQuery(branch, query.toLowerCase())) continue
      items.push(suggestion('branch', branch, branch === state.selectedBranch(), () => pickBranch(branch)))
      branches++
    }
    if (!items.length) items.push(Object.assign(document.createElement('div'), { className: 'review-target-empty', textContent: reviewT('noMatchingTargets') }))
    suggestions.replaceChildren(...items)
    isOpen = true
    suggestions.classList.remove('hidden')
  }

  const refreshSuggestions = (): void => { if (isOpen) render() }

  const loadPrList = async (): Promise<void> => {
    if (!state.repoPath()) return
    try {
      state.setOpenPrs(await invoke<GhPr[]>('gh_pr_list_open', { path: state.repoPath() }))
    } catch { state.setOpenPrs([]) }
    refreshSuggestions()
  }

  // ── Base dropdown ─────────────────────────────────────────────────────────
  const renderBaseDropdown = (): void => {
    const q = branchInput.value.toLowerCase()
    const items: HTMLElement[] = []
    for (const b of state.allBranches()) {
      if (items.length === MAX_BASES) break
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

  targetInput.addEventListener('focus', render)
  targetInput.addEventListener('input', render)
  targetInput.addEventListener('blur', () => setTimeout(close, 150))
  targetInput.addEventListener('keydown', e => { if (e.key === 'Escape') close() })
  branchInput.addEventListener('focus', renderBaseDropdown)
  branchInput.addEventListener('input', renderBaseDropdown)
  branchInput.addEventListener('blur', () => setTimeout(() => branchDropdown.classList.add('hidden'), 150))
  branchInput.addEventListener('keydown', e => {
    if (e.key === 'Escape') { branchDropdown.classList.add('hidden'); return }
    if (e.key !== 'Enter') return
    branchDropdown.classList.add('hidden')
    const next = branchInput.value.trim().replace(':', '/')
    branchInput.value = next
    if (!next || next === state.baseBranch()) return
    state.setBaseBranch(next)
    if (state.selectedBranch()) state.loadDiff()
  })

  return { refreshSuggestions, loadPrList, renderBaseDropdown, pickBranch }
}
