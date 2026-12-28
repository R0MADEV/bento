// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { createTerminalReport } from '../../../src/panels/review/reviewTerminalReport'

const noForget = async (_id: string): Promise<void> => {}

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})

describe('the report above a review terminal', () => {
  it('is hidden until a review in a terminal is shown', () => {
    const report = createTerminalReport(noForget)
    expect(report.element.classList.contains('hidden')).toBe(true)
    report.show(null)
    expect(report.element.classList.contains('hidden')).toBe(true)
  })

  it('says the review is being done in the terminal, then shows the report once written', () => {
    const report = createTerminalReport(noForget)
    report.show({ status: 'El agente hace la review en su terminal', meta: 'feat/x' })
    expect(report.element.classList.contains('hidden')).toBe(false)
    expect(report.element.textContent).toContain('El agente hace la review en su terminal')
    expect(report.element.textContent).toContain('feat/x')
    report.show({ content: '# Informe\n\n**Veredicto:** bien', meta: 'feat/x · abc1234' })
    expect(report.element.querySelector('h1')?.textContent).toBe('Informe')
    expect(report.element.textContent).not.toContain('El agente hace la review')
  })

  it('folds and remembers it was folded', () => {
    const report = createTerminalReport(noForget)
    report.show({ content: 'texto', meta: 'feat/x' })
    report.element.querySelector<HTMLButtonElement>('.review-terminal-report-toggle')!.click()
    expect(report.element.classList.contains('folded')).toBe(true)
    const again = createTerminalReport(noForget)
    again.show({ content: 'texto', meta: 'feat/x' })
    expect(again.element.classList.contains('folded')).toBe(true)
  })

  it('deletes the report, once confirmed, and leaves only the terminal', async () => {
    vi.stubGlobal('confirm', vi.fn(() => true))
    const forget = vi.fn(async (_id: string) => {})
    const report = createTerminalReport(forget)
    report.show({ content: '# Informe', meta: 'feat/x', runId: 'r-7' })
    report.element.querySelector<HTMLButtonElement>('.review-terminal-report-delete')!.click()
    await vi.waitFor(() => expect(forget).toHaveBeenCalledWith('r-7'))
    await vi.waitFor(() => expect(report.element.querySelector('h1')).toBeNull())
    expect(report.element.textContent).toContain('Sin informe')
  })

  it('says why the report could not be deleted, and keeps it', async () => {
    vi.stubGlobal('confirm', vi.fn(() => true))
    const report = createTerminalReport(async () => { throw new Error('la review sigue en marcha') })
    report.show({ content: '# Informe', meta: 'feat/x', runId: 'r-7' })
    report.element.querySelector<HTMLButtonElement>('.review-terminal-report-delete')!.click()
    await vi.waitFor(() => expect(report.element.querySelector('.review-error')?.textContent).toContain('la review sigue en marcha'))
    expect(report.element.querySelector('h1')?.textContent).toBe('Informe')
  })

  it('keeps the report when the deletion is not confirmed', () => {
    vi.stubGlobal('confirm', vi.fn(() => false))
    const forget = vi.fn(async (_id: string) => {})
    const report = createTerminalReport(forget)
    report.show({ content: '# Informe', meta: 'feat/x', runId: 'r-7' })
    report.element.querySelector<HTMLButtonElement>('.review-terminal-report-delete')!.click()
    expect(forget).not.toHaveBeenCalled()
    expect(report.element.querySelector('h1')?.textContent).toBe('Informe')
  })

  it('offers deleting only a written report it knows the review of', () => {
    const report = createTerminalReport(vi.fn(async () => {}))
    const deleteButton = (): HTMLButtonElement => report.element.querySelector<HTMLButtonElement>('.review-terminal-report-delete')!
    report.show({ status: 'trabajando', meta: 'feat/x', runId: 'r-7' })
    expect(deleteButton().classList.contains('hidden')).toBe(true)
    report.show({ content: '# Informe', meta: 'feat/x' })
    expect(deleteButton().classList.contains('hidden')).toBe(true)
    report.show({ content: '# Informe', meta: 'feat/x', runId: 'r-7' })
    expect(deleteButton().classList.contains('hidden')).toBe(false)
  })
})
