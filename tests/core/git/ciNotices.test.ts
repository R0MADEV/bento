// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { ciNotice } from '../../../src/core/git/ciNotices'
import { setAppLocale } from '../../../src/i18n'
import { makeLocalStorage } from '../../helpers/localStorage'

const turned = { path: '/r/task', number: 402, title: 'Rebranding', url: 'https://github.test/pr/402' }

describe('CI notices', () => {
  beforeEach(() => vi.stubGlobal('localStorage', makeLocalStorage()))

  it('says a pull request passed, by its number and title', () => {
    setAppLocale('es')
    expect(ciNotice({ ...turned, turn: 'passed' })).toEqual({ title: 'PR #402: el CI ha pasado', body: 'Rebranding' })
  })

  it('says a pull request failed, in the language on screen', () => {
    setAppLocale('en')
    expect(ciNotice({ ...turned, turn: 'failed' })).toEqual({ title: 'PR #402: CI failed', body: 'Rebranding' })
  })
})
