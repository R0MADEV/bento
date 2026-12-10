import { invoke } from '@tauri-apps/api/core'
import { renderMarkdown } from '../notes/renderMarkdown'

// Jira's wiki markup as safe HTML. Reading the markup is the core's
// (`bento_jira::wiki::to_markdown`), as the CLI and the phone read it; here
// its markdown is only drawn. Without an answer the markup shows as text.
export async function jiraWikiToHtml(wiki: string): Promise<string> {
  const markdown = await invoke<string>('jira_wiki_markdown', { wiki }).catch(() => null)
  if (markdown === null) return renderMarkdown(['```', wiki, '```'].join('\n'))
  return renderMarkdown(markdown)
}
