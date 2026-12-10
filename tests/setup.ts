import { beforeEach, vi } from 'vitest'
import { makeLocalStorage } from './helpers/localStorage'

// Each test file runs in the same worker as others, and several change the
// global `localStorage`. Without this, the language a panel was drawn in
// depended on which file had run before: locally it came out Spanish and in CI
// English, and tests that look up a button by its text failed only there.
//
// The language is set before each test. A test that needs another only has to
// write it on top, as the ones checking the translation already do.
beforeEach(() => {
  vi.stubGlobal('localStorage', makeLocalStorage())
  localStorage.setItem('bento.locale', 'es')
})
