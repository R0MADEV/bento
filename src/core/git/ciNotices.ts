import { appT } from '../../i18n'
import { createListenerScope } from '../../adapters/listenerScope'
import type { CiTurned } from '../../generated/bindings/CiTurned'

/// How the desktop words a pull request whose CI just passed or failed
/// (`ci.turned`, decided by `bento_review::ci_turn`).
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
