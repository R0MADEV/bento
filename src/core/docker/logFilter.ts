import { invoke } from '@tauri-apps/api/core'

// The error lines of a container's log, each with the trace that follows it.
// Which lines those are is the core's (`bento_docker::log_filter`), the same
// for the CLI. Without an answer nothing is hidden: better every line than
// none.
export async function errorLines(text: string): Promise<string[]> {
  return await invoke<string[]>('docker_error_lines', { text }).catch(() => text.split('\n'))
}
