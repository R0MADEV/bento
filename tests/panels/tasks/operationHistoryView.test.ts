// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { buildOperationHistoryView } from '../../../src/panels/tasks/OperationHistoryView'
import { makeLocalStorage } from '../../helpers/localStorage'

describe('operation history view', () => {
  it('renders what was done, failures included, and exposes accessible controls', () => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    localStorage.setItem('bento.tasks.locale', 'es')
    const onBack = vi.fn()
    const onClear = vi.fn()
    const view = buildOperationHistoryView({
      branch: 'task/a', onBack, onClear,
      entries: [
        { timestamp: 1, operation: 'rebase', status: 'success', detail: 'ok' },
        { timestamp: 2, operation: 'push', status: 'error', detail: 'rechazado' },
      ],
    })
    expect(view.textContent).toContain('rebase')
    expect(view.textContent).toContain('rechazado')
    ;(view.querySelector('[aria-label="Volver a los cambios"]') as HTMLButtonElement).click()
    ;([...view.querySelectorAll('button')].find(button => button.textContent === 'Limpiar registro') as HTMLButtonElement).click()
    expect(onBack).toHaveBeenCalledOnce()
    expect(onClear).toHaveBeenCalledOnce()
  })
})
