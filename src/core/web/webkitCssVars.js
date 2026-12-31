/* global window, document, CSSStyleDeclaration */
// Injected into every page of the web panel (src-tauri web_panel.rs), before
// the page's own scripts. WebKit (macOS, Linux) may run a page's module
// scripts while its stylesheets are still pending, and meanwhile answers a
// computed custom property with "": an app reading its theme colours at
// startup (`getComputedStyle(root).getPropertyValue('--color-primary')`)
// gets nothing and may fail to render. Chromium waits for the sheets, so it
// never sees this. Only a computed style's empty custom property is answered,
// from the :root / html rules already parsed, the last one winning as in the
// cascade; anything else is left untouched.
(() => {
  const proto = CSSStyleDeclaration.prototype
  if (proto.getPropertyValue.bentoCssVars) return

  const native = proto.getPropertyValue
  const nativeComputed = window.getComputedStyle
  const computed = new WeakSet()
  const ROOT_SELECTORS = [':root', 'html']

  window.getComputedStyle = function (...args) {
    const style = nativeComputed.apply(this, args)
    computed.add(style)
    return style
  }

  const rulesOf = sheet => {
    try {
      return sheet.cssRules
    } catch {
      // A cross-origin sheet does not let its rules be read.
      return []
    }
  }

  const declared = name => {
    let value = ''
    for (const sheet of document.styleSheets) {
      for (const rule of rulesOf(sheet)) {
        if (!ROOT_SELECTORS.includes(rule.selectorText)) continue
        const own = native.call(rule.style, name)
        if (own) value = own
      }
    }
    return value
  }

  function getPropertyValue(name) {
    const value = native.call(this, name)
    if (value) return value
    const isCustom = typeof name === 'string' && name.startsWith('--')
    if (!isCustom || !computed.has(this)) return value
    return declared(name)
  }
  getPropertyValue.bentoCssVars = true
  proto.getPropertyValue = getPropertyValue
})()
