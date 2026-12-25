import { isPermissionGranted, requestPermission, sendNotification } from '@tauri-apps/plugin-notification'
import type { CiNotice } from '../core/git/ciNotices'

/// Shows `notice` as a system notification, asking for permission the first
/// time. Refused or unavailable, it shows nothing.
export async function showOsNotification(notice: CiNotice): Promise<void> {
  let granted = await isPermissionGranted().catch(() => false)
  if (!granted) granted = (await requestPermission().catch(() => 'denied')) === 'granted'
  if (!granted) return
  sendNotification({ title: notice.title, body: notice.body })
}
