// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const mocks = vi.hoisted(() => {
  let emitChunk: ((text: string) => void) | undefined
  let finish: (() => void) | undefined
  let fail: ((message: string) => void) | undefined
  let emitTool: ((tool: string) => void) | undefined
  let loadedHistory = '[]'
  const startAgent = vi.fn((_params, onChunk: (text: string) => void, onDone: (sessionId: string | null) => void, onError: (message: string) => void, onTool?: (tool: string) => void) => {
    let resolveCompleted!: () => void
    emitChunk = onChunk
    finish = () => { onDone('session-1'); resolveCompleted() }
    fail = message => { onError(message); resolveCompleted() }
    emitTool = tool => onTool?.(tool)
    return {
      requestId: 'request-1',
      ready: Promise.resolve(),
      completed: new Promise<void>(resolve => { resolveCompleted = resolve }),
      cancel: vi.fn(async () => {}),
      unlisten: vi.fn(),
    }
  })
  const invoke = vi.fn(async (command: string, args?: Record<string, unknown>) => {
    if (command === 'chat_history_load') return loadedHistory
    if (command === 'agent_resumable_session') return (args as { sessionId: string }).sessionId
    return undefined
  })
  let answer: ((error: string | null) => void) | undefined
  let answerChunk: ((text: string) => void) | undefined
  const askReview = vi.fn((_args: unknown, onChunk: (text: string) => void) => new Promise<string | null>(resolve => {
    answerChunk = onChunk
    answer = resolve
  }))
  return {
    invoke,
    startAgent,
    askReview,
    answerChunk: (text: string) => answerChunk?.(text),
    answer: (error: string | null) => answer?.(error),
    setLoadedHistory: (history: string) => { loadedHistory = history },
    emitChunk: (text: string) => emitChunk?.(text),
    finish: () => finish?.(),
    fail: (message: string) => fail?.(message),
    emitTool: (tool: string) => emitTool?.(tool),
  }
})

vi.mock('@tauri-apps/api/core', () => ({ invoke: mocks.invoke }))
vi.mock('../../../src/adapters/aiKeys', () => ({
  getAiKey: vi.fn(async () => ''),
  setAiKey: vi.fn(async () => true),
  vaultStatus: vi.fn(async () => 'unlocked'),
}))
vi.mock('../../../src/adapters/agentRunner', () => ({ startAgent: mocks.startAgent }))
vi.mock('../../../src/panels/review/reviewAsk', () => ({ askReview: mocks.askReview }))
vi.mock('../../../src/core/ai/agentClient', async (importOriginal) => ({
  ...(await importOriginal<typeof import('../../../src/core/ai/agentClient')>()),
}))

import { createAiChat } from '../../../src/ui/aiChat/index'
import { AI_ASK_EVENT } from '../../../src/ui/askAi'
import type { MemoryRepository } from '../../../src/ports/MemoryRepository'

describe('AI chat agent follow-ups', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    mocks.setLoadedHistory('[]')
    mocks.invoke.mockClear()
    mocks.startAgent.mockClear()
    mocks.askReview.mockClear()
    vi.spyOn(window, 'confirm').mockReturnValue(true)
  })

  it('asks the daemon about the review and keeps the answer in the conversation', async () => {
    const memoryRepo = { list: vi.fn(async () => []) } as unknown as MemoryRepository
    const root = createAiChat(memoryRepo)
    document.body.appendChild(root)
    expect(root.querySelector('[data-testid="ai-mode-badge"]')?.textContent).toBe('Chat mode')
    window.dispatchEvent(new CustomEvent(AI_ASK_EVENT, { detail: {
      text: '',
      projectPath: '/tmp/review-project',
      agentType: 'claude',
      conversationKey: 'tech-review:/tmp/review-project:feat/review',
      conversationTitle: 'review-project · feat/review',
      conversationBranch: 'feat/review',
      conversationRunId: 'run-7',
      inject: { role: 'assistant', content: 'Initial review' },
    } }))

    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Initial review'), { timeout: 3_000 })
    expect(root.querySelector<HTMLSelectElement>('.ai-agent-select')?.disabled).toBe(true)
    expect(root.querySelector<HTMLElement>('[data-testid="ai-review-agent"]')?.textContent).toBe('Fixed agent: Claude')
    expect(root.querySelector('[data-testid="ai-mode-badge"]')?.textContent).toBe('Agent mode')
    const input = root.querySelector<HTMLTextAreaElement>('.ai-input')!
    input.value = 'Explain the first finding'
    root.querySelector<HTMLButtonElement>('.ai-send')!.click()

    await vi.waitFor(() => expect(mocks.askReview).toHaveBeenCalledOnce())
    expect(mocks.askReview.mock.calls[0][0]).toMatchObject({
      cwd: '/tmp/review-project',
      branch: 'feat/review',
      runId: 'run-7',
      agent: 'claude',
      question: 'Explain the first finding',
    })
    expect(mocks.startAgent).not.toHaveBeenCalled()
    expect(root.classList.contains('busy')).toBe(true)
    expect(root.querySelector('.ai-msg-pending')?.textContent).toContain('working')
    expect(root.querySelector<HTMLButtonElement>('.ai-send')?.disabled).toBe(true)
    mocks.answerChunk('Follow-up ')
    mocks.answerChunk('response')
    // Painted on the next frame, not once per chunk.
    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Follow-up response'))
    expect(root.querySelector('.ai-msg-pending')).toBeNull()

    mocks.answer(null)
    await vi.waitFor(() => expect(root.classList.contains('busy')).toBe(false))
    await vi.waitFor(() => {
      const saves = mocks.invoke.mock.calls.filter(([command]) => command === 'chat_history_save')
      const latest = JSON.parse(saves.at(-1)?.[1]?.content as string)
      expect(latest.conversations['tech-review:/tmp/review-project:feat/review']).toContainEqual({ role: 'assistant', content: 'Follow-up response' })
      expect(latest.contexts['tech-review:/tmp/review-project:feat/review']).toEqual({
        projectPath: '/tmp/review-project',
        agentType: 'claude',
        title: 'review-project · feat/review',
        branch: 'feat/review',
        runId: 'run-7',
      })
    })
    expect(root.querySelector<HTMLButtonElement>('.ai-send')?.disabled).toBe(false)
    root.remove()
  })

  it('keeps a finished review ready to ask about without popping the chat open', async () => {
    // Every finished review opened the floating chat over the panel by itself.
    const memoryRepo = { list: vi.fn(async () => []) } as unknown as MemoryRepository
    const root = createAiChat(memoryRepo)
    document.body.appendChild(root)
    window.dispatchEvent(new CustomEvent(AI_ASK_EVENT, { detail: {
      text: '',
      quiet: true,
      projectPath: '/tmp/review-project',
      agentType: 'claude',
      conversationKey: 'tech-review:/tmp/review-project:feat/quiet',
      conversationTitle: 'review-project · feat/quiet',
      conversationBranch: 'feat/quiet',
      inject: { role: 'assistant', content: 'Quiet review' },
    } }))
    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Quiet review'), { timeout: 3_000 })
    expect(root.querySelector('.ai-modal')?.classList.contains('hidden')).toBe(true)
    expect(root.classList.contains('open')).toBe(false)
    root.remove()
  })

  it('says why the daemon could not answer', async () => {
    const memoryRepo = { list: vi.fn(async () => []) } as unknown as MemoryRepository
    const root = createAiChat(memoryRepo)
    document.body.appendChild(root)
    window.dispatchEvent(new CustomEvent(AI_ASK_EVENT, { detail: {
      text: '',
      projectPath: '/tmp/review-project',
      agentType: 'codex',
      conversationKey: 'tech-review:/tmp/review-project:origin/feat/failure',
      conversationTitle: 'review-project · origin/feat/failure',
      conversationBranch: 'origin/feat/failure',
      inject: { role: 'assistant', content: 'Initial review' },
    } }))
    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Initial review'))

    const input = root.querySelector<HTMLTextAreaElement>('.ai-input')!
    input.value = 'Continue after this review'
    root.querySelector<HTMLButtonElement>('.ai-send')!.click()
    await vi.waitFor(() => expect(mocks.askReview).toHaveBeenCalledOnce())
    expect(mocks.askReview.mock.calls[0][0]).toMatchObject({ runId: null, agent: 'codex' })
    mocks.answer('no saved analysis for this branch')

    await vi.waitFor(() => expect(root.classList.contains('busy')).toBe(false))
    expect(root.querySelector('.ai-thread')?.textContent).toContain('⚠️ no saved analysis for this branch')
    root.remove()
  })

  it('asks a persisted review conversation after reopening Bento', async () => {
    mocks.setLoadedHistory(JSON.stringify({
      version: 2,
      activeConversation: 'tech-review:D:/work/repo:feat/review',
      conversations: {
        'tech-review:D:/work/repo:feat/review': [{ role: 'assistant', content: 'Persisted review' }],
      },
      contexts: {
        'tech-review:D:/work/repo:feat/review': {
          projectPath: 'D:\\work\\repo',
          agentType: 'codex',
          title: 'repo · feat/review',
          branch: 'feat/review',
          runId: 'run-3',
        },
      },
    }))
    const memoryRepo = { list: vi.fn(async () => []) } as unknown as MemoryRepository
    const root = createAiChat(memoryRepo)
    document.body.appendChild(root)
    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Persisted review'))
    expect(root.querySelector<HTMLElement>('[data-testid="ai-review-agent"]')?.textContent).toBe('Fixed agent: Codex')

    const input = root.querySelector<HTMLTextAreaElement>('.ai-input')!
    input.value = 'Continue this review'
    root.querySelector<HTMLButtonElement>('.ai-send')!.click()

    await vi.waitFor(() => expect(mocks.askReview).toHaveBeenCalledOnce())
    expect(mocks.askReview.mock.calls[0][0]).toMatchObject({
      cwd: 'D:\\work\\repo',
      branch: 'feat/review',
      runId: 'run-3',
      agent: 'codex',
      question: 'Continue this review',
    })
    mocks.answer(null)
    await vi.waitFor(() => expect(root.classList.contains('busy')).toBe(false))
    root.remove()
  })

  it('queues a new Tech Review until the active response is saved to its original branch', async () => {
    const memoryRepo = { list: vi.fn(async () => []) } as unknown as MemoryRepository
    const root = createAiChat(memoryRepo)
    document.body.appendChild(root)
    window.dispatchEvent(new CustomEvent(AI_ASK_EVENT, { detail: {
      text: '',
      projectPath: '/work/repo',
      agentType: 'claude',
      conversationKey: 'tech-review:/work/repo:feat/one',
      conversationTitle: 'repo · feat/one',
      conversationBranch: 'feat/one',
      inject: { role: 'assistant', content: 'Review for branch one' },
    } }))
    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Review for branch one'))

    const input = root.querySelector<HTMLTextAreaElement>('.ai-input')!
    input.value = 'Analyze branch one further'
    root.querySelector<HTMLButtonElement>('.ai-send')!.click()
    await vi.waitFor(() => expect(mocks.askReview).toHaveBeenCalledOnce())

    window.dispatchEvent(new CustomEvent(AI_ASK_EVENT, { detail: {
      text: '',
      projectPath: '/work/repo',
      agentType: 'codex',
      conversationKey: 'tech-review:/work/repo:feat/two',
      conversationTitle: 'repo · feat/two',
      conversationBranch: 'feat/two',
      inject: { role: 'assistant', content: 'Review for branch two' },
    } }))
    await Promise.resolve()
    expect(root.querySelector('.ai-thread')?.textContent).toContain('Review for branch one')
    expect(root.querySelector('.ai-thread')?.textContent).not.toContain('Review for branch two')

    mocks.answerChunk('Completed analysis for branch one')
    mocks.answer(null)
    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Review for branch two'))

    const history = root.querySelector<HTMLSelectElement>('[data-testid="ai-history-select"]')!
    history.value = 'tech-review:/work/repo:feat/one'
    history.dispatchEvent(new Event('change'))
    expect(root.querySelector('.ai-thread')?.textContent).toContain('Completed analysis for branch one')
    expect(root.querySelector('.ai-thread')?.textContent).not.toContain('Review for branch two')
    root.remove()
  })

  it('switches between persisted branch reviews and deletes only the selected conversation', async () => {
    mocks.setLoadedHistory(JSON.stringify({
      version: 2,
      activeConversation: 'tech-review:/work/repo:feat/two',
      conversations: {
        global: [{ role: 'user', content: 'General question' }],
        'tech-review:/work/repo:feat/one': [{ role: 'assistant', content: 'Review for branch one' }],
        'tech-review:/work/repo:feat/two': [{ role: 'assistant', content: 'Review for branch two' }],
      },
      contexts: {
        'tech-review:/work/repo:feat/one': { projectPath: '/work/repo', agentType: 'claude', title: 'repo · feat/one', branch: 'feat/one' },
        'tech-review:/work/repo:feat/two': { projectPath: '/work/repo', agentType: 'codex', title: 'repo · feat/two', branch: 'feat/two' },
      },
    }))
    const memoryRepo = { list: vi.fn(async () => []) } as unknown as MemoryRepository
    const root = createAiChat(memoryRepo)
    document.body.appendChild(root)
    await vi.waitFor(() => expect(root.querySelector('.ai-thread')?.textContent).toContain('Review for branch two'))

    const history = root.querySelector<HTMLSelectElement>('[data-testid="ai-history-select"]')!
    expect(Array.from(history.options).map(option => option.textContent)).toEqual([
      'General chat',
      'repo · feat/one',
      'repo · feat/two',
    ])

    history.value = 'tech-review:/work/repo:feat/one'
    history.dispatchEvent(new Event('change'))
    expect(root.querySelector('.ai-thread')?.textContent).toContain('Review for branch one')
    expect(root.querySelector('.ai-thread')?.textContent).not.toContain('Review for branch two')
    expect(mocks.askReview).not.toHaveBeenCalled()

    root.querySelector<HTMLButtonElement>('[data-testid="ai-history-delete"]')!.click()
    expect(Array.from(history.options).map(option => option.textContent)).toEqual([
      'General chat',
      'repo · feat/two',
    ])
    expect(root.querySelector('.ai-thread')?.textContent).toContain('Review for branch two')

    await vi.waitFor(() => {
      const saves = mocks.invoke.mock.calls.filter(([command]) => command === 'chat_history_save')
      const latest = JSON.parse(saves.at(-1)?.[1]?.content as string)
      expect(latest.conversations['tech-review:/work/repo:feat/one']).toBeUndefined()
      expect(latest.conversations['tech-review:/work/repo:feat/two']).toHaveLength(1)
    })
    root.remove()
  })
})
