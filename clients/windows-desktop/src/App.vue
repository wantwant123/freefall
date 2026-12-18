<script setup lang="ts">
import { computed, nextTick, onMounted, onUnmounted, ref } from 'vue'
import { Channel, invoke, isTauri } from '@tauri-apps/api/core'
import {
  PictureInPicture2,
  GripVertical,
  Expand,
  PanelBottomClose,
  Minus,
  Plus,
  Workflow,
  Settings2,
  Play,
  Pause,
  MessageSquare,
  ChevronDown,
  ArrowUp,
  Monitor,
  Square,
  History,
  ShieldCheck,
  Layers,
  RefreshCw,
  X,
  AppWindow,
  CircleCheck,
  CircleAlert,
  ScanText,
  FilePenLine,
  ListChecks,
  LoaderCircle,
  Trash2,
  CircleHelp,
  LockKeyhole,
  Check,
} from 'lucide-vue-next'
import {
  delivery,
  modes,
  type Mode,
  type Confirm,
  type Paused,
  type Event,
  type Profile,
  type Target,
  type Task,
  type Request,
  type RunEvent,
} from './model'
import Settings from './Settings.vue'
import FlowEditor from './FlowEditor.vue'
import Landscape from './Landscape.vue'
import mark from './mark.svg'

const native = isTauri()
const workflow = ref(false)
const preparing = ref(false)
const locked = computed(() => busy.value || preparing.value)
function showWorkflow(open: boolean) {
  if (locked.value) return
  notice.value = ''
  workflow.value = open
}
const current = ref<Profile>(),
  settings = ref(false),
  picker = ref(false),
  help = ref(false)
const targets = ref<Target[]>([]),
  selected = ref<Target>(),
  screen = ref(false)
const scope = computed(() => selected.value?.name ?? (screen.value ? '主显示器' : '选择应用'))
const busy = ref(false),
  stopping = ref(false),
  paused = ref<Paused>(),
  changing = ref(false),
  mode = ref<Mode>('dry-run'),
  notice = ref(''),
  input = ref('')
const tasks = ref<Task[]>([]),
  task = ref<Task>(),
  dialog = ref<Confirm>(),
  seconds = ref(0)
const transcript = ref<HTMLElement>(),
  field = ref<HTMLTextAreaElement>()
let timer: number | undefined
const examples = [
  { icon: ScanText, title: '提取文字', text: '提取当前应用画面中的文字，按阅读顺序整理。' },
  { icon: ListChecks, title: '梳理重点', text: '总结当前应用里显示的内容，列出三个关键点。' },
  { icon: FilePenLine, title: '填写内容', text: '在选定应用的输入框中填写“会议时间待确认”，不要发送。' },
]
function revealPause() {
  if (paused.value) scroll()
}
onMounted(async () => {
  window.addEventListener('resize', revealPause)
  if (native)
    try {
      current.value = await invoke<Profile>('profile')
    } catch (e) {
      notice.value = String(e)
    }
})
onUnmounted(() => {
  window.removeEventListener('resize', revealPause)
  clearInterval(timer)
})
const overlay = computed(() => !!(dialog.value || settings.value || picker.value || help.value))
async function windowAction(action: 'main' | 'float' | 'hide' | 'drag') {
  if (!native) {
    if (action !== 'drag') notice.value = '窗口与托盘操作请在 Windows 客户端中使用。'
    return
  }
  try {
    await invoke('window_action', { action })
  } catch (e) {
    notice.value = String(e)
  }
}
async function openSettings() {
  if (window.matchMedia('(max-width: 640px)').matches) await windowAction('main')
  settings.value = true
}
function fill(text: string) {
  input.value = text
  field.value?.focus()
}
function prepareDrive(entry: Task) {
  if (busy.value || !entry.target) return
  choose(entry.target)
  mode.value = 'drive'
  fill(entry.text)
}
function clearHistory() {
  tasks.value = []
  reset()
}
function openHistory(entry: Task) {
  showWorkflow(false)
  task.value = entry
}
function reset() {
  showWorkflow(false)
  task.value = undefined
  input.value = ''
  notice.value = ''
  mode.value = 'dry-run'
  screen.value = false
  selected.value = undefined
  nextTick(() => field.value?.focus())
}
function save(p: Profile) {
  current.value = p
  settings.value = false
  notice.value = ''
  nextTick(() => field.value?.focus())
}
function choose(item?: Target) {
  selected.value = item
  screen.value = !item
  picker.value = false
  mode.value = 'dry-run'
}
async function refresh() {
  picker.value = true
  if (!native) return
  try {
    targets.value = await invoke<Target[]>('applications')
  } catch (e) {
    notice.value = String(e)
    picker.value = false
  }
}
async function answer(allow: boolean) {
  if (!dialog.value) return
  const id = dialog.value.id
  dialog.value = undefined
  clearInterval(timer)
  await invoke('answer', { id, allow })
}
async function changeExecution(resume?: Paused) {
  if (changing.value || stopping.value || paused.value !== resume) return
  changing.value = true
  try {
    if (resume) await invoke('answer', { id: resume.id, allow: true })
    else await invoke('pause')
  } catch (e) {
    notice.value = String(e)
    changing.value = false
  }
}
async function stop() {
  stopping.value = true
  try {
    await invoke('stop')
  } catch (e) {
    notice.value = String(e)
    stopping.value = false
  }
}
function scroll() {
  nextTick(() => {
    if (transcript.value) transcript.value.scrollTop = transcript.value.scrollHeight
  })
}
async function run(demo = false) {
  if (busy.value) return
  if (demo) showWorkflow(false)
  notice.value = ''
  if (!demo) {
    if (!current.value) {
      await openSettings()
      return
    }
    if (!input.value.trim()) {
      field.value?.focus()
      return
    }
    if (!selected.value && !screen.value) {
      await refresh()
      return
    }
  }
  if (!native) {
    notice.value = '浏览器仅用于预览界面，请在 Windows 客户端中运行。'
    return
  }
  const text = demo ? '离线演示 · 模拟点击与输入' : input.value.trim()
  const runMode = demo ? 'dry-run' : mode.value
  tasks.value.unshift({
    text,
    scope: demo ? '演示桌面' : scope.value,
    demo,
    mode: runMode,
    target: demo ? undefined : selected.value,
    steps: [],
    result: '',
    failed: false,
  })
  tasks.value.length = Math.min(tasks.value.length, 30)
  const entry = tasks.value[0]
  task.value = entry
  if (!demo) input.value = ''
  try {
    await execute({ text, demo, mode: runMode, target: entry.target?.id ?? null }, (e) => {
      if (e.kind === 'checkpoint' || e.kind === 'step-start') return
      if (demo && e.kind === 'say') {
        e.text = entry.steps.some((s) => s.kind === 'say')
          ? '演示结束，没有向真实应用发送内容。'
          : '这是离线演示，以下点击和输入只在模拟桌面上规划。'
      }
      entry.steps.push(e)
      scroll()
    })
    entry.failed = entry.steps.some((s) => s.ok === false)
    const delivered = entry.steps.filter(delivery).length
    entry.result =
      runMode === 'dry-run'
        ? '仅预览，未向桌面发送任何操作'
        : delivered
          ? `已发送 ${delivered} 次操作，请在目标应用核对结果`
          : '未向目标应用发送操作'
    if (entry.failed) entry.result += '，部分步骤失败'
  } catch (e) {
    entry.result = (runMode === 'dry-run' ? '仅预览，未操作桌面 · ' : '') + String(e)
    entry.failed = true
  }
  scroll()
}
async function execute(request: Request, progress: (event: RunEvent) => void) {
  if (busy.value) throw new Error('已有任务正在执行')
  busy.value = true
  stopping.value = false
  notice.value = ''
  mode.value = request.mode
  const events = new Channel<Event>()
  let open = true
  events.onmessage = (e) => {
    if (!open) return
    if (e.kind === 'paused' || e.kind === 'resumed') {
      changing.value = false
      paused.value = e.kind === 'paused' ? e : undefined
      scroll()
    } else if (e.kind === 'confirm') {
      dialog.value = e
      seconds.value = Math.ceil(e.seconds)
      clearInterval(timer)
      timer = window.setInterval(() => {
        seconds.value = Math.max(0, seconds.value - 1)
      }, 1000)
    } else if (e.kind === 'dismiss') {
      dialog.value = undefined
      clearInterval(timer)
    } else {
      progress(e)
    }
  }
  try {
    await invoke('start', { request, events })
  } finally {
    open = false
    busy.value = false
    changing.value = false
    paused.value = undefined
    dialog.value = undefined
    clearInterval(timer)
    mode.value = 'dry-run'
    scroll()
  }
}
function send(e: KeyboardEvent) {
  if (e.isComposing || e.shiftKey || e.key !== 'Enter') return
  e.preventDefault()
  run()
}
</script>

<template>
  <aside :inert="overlay">
    <div class="brand"><img :src="mark" alt="" />Freefall</div>
    <button class="primary new" @click="reset" :disabled="locked"><Plus />新建任务</button>
    <button
      class="nav flow-link"
      :class="{ active: workflow }"
      @click="showWorkflow(true)"
      :disabled="locked"
    >
      <Workflow />工作流
    </button>
    <button class="nav" @click="run(true)" :disabled="locked"><Play />离线演示</button>
    <div class="between recent">
      <span>本次会话</span
      ><button
        v-if="tasks.length"
        class="icon"
        aria-label="清空会话记录"
        :disabled="locked"
        @click="clearHistory"
      >
        <Trash2 />
      </button>
    </div>
    <nav>
      <div v-if="!tasks.length" class="empty"><History />暂无任务记录</div>
      <button
        v-for="(item, i) in tasks"
        :key="i"
        class="nav"
        :class="{ active: !workflow && item === task }"
        :disabled="locked"
        @click="openHistory(item)"
      >
        <MessageSquare /><span>{{ item.text }}</span>
      </button>
    </nav>
    <div class="bottom">
      <button class="nav" @click="help = true" :disabled="locked"><CircleHelp />使用帮助</button>
      <button class="nav" @click="openSettings" :disabled="locked"><Settings2 />模型设置</button>
    </div>
  </aside>
  <main :inert="overlay">
    <header class="top">
      <div class="grip" title="拖动悬浮窗" @mousedown.left.prevent="windowAction('drag')">
        <GripVertical /><img :src="mark" alt="" draggable="false" />Freefall
      </div>
      <button class="model" @click="openSettings" :disabled="locked">
        <Layers /><span>{{ current?.model || '连接模型' }}</span
        ><ChevronDown />
      </button>
      <div class="status" :class="{ running: busy, paused: !!paused }">
        <i />{{
          !native
            ? '界面预览'
            : paused
              ? '已暂停共享'
              : busy
                ? dialog
                  ? '等待确认'
                  : '任务运行中'
                : '未共享屏幕'
        }}
      </div>
      <div class="window-tools">
        <button class="float-mode" @click="windowAction('float')" title="切换到置顶悬浮窗">
          <PictureInPicture2 />悬浮窗
        </button>
        <button
          class="icon full-mode"
          aria-label="打开主窗口"
          title="打开主窗口"
          @click="windowAction('main')"
        >
          <Expand />
        </button>
        <button
          class="icon tuck"
          @click="windowAction('hide')"
          aria-label="收起到托盘"
          :title="busy ? '收起到托盘，任务继续运行' : '收起到托盘'"
        >
          <PanelBottomClose class="wide-icon" /><Minus class="narrow-icon" />
        </button>
      </div>
    </header>
    <FlowEditor
      v-show="workflow"
      :profile="current"
      :busy="busy && workflow"
      :paused="paused"
      :changing="changing"
      :stopping="stopping"
      :execute="execute"
      @settings="openSettings"
      @preparing="preparing = $event"
      @pause="changeExecution()"
      @resume="changeExecution(paused)"
      @stop="stop"
    />
    <div v-if="workflow && notice" class="feedback error" role="alert">{{ notice }}</div>
    <div v-show="!workflow" class="workspace" :class="{ thread: task }">
      <div v-if="!task" class="intro">
        <Landscape />
        <button v-if="current" class="small-model" @click="openSettings">
          <Layers /><span>{{ current.model }}</span
          ><ChevronDown />
        </button>
        <h1>{{ current ? '今天，想完成什么？' : '欢迎使用 Freefall' }}</h1>
        <p>
          {{
            current ? '选择一个应用，告诉我你想做什么。' : '连接视觉模型，或先体验一次无需密钥的离线演示。'
          }}
        </p>
        <div v-if="!current" class="welcome">
          <button class="primary" @click="openSettings"><Settings2 />配置模型</button>
          <button class="outline" @click="run(true)"><Play />试用离线演示</button>
        </div>
      </div>
      <div v-else class="transcript" ref="transcript" aria-live="polite">
        <div class="question">{{ task.text }}</div>
        <div class="caption">
          <img :src="mark" alt="" />Freefall
          <small>{{ task.scope }} · {{ modes[task.mode] }}</small>
        </div>
        <div
          v-for="(s, i) in task.steps"
          :key="i"
          class="line"
          :class="{ error: s.ok === false, say: s.kind === 'say' }"
        >
          <CircleAlert v-if="s.ok === false" />
          <ListChecks v-else-if="s.kind === 'action' && task.mode === 'dry-run'" />
          <Check v-else-if="s.kind !== 'say'" />
          <span
            ><strong v-if="s.kind === 'action' && task.mode === 'dry-run'" class="planned">未执行</strong>
            <small v-else-if="delivery(s)" class="delivered">{{ delivery(s) }}</small>{{ s.text
            }}<small v-if="s.error"> · {{ s.error }}</small></span
          >
        </div>
        <div class="line paused" role="status" v-if="paused && !stopping">
          <Pause />{{ changing ? '正在恢复原窗口…' : '已暂停 · ' + paused.text }}
        </div>
        <div class="line" v-else-if="busy">
          <LoaderCircle class="spin" />{{ stopping ? '正在停止' : dialog ? '等待你的确认' : '处理中…' }}
        </div>
        <div v-else class="line result" :class="{ error: task.failed }">
          <CircleAlert v-if="task.failed" /><CircleCheck v-else />{{ task.result }}
        </div>
        <button
          v-if="!busy && task.target && task.mode !== 'drive'"
          class="outline again"
          @click="prepareDrive(task)"
        >
          改用前台执行
        </button>
        <button v-if="!busy && !task.demo" class="outline again" @click="fill(task.text)">修改后再试</button>
      </div>
      <div v-if="notice" class="feedback error" role="alert">{{ notice }}</div>
      <div class="composer">
        <textarea
          ref="field"
          v-model="input"
          :disabled="busy"
          maxlength="4000"
          aria-label="任务内容"
          :placeholder="busy ? task?.text : '描述任务，例如「把当前页面整理成三条要点」'"
          @keydown="send"
        />
        <div class="between">
          <template v-if="busy && task?.mode === 'drive'">
            <button
              v-if="paused"
              class="primary playback"
              :disabled="changing || stopping"
              @click="changeExecution(paused)"
            >
              <Play />继续
            </button>
            <span class="drive-target" :title="task.target?.title">{{ task.scope }} · 前台执行</span>
            <button
              v-if="!paused"
              class="outline playback"
              :disabled="changing || stopping || !!dialog"
              @click="changeExecution()"
            >
              <Pause />暂停
            </button>
          </template>
          <div v-else class="inline">
            <button class="chip" :disabled="busy" @click="refresh">
              <Monitor /><span>{{ scope }}</span
              ><ChevronDown />
            </button>
            <label class="chip" :class="{ live: mode !== 'dry-run' }"
              ><ShieldCheck />
              <select aria-label="执行模式" v-model="mode" :disabled="busy">
                <option value="dry-run">仅预览</option>
                <option value="drive" :disabled="!selected">
                  前台执行{{ selected ? '' : '（先选应用）' }}
                </option>
                <option value="background" :disabled="!selected">
                  后台执行{{ selected ? '' : '（先选应用）' }}
                </option></select
              ><ChevronDown />
            </label>
          </div>
          <button v-if="busy" class="stop" :disabled="stopping" @click="stop"><Square />停止</button>
          <button v-else class="primary send" aria-label="发送任务" :disabled="!input.trim()" @click="run()">
            <ArrowUp />
          </button>
        </div>
      </div>
      <div class="examples" v-if="!task && current">
        <button v-for="e in examples" :key="e.title" @click="fill(e.text)">
          <component :is="e.icon" />{{ e.title }}
        </button>
      </div>
      <div class="footnote">
        {{
          mode === 'drive'
            ? paused
              ? '继续后将激活原窗口，重新读取画面并规划剩余步骤。'
              : '轻微移动不影响执行，接管会暂停。连按两次 Esc 停止。'
            : mode === 'background'
              ? '后台执行会修改应用。浏览器快捷键请用前台执行。'
              : '仅预览会共享画面，不会操作桌面。要实际操作请选择前台执行。'
        }}
      </div>
    </div>
  </main>
  <Settings v-if="settings" :current="current" @close="settings = false" @saved="save" />
  <div class="veil" v-if="picker" @click.self="picker = false" @keydown.esc="picker = false">
    <section class="modal" role="dialog" aria-label="选择应用">
      <header>
        <h2>选择共享范围</h2>
        <div class="inline">
          <button class="icon" @click="refresh" aria-label="刷新应用"><RefreshCw /></button
          ><button class="icon" @click="picker = false" aria-label="关闭"><X /></button>
        </div>
      </header>
      <p>同一进程在目标显示器上的可见窗口将一并共享。请先还原最小化的应用。</p>
      <div class="choices">
        <button v-for="app in targets" :key="app.id" @click="choose(app)">
          <AppWindow /><span
            >{{ app.title }}<small>{{ app.name }} · PID {{ app.id.split('-')[0] }}</small></span
          ><Check v-if="app.id === selected?.id" />
        </button>
        <p v-if="!targets.length">未找到可用应用，请打开目标窗口后刷新。</p>
      </div>
      <button class="nav screen" @click="choose()"><Monitor />整个主显示器 <small>仅预览</small></button>
    </section>
  </div>
  <div class="veil" v-if="dialog">
    <section class="modal" role="alertdialog" aria-modal="true" aria-label="任务确认">
      <header>
        <h2>
          {{
            dialog.share
              ? workflow
                ? '确认工作流与共享范围'
                : '确认' + modes[mode] + '与共享范围'
              : '允许这次操作？'
          }}
        </h2>
        <LockKeyhole />
      </header>
      <p class="summary">{{ dialog.text }}</p>
      <div class="feedback">{{ seconds }} 秒后自动拒绝。可连续按两次 Esc 停止任务。</div>
      <footer>
        <button class="outline" @click="stop">停止任务</button
        ><button class="outline" @click="answer(false)">拒绝</button
        ><button class="primary" :disabled="!seconds" @click="answer(true)">
          {{ dialog.share ? (mode === 'dry-run' ? '开始预览' : '同意并执行') : '仅允许这次' }}
        </button>
      </footer>
    </section>
  </div>
  <div class="veil" v-if="help" @click.self="help = false">
    <section class="modal">
      <header>
        <h2>开始使用</h2>
        <button class="icon" @click="help = false" aria-label="关闭"><X /></button>
      </header>
      <h3>先试一试</h3>
      <p>离线演示使用内置样例，不需要密钥，也不读取屏幕。使用真实任务时，先配置模型并测试连接。</p>
      <h3>选择应用与模式</h3>
      <p>
        仅预览只展示计划。用 Chrome
        查资料时，请选具体窗口和「前台执行」，确认后保持窗口在前台。后台执行可操作部分控件，不支持 Ctrl+T
        等组合键。每次任务结束后会回到仅预览。
      </p>
      <h3>工作流</h3>
      <p>
        导入文档或粘贴说明，按行拆分或使用模型拆解。核对步骤后选择一个窗口执行。每步单独验证，失败后先核对原窗口，再编辑、跳过或继续。运行进度与模板保存在本机，可在工作流内清除。
      </p>
      <h3>暂停与继续</h3>
      <p>
        前台执行时，鼠标位移达到 36
        像素、点击、滚动、按键或切换窗口都会暂停。暂停时不再采集新画面或发送输入。点「继续」会重新读取原窗口，规划剩余步骤。已执行的操作不会撤销，请先核对提交结果。连按两次
        Esc 可停止。
      </p>
      <h3>悬浮窗与系统托盘</h3>
      <p>
        点右上角「悬浮窗」切换到置顶小窗，拖住左上角调整位置。收起到托盘后任务继续运行，需要确认时会重新显示。左击托盘图标打开主窗口，右击可切换窗口、停止任务或退出。
      </p>
      <p>点系统关闭按钮会停止任务并收起到托盘。要完全关闭程序，请在托盘菜单选择「退出 Freefall」。</p>
      <h3>随时停止</h3>
      <p>点击停止，或在普通权限窗口中连按两次 Esc。管理员窗口可能收不到快捷键。停止不会撤销已执行的操作。</p>
      <p>
        任务记录仅保留在当前界面会话中。已保存的模型可在 Windows 凭据管理器中删除，名称为 Freefall
        Desktop/model/v1。
      </p>
    </section>
  </div>
</template>
