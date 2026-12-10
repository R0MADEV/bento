// @vitest-environment happy-dom
import { readFileSync } from 'node:fs'
import { beforeEach, describe, expect, it, vi } from 'vitest'

// The phone client is a plain script the daemon serves, not a module: it is
// loaded here the way the browser loads it, so its own functions are what the
// tests call. Nothing in it runs at load time.
const source = readFileSync('daemon/bento-daemon/src/remote/web/review.js', 'utf8')

interface ReviewClient {
  fmtRelDate: (iso: string) => string
  restoreReviewCheckpoint: (dir: string, base: string, runId?: string) => Promise<void>
  reviewRunId: string | null
  reviewSessionId: string | null
  q: string
}

function load(): ReviewClient {
  const client = globalThis as unknown as ReviewClient
  // The page the daemon renders defines these around the script: the token
  // query string, the chat panel the sibling files own, and the escaper the
  // shared one exports.
  client.q = '?token=t'
  vi.stubGlobal('showChat', vi.fn())
  vi.stubGlobal('hideChat', vi.fn())
  vi.stubGlobal('esc', (text: string) => text.replace(/&/g, '&amp;').replace(/</g, '&lt;'))
  // Its top-level state is `let`, which in the browser is exactly what the
  // sibling scripts write to. Reached from a test only as `var`, because a
  // lexical global is not a property of `globalThis`.
  ;(0, eval)(source.replace(/^(let|const) /gm, 'var '))
  return client
}

function fetchSpy(response?: Partial<Response>) {
  const spy = vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve({}), ...response } as Response))
  vi.stubGlobal('fetch', spy)
  return spy
}

describe('el cliente de review del móvil', () => {
  beforeEach(() => {
    document.body.innerHTML = ''
  })

  it('cuenta cuánto hace que se guardó una review', () => {
    const client = load()
    const minutesAgo = (mins: number) => new Date(Date.now() - mins * 60_000).toISOString()

    expect(client.fmtRelDate(minutesAgo(0))).toBe('ahora')
    expect(client.fmtRelDate(minutesAgo(5))).toBe('5m')
    expect(client.fmtRelDate(minutesAgo(120))).toBe('2h')
    expect(client.fmtRelDate(minutesAgo(60 * 24 * 3))).toBe('3d')
  })

  it('pide la review que nombras, no la última de la rama', async () => {
    const client = load()
    const fetched = fetchSpy({ json: () => Promise.resolve({ content: '# informe' }) })
    document.body.innerHTML = '<div id="rv-output"></div>'

    await client.restoreReviewCheckpoint('/repo', 'main', 'run-3')

    expect(String(fetched.mock.calls[0]?.[0])).toContain('run_id=run-3')
    expect(document.getElementById('rv-output')?.innerHTML).toContain('informe')
  })

  it('sin review guardada deja el hueco explicado en vez de en blanco', async () => {
    const client = load()
    fetchSpy({ ok: false })
    document.body.innerHTML = '<div id="rv-output">lo de antes</div>'

    await client.restoreReviewCheckpoint('/repo', 'main')

    expect(document.getElementById('rv-output')?.textContent).toContain('Elige un proyecto')
  })
})

// review-run.js fills the agent selects as it loads, so its DOM has to exist
// first — the same order the page uses.
const runSource = readFileSync('daemon/bento-daemon/src/remote/web/review-run.js', 'utf8')

interface ReviewRunClient {
  selectedAgents: () => string[]
  BENTO_AGENTS: { id: string, label: string }[]
}

function loadRun(): ReviewRunClient {
  const client = globalThis as unknown as ReviewRunClient
  document.body.innerHTML = `
    <select id="rv-agent"></select>
    <input id="rv-compare-toggle" type="checkbox">
    <select id="rv-agent-secondary"><option value=""></option></select>
    <select id="rv-agent-tertiary"><option value=""></option></select>`
  // Served by the daemon at /agents.js, generated from `bento_review::agents`.
  client.BENTO_AGENTS = [{ id: 'claude', label: 'Claude' }, { id: 'codex', label: 'Codex' }]
  ;(0, eval)(runSource.replace(/^(let|const) /gm, 'var '))
  return client
}

describe('los agentes que corre el móvil', () => {
  it('con comparar apagado corre solo el primario', () => {
    const client = loadRun()
    ;(document.getElementById('rv-agent') as HTMLSelectElement).value = 'codex'

    expect(client.selectedAgents()).toEqual(['codex'])
  })

  it('con comparar encendido añade las pasadas extra que son agentes de verdad', () => {
    const client = loadRun()
    ;(document.getElementById('rv-compare-toggle') as HTMLInputElement).checked = true
    ;(document.getElementById('rv-agent-secondary') as HTMLSelectElement).value = 'codex'

    // La terciaria se queda en "" — sin filtrarla se pediría una review a un
    // agente que no existe.
    expect(client.selectedAgents()).toEqual(['claude', 'codex'])
  })
})

describe('el stream de la review, ya tipado por el daemon', () => {
  // The daemon sends each line as the core's `StreamLine`: {kind, value}.
  function startWithStream(base = 'main') {
    const client = loadRun() as unknown as {
      startReview: () => void
      reviewRunId: string | null
      reviewSessionId: string | null
      reviewSessionAgent: string | null
    }
    document.body.insertAdjacentHTML('beforeend', `
      <input id="rv-base" value="${base}"><input id="rv-branch" value=""><textarea id="rv-context"></textarea>
      <div id="rv-output"></div><div id="rv-progress"></div><div id="rv-progress-status"></div>
      <div id="rv-progress-meta"></div><div id="rv-progress-stream"></div><div id="rv-progress-toggle"></div>
      <button id="rv-start"></button><button id="rv-stop"></button>`)
    vi.stubGlobal('cwd', () => '/repo')
    vi.stubGlobal('hideChat', vi.fn())
    vi.stubGlobal('showChat', vi.fn())
    vi.stubGlobal('mdToHtml', (text: string) => `<p>${text}</p>`)
    vi.stubGlobal('appendPinned', (_el: HTMLElement, render: () => void) => render())
    let source: { onmessage: (e: { data: string }) => void } | null = null
    const urls: string[] = []
    vi.stubGlobal('EventSource', class { onmessage = () => {}; onerror = () => {}; constructor(url: string) { urls.push(url); source = this as never } close() {} })
    client.startReview()
    const send = (event: object) => source!.onmessage({ data: JSON.stringify(event) })
    return { client, send, urls }
  }

  it('sin base deja que el daemon compare contra la del repo, sin inventarse main', () => {
    const { urls } = startWithStream('')
    expect(urls[0]).not.toContain('base=main')
  })

  it('se queda con la run y la sesión que nombra el daemon', () => {
    const { client, send } = startWithStream()
    send({ kind: 'run', value: 'run-7' })
    send({ kind: 'session', value: { agent: 'claude', id: 's-1' } })
    expect(client.reviewRunId).toBe('run-7')
    expect(client.reviewSessionAgent).toBe('claude')
    expect(client.reviewSessionId).toBe('s-1')
  })

  it('pinta el documento del motor y no el texto suelto', () => {
    const { send } = startWithStream()
    send({ kind: 'batch', value: { index: 1, total: 1, label: 'Agente 1/1 (claude)' } })
    send({ kind: 'text', value: 'parcial' })
    send({ kind: 'document', value: '# Informe' })
    send({ kind: 'done' })
    expect(document.getElementById('rv-output')?.innerHTML).toBe('<p># Informe</p>')
  })

  it('enseña el error que manda el daemon', () => {
    const { send } = startWithStream()
    send({ kind: 'error', value: 'sin red' })
    expect(document.getElementById('rv-output')?.textContent).toBe('sin red')
  })
})

// Los PRs y el chat de seguimiento del móvil: escriben en GitHub desde el
// teléfono, y hasta ahora no los probaba nadie.
const prSource = readFileSync('daemon/bento-daemon/src/remote/web/review-pr.js', 'utf8')
const askSource = readFileSync('daemon/bento-daemon/src/remote/web/review-ask.js', 'utf8')

interface PrClient {
  submitComment: () => Promise<void>
  submitReview: () => Promise<void>
  switchPRTab: (name: string) => void
  currentPR: number | null
}

function loadPr(): PrClient {
  const client = globalThis as unknown as PrClient
  document.body.innerHTML = `
    <div id="rv-pr-view"></div>
    <textarea id="rv-comment-text"></textarea>
    <button id="rv-comment-submit"></button>
    <textarea id="rv-submit-body"></textarea>
    <button id="rv-submit-btn"></button>
    <input type="radio" name="rv-event" value="APPROVE" checked>
    <select id="rv-project"><option value="/repo" selected>/repo</option></select>
    <div id="rv-pr-tab-diff" class="rv-pr-tab"></div>
    <div id="rv-pr-tab-comments" class="rv-pr-tab"></div>
    <div id="rv-pr-diff"></div>
    <div id="rv-pr-comments"></div>
    <div id="rv-comments-list"></div>`
  ;(globalThis as unknown as { q: string }).q = '?token=t'
  ;(0, eval)(prSource.replace(/^(let|const) /gm, 'var '))
  client.currentPR = 7
  return client
}

describe('los PRs desde el móvil', () => {
  it('pinta la conversación del PR tal y como la decide el daemon', async () => {
    const client = loadPr() as unknown as { loadPRComments: () => Promise<void> }
    // What `/api/review/pr/comments` answers (`bento_review::pr_discussion`).
    const thread = [
      { author: 'eva', body: 'cambia esto', time: '2026-01-01T00:00:00Z', decision: 'CHANGES_REQUESTED' },
      { author: 'ana', body: 'hecho', time: '2026-01-02T00:00:00Z', decision: null },
    ]
    vi.stubGlobal('fmtDate', (iso: string) => iso.slice(0, 10))
    fetchSpy({ json: () => Promise.resolve(thread) })

    await client.loadPRComments()

    const items = document.querySelectorAll('#rv-comments-list .comment-item')
    expect(items).toHaveLength(2)
    expect(items[0].textContent).toContain('@eva')
    expect(items[0].querySelector('.state-CHANGES_REQUESTED')?.textContent).toBe('CHANGES REQUESTED')
    expect(items[1].querySelector('.comment-state')).toBeNull()
    expect(items[1].textContent).toContain('hecho')
  })

  it('no manda un comentario vacío', async () => {
    const client = loadPr()
    const fetched = fetchSpy()

    await client.submitComment()

    expect(fetched).not.toHaveBeenCalled()
  })

  it('manda el comentario al PR abierto y vacía la caja', async () => {
    const client = loadPr()
    const fetched = fetchSpy()
    const textarea = document.getElementById('rv-comment-text') as HTMLTextAreaElement
    textarea.value = '  esto está mal  '

    await client.submitComment()

    const [url, init] = fetched.mock.calls[0] as [string, RequestInit]
    expect(url).toContain('/api/review/pr/comment')
    expect(url).toContain('pr=7')
    expect(JSON.parse(String(init.body))).toEqual({ body: 'esto está mal' })
    expect(textarea.value).toBe('')
  })

  it('deja el botón usable aunque la petición falle', async () => {
    const client = loadPr()
    vi.stubGlobal('fetch', vi.fn(() => Promise.reject(new Error('sin red'))))
    ;(document.getElementById('rv-comment-text') as HTMLTextAreaElement).value = 'algo'
    const btn = document.getElementById('rv-comment-submit') as HTMLButtonElement

    // Un botón que se queda deshabilitado tras un fallo de red deja el panel
    // muerto hasta recargar.
    await expect(client.submitComment()).rejects.toThrow('sin red')
    expect(btn.disabled).toBe(false)
  })

  it('manda la revisión con el veredicto marcado', async () => {
    const client = loadPr()
    const fetched = fetchSpy()
    ;(document.getElementById('rv-submit-body') as HTMLTextAreaElement).value = 'ok por mí'

    await client.submitReview()

    const [, init] = fetched.mock.calls[0] as [string, RequestInit]
    expect(JSON.parse(String(init.body))).toEqual({ event: 'APPROVE', body: 'ok por mí' })
  })
})

describe('el chat de seguimiento del móvil', () => {
  function loadAsk() {
    document.body.innerHTML = `
      <div id="rv-chat"></div>
      <div id="rv-chat-msgs"><div>lo de antes</div></div>
      <textarea id="rv-ask-input"></textarea>
      <button id="rv-ask-send"></button>`
    ;(0, eval)(askSource.replace(/^(let|const) /gm, 'var '))
    return globalThis as unknown as {
      showChat: () => void
      hideChat: () => void
      sendAsk: () => void
    }
  }

  it('esconder el chat se lleva la conversación de antes', () => {
    const client = loadAsk()

    client.hideChat()

    // Si no, la siguiente review abre con las respuestas de la anterior.
    expect(document.getElementById('rv-chat-msgs')?.innerHTML).toBe('')
    expect((document.getElementById('rv-chat') as HTMLElement).style.display).toBe('none')
  })

  it('no manda una pregunta vacía', () => {
    const client = loadAsk()
    const opened: string[] = []
    vi.stubGlobal('EventSource', class { constructor(url: string) { opened.push(url) } close() {} })
    ;(document.getElementById('rv-ask-input') as HTMLTextAreaElement).value = '   '

    client.sendAsk()

    expect(opened).toEqual([])
  })
})

// El cliente de terminales del móvil. Vive en el mismo daemon y hasta ahora
// solo sabía abrir una shell en casa.
const terminalSource = readFileSync('daemon/bento-daemon/src/remote/web/terminal.js', 'utf8')

interface TerminalClient {
  newTerminalUrl: (cwd: string | null) => string
}

function loadTerminal(): TerminalClient {
  document.body.innerHTML = `
    <div id="page-terminals"></div>
    <div id="list"></div>
    <button id="newbtn"></button>
    <input id="inp">
    <div id="term"></div>
    <div id="dot"></div>`
  ;(globalThis as unknown as { q: string }).q = '?token=t'
  vi.stubGlobal('fetch', vi.fn(() => Promise.resolve({ ok: true, json: () => Promise.resolve([]) } as Response)))
  ;(0, eval)(terminalSource.replace(/^(let|const) /gm, 'var '))
  return globalThis as unknown as TerminalClient
}

describe('abrir una terminal desde el móvil', () => {
  it('la abre en el proyecto que elijas', () => {
    const client = loadTerminal()

    // Sin decir dónde, el daemon la abre en casa — que para trabajar en un
    // proyecto no vale de nada.
    expect(client.newTerminalUrl('/repo/bento')).toBe('/api/terminals?token=t&cwd=%2Frepo%2Fbento')
  })

  it('y sin proyecto, donde el daemon decida', () => {
    const client = loadTerminal()

    expect(client.newTerminalUrl(null)).toBe('/api/terminals?token=t')
  })
})

describe('buscar en el terminal del móvil', () => {
  it('busca hacia delante y hacia atrás con el mismo addon que el escritorio', () => {
    const client = loadTerminal() as unknown as {
      searchTerminal: (addon: unknown, term: string, backwards: boolean) => void
    }
    const calls: string[] = []
    const addon = {
      findNext: (t: string) => calls.push(`next:${t}`),
      findPrevious: (t: string) => calls.push(`prev:${t}`),
    }

    client.searchTerminal(addon, 'error', false)
    client.searchTerminal(addon, 'error', true)

    expect(calls).toEqual(['next:error', 'prev:error'])
  })

  it('no busca una cadena vacía', () => {
    const client = loadTerminal() as unknown as {
      searchTerminal: (addon: unknown, term: string, backwards: boolean) => void
    }
    const calls: string[] = []
    const addon = { findNext: () => calls.push('x'), findPrevious: () => calls.push('x') }

    client.searchTerminal(addon, '   ', false)

    expect(calls).toEqual([])
  })
})

describe('el diff en una columna del móvil', () => {
  type Line = { kind: string, file: string, oldNo: number | null, newNo: number | null, text: string }
  const line = (kind: string, oldNo: number | null, newNo: number | null, text: string, file = 'src/a.ts'): Line =>
    ({ kind, file, oldNo, newNo, text })
  // What the daemon answers (`bento_review::diff_lines::diff_lines`): the
  // count every client anchors comments to, so the page never counts.
  const LINES = [
    line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts'),
    line('hunk', null, null, '@@ -10,3 +10,4 @@'),
    line('context', 10, 10, 'contexto'),
    line('removed', 11, null, 'lo viejo'),
    line('added', null, 11, 'lo nuevo <b>'),
  ]

  function loadLines() {
    return load() as unknown as {
      renderLines: (lines: unknown[], path?: string) => string
      fetchDiffLines: (text: string) => Promise<unknown[]>
    }
  }

  it('numera con lo que manda el daemon y ancla al fichero nuevo', () => {
    document.body.innerHTML = loadLines().renderLines(LINES)

    const anchored = document.querySelectorAll<HTMLElement>('[data-line]')
    expect(anchored).toHaveLength(2)
    expect(anchored[0].dataset.line).toBe('10')
    expect(anchored[1].dataset.line).toBe('11')
    expect(anchored[1].dataset.file).toBe('src/a.ts')
    expect(anchored[1].textContent).toContain('lo nuevo <b>')
  })

  it('no deja comentar donde GitHub no ancla nada', () => {
    document.body.innerHTML = loadLines().renderLines(LINES)

    // Una línea borrada ya no está en la versión nueva; las cabeceras no son
    // código.
    expect(document.querySelector('.dl-del')?.hasAttribute('data-line')).toBe(false)
    expect(document.querySelector('.dl-hdr')?.hasAttribute('data-line')).toBe(false)
    expect(document.querySelector('.dl-del .dl-no')?.textContent).toBe('')
  })

  it('colorea con los tokens que manda el daemon, los mismos que el cli y el móvil', () => {
    // `zap` is no keyword the page would know: only the daemon's tokens say so.
    const tokened = { ...line('added', null, 4, 'zap x'), tokens: [{ kind: 'keyword', text: 'zap' }, { kind: 'plain', text: ' x' }] }
    document.body.innerHTML = loadLines().renderLines([tokened])
    expect(document.querySelector('.sh-keyword')?.textContent).toBe('zap')
    expect(document.querySelector<HTMLElement>('[data-line]')?.textContent).toContain('zap x')
  })

  it('sin cabecera de git ancla al fichero que se está viendo', () => {
    document.body.innerHTML = loadLines().renderLines([line('added', null, 3, 'x', '')], 'otro.ts')

    expect(document.querySelector<HTMLElement>('[data-line]')?.dataset.file).toBe('otro.ts')
  })

  it('pide las líneas al daemon con el diff que ya tiene', async () => {
    const spy = fetchSpy({ json: () => Promise.resolve(LINES) })
    const lines = await loadLines().fetchDiffLines('el diff')

    expect(spy).toHaveBeenCalledWith('/api/review/diff/lines?token=t', { method: 'POST', body: 'el diff' })
    expect(lines).toEqual(LINES)
  })
})

describe('la lista de ficheros del móvil', () => {
  function loadRunWithFiles() {
    return loadRun() as unknown as {
      filterFiles: (files: Array<{ status?: string }>, filter: string) => Promise<unknown>
      isViewed: (path: string) => boolean
      reviewViewed: string[]
    }
  }

  it('pide al daemon qué enseña cada filtro, la regla de los otros dos clientes', async () => {
    const client = loadRunWithFiles()
    const answer = { shown: [1], counts: { all: 2, added: 0, modified: 1, deleted: 1, commented: 0 }, filter: 'M' }
    const fetchMock = vi.fn(async () => new Response(JSON.stringify(answer)))
    vi.stubGlobal('fetch', fetchMock)

    expect(await client.filterFiles([{ status: 'D' }, { status: 'R100' }], 'M')).toEqual(answer)
    const [url, init] = fetchMock.mock.calls[0] as unknown as [string, RequestInit]
    expect(url).toContain('/api/review/file_filter')
    expect(JSON.parse(String(init.body))).toEqual({ files: [{ status: 'D' }, { status: 'R100' }], filter: 'M' })
  })

  it('sabe qué ficheros ya están revisados', () => {
    const client = loadRunWithFiles()
    client.reviewViewed = ['src/a.ts']

    expect(client.isViewed('src/a.ts')).toBe(true)
    expect(client.isViewed('src/b.ts')).toBe(false)
  })
})

describe('abrir con un perfil desde el móvil', () => {
  it('manda el perfil elegido, no el shell', () => {
    const client = loadTerminal() as unknown as {
      newTerminalUrl: (cwd: string | null, profile?: string | null) => string
    }

    // El shell sale del perfil guardado, en el daemon: si viajara por la red,
    // abrir una terminal sería pedir la ejecución de lo que fuera.
    expect(client.newTerminalUrl('/repo', 'perfil-1'))
      .toBe('/api/terminals?token=t&cwd=%2Frepo&profile=perfil-1')
  })

  it('sin perfil, el daemon abre con el shell de siempre', () => {
    const client = loadTerminal() as unknown as {
      newTerminalUrl: (cwd: string | null, profile?: string | null) => string
    }

    expect(client.newTerminalUrl('/repo', null)).toBe('/api/terminals?token=t&cwd=%2Frepo')
  })
})

describe('el diff en dos columnas del móvil', () => {
  type Line = { kind: string, file: string, oldNo: number | null, newNo: number | null, text: string }
  const line = (kind: string, oldNo: number | null, newNo: number | null, text: string, file = 'src/a.ts'): Line =>
    ({ kind, file, oldNo, newNo, text })
  const same = (l: Line) => ({ left: l, right: l })
  // What the daemon answers (`bento_review::diff_lines::split_rows`).
  const ROWS = [
    same(line('header', null, null, 'diff --git a/src/a.ts b/src/a.ts')),
    same(line('hunk', null, null, '@@ -10,2 +10,3 @@')),
    same(line('context', 10, 10, 'contexto')),
    { left: line('removed', 11, null, 'lo viejo'), right: line('added', null, 11, 'lo nuevo') },
    { left: null, right: line('added', null, 12, 'otra <b>') },
  ]

  function loadSplit() {
    return load() as unknown as {
      renderSplitRows: (rows: unknown[], path?: string) => string
      fetchSplitRows: (text: string) => Promise<unknown[]>
    }
  }

  it('numera cada lado con lo que manda el daemon y ancla los comentarios al fichero nuevo', () => {
    document.body.innerHTML = loadSplit().renderSplitRows(ROWS)

    const rows = document.querySelectorAll('.split-row')
    expect(rows).toHaveLength(3)
    expect(rows[1].querySelector('.split-del .dl-no')?.textContent).toBe('11')
    expect(rows[1].querySelector('.split-add')?.getAttribute('data-line')).toBe('11')
    expect(rows[1].querySelector('.split-add')?.getAttribute('data-file')).toBe('src/a.ts')
    expect(rows[2].querySelector('.split-left.split-empty')).not.toBeNull()
    expect(rows[2].textContent).toContain('otra <b>')
    expect(document.querySelector('.dl-hdr')?.textContent).toContain('diff --git')
  })

  it('sin cabecera de git ancla al fichero que se está viendo', () => {
    const rows = [{ left: null, right: line('added', null, 3, 'x', '') }]
    document.body.innerHTML = loadSplit().renderSplitRows(rows, 'otro.ts')

    expect(document.querySelector('.split-add')?.getAttribute('data-file')).toBe('otro.ts')
  })

  it('pide las filas al daemon con el diff que ya tiene', async () => {
    const spy = fetchSpy({ json: () => Promise.resolve(ROWS) })
    const rows = await loadSplit().fetchSplitRows('el diff')

    expect(spy).toHaveBeenCalledWith('/api/review/diff/split?token=t', { method: 'POST', body: 'el diff' })
    expect(rows).toEqual(ROWS)
  })
})
