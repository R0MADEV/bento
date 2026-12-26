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
