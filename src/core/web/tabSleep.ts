import type { WebTab } from './webTabs'

// Every loaded tab is a WebKit process (100–300 MB). Like a browser, the web
// panel puts to sleep the tabs not used for a while: their process goes, the
// tab and its address stay, and its page loads again when it is shown. The
// active tab and the last ones used stay warm, so switching among them is
// instant.
const KEEP_WARM = 2
const IDLE_MS = 10 * 60_000

export interface SleepInput {
  tabs: WebTab[]
  active: string | null
  // When each tab was last shown (ms); a tab never shown is unused since ever.
  lastShown: Record<string, number>
  loaded: ReadonlySet<string>
  now: number
}

export function tabsToSleep(input: SleepInput): string[] {
  const candidates: WebTab[] = []
  for (const tab of input.tabs) {
    const awake = input.loaded.has(tab.id) && tab.id !== input.active
    if (awake) candidates.push(tab)
  }
  const shown = (tab: WebTab): number => input.lastShown[tab.id] ?? Number.NEGATIVE_INFINITY
  candidates.sort((a, b) => shown(b) - shown(a))
  const asleep: string[] = []
  for (let i = KEEP_WARM; i < candidates.length; i++) {
    const idle = input.now - shown(candidates[i]) >= IDLE_MS
    if (idle) asleep.push(candidates[i].id)
  }
  return asleep
}
