import { invoke } from '@tauri-apps/api/core'
// La forma la define `bento_docker::Container`, que es quien la produce.
export type { Container } from '../../generated/bindings/Container'
import type { Container } from '../../generated/bindings/Container' 

export type { ProjectGroup } from '../../generated/bindings/ProjectGroup'
import type { ProjectGroup } from '../../generated/bindings/ProjectGroup'

// Every container, read and parsed in Rust (`bento_docker::list`), as the
// daemon lists them for the CLI and the phone. None when docker cannot answer.
export function loadContainers(): Promise<Container[]> {
  return invoke<Container[]>('docker_list').then(list => Array.isArray(list) ? list : []).catch(() => [])
}

// The containers of the task at `path` (`bento_docker::task_containers`).
export async function taskContainers(path: string): Promise<Container[]> {
  const containers = await loadContainers()
  const mine = await invoke<Container[]>('docker_task_containers', { path, containers }).catch(() => [])
  return Array.isArray(mine) ? mine : []
}

// Which of `paths` (tasks) have their stack up, by the rule every client uses
// (`bento_docker::task_is_running`).
export async function runningTaskPaths(paths: string[], containers: Container[]): Promise<Set<string>> {
  const running = await invoke<boolean[]>('docker_running_tasks', { paths, containers }).catch(() => [] as boolean[])
  return new Set(Array.isArray(running) ? paths.filter((_, index) => running[index]) : [])
}

export function isRunning(c: Container): boolean {
  return c.state === 'running'
}

export function runningCount(containers: Container[]): number {
  return containers.filter(isRunning).length
}

// The containers by compose project, A→Z, loose ones last
// (`bento_docker::group_by_project`), as every client lists them.
export async function groupByProject(containers: Container[]): Promise<ProjectGroup[]> {
  const groups = await invoke<ProjectGroup[]>('docker_groups', { containers }).catch(() => [] as ProjectGroup[])
  return Array.isArray(groups) ? groups : []
}
