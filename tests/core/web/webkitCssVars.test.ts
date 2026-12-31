// @vitest-environment happy-dom
import { afterEach, beforeEach, describe, expect, it } from 'vitest'
import shim from '../../../src/core/web/webkitCssVars.js?raw'

// WebKit runs a page's module scripts while its stylesheets may still be
// pending, and then answers a computed custom property with "". The panel's
// pages get this shim, which reads the value from the sheets already parsed.
const native = CSSStyleDeclaration.prototype.getPropertyValue
const nativeComputed = window.getComputedStyle

function racing(): void {
  // What WebKit answers while the sheets are pending: a computed style has no
  // custom properties yet, though the parsed rules do.
  const pending = new WeakSet<CSSStyleDeclaration>()
  window.getComputedStyle = function (element: Element, pseudo?: string | null): CSSStyleDeclaration {
    const style = nativeComputed.call(window, element, pseudo)
    pending.add(style)
    return style
  }
  CSSStyleDeclaration.prototype.getPropertyValue = function (this: CSSStyleDeclaration, name: string): string {
    if (pending.has(this) && name.startsWith('--')) return ''
    return native.call(this, name)
  }
}

function install(): void {
  new Function(shim)()
}

describe('webkit css variables shim', () => {
  beforeEach(() => {
    document.head.innerHTML = '<style>:root { --color-primary: #6666fe; } html { --color-button: #edeeef; }</style>'
    racing()
  })

  afterEach(() => {
    CSSStyleDeclaration.prototype.getPropertyValue = native
    window.getComputedStyle = nativeComputed
    document.head.innerHTML = ''
  })

  it('answers a root variable the engine left empty from the parsed sheets', () => {
    install()
    const style = getComputedStyle(document.documentElement)
    expect(style.getPropertyValue('--color-primary').trim()).toBe('#6666fe')
    expect(style.getPropertyValue('--color-button').trim()).toBe('#edeeef')
  })

  it('takes the last declaration, as the cascade does', () => {
    document.head.innerHTML += '<style>:root { --color-primary: #ff664a; }</style>'
    install()
    expect(getComputedStyle(document.documentElement).getPropertyValue('--color-primary').trim()).toBe('#ff664a')
  })

  it('leaves an inline style alone: an empty value there is the truth', () => {
    install()
    expect(document.documentElement.style.getPropertyValue('--color-primary')).toBe('')
  })

  it('answers nothing for a variable no sheet declares', () => {
    install()
    expect(getComputedStyle(document.documentElement).getPropertyValue('--nope')).toBe('')
  })

  it('installs once however many times the page runs it', () => {
    install()
    const patched = CSSStyleDeclaration.prototype.getPropertyValue
    install()
    expect(CSSStyleDeclaration.prototype.getPropertyValue).toBe(patched)
  })
})
