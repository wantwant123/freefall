<script setup lang="ts">
import { computed, ref, nextTick, watch } from 'vue'
import { invoke, isTauri } from '@tauri-apps/api/core'
import {
  FileUp,
  ArrowDown,
  ArrowUp,
  Bookmark,
  Plus,
  Pause,
  Play,
  Square,
  Check,
  X,
  Trash2,
  SkipForward,
  Monitor,
  ChevronDown,
  RotateCcw,
  LoaderCircle,
  Layers,
  FolderOpen,
  ListOrdered,
  ArrowLeft,
  Sparkles,
  Workflow,
  FileText,
  CircleAlert,
} from 'lucide-vue-next'
import type { Profile, Request, RunEvent, Paused, Target } from './model'
import { type Plan, type Step, emptyStep, readPlans, snapshot, splitLines, validSteps } from './workflow'
import './workflow.css'

const props = defineProps<{
  profile?: Profile
  busy: boolean
  paused?: Paused
  changing: boolean
  stopping: boolean
  execute: (request: Request, progress: (e: RunEvent) => void) => Promise<void>
}>()
const emit = defineEmits<{ settings: []; preparing: [value: boolean]; pause: []; resume: []; stop: [] }>()
const LAST = 'freefall.flow.last.v1',
  TEMPLATES = 'freefall.flow.templates.v1'
const source = ref(''),
  file = ref<HTMLInputElement>(),
  filename = ref(''),
  title = ref(''),
  steps = ref<Step[]>([])
const templates = ref<Plan[]>([]),
  saved = ref<Plan>(),
  target = ref<Target>(),
  targets = ref<Target[]>([])
const fault = ref(''),
  info = ref(''),
  pending = ref(''),
  status = ref(''),
  active = ref(-1),
  list = ref<HTMLElement>()
const modal = ref<
  '' | 'templates' | 'target' | 'plan' | 'replace' | 'reset' | 'skip' | 'clear' | 'parameters' | 'discard'
>('')
const variables = ref<Record<string, string>>({})
const template = ref<Plan>()
const progress = computed(() => steps.value.filter((s) => s.state !== 'pending').length)
const done = computed(() => steps.value.filter((s) => s.state === 'done').length)
const ready = computed(() => steps.value.length > 0)
const complete = computed(() => ready.value && progress.value === steps.value.length)
const next = computed(() => steps.value.findIndex((s) => s.state === 'pending'))
const plan = () => ({ title: title.value, steps: steps.value })
const working = computed(() => !!pending.value || props.busy)
const log = (e: unknown) => {
  fault.value = e instanceof Error ? e.message : String(e)
}
function clearMessages() {
  fault.value = ''
  info.value = ''
}
try {
  templates.value = readPlans(TEMPLATES)
  saved.value = readPlans(LAST)[0]
} catch (e) {
  log(e)
}
watch(pending, (v) => emit('preparing', !!v), { flush: 'sync' })
watch(
  () => props.busy,
  (b) => {
    if (!b) modal.value = ''
  },
)
watch(
  () => props.paused,
  () => {
    if (props.busy) reveal()
  },
)
function storeProgress() {
  const copy = snapshot(plan())
  localStorage.setItem(LAST, JSON.stringify([copy]))
  saved.value = copy
}
function load(plan?: Plan) {
  clearMessages()
  modal.value = ''
  steps.value = plan ? snapshot(plan).steps : []
  title.value = plan?.title ?? ''
  source.value = ''
  filename.value = ''
  target.value = undefined
  active.value = -1
  status.value = ''
  reveal()
}
function openTemplate(p: Plan) {
  template.value = p
  const names = new Set(
    p.steps.flatMap((s) => [...s.text.matchAll(/\{\{([^{}\n]{1,40})\}\}/g)].map((m) => m[1])),
  )
  variables.value = Object.fromEntries([...names].map((k) => [k, '']))
  if (names.size) modal.value = 'parameters'
  else load(p)
}
function applyTemplate() {
  if (!template.value) return
  const p = snapshot(template.value, true)
  for (const step of p.steps)
    step.text = step.text.replace(/\{\{([^{}\n]{1,40})\}\}/g, (_, key: string) => variables.value[key] || '')
  load(p)
}
function storeTemplates(plans: Plan[]) {
  try {
    localStorage.setItem(TEMPLATES, JSON.stringify(plans))
    templates.value = plans
    return true
  } catch {
    fault.value = '模板保存失败，请检查本机存储空间。'
    return false
  }
}
function saveTemplate(replace = false) {
  clearMessages()
  try {
    validSteps(steps.value.map((s) => s.text))
    const item = snapshot(plan(), true)
    if (!replace && templates.value.some((p) => p.title === item.title)) {
      modal.value = 'replace'
      return
    }
    if (storeTemplates([item, ...templates.value.filter((p) => p.title !== item.title)]))
      info.value = '模板已保存在本机'
  } catch (e) {
    log(e)
  }
  modal.value = ''
}
function clearSaved() {
  try {
    localStorage.removeItem(LAST)
    saved.value = undefined
    modal.value = ''
    info.value = '已删除本机进度记录'
  } catch (e) {
    log(e)
  }
}
async function prepare(kind: string, content: string) {
  if (!isTauri()) throw new Error('请在 Windows 客户端中使用文档和模型功能。')
  const r = await invoke<{ error?: string; text: string; steps: string[] }>('prepare_workflow', {
    kind,
    content,
  })
  if (r.error) throw new Error(r.error)
  return r
}
async function importFile() {
  const input = file.value
  const item = input?.files?.[0]
  if (!input || !item || working.value) return
  input.value = ''
  clearMessages()
  pending.value = '正在本机读取文件…'
  try {
    if (item.size > 8 * 1024 * 1024) throw new Error('文件不能超过 8 MB。')
    const kind = item.name.split('.').pop()?.toLowerCase() || ''
    const data = await new Promise<string>((resolve, reject) => {
      const reader = new FileReader()
      reader.onload = () => resolve(String(reader.result).split(',')[1] || '')
      reader.onerror = () => reject(new Error('无法打开文件'))
      reader.readAsDataURL(item)
    })
    const r = await prepare(kind, data)
    source.value = r.text
    filename.value = item.name
    title.value = item.name.replace(/\.[^.]+$/, '').slice(0, 80)
  } catch (e) {
    log(e)
  } finally {
    pending.value = ''
  }
}
function confirmChoice() {
  switch (modal.value) {
    case 'skip':
      skip()
      break
    case 'replace':
      saveTemplate(true)
      break
    case 'clear':
      clearSaved()
      break
    case 'reset':
      load(snapshot(plan(), true))
      break
    case 'discard':
      load()
      break
  }
}
async function create(ai = false) {
  clearMessages()
  modal.value = ''
  pending.value = ai ? '正在拆解步骤…' : '正在整理…'
  try {
    const items = ai ? validSteps((await prepare('plan', source.value)).steps) : splitLines(source.value)
    steps.value = items.map(emptyStep)
    title.value = title.value || '新建工作流'
    if (ai) info.value = '请对照原文核对步骤和参数，再开始执行。'
  } catch (e) {
    log(e)
  } finally {
    pending.value = ''
  }
}
function reveal() {
  nextTick(() => list.value?.querySelector('.current')?.scrollIntoView({ block: 'nearest' }))
}
function move(i: number, delta: number) {
  const items = steps.value
  const [row] = items.splice(i, 1)
  items.splice(i + delta, 0, row)
}
function resetStep(row: Step) {
  row.state = 'pending'
  row.result = undefined
}
function editSource() {
  steps.value = []
  clearMessages()
}
function choose(item: Target) {
  target.value = item
  modal.value = ''
}
function add() {
  steps.value.push(emptyStep())
  nextTick(() => {
    const rows = list.value?.querySelectorAll('textarea')
    rows?.[rows.length - 1]?.focus()
  })
}
async function pick() {
  clearMessages()
  modal.value = 'target'
  targets.value = []
  try {
    if (isTauri()) targets.value = await invoke<Target[]>('applications')
  } catch (e) {
    modal.value = ''
    log(e)
  }
}
let skipOnStop = false
function skip() {
  modal.value = ''
  if (props.busy) {
    skipOnStop = true
    emit('stop')
    return
  }
  markSkipped()
}
function markSkipped() {
  const step = steps.value[next.value]
  if (!step) return
  step.state = 'skipped'
  try {
    storeProgress()
  } catch (e) {
    log(e)
  }
  reveal()
}
async function run() {
  if (working.value || complete.value) return
  clearMessages()
  if (!props.profile) {
    emit('settings')
    return
  }
  if (!target.value) {
    await pick()
    return
  }
  const rows = steps.value.filter((s) => s.state === 'pending')
  skipOnStop = false
  active.value = -1
  try {
    const lines = validSteps(rows.map((s) => s.text))
    for (const row of rows) row.result = undefined
    if (lines.some((s) => /\{\{[^{}\n]+\}\}/.test(s)))
      throw new Error('有未填写的模板参数，请替换双花括号中的内容。')
    status.value = '正在启动…'
    await props.execute(
      {
        text: title.value.trim() || '未命名工作流',
        mode: 'drive',
        target: target.value.id,
        demo: false,
        steps: lines,
      },
      (e) => {
        if (e.kind === 'step-start') {
          active.value = steps.value.indexOf(rows[e.index])
          status.value = '正在检查目标窗口'
          reveal()
          try {
            storeProgress()
          } catch {
            fault.value = '进度保存失败，已请求停止'
            emit('stop')
          }
        } else if (e.kind === 'checkpoint') {
          const step = rows[e.index]
          let allow = false
          try {
            if (!step || step !== steps.value[active.value]) throw new Error('进度与任务不匹配')
            step.state = 'done'
            step.result = e.summary
            storeProgress()
            allow = true
          } catch (e) {
            log(e)
          }
          void invoke('answer', { id: e.id, allow }).catch(() => emit('stop'))
        } else {
          status.value = e.error || e.text
          if (e.kind === 'say' && active.value >= 0) steps.value[active.value].result = e.text
        }
      },
    )
    info.value = '工作流已结束，请核对目标窗口中的结果。'
  } catch (e) {
    if (skipOnStop && String(e) === '已停止') {
      markSkipped()
      info.value = '已跳过当前步骤，核对后可继续。'
    } else if (!fault.value) log(e)
  } finally {
    active.value = -1
    skipOnStop = false
    reveal()
  }
}
</script>

<template>
  <section class="flow" aria-label="工作流">
    <div class="flow-heading">
      <div>
        <h1>工作流</h1>
        <p v-if="!ready">从一份操作说明开始，逐步执行并保存进度。</p>
      </div>
      <div class="inline">
        <button v-if="ready" class="nav-mini" :disabled="working" @click="modal = 'discard'">
          <Plus />新建
        </button>
        <button class="outline" :disabled="working" @click="modal = 'templates'">
          <Layers />我的模板 <small>{{ templates.length }}</small>
        </button>
      </div>
    </div>
    <template v-if="!ready">
      <div class="source-panel">
        <div class="source-head between">
          <span class="inline"><FileText />{{ filename || '流程说明' }}</span>
          <button class="outline" :disabled="working" @click="file?.click()"><FileUp />导入文件</button>
          <input ref="file" type="file" hidden accept=".docx,.xlsx,.pdf,.txt,.md" @change="importFile" />
        </div>
        <textarea
          aria-label="流程说明"
          :disabled="working"
          maxlength="60000"
          v-model="source"
          placeholder="粘贴操作步骤，或描述你想完成的流程。&#10;&#10;例如&#10;1. 进入订单列表，筛选昨天的订单&#10;2. 统计已完成的订单数量&#10;3. 按地区汇总，在对话中给出结果"
        />
        <div class="source-foot between">
          <small>Word · Excel · PDF · TXT · Markdown　最多 8 MB</small
          ><small>{{ source.length.toLocaleString() }} / 60,000</small>
        </div>
      </div>
      <div class="flow-actions between">
        <button :disabled="working" @click="add"><Plus />手动添加步骤</button>
        <div class="inline">
          <button class="outline" :disabled="working || !source.trim()" @click="create()">
            <ListOrdered />按行拆分
          </button>
          <button
            class="primary"
            :disabled="working || !source.trim()"
            @click="profile ? (modal = 'plan') : emit('settings')"
          >
            <Sparkles />AI 拆解
          </button>
        </div>
      </div>
      <div class="restore between" v-if="saved">
        <button @click="load(saved)" :disabled="working">
          <FolderOpen /><span>上次进度 · {{ saved.title }}</span
          ><small
            >{{ saved.steps.filter((s) => s.state !== 'pending').length }} / {{ saved.steps.length }}</small
          >
        </button>
        <button
          class="icon"
          title="删除进度"
          aria-label="删除进度"
          @click="modal = 'clear'"
          :disabled="working"
        >
          <Trash2 />
        </button>
      </div>
      <p class="flow-tip" v-else>导入和按行拆分在本机完成。AI 拆解前会请你确认发送内容。</p>
    </template>
    <template v-else>
      <div class="plan-title between">
        <input
          aria-label="工作流名称"
          v-model="title"
          maxlength="80"
          placeholder="未命名工作流"
          :disabled="busy"
        />
        <button class="nav-mini" :disabled="busy" @click="saveTemplate()"><Bookmark />保存模板</button>
      </div>
      <div class="meter">
        <div class="between">
          <span
            >已完成 {{ done }} 步<span v-if="progress > done"> · 已跳过 {{ progress - done }} 步</span></span
          ><b>{{ progress }} / {{ steps.length }}</b>
        </div>
        <div class="track"><div :style="{ width: (progress / steps.length) * 100 + '%' }" /></div>
      </div>
      <div ref="list" class="plan-list">
        <div
          v-for="(row, i) in steps"
          :key="i"
          class="step-row"
          :class="[row.state, { current: i === (active >= 0 ? active : next) }]"
        >
          <span class="marker"
            ><Check v-if="row.state === 'done'" /><SkipForward
              v-else-if="row.state === 'skipped'"
            /><LoaderCircle class="spin" v-else-if="busy && active === i && !paused" /><template v-else>{{
              String(i + 1).padStart(2, '0')
            }}</template></span
          >
          <div class="row-content">
            <textarea
              v-if="!busy && row.state === 'pending'"
              v-model="row.text"
              :aria-label="'步骤 ' + (i + 1)"
              maxlength="2000"
              rows="1"
              placeholder="输入操作和预期结果"
            />
            <span v-else>{{ row.text }}</span>
            <small v-if="row.result">{{ row.result }}</small>
          </div>
          <div class="row-tools inline" v-if="!busy">
            <template v-if="row.state === 'pending'">
              <button
                class="icon"
                :disabled="!i || steps[i - 1].state !== 'pending'"
                aria-label="上移"
                @click="move(i, -1)"
              >
                <ArrowUp />
              </button>
              <button
                class="icon"
                :disabled="i === steps.length - 1 || steps[i + 1].state !== 'pending'"
                aria-label="下移"
                @click="move(i, 1)"
              >
                <ArrowDown />
              </button>
              <button class="icon" aria-label="删除步骤" @click="steps.splice(i, 1)"><Trash2 /></button>
            </template>
            <button v-else @click="resetStep(row)">
              {{ row.state === 'done' ? '重做' : '恢复' }}
            </button>
          </div>
        </div>
        <button v-if="!busy && steps.length < 200" @click="add"><Plus />添加步骤</button>
      </div>
      <div class="flow-runtime" v-if="busy" role="status" :class="{ paused }">
        <Pause v-if="paused" /><LoaderCircle v-else class="spin" /><span>{{
          stopping ? '正在停止' : paused ? '已暂停 · ' + paused.text : status
        }}</span>
      </div>
      <div v-else class="flow-tip">
        <button v-if="!progress && source" @click="editSource"><ArrowLeft />返回原文</button>
        <span>前台执行 · 步骤和参数将明文保存在本机，请勿填写密码</span>
      </div>
      <div class="flow-run between">
        <button class="outline target" :disabled="busy" :title="target?.title" @click="pick">
          <Monitor /><span>{{ target?.name || '选择窗口' }}</span
          ><ChevronDown />
        </button>
        <div class="inline" v-if="busy">
          <button class="primary" v-if="paused" :disabled="changing || stopping" @click="emit('resume')">
            <Play />继续
          </button>
          <button class="outline" v-if="paused" @click="modal = 'skip'" :disabled="changing || stopping">
            <SkipForward />跳过
          </button>
          <button class="outline" v-else @click="emit('pause')" :disabled="changing || stopping">
            <Pause />暂停
          </button>
          <button class="stop" :disabled="stopping" @click="emit('stop')"><Square />停止</button>
        </div>
        <button class="outline" v-else-if="complete" @click="modal = 'reset'"><RotateCcw />重新准备</button>
        <div class="inline" v-else>
          <button class="nav-mini" @click="modal = 'skip'"><SkipForward />跳过当前步</button>
          <button class="primary" @click="run">
            <Play />{{ !profile ? '配置模型' : progress || fault ? '继续执行' : '开始执行' }}
          </button>
        </div>
      </div>
    </template>
    <div class="flow-msg" v-if="pending || fault || info" :class="{ error: fault }" role="status">
      <LoaderCircle v-if="pending" class="spin" /><CircleAlert v-else-if="fault" />{{
        pending || fault || info
      }}
    </div>
    <div class="veil" v-if="modal" @click.self="modal = ''" @keydown.esc="modal = ''">
      <section class="modal" role="dialog">
        <header>
          <h2>
            {{
              {
                templates: '我的模板',
                plan: '确认发送流程说明',
                target: '选择执行窗口',
                replace: '覆盖同名模板？',
                skip: '跳过当前步骤？',
                reset: '重置进度？',
                clear: '删除本机进度？',
                discard: '新建工作流？',
                parameters: '填写模板参数',
              }[modal]
            }}
          </h2>
          <button class="icon" aria-label="关闭" @click="modal = ''"><X /></button>
        </header>
        <template v-if="modal === 'templates'">
          <p>
            模板只保存步骤，打开后从头开始。步骤中的双花括号可定义参数，例如
            <code v-pre>{{ 日期 }}</code>。打开模板会替换当前编辑内容。
          </p>
          <p v-if="!templates.length">还没有模板。编辑步骤后，点击「保存模板」。</p>
          <div class="between template" v-for="p in templates" :key="p.title">
            <button @click="openTemplate(p)">
              <Workflow />{{ p.title }}<small>{{ p.steps.length }} 步</small></button
            ><button
              class="icon"
              aria-label="删除模板"
              @click="storeTemplates(templates.filter((t) => t !== p))"
            >
              <Trash2 />
            </button>
          </div>
        </template>
        <template v-else-if="modal === 'parameters'">
          <label class="parameter" v-for="(_, key) in variables" :key="key"
            >{{ key }}<input v-model="variables[key]" maxlength="500"
          /></label>
          <footer>
            <button
              class="primary"
              @click="applyTemplate"
              :disabled="Object.values(variables).some((v) => !v.trim())"
            >
              应用参数
            </button>
          </footer>
        </template>
        <template v-else-if="modal === 'target'">
          <p>本次执行限于所选窗口。运行中可随时暂停或连按两次 Esc 停止。</p>
          <div class="choices">
            <button v-for="item in targets" :key="item.id" @click="choose(item)">
              <Monitor /><span
                >{{ item.title }}<small>{{ item.name }}</small></span
              >
            </button>
            <p v-if="!targets.length">请先打开或还原目标应用，再重新选择。</p>
          </div>
        </template>
        <template v-else-if="modal === 'plan'">
          <p>
            将编辑区的 {{ source.length }} 个字符发送给 {{ profile?.model }}（{{
              profile?.url
            }}）拆解为步骤，可能产生费用。请先移除敏感信息。此时不会共享屏幕或操作应用。
          </p>
          <footer>
            <button class="outline" @click="modal = ''">取消</button
            ><button class="primary" @click="create(true)">发送并拆解</button>
          </footer>
        </template>
        <template v-else>
          <p v-if="modal === 'replace'">之前保存的同名模板将被替换。</p>
          <p v-if="modal === 'skip'">跳过后不会撤销已生效的操作。请先核对窗口，再继续后面的步骤。</p>
          <p v-if="modal === 'reset'">将所有步骤设为待执行，不会撤销已完成的操作。</p>
          <p v-if="modal === 'discard'">当前未保存的编辑将丢失，已保存的模板和上次进度会保留。</p>
          <p v-if="modal === 'clear'">只清除上次运行记录，已保存的模板会保留。</p>
          <footer>
            <button class="outline" @click="modal = ''">取消</button
            ><button class="primary" @click="confirmChoice">确认</button>
          </footer>
        </template>
      </section>
    </div>
  </section>
</template>
