export type Profile = { vendor: string; url: string; model: string; saved: boolean }
export type Target = { name: string; title: string; id: string }
export const services: Record<string, [string, string, string]> = {
  'openai-compatible': ['OpenAI 兼容接口', '', ''],
  openai: ['OpenAI', 'https://api.openai.com/v1', 'gpt-6-luna'],
  anthropic: ['Anthropic · Claude', 'https://api.anthropic.com/v1', 'claude-haiku-5-5'],
  gemini: ['Google · Gemini', 'https://generativelanguage.googleapis.com/v1beta', ''],
  openrouter: ['OpenRouter', 'https://openrouter.ai/api/v1', 'anthropic/claude-haiku-5.5'],
  deepseek: ['DeepSeek', 'https://api.deepseek.com', 'deepseek-flash'],
  ollama: ['Ollama · 本地', 'http://localhost:11434/v1', 'qwen3-vl:4b-instruct'],
}
export type Progress = { kind: 'step' | 'say' | 'action'; text: string; ok?: boolean; error?: string }
export type Confirm = { kind: 'confirm'; id: string; text: string; seconds: number; share: boolean }
export type Event = Progress | Confirm | { kind: 'dismiss' }
export type Task = {
  text: string
  scope: string
  demo: boolean
  background: boolean
  steps: Progress[]
  result: string
  failed: boolean
}
