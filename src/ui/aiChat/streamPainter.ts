import type { ChatMessage } from '../../core/ai/config'

// An answer arrives in thousands of chunks. Each one keeps the text at once,
// but the thread is repainted at most once a frame and the history saved once
// the chunks pause: doing both per chunk froze the window and queued
// megabytes of writes.
const REPAINT_EVERY_MS = 16
const SAVE_AFTER_MS = 1_000

export function createStreamPainter(render: () => void, persist: () => void): (message: Pick<ChatMessage, 'content'>, text: string) => void {
  let repaint: ReturnType<typeof setTimeout> | null = null
  let save: ReturnType<typeof setTimeout> | null = null
  return (message, text) => {
    message.content = text
    repaint ??= setTimeout(() => { repaint = null; render() }, REPAINT_EVERY_MS)
    if (save !== null) clearTimeout(save)
    save = setTimeout(() => { save = null; persist() }, SAVE_AFTER_MS)
  }
}
