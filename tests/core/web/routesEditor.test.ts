import { describe, it, expect } from 'vitest'
import { changedRoute, editableRoutes, routeServices, sourceKey, withoutRoute, withRoute } from '../../../src/core/web/routesEditor'
import type { RoutesView } from '../../../src/generated/bindings/RoutesView'

const view: RoutesView = {
  source: 'apps',
  routes: [{ prefix: '/brand/', service: 'portal-brand' }, { prefix: '/', service: 'backend' }],
  separate: ['data'],
}

describe('routesEditor', () => {
  it('starts editing from the routes in use', () => {
    expect(editableRoutes(view)).toEqual([
      { prefix: '/brand/', service: 'portal-brand', port: null },
      { prefix: '/', service: 'backend', port: null },
    ])
  })

  it('offers every service of the worktree to route to, each once', () => {
    expect(routeServices(view)).toEqual(['portal-brand', 'backend', 'data'])
  })

  it('adds a route for the first service', () => {
    expect(withRoute([], view)).toEqual([{ prefix: '/', service: 'portal-brand', port: null }])
  })

  it('removes and changes a route without touching the others', () => {
    const routes = editableRoutes(view)
    expect(withoutRoute(routes, 0)).toEqual([routes[1]])
    expect(changedRoute(routes, 1, { prefix: '/api' })[1]).toEqual({ prefix: '/api', service: 'backend', port: null })
    expect(routes[1].prefix).toBe('/')
  })

  it('names where the routes came from for the interface to say it', () => {
    expect(sourceKey('project')).toBe('routesFromProject')
    expect(sourceKey('compose')).toBe('routesFromCompose')
    expect(sourceKey('apps')).toBe('routesFromApps')
    expect(sourceKey('ports')).toBe('routesFromPorts')
    expect(sourceKey('other')).toBe('routesFromPorts')
  })
})
