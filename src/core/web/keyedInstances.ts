export interface Disposable { dispose: () => void }

export interface KeyedInstances<T extends Disposable> {
  get: (key: string) => T
  take: (key: string) => { instance: T, isNew: boolean }
  forget: (key: string) => void
  disposeAll: () => void
}

// Holds one instance per key (a worktree's browser, for example): asking for a
// key again hands back the same instance instead of making another one.
export function createKeyedInstances<T extends Disposable>(make: (key: string) => T): KeyedInstances<T> {
  const held = new Map<string, T>()

  const take = (key: string): { instance: T, isNew: boolean } => {
    const found = held.get(key)
    if (found) return { instance: found, isNew: false }
    const instance = make(key)
    held.set(key, instance)
    return { instance, isNew: true }
  }

  const forget = (key: string): void => {
    const found = held.get(key)
    if (!found) return
    held.delete(key)
    found.dispose()
  }

  const disposeAll = (): void => {
    for (const instance of held.values()) instance.dispose()
    held.clear()
  }

  return { get: key => take(key).instance, take, forget, disposeAll }
}
