import { describe, it, expect } from 'vitest'
import { worktreeBlankTab, worktreePagesRequests, worktreeTabRequest } from '../../../src/core/web/worktreeTab'

const worktree = { path: '/repo/.worktrees/feat-login', branch: 'feat/login' }

describe('worktreeTabRequest', () => {
  it('opens the page in the worktree session, named after its branch', () => {
    const request = worktreeTabRequest(worktree, { service: 'web', url: 'http://localhost:3001' }, 1)
    expect(request).toEqual({ url: 'http://localhost:3001', title: 'feat/login', session: '/repo/.worktrees/feat-login' })
  })

  it('adds the service to the name when the stack serves several pages', () => {
    const request = worktreeTabRequest(worktree, { service: 'api', url: 'http://localhost:3002' }, 2)
    expect(request.title).toBe('feat/login · api')
  })

  it('names a detached worktree after its folder', () => {
    const request = worktreeTabRequest({ path: '/repo/.worktrees/spike/', branch: null }, { service: 'web', url: 'http://localhost:3001' }, 1)
    expect(request.title).toBe('spike')
  })

  it('strips refs/heads/ from the branch', () => {
    const request = worktreeTabRequest({ ...worktree, branch: 'refs/heads/feat/login' }, { service: 'web', url: 'http://localhost:3001' }, 1)
    expect(request.title).toBe('feat/login')
  })
})

describe('worktreeBlankTab', () => {
  it('opens a blank tab in the worktree session, named after its branch', () => {
    expect(worktreeBlankTab(worktree)).toEqual({ url: '', title: 'feat/login', session: '/repo/.worktrees/feat-login' })
  })
})

describe('worktreePagesRequests', () => {
  it('opens every page of the stack but loads only the first: the rest wait in the background', () => {
    const pages = [
      { service: 'portal-platform', url: 'http://localhost:33100/platform/' },
      { service: 'portal-brand', url: 'http://localhost:33100/brand/' },
    ]
    const requests = worktreePagesRequests(worktree, pages)
    expect(requests.map(r => r.background ?? false)).toEqual([false, true])
    expect(requests[1].title).toBe('feat/login · portal-brand')
  })

  it('opens the worktree blank tab when its stack serves no page', () => {
    expect(worktreePagesRequests(worktree, [])).toEqual([worktreeBlankTab(worktree)])
  })
})
