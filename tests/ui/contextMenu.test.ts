// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { showContextMenu } from '../../src/ui/contextMenu'
import { WEB_OVERLAY } from '../../src/ui/helpers/webOverlay'

describe('context menu', () => {
  it('exposes a stable test id and invokes its action', () => {
    const onClick = vi.fn()
    showContextMenu(10, 20, [{ label: 'Backups', testId: 'tasks-backups-action', onClick }])

    const item = document.querySelector<HTMLElement>('[data-testid="tasks-backups-action"]')
    expect(item?.tagName).toBe('BUTTON')
    expect(item?.textContent).toBe('Backups')
    item?.click()
    expect(onClick).toHaveBeenCalledOnce()
    expect(document.querySelector('.context-menu')).toBeNull()
  })
})

// The native page (a task's web) paints above Bento's HTML: a menu opened over
// it showed behind it. The menu says it covers the page while it is open.
describe('context menu over a page', () => {
  it('hides the native page while open and gives it back once closed', () => {
    const told: boolean[] = []
    const listen = (event: Event): void => { told.push((event as CustomEvent<boolean>).detail) }
    window.addEventListener(WEB_OVERLAY, listen)
    showContextMenu(10, 20, [{ label: 'Uno', testId: 'first', onClick: () => {} }])
    showContextMenu(10, 20, [{ label: 'Dos', testId: 'second', onClick: () => {} }])
    expect(told).toEqual([true])
    document.querySelector<HTMLElement>('[data-testid="second"]')?.click()
    expect(told).toEqual([true, false])
    window.removeEventListener(WEB_OVERLAY, listen)
  })
})
