// The last part of a folder's path, whatever the slashes: what a project or a
// worktree is called when nothing better names it.
export function folderName(path: string): string {
  const parts = path.replace(/\\/g, '/').split('/')
  for (let i = parts.length - 1; i >= 0; i--) {
    if (parts[i]) return parts[i]
  }
  return path
}
