import { invoke } from '@tauri-apps/api/core'
// The shape is defined by `bento_docker::Container`, which is what produces it.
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
