<script setup lang="ts">
import { computed, ref, watch } from 'vue'
import { invoke } from '@tauri-apps/api/core'
import {
  Check,
  X,
  Eye,
  EyeOff,
  LoaderCircle,
  KeyRound,
  ScanLine,
  ListRestart,
  LockKeyhole,
} from 'lucide-vue-next'
import { services, type Profile } from './model'

const props = defineProps<{ current?: Profile }>()
const emit = defineEmits<{ close: []; saved: [profile: Profile] }>()
const draft = ref({
  ...(props.current ?? { vendor: 'openai-compatible', url: '', model: '', saved: false }),
  key: '',
})
const visible = ref(false),
  busy = ref(''),
  info = ref(''),
  error = ref('')
const models = ref<string[]>([])
const reuse = computed(
  () =>
    !!props.current?.saved &&
    draft.value.vendor === props.current.vendor &&
    draft.value.url === props.current.url &&
    !draft.value.key,
)
watch(
  () => draft.value.url,
  () => {
    models.value = []
    draft.value.key = ''
  },
)
watch(
  draft,
  () => {
    error.value = ''
    info.value = ''
  },
  { deep: true, flush: 'sync' },
)
function change() {
  const vendor = draft.value.vendor
  const [, url, model] = services[vendor]
  draft.value = {
    ...(props.current?.vendor === vendor ? props.current : { vendor, url, model, saved: false }),
    key: '',
  }
  models.value = []
}
async function submit(action: string) {
  if (busy.value) return
  busy.value = action
  info.value = error.value = ''
  const args = { profile: draft.value, reuse: reuse.value }
  try {
    if (action === 'save') {
      emit('saved', await invoke<Profile>('save_profile', args))
      return
    }
    const data = await invoke<{ models?: string[]; error?: string; ok?: boolean }>('check_model', {
      ...args,
      listing: action === 'list',
    })
    if (data.error) throw data.error
    if (data.models) {
      models.value = data.models
      if (!models.value.includes(draft.value.model)) draft.value.model = ''
      info.value = models.value.length
        ? '获取到 ' + models.value.length + ' 个模型，点击模型框选择。'
        : '服务未返回模型，请手动填写。'
    } else if (data.ok) info.value = '连接正常，模型已识别测试图片。'
  } catch (e) {
    error.value = String(e)
  } finally {
    busy.value = ''
  }
}
</script>
<template>
  <div class="veil" @click.self="!busy && emit('close')">
    <form
      class="modal settings"
      role="dialog"
      aria-label="模型设置"
      @submit.prevent="submit('save')"
      @keydown.esc="!busy && emit('close')"
    >
      <header>
        <h2>模型设置</h2>
        <button type="button" class="icon" aria-label="关闭" :disabled="!!busy" @click="emit('close')">
          <X />
        </button>
      </header>
      <p>连接一个支持图片输入的模型，供 Freefall 分析画面、规划操作。</p>
      <fieldset :disabled="!!busy">
        <label
          >模型服务<select v-model="draft.vendor" @change="change">
            <option v-for="([label], id) in services" :value="id" :key="id">{{ label }}</option>
          </select></label
        >
        <label
          >API 地址<input
            type="url"
            required
            v-model="draft.url"
            placeholder="https://example.com/v1"
            autocomplete="off"
            spellcheck="false"
        /></label>
        <label
          >API Key <small>本地服务可留空</small>
          <span class="key"
            ><input
              v-model="draft.key"
              :type="visible ? 'text' : 'password'"
              :placeholder="reuse ? '已保存，留空继续使用' : '粘贴服务商提供的密钥'"
              autocomplete="new-password"
              spellcheck="false" />
            <button
              type="button"
              class="icon"
              :aria-label="visible ? '隐藏密钥' : '显示密钥'"
              @click="visible = !visible"
            >
              <EyeOff v-if="visible" /><Eye v-else /></button
          ></span>
        </label>
        <label
          >模型名称<span class="inline"
            ><input
              required
              list="models"
              v-model="draft.model"
              placeholder="输入或获取模型名称"
              autocomplete="off"
              spellcheck="false"
            />
            <datalist id="models"><option v-for="m in models" :value="m" :key="m"></option></datalist>
            <button type="button" class="outline" @click="submit('list')">
              <LoaderCircle v-if="busy === 'list'" class="spin" /><ListRestart v-else />获取模型
            </button></span
          >
        </label>
      </fieldset>
      <p class="hint"><LockKeyhole />配置和密钥保存在当前用户的 Windows 凭据管理器中。</p>
      <div class="feedback" aria-live="polite" :class="{ error }">
        {{ error || info || '连接测试只发送一张生成的色块图，可能消耗少量额度。' }}
      </div>
      <footer>
        <button class="outline" type="button" :disabled="!!busy" @click="submit('test')">
          <LoaderCircle v-if="busy === 'test'" class="spin" /><ScanLine v-else />测试连接
        </button>
        <button class="primary" :disabled="!!busy">
          <Check v-if="current" /><KeyRound v-else />保存并使用
        </button>
      </footer>
    </form>
  </div>
</template>
