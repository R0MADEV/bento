// The desktop's language kept in the core (`bento_core::locale`), so the CLI
// and the app speak the same one. localStorage stays the synchronous copy the
// catalogs read while painting; the core is the one both sides agree on.
import { call } from '../core/transport'
import { getAppLocale, setAppLocale, type AppLocale } from './index'

const isLocale = (value: unknown): value is AppLocale => value === 'es' || value === 'en'

function saveCoreLocale(locale: AppLocale): Promise<void> {
  return call<void>('locale_set', { locale }).catch(() => {})
}

/** Takes the core's language. True when it changed the app's, which then has
 *  to reload to paint in it. A core with none yet is handed the app's. */
export async function adoptCoreLocale(): Promise<boolean> {
  const saved = await call<string | null>('locale_get').catch(() => undefined)
  if (saved === undefined) return false
  if (!isLocale(saved)) {
    await saveCoreLocale(getAppLocale())
    return false
  }
  if (saved === getAppLocale()) return false
  setAppLocale(saved)
  return true
}

/** Switches the language everywhere: the app's copy, then the core's, then
 *  `reload` once the core has it, so a reload never loses the change. */
export async function changeLocale(locale: AppLocale, reload: () => void = () => location.reload()): Promise<void> {
  setAppLocale(locale)
  await saveCoreLocale(locale)
  reload()
}
