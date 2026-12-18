export type Step = { text: string; state: 'pending' | 'done' | 'skipped'; result?: string }
export type Plan = { title: string; steps: Step[] }
export const emptyStep = (text = ''): Step => ({ text, state: 'pending' })
export const validSteps = (steps: string[]) => {
  if (!steps.length || steps.length > 200) throw new Error('每个工作流需要 1 至 200 步，请检查或分批执行。')
  if (steps.some((s) => !s.trim() || s.length > 2000)) throw new Error('步骤不能为空，每步最多 2000 字。')
  return steps.map((s) => s.trim())
}
export function splitLines(text: string) {
  return validSteps(
    text
      .split(/\r?\n/)
      .map((s) => s.trim().replace(/^(?:[-*•]\s+|\d{1,3}[、)）]\s*|\d{1,3}\.\s+)/, ''))
      .filter(Boolean),
  )
}
export function snapshot(plan: Plan, template = false): Plan {
  return {
    title: plan.title.trim() || '未命名工作流',
    steps: plan.steps.map(({ text, state }) => ({ text, state: template ? 'pending' : state })),
  }
}
export function readPlans(key: string): Plan[] {
  const data = JSON.parse(localStorage.getItem(key) || '[]')
  if (
    !Array.isArray(data) ||
    data.some(
      (p) =>
        typeof p?.title !== 'string' ||
        !Array.isArray(p.steps) ||
        p.steps.some(
          (s: Step) => typeof s?.text !== 'string' || !['done', 'pending', 'skipped'].includes(s.state),
        ),
    )
  )
    throw new Error('本机工作流记录格式异常')
  return data.map((p: Plan) => snapshot(p))
}
