export interface DockerContainer {
  name: string
  image: string
  ports: string
}

// Parse the output of `docker ps --format '{{.Names}}|{{.Image}}|{{.Ports}}'`.
export function parseDockerPs(raw: string): DockerContainer[] {
  const containers: DockerContainer[] = []
  for (const rawLine of raw.split('\n')) {
    const line = rawLine.trim()
    if (!line) continue
    const [name = '', image = '', ports = ''] = line.split('|')
    containers.push({ name: name.trim(), image: image.trim(), ports: ports.trim() })
  }
  return containers
}
