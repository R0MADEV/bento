import type { ChatMessage } from '../../core/ai/config'
import { isAtBottom } from '../helpers/tailPainter'

// The chat thread, painted row by row: a message's row is rebuilt only when
// its text changed, so a streaming answer repaints one row instead of the
// whole history as Markdown. The view follows the answer only while the
// reader is at the bottom, and goes there when a new message is added.

export interface ThreadView {
  paint(messages: ChatMessage[], pending: ChatMessage | null): void
}

interface Row {
  element: HTMLElement
  content: string
}

export function createThreadView(
  thread: HTMLElement,
  renderMarkdown: (text: string) => string,
  decorate: (row: HTMLElement) => void,
): ThreadView {
  let rows = new Map<ChatMessage, Row>()

  const fill = (element: HTMLElement, message: ChatMessage): void => {
    // The assistant is Markdown (renderMarkdown escapes the HTML first, so
    // it's safe); the user's message goes as plain text.
    if (message.role === 'assistant') element.innerHTML = renderMarkdown(message.content)
    else element.textContent = message.content
  }

  const rowFor = (message: ChatMessage): Row => {
    const known = rows.get(message)
    if (known && known.content === message.content) return known
    const element = known?.element ?? document.createElement('div')
    element.className = `ai-msg ai-msg-${message.role}`
    fill(element, message)
    decorate(element)
    return { element, content: message.content }
  }

  return {
    paint(messages, pending) {
      const follow = isAtBottom(thread)
      let added = false
      const next = new Map<ChatMessage, Row>()
      const elements: HTMLElement[] = []
      for (const message of messages) {
        if (!rows.has(message)) added = true
        const row = rowFor(message)
        row.element.classList.toggle('ai-msg-pending', message === pending)
        next.set(message, row)
        elements.push(row.element)
      }
      rows = next
      thread.replaceChildren(...elements)
      if (follow || added) thread.scrollTop = thread.scrollHeight
    },
  }
}
