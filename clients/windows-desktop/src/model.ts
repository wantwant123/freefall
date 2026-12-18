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
export const modes = { 'dry-run': '仅预览', drive: '前台执行', background: '后台执行' } as const
export type Mode = keyof typeof modes
export type Progress = {
  kind: 'step' | 'say' | 'action'
  text: string
  ok?: boolean
  error?: string
  via?: string
}
export type Confirm = { kind: 'confirm'; id: string; text: string; seconds: number; share: boolean }
export type Paused = { kind: 'paused'; id: string; text: string }
export type Event = RunEvent | Confirm | Paused | { kind: 'dismiss' } | { kind: 'resumed' }
export type Task = {
  text: string
  scope: string
  demo: boolean
  mode: Mode
  target?: Target
  steps: Progress[]
  result: string
  failed: boolean
}

export function delivery(s: Progress) {
  if (s.kind !== 'action' || !s.ok) return ''
  if (s.via === 'hid-events') return '已发送键鼠输入'
  if (s.via === 'pid-events') return '已投递后台消息'
  if (s.via?.startsWith('ax-')) return '已调用控件'
  return ''
}

export type FlowEvent =
  { kind: 'step-start'; index: number } | { kind: 'checkpoint'; index: number; id: string; summary: string }
export type RunEvent = Progress | FlowEvent
export type Request = { text: string; demo: boolean; mode: Mode; target: string | null; steps?: string[] }
