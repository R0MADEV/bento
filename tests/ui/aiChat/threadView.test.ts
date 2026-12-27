// @vitest-environment happy-dom
import { describe, expect, it, vi } from 'vitest'
import { createThreadView } from '../../../src/ui/aiChat/threadView'
import type { ChatMessage } from '../../../src/core/ai/config'

function scrollable(thread: HTMLElement, height: number, viewport: number): void {
  Object.defineProperty(thread, 'scrollHeight', { configurable: true, get: () => height })
  Object.defineProperty(thread, 'clientHeight', { configurable: true, get: () => viewport })
}

// While an answer streams, rebuilding every message as Markdown on each
// repaint took tens of ms in a long chat, and forcing the scroll to the bottom
// pulled back whoever had scrolled up to read.
describe('painting the chat thread', () => {
  it('keeps the rows of finished messages and repaints only the one still arriving', () => {
    const thread = document.createElement('div')
    const markdown = vi.fn((text: string) => `<p>${text}</p>`)
    const view = createThreadView(thread, markdown, () => {})
    const question: ChatMessage = { role: 'user', content: 'hola' }
    const done: ChatMessage = { role: 'assistant', content: 'primera' }
    const pending: ChatMessage = { role: 'assistant', content: 'va' }

    view.paint([question, done, pending], pending)
    const finishedRow = thread.children[1]
    markdown.mockClear()
    pending.content = 'va llegando'
    view.paint([question, done, pending], pending)

    expect(thread.children[1]).toBe(finishedRow)
    expect(markdown).toHaveBeenCalledTimes(1)
    expect(thread.children[2].innerHTML).toBe('<p>va llegando</p>')
    expect(thread.children[2].classList.contains('ai-msg-pending')).toBe(true)
  })

  it('marks a message no longer pending and drops rows of messages that are gone', () => {
    const thread = document.createElement('div')
    const view = createThreadView(thread, text => text, () => {})
    const answer: ChatMessage = { role: 'assistant', content: 'fin' }

    view.paint([answer], answer)
    view.paint([answer], null)
    expect(thread.children[0].classList.contains('ai-msg-pending')).toBe(false)

    view.paint([], null)
    expect(thread.children.length).toBe(0)
  })

  it('decorates only the rows it has just painted', () => {
    const thread = document.createElement('div')
    const decorate = vi.fn()
    const view = createThreadView(thread, text => text, decorate)
    const done: ChatMessage = { role: 'assistant', content: 'a' }
    const pending: ChatMessage = { role: 'assistant', content: 'b' }

    view.paint([done, pending], pending)
    decorate.mockClear()
    pending.content = 'bc'
    view.paint([done, pending], pending)

    expect(decorate).toHaveBeenCalledTimes(1)
    expect(decorate).toHaveBeenCalledWith(thread.children[1])
  })

  it('follows the answer only while the reader is at the bottom', () => {
    const thread = document.createElement('div')
    const view = createThreadView(thread, text => text, () => {})
    const answer: ChatMessage = { role: 'assistant', content: 'x' }

    scrollable(thread, 1_000, 200)
    thread.scrollTop = 800
    view.paint([answer], answer)
    expect(thread.scrollTop).toBe(1_000)

    thread.scrollTop = 300
    view.paint([answer], answer)
    expect(thread.scrollTop).toBe(300)
  })

  it('goes to the bottom when a new message is added, wherever the reader was', () => {
    const thread = document.createElement('div')
    const view = createThreadView(thread, text => text, () => {})
    const first: ChatMessage = { role: 'assistant', content: 'x' }
    view.paint([first], null)

    scrollable(thread, 2_000, 200)
    thread.scrollTop = 100
    const asked: ChatMessage = { role: 'user', content: 'otra' }
    view.paint([first, asked], null)
    expect(thread.scrollTop).toBe(2_000)
  })
})
