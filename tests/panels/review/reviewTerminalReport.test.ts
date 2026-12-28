// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'
import { createTerminalReport } from '../../../src/panels/review/reviewTerminalReport'

beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})

describe('the report above a review terminal', () => {
  it('is hidden until a review in a terminal is shown', () => {
    const report = createTerminalReport()
    expect(report.element.classList.contains('hidden')).toBe(true)
    report.show(null)
    expect(report.element.classList.contains('hidden')).toBe(true)
  })

  it('says the review is being done in the terminal, then shows the report once written', () => {
    const report = createTerminalReport()
    report.show({ status: 'El agente hace la review en su terminal', meta: 'feat/x' })
    expect(report.element.classList.contains('hidden')).toBe(false)
    expect(report.element.textContent).toContain('El agente hace la review en su terminal')
    expect(report.element.textContent).toContain('feat/x')
    report.show({ content: '# Informe\n\n**Veredicto:** bien', meta: 'feat/x · abc1234' })
    expect(report.element.querySelector('h1')?.textContent).toBe('Informe')
    expect(report.element.textContent).not.toContain('El agente hace la review')
  })

  it('folds and remembers it was folded', () => {
    const report = createTerminalReport()
    report.show({ content: 'texto', meta: 'feat/x' })
    report.element.querySelector<HTMLButtonElement>('.review-terminal-report-toggle')!.click()
    expect(report.element.classList.contains('folded')).toBe(true)
    const again = createTerminalReport()
    again.show({ content: 'texto', meta: 'feat/x' })
    expect(again.element.classList.contains('folded')).toBe(true)
  })
})
