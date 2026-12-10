// A tool the model can call (function calling): the DB panel
// offers get_columns so it asks for the real columns instead of
// making them up. It lives in core because the domain defines it, not the UI.
export interface AiTool {
  name: string
  // OpenAI spec: { type: 'function', function: { name, description, parameters } }
  schema: Record<string, unknown>
  run: (args: Record<string, unknown>) => Promise<string>
}
