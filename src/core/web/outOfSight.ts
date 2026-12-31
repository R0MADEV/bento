// When a web tab is out of sight, as Chromium sees a hidden tab: behind
// another tab, in a panel not on screen, or while Bento's window is away
// (minimized, or another app in front). A page in a call then opens its
// floating window (`pictureInPicture.js`), and closes it once seen again.

export interface Sight { panelShown: boolean, active: boolean, windowFocused: boolean }
export interface SightChange { id: string, hidden: boolean }

export function outOfSight(sight: Sight): boolean {
  return !(sight.panelShown && sight.active && sight.windowFocused)
}

// What each tab is told: only the tabs whose sight changed, or that were
// never told.
export function sightChanges(before: Map<string, boolean>, now: Map<string, boolean>): SightChange[] {
  const changes: SightChange[] = []
  for (const [id, hidden] of now) {
    if (before.get(id) === hidden) continue
    changes.push({ id, hidden })
  }
  return changes
}
