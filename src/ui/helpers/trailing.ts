// A call that waits until the calls stop for `ms`, then runs once with the
// last arguments.
export interface Trailing<Args extends unknown[]> {
  call(...args: Args): void
  cancel(): void
}

export function trailing<Args extends unknown[]>(run: (...args: Args) => void, ms: number): Trailing<Args> {
  let timer: ReturnType<typeof setTimeout> | undefined
  return {
    call(...args) {
      if (timer) clearTimeout(timer)
      timer = setTimeout(() => { timer = undefined; run(...args) }, ms)
    },
    cancel() {
      if (timer) clearTimeout(timer)
      timer = undefined
    },
  }
}
