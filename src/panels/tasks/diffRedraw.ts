// A diff on screen is refreshed every few seconds, and replacing it replaces
// the commit box with it. It is redrawn only when the diff changed, and never
// under a commit message being written: the rebase's edit step put the
// original subject back over what the user was typing.

export interface CommitDraft {
  value: string
  /** What the box started with: a rebase's edit step starts with the subject. */
  initial: string
  isFocused: boolean
}

export function shouldRedraw(shown: string, fresh: string | null, draft: CommitDraft | null): boolean {
  if (fresh === null || fresh === shown) return false
  if (!draft) return true
  const isBeingWritten = draft.isFocused || draft.value !== draft.initial
  return !isBeingWritten
}

/// The commit box under `root`, as `shouldRedraw` reads it.
export function commitDraftIn(root: ParentNode, initial: string): CommitDraft | null {
  const box = root.querySelector<HTMLInputElement>('[data-testid="tasks-commit-message"]')
  if (!box) return null
  return { value: box.value, initial, isFocused: document.activeElement === box }
}

/// Whether files or hunks are picked for a commit under `root`. The picks are
/// kept by hunk position, so a redraw under them would forget them or, worse,
/// leave them pointing at other hunks of the fresh diff: it waits instead.
export function isPicking(root: ParentNode): boolean {
  const checks = root.querySelectorAll<HTMLInputElement>('.tasks-diff-check, .tasks-hunk-check')
  for (const check of checks) {
    if (check.checked || check.indeterminate) return true
  }
  return false
}

/// Shows `fresh` in `pane` where the reader was: the same scroll, and the
/// same files open (opening one paints its code).
export function swapKeepingPlace(pane: HTMLElement, fresh: HTMLElement): void {
  const shown = pane.querySelector<HTMLElement>('.tasks-diff')
  const scrollTop = shown?.scrollTop ?? 0
  const open = new Set<string>()
  for (const file of shown?.querySelectorAll<HTMLDetailsElement>('.tasks-diff-file[open]') ?? []) {
    if (file.dataset.file) open.add(file.dataset.file)
  }
  pane.replaceChildren(fresh)
  for (const file of fresh.querySelectorAll<HTMLDetailsElement>('.tasks-diff-file')) {
    if (file.dataset.file && open.has(file.dataset.file)) file.open = true
  }
  const target = fresh.classList.contains('tasks-diff') ? fresh : fresh.querySelector<HTMLElement>('.tasks-diff')
  if (target) target.scrollTop = scrollTop
}
