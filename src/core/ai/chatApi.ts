import { buildChatBody, type ChatMessage } from './config'
import { splitLines, deltaFromLine, isDoneLine } from './sseStream'
import type { AiTool } from './tools'

// The two ways of talking to an OpenAI-compatible API: streaming for a
// normal answer, and a non-streaming loop when the model may call
// tools. They lived inside the `createAiChat` closure, where there was no
// way to test them.

// Messages as the API expects them (with tool_calls and tool responses).
interface ApiToolCall { id: string; function: { name: string; arguments: string } }
interface ApiMessage { role: string; content?: string | null; tool_calls?: ApiToolCall[]; tool_call_id?: string }

export interface ChatEndpoint {
  url: string
  headers: Record<string, string>
  model: string
}

export function chatEndpoint(baseUrl: string, model: string, apiKey: string): ChatEndpoint {
  return {
    url: `${baseUrl.replace(/\/$/, '')}/chat/completions`,
    headers: { 'Content-Type': 'application/json', Authorization: `Bearer ${apiKey}` },
    model,
  }
}

// How many times in a row the model may call tools before we give the
// turn up as lost.
const MAX_TOOL_ROUNDS = 6

async function failure(res: Response): Promise<Error> {
  return new Error(`Error ${res.status}: ${(await res.text()).slice(0, 300)}`)
}

/// Calls the model and hands over the text as it arrives.
export async function streamChat(endpoint: ChatEndpoint, messages: ChatMessage[], onDelta: (delta: string) => void): Promise<void> {
  const res = await fetch(endpoint.url, {
    method: 'POST',
    headers: endpoint.headers,
    body: JSON.stringify(buildChatBody(messages, endpoint.model)),
  })
  if (!res.ok || !res.body) throw await failure(res)

  const reader = res.body.getReader()
  const decoder = new TextDecoder()
  let buffer = ''
  let done = false
  while (!done) {
    const chunk = await reader.read()
    if (chunk.done) break
    buffer += decoder.decode(chunk.value, { stream: true })
    const split = splitLines(buffer)
    buffer = split.rest
    for (const line of split.lines) {
      if (isDoneLine(line)) { done = true; break }
      const delta = deltaFromLine(line)
      if (delta) onDelta(delta)
    }
  }
}

/// With tools: non-streaming loop. The model asks for data (get_columns…),
/// we run it and hand it back until it produces the final answer.
/// A failing tool returns its error to the model, which knows how to carry on;
/// what it can't do is swallow the failure silently.
export async function runWithTools(
  endpoint: ChatEndpoint,
  messages: ChatMessage[],
  tools: AiTool[],
  onToolRound: () => void,
): Promise<string> {
  const byName = new Map(tools.map(tool => [tool.name, tool]))
  const conversation: ApiMessage[] = [...messages]

  for (let round = 0; round < MAX_TOOL_ROUNDS; round++) {
    const res = await fetch(endpoint.url, {
      method: 'POST',
      headers: endpoint.headers,
      body: JSON.stringify({ model: endpoint.model, messages: conversation, tools: tools.map(t => t.schema), tool_choice: 'auto' }),
    })
    if (!res.ok) throw await failure(res)

    const data = await res.json() as { choices?: Array<{ message?: ApiMessage }> }
    const reply = data.choices?.[0]?.message
    if (!reply) throw new Error('empty model response')
    if (!reply.tool_calls?.length) return reply.content ?? ''

    conversation.push(reply)
    onToolRound()
    for (const call of reply.tool_calls) {
      const tool = byName.get(call.function?.name)
      let result = 'herramienta desconocida'
      if (tool) {
        try { result = await tool.run(JSON.parse(call.function.arguments || '{}')) }
        catch (err) { result = `error: ${err instanceof Error ? err.message : String(err)}` }
      }
      conversation.push({ role: 'tool', tool_call_id: call.id, content: result })
    }
  }
  throw new Error('too many tool calls')
}
