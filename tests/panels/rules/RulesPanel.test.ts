// @vitest-environment happy-dom
import { afterEach, describe, expect, it, vi } from 'vitest'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { createRulesPanel } from '../../../src/panels/rules/RulesPanel'

const settle = async (): Promise<void> => {
  for (let index = 0; index < 12; index += 1) await Promise.resolve()
}

const tree = (current: string | null) => ({
  global: ['roma'],
  current,
  projects: [
    {
      path: '/code/ivoz', name: 'ivoz', rules: ['ivoz', 'review'],
      task: [{ name: 'ivoz', position: 1 }, { name: 'review', position: null }],
      review: [{ name: 'ivoz', position: null }, { name: 'review', position: null }],
    },
    { path: '/code/isbc', name: 'isbc', rules: ['isbc'], task: [{ name: 'isbc', position: null }], review: [{ name: 'isbc', position: null }] },
  ],
})

function backend() {
  invokeMock.mockImplementation(async (cmd: string, args?: Record<string, unknown>) => {
    if (cmd === 'rules_tree') return tree(args?.folder ? '/code/ivoz' : null)
    if (cmd === 'rules_get') return `# ${String(args?.name)} @ ${String(args?.folder)}`
    return null
  })
}

const titles = (root: HTMLElement) => [...root.querySelectorAll('.notes-item-title')].map(node => node.textContent)
const heads = (root: HTMLElement) => [...root.querySelectorAll('.rules-node-name')].map(node => node.textContent)

describe('rules panel', () => {
  afterEach(() => { invokeMock.mockReset(); localStorage.clear() })

  it('shows the global rules and every project, each with how many rules it has', async () => {
    backend()
    const panel = createRulesPanel(undefined)
    await settle()

    expect(heads(panel.element)).toEqual(['ivoz (2)', 'isbc (1)'])
    expect(titles(panel.element)).toEqual(['roma'])
  })

  it('opening a project shows all its rules and its task and review choices', async () => {
    backend()
    const panel = createRulesPanel(undefined)
    await settle()

    ;(panel.element.querySelectorAll('.rules-node-head')[1] as HTMLElement).click()
    await settle()

    expect(titles(panel.element)).toEqual(['roma', 'isbc'])
    expect(panel.element.querySelectorAll('.rules-set')).toHaveLength(2)
  })

  it("the session's project, a task's worktree included, opens by itself", async () => {
    backend()
    const panel = createRulesPanel('/code/ivoz-mi-tarea')
    await settle()

    expect(invokeMock).toHaveBeenCalledWith('rules_tree', { folder: '/code/ivoz-mi-tarea' })
    expect(titles(panel.element)).toEqual(['roma', 'ivoz', 'review'])
    const taskRows = [...panel.element.querySelectorAll('.rules-set')[0].querySelectorAll('.rules-set-row span')].map(node => node.textContent)
    expect(taskRows).toEqual(['1. ivoz', 'review'])
  })

  it('checking a rule asks the core to choose it for that project and kind', async () => {
    backend()
    const panel = createRulesPanel('/code/ivoz')
    await settle()

    const reviewSet = panel.element.querySelectorAll('.rules-set')[1]
    const reviewCheck = [...reviewSet.querySelectorAll('.rules-set-row')].find(row => row.textContent === 'review')!.querySelector('input')!
    reviewCheck.checked = true
    reviewCheck.dispatchEvent(new Event('change'))
    await settle()

    expect(invokeMock).toHaveBeenCalledWith('rules_choose', { folder: '/code/ivoz', kind: 'review', name: 'review', chosen: true })
  })

  it("clicking a rule's name in the choices opens it; only the box turns it on or off", async () => {
    backend()
    const panel = createRulesPanel('/code/ivoz')
    await settle()

    const name = [...panel.element.querySelectorAll('.rules-set')[1].querySelectorAll('.rules-set-name')].find(node => node.textContent === 'review') as HTMLElement
    name.click()
    await settle()

    expect(panel.element.querySelector('textarea')!.value).toBe('# review @ /code/ivoz')
    expect(invokeMock).not.toHaveBeenCalledWith('rules_choose', expect.anything())
  })

  it('opening a rule loads its text from its own scope', async () => {
    backend()
    const panel = createRulesPanel('/code/ivoz')
    await settle()

    ;(panel.element.querySelectorAll('.notes-item')[0] as HTMLElement).click()
    await settle()
    expect(panel.element.querySelector('textarea')!.value).toBe('# roma @ null')

    ;(panel.element.querySelectorAll('.notes-item')[1] as HTMLElement).click()
    await settle()
    expect(panel.element.querySelector('textarea')!.value).toBe('# ivoz @ /code/ivoz')
  })
})
