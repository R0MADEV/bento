import type { RoutesView } from '../../generated/bindings/RoutesView'
import type { WebRoute } from '../../generated/bindings/WebRoute'

// Editing a project's web routes (`bento_review::web_routes`): the core of
// Bento decides them (`bento_docker::routes`); this only shapes the list the
// user changes, which the core checks again when it is saved.

export type RouteSourceKey = 'routesFromProject' | 'routesFromCompose' | 'routesFromApps' | 'routesFromPorts'

const SOURCE_KEYS: Record<string, RouteSourceKey> = {
  project: 'routesFromProject',
  compose: 'routesFromCompose',
  apps: 'routesFromApps',
  ports: 'routesFromPorts',
}

export function sourceKey(source: string): RouteSourceKey {
  return SOURCE_KEYS[source] ?? 'routesFromPorts'
}

export function editableRoutes(view: RoutesView): WebRoute[] {
  const routes: WebRoute[] = []
  for (const route of view.routes) routes.push({ prefix: route.prefix, service: route.service, port: null })
  return routes
}

// Every service of the worktree a route can lead to, each once.
export function routeServices(view: RoutesView): string[] {
  const services: string[] = []
  const add = (service: string): void => {
    if (!services.includes(service)) services.push(service)
  }
  for (const route of view.routes) add(route.service)
  for (const service of view.separate) add(service)
  return services
}

export function withRoute(routes: WebRoute[], view: RoutesView): WebRoute[] {
  const service = routeServices(view)[0] ?? ''
  return [...routes, { prefix: '/', service, port: null }]
}

export function withoutRoute(routes: WebRoute[], index: number): WebRoute[] {
  return [...routes.slice(0, index), ...routes.slice(index + 1)]
}

export function changedRoute(routes: WebRoute[], index: number, change: Partial<WebRoute>): WebRoute[] {
  const changed = [...routes]
  changed[index] = { ...changed[index], ...change }
  return changed
}
