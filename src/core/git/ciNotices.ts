import { appT } from '../../i18n'
import { createListenerScope } from '../../adapters/listenerScope'
import type { CiTurn } from '../../generated/bindings/CiTurn'

/// A pull request whose CI just passed or failed, as the daemon tells it
/// (`ci.turned`, decided by `bento_review::ci_turn`).
export type CiTurned = {
  path: string
  number: number
  title: string
  url: string
  turn: CiTurn
}

export type CiNotice = { title: string; body: string }

export function ciNotice(event: CiTurned): CiNotice {
  const key = event.turn === 'passed' ? 'ciPassed' : 'ciFailed'
  return { title: appT(key, { number: event.number }), body: event.title }
}

/// Calls `notify` each time a pull request's CI passes or fails. Returns how
/// to stop.
export function followCiTurns(notify: (notice: CiNotice) => void): () => void {
  const scope = createListenerScope()
  void scope.listen<CiTurned>('ci-turned', event => notify(ciNotice(event.payload)))
  return () => scope.close()
}
