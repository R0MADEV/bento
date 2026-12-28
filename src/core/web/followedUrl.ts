// The page the webview finished loading becomes the panel's URL when the user
// got there from inside the web (a link, a redirect), so the URL bar, the
// history and reload follow it. Non-web pages (about:blank) are not followed.
const WEB_PAGE = /^https?:\/\//i

export function followedUrl(current: string, loaded: string): string | undefined {
  if (!WEB_PAGE.test(loaded)) return undefined
  if (loaded === current) return undefined
  return loaded
}
