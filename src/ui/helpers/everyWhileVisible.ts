// Runs `task` every `everyMs` while the page is on screen, and once as soon as
// it shows again. Minimised or covered by another app nothing it paints can be
// seen, and repeating it then only kept Bento awake. Returns how to stop.
export function everyWhileVisible(task: () => void, everyMs: number): () => void {
  let timer: ReturnType<typeof setInterval> | null = null
  const pause = (): void => {
    if (timer === null) return
    clearInterval(timer)
    timer = null
  }
  const resume = (): void => {
    if (timer !== null) return
    timer = setInterval(task, everyMs)
  }
  const onVisibilityChange = (): void => {
    if (document.hidden) {
      pause()
      return
    }
    if (timer !== null) return
    task()
    resume()
  }
  document.addEventListener('visibilitychange', onVisibilityChange)
  if (!document.hidden) resume()
  return () => {
    document.removeEventListener('visibilitychange', onVisibilityChange)
    pause()
  }
}
