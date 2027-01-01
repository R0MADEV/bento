// @vitest-environment happy-dom
import { beforeEach, describe, expect, it, vi } from 'vitest'
import { makeLocalStorage } from '../../helpers/localStorage'

const { invokeMock } = vi.hoisted(() => ({ invokeMock: vi.fn() }))
vi.mock('@tauri-apps/api/core', () => ({ invoke: invokeMock }))

import { buildRequestView } from '../../../src/panels/http/httpRequestView'

function view() {
  const built = buildRequestView('http-test')
  document.body.append(built.element)
  const url = built.element.querySelector('.http-url') as HTMLInputElement
  const send = built.element.querySelector('.http-send') as HTMLButtonElement
  const status = built.element.querySelector('.http-status') as HTMLElement
  const response = built.element.querySelector('.http-response') as HTMLElement
  return { built, url, send, status, response }
}

describe('HTTP request view', () => {
  beforeEach(() => {
    vi.stubGlobal('localStorage', makeLocalStorage())
    document.body.replaceChildren()
    invokeMock.mockReset()
  })

  it('sends the request as typed through the core and shows what came', async () => {
    invokeMock.mockResolvedValue({ Ok: { status: 200, statusText: 'OK', headers: [], body: '{\n  "a": 1\n}' } })
    const { built, url, send, status, response } = view()
    built.fill({ method: 'POST', url: 'http://localhost:3000/aps/api/users', headers: 'X-Tenant: acme', body: '{"a":1}' })
    expect(url.value).toBe('http://localhost:3000/aps/api/users')
    send.click()
    await vi.waitFor(() => expect(status.textContent).toBe('200 OK'))
    expect(invokeMock).toHaveBeenCalledWith('http_send', { request: { method: 'POST', url: 'http://localhost:3000/aps/api/users', headers: 'X-Tenant: acme', body: '{"a":1}' } })
    expect(response.textContent).toBe('{\n  "a": 1\n}')
    expect(status.className).toContain('ok')
  })

  it('says which parameters are left to fill when the core did not send it', async () => {
    invokeMock.mockResolvedValue({ Err: { kind: 'missingParams', detail: ['id', 'tab'] } })
    const { url, send, status } = view()
    url.value = 'http://localhost:3000/users/{id}/{tab}'
    send.click()
    await vi.waitFor(() => expect(status.textContent).toContain('{id}, {tab}'))
    expect(status.className).toContain('warn')
  })

  it('says why it failed', async () => {
    invokeMock.mockResolvedValue({ Err: { kind: 'failed', detail: 'connection refused' } })
    const { url, send, status, response } = view()
    url.value = 'http://127.0.0.1:9/'
    send.click()
    await vi.waitFor(() => expect(response.textContent).toBe('connection refused'))
    expect(status.className).toContain('err')
  })
})
