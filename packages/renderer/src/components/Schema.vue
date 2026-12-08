<!-- App.vue -->
<template>
  <div class="fixed-element">
    <el-button class="schema-button" type="primary" @click="reloadConfig"
      >重载配置</el-button
    >
  </div>
  <k-form
    class="config-schema"
    v-model="config"
    :schema="ConfigSchema"
    :initial="initial"
  ></k-form>
  <!-- 添加遮罩层 - 现在相对于容器定位 -->
  <div class="loading-mask" v-if="loading" @dblclick="loading = false">
    <div class="loading-content">
      <el-icon class="loading-icon"><Loading /></el-icon>
      <span>正在保存配置，请稍候...<br />双击关闭遮罩</span>
    </div>
  </div>
</template>

<script lang="ts" setup>
import { ref, onMounted, watch } from 'vue'
import { ElMessage } from 'element-plus'
import { Loading } from '@element-plus/icons-vue'
import { Config, ConfigSchema } from '../schema'
import { apiManager } from '../utils/api'
import { ipcManager } from '../utils/ipcManager'

const defaultConfig: Config = {
  server: {
    baseUrl: 'https://',
    username: '',
    password: '',
    port: 25455,
    debug: false,
    logEnabled: false,
  },
  base: {
    autoStart: false,
    silentStart: false,
    nothing: '',
  },
  hotkey: {
    copyEnable: false,
    copyKey: 'ctrl+shift+z',
    uploadEnable: false,
    uploadKey: 'ctrl+shift+u',
    customHotkey: [
      {
        hotkey: 'ctrl+NUMPADADD',
        cmd: 'calc',
      },
    ],
  },
  llm: {
    baseUrl: 'https://api.moonshot.cn/v1',
    apiKey: '',
    model: 'moonshot-v1-128k',
    thinking: false,
  },
  other: {
    queryServerHost: '192.168.0.195',
    batchRenameWatchEnabled: false,
    batchRenameWatchDir: '',
  },
}
const loading = ref(false)
const config = ref<Config>(defaultConfig)
const initial = ref<Config>(defaultConfig)

// 防抖函数
const debounce = (func: Function, delay: number) => {
  let timeoutId: any
  return (...args: any[]) => {
    clearTimeout(timeoutId)
    timeoutId = setTimeout(() => func.apply(null, args), delay)
  }
}

// 防抖保存函数
const debouncedSave = debounce(() => {
  saveConfig()
}, 1000)

async function getConfig() {
  try {
    const appConfigResponse = await apiManager.get('/get-config')
    console.log(appConfigResponse)
    config.value = appConfigResponse
  } catch (error) {
    console.error('获取配置失败:', error)
  }

  watch(
    config,
    (newConfig: Config, oldConfig: Config) => {
      if (oldConfig && newConfig) debouncedSave(newConfig)
    },
    {
      deep: true, // 深度监听对象属性变化
      immediate: false, // 不立即执行
    }
  )
}
async function saveConfig() {
  const tmpConfig: Config = new ConfigSchema(config.value)
  loading.value = true
  try {
    await apiManager.post('/save-config', tmpConfig)
    ipcManager.invoke('reload_config', { config: tmpConfig })
    ElMessage.success('保存成功')
  } catch (error) {
    ElMessage.error(JSON.stringify(error))
  } finally {
    loading.value = false
  }
}

async function reloadConfig() {
  const tmpConfig: Config = new ConfigSchema(config.value)
  loading.value = true
  try {
    await apiManager.post('/reload-config', tmpConfig)
    ElMessage.success('重载成功')
  } catch {
    ElMessage.error('重载失败')
  } finally {
    loading.value = false
  }
}

onMounted(async () => {
  getConfig()
})
</script>

<style scoped>
.fixed-element {
  position: fixed;
  top: 60px;
  left: 150px;
  z-index: 999;
}
.config-schema {
  margin-top: 50px; /* 给按钮留出空间 */
}
.schema-button {
  background-color: var(--color-background-deep);
}
.schema-button:hover {
  background-color: var(--color-primary-hover);
}
.loading-mask {
  position: absolute; /* 改为绝对定位，相对于.pdf-parse-container */
  top: 0;
  left: 0;
  width: 100%;
  height: 180%;
  background-color: rgba(0, 0, 0, 0.5);
  display: flex;
  justify-content: center;
  align-items: center;
  z-index: 10; /* 降低z-index，只要能覆盖当前组件即可 */
}

.loading-content {
  padding: 20px;
  border-radius: 4px;
  display: flex;
  flex-direction: column;
  align-items: center;
  color: var(--color-on-dark); /* 遮罩为深色，文字保持白色 */
}

.loading-icon {
  font-size: 24px;
  margin-bottom: 10px;
  animation: rotate 1.5s linear infinite;
}
</style>
