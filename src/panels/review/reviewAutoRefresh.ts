// Tech Review's auto refresh (the 👁 button): the diff asked for again every
// few seconds while it is on and the panel can be seen. Quietly: it is only
// redrawn when it changed (`refreshDiff`).

const EVERY_MS = 5000
const ACTIVE = 'review-icon-btn--active'

export interface AutoRefresh {
  setVisible: (visible: boolean) => void
  dispose: () => void
}

export function wireAutoRefresh(button: HTMLElement, tick: () => void): AutoRefresh {
  let on = false
  let visible = true
  let timer: ReturnType<typeof setInterval> | null = null

  const stop = (): void => {
    if (timer) clearInterval(timer)
    timer = null
  }
  const sync = (): void => {
    stop()
    if (on && visible) timer = setInterval(tick, EVERY_MS)
  }

  button.addEventListener('click', () => {
    on = !on
    button.classList.toggle(ACTIVE, on)
    sync()
  })

  return {
    setVisible: next => { visible = next; sync() },
    dispose: stop,
  }
}
