import { t as i18nT } from '../../i18n'
import { invoke } from '@tauri-apps/api/core'
import type { HttpRequest } from '../../generated/bindings/HttpRequest'
import type { HttpResponse } from '../../generated/bindings/HttpResponse'
import type { SendError } from '../../generated/bindings/SendError'
import { showContextMenu } from '../../ui/contextMenu'
import { icon } from '../../ui/helpers/icons'
import { askAi } from '../../ui/askAi'

// The request being written (method, URL, headers, body) and the response it
// got. Kept per panel; what fills it (an endpoint, an environment) is the
// panel's.

const COMMON_HEADERS = [
  'Content-Type: application/json',
  'Accept: application/json',
  'Authorization: Bearer ',
  'Content-Type: application/x-www-form-urlencoded',
  'X-Requested-With: XMLHttpRequest',
]

const BODY_TEMPLATES: { label: string; header?: string; body: string }[] = [
  { label: 'JSON', header: 'Content-Type: application/json', body: '{\n  "": ""\n}' },
  { label: 'Form urlencoded', header: 'Content-Type: application/x-www-form-urlencoded', body: i18nT('http.fieldValueOtherValue') },
  { label: i18nT('http.emptyText'), body: '' },
]

interface SavedRequest { method: string; url: string; headers: string; body: string }

const STATE_KEY = (id: string) => `bento.http.${id}`
const METHODS = ['GET', 'POST', 'PUT', 'PATCH', 'DELETE']

const JSON_CONTENT_TYPE = 'Content-Type: application/json'

/** What the core answers a request sent. */
type SendOutcome = { Ok: HttpResponse } | { Err: SendError }

function statusKind(status: number): 'ok' | 'warn' | 'err' {
  if (status >= 500) return 'err'
  if (status >= 400) return 'warn'
  return 'ok'
}

export interface RequestFill { method: string; url: string; headers: string; body: string }

export interface RequestView {
  element: HTMLElement
  url: HTMLInputElement
  importBtn: HTMLButtonElement
  fill: (request: RequestFill) => void
  save: () => void
  showStatus: (text: string, kind: 'ok' | 'warn' | 'err' | '') => void
  focus: () => void
  dispose: () => void
}

export function buildRequestView(id: string): RequestView {
  const bar = document.createElement('div')
  bar.className = 'http-bar'
  const method = document.createElement('select')
  method.className = 'http-method'
  METHODS.forEach(m => {
    const opt = document.createElement('option')
    opt.value = m
    opt.textContent = m
    method.appendChild(opt)
  })
  const url = document.createElement('input')
  url.className = 'http-url'
  url.placeholder = i18nT('http.urlPlaceholder')
  url.spellcheck = false
  const importBtn = document.createElement('button')
  importBtn.className = 'http-import'
  importBtn.textContent = i18nT('http.importOpenapi')
  importBtn.title = i18nT('http.enterTheUrlOfASwaggerJsonOpenapi')
  const sendBtn = document.createElement('button')
  sendBtn.className = 'http-send'
  sendBtn.textContent = i18nT('common.send')
  bar.append(method, url, importBtn, sendBtn)

  const reqHeaders = document.createElement('textarea')
  reqHeaders.className = 'http-area'
  reqHeaders.placeholder = i18nT('common.headersOnePerLineContentTypeApplicationJson')
  reqHeaders.spellcheck = false
  const reqBody = document.createElement('textarea')
  reqBody.className = 'http-area'
  reqBody.placeholder = i18nT('http.requestBodyJsonText')
  reqBody.spellcheck = false

  const headersField = labeled(i18nT('http.headers'), reqHeaders, [
    action(i18nT('http.common'), el => showContextMenu(rectLeft(el), rectBottom(el),
      COMMON_HEADERS.map(h => ({ label: h, onClick: () => { void addHeader(h) } })))),
  ])
  const bodyField = labeled('Body', reqBody, [
    action(i18nT('http.template'), el => showContextMenu(rectLeft(el), rectBottom(el),
      BODY_TEMPLATES.map(t => ({ label: t.label, onClick: () => {
        reqBody.value = t.body
        save()
        if (t.header) void addHeader(t.header)
      } })))),
    action(i18nT('common.format'), () => {
      void invoke<string>('http_pretty', { body: reqBody.value }).then(body => { reqBody.value = body; save() })
    }),
  ])

  const reqSection = document.createElement('div')
  reqSection.className = 'http-req'
  reqSection.append(headersField, bodyField)

  const status = document.createElement('div')
  status.className = 'http-status'
  const response = document.createElement('pre')
  response.className = 'http-response'
  const askAiBtn = document.createElement('button')
  askAiBtn.className = 'http-ask-ai'
  askAiBtn.title = i18nT('http.sendTheResponseToAiChat')
  askAiBtn.innerHTML = icon('chat')
  askAiBtn.addEventListener('click', () => {
    const body = response.textContent?.trim()
    if (body) askAi(`Contexto — respuesta HTTP:\n\n\`\`\`\n${body}\n\`\`\`\n\n`)
  })
  const resSection = document.createElement('div')
  resSection.className = 'http-res'
  resSection.append(status, askAiBtn, response)

  // Draggable divider: give more height to the request (big body) or the response.
  const divider = document.createElement('div')
  divider.className = 'http-divider'
  let dragging = false
  const onMove = (e: MouseEvent): void => {
    if (!dragging) return
    const top = reqSection.getBoundingClientRect().top
    reqSection.style.height = `${Math.max(80, e.clientY - top)}px`
  }
  const onUp = (): void => { dragging = false }
  divider.addEventListener('mousedown', e => { dragging = true; e.preventDefault() })
  window.addEventListener('mousemove', onMove)
  window.addEventListener('mouseup', onUp)

  const main = document.createElement('div')
  main.className = 'http-main'
  main.append(bar, reqSection, divider, resSection)

  const fields = [url, reqHeaders, reqBody]
  fields.forEach(el => el.addEventListener('keydown', e => e.stopPropagation()))

  const saved = readState()
  if (saved) {
    method.value = saved.method
    url.value = saved.url
    reqHeaders.value = saved.headers
    reqBody.value = saved.body
  }

  function readState(): SavedRequest | null {
    try { return JSON.parse(localStorage.getItem(STATE_KEY(id)) ?? '') } catch { return null }
  }
  const save = (): void => {
    const state: SavedRequest = { method: method.value, url: url.value, headers: reqHeaders.value, body: reqBody.value }
    try { localStorage.setItem(STATE_KEY(id), JSON.stringify(state)) } catch { /* lleno */ }
  }
  ;[method, url, reqHeaders, reqBody].forEach(el => el.addEventListener('change', save))

  // A header added unless one of its name is there (the core's `with_header`).
  const addHeader = async (line: string): Promise<void> => {
    reqHeaders.value = await invoke<string>('http_with_header', { text: reqHeaders.value, line }).catch(() => reqHeaders.value)
    save()
  }

  const fill = (request: RequestFill): void => {
    method.value = request.method
    url.value = request.url
    reqBody.value = request.body
    reqHeaders.value = request.headers
    save()
    if (request.body) void addHeader(JSON_CONTENT_TYPE)
  }

  const showStatus = (text: string, kind: 'ok' | 'warn' | 'err' | ''): void => {
    status.className = kind ? `http-status ${kind}` : 'http-status'
    status.textContent = text
  }

  // Sent by the core (`http_request::send`), which says when it was not:
  // `{parameters}` to fill, or why the connection failed.
  const send = (): void => {
    if (!url.value.trim()) return
    save()
    showStatus('…', '')
    response.textContent = ''
    const request: HttpRequest = { method: method.value, url: url.value.trim(), headers: reqHeaders.value, body: reqBody.value }
    invoke<SendOutcome>('http_send', { request })
      .then(outcome => {
        if ('Ok' in outcome) { showResponse(outcome.Ok); return }
        showError(outcome.Err)
      })
      .catch(err => showError({ kind: 'failed', detail: String(err) }))
  }

  const showResponse = (res: HttpResponse): void => {
    showStatus(`${res.status} ${res.statusText}`, statusKind(res.status))
    response.textContent = res.body
  }

  const showError = (error: SendError): void => {
    if (error.kind === 'missingParams') {
      const parameters = error.detail.map(name => `{${name}}`).join(', ')
      showStatus(i18nT('http.fillUrlParameters', { parameters }), 'warn')
      return
    }
    showStatus(i18nT('common.error'), 'err')
    response.textContent = error.detail
  }

  sendBtn.addEventListener('click', send)
  url.addEventListener('keydown', e => { if (e.key === 'Enter') { e.preventDefault(); send() } })

  return {
    element: main,
    url,
    importBtn,
    fill,
    save,
    showStatus,
    focus: () => url.focus(),
    dispose: () => {
      save()
      window.removeEventListener('mousemove', onMove)
      window.removeEventListener('mouseup', onUp)
    },
  }
}

function labeled(label: string, el: HTMLElement, actions: HTMLElement[] = []): HTMLElement {
  const wrap = document.createElement('div')
  wrap.className = 'http-field'
  const row = document.createElement('div')
  row.className = 'http-label-row'
  const txt = document.createElement('span')
  txt.className = 'http-label'
  txt.textContent = label
  row.append(txt, ...actions)
  wrap.append(row, el)
  return wrap
}

function action(text: string, onClick: (el: HTMLElement) => void): HTMLElement {
  const btn = document.createElement('button')
  btn.className = 'http-action'
  btn.textContent = text
  btn.addEventListener('click', () => onClick(btn))
  return btn
}

const rectLeft = (el: HTMLElement): number => el.getBoundingClientRect().left
const rectBottom = (el: HTMLElement): number => el.getBoundingClientRect().bottom
