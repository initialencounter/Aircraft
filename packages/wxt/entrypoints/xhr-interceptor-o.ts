import { getHost } from './modules/utils/helpers'
import { ConsoleLogger } from './modules/utils/logger'

declare global {
  interface Window {
    __xhr_intercepted?: boolean
    __last_intercepted_inspect_task_query_response?: any
  }
  interface XMLHttpRequest {
    __intercepted?: boolean
    _should_intercept_response?: boolean
    _intercepted_method?: string
    _intercepted_url?: string
    _response_intercepted?: boolean
  }
}

interface QueryInspectTaskResponse {
  total: number
  rows: RowsItem[]
}

interface RowsItem {
  id: string
  entrustId: string
  taskName: string
  assignee: string
  createTime: number
  submitUser: string
  backId: null
  parallel: boolean
  completeTime: null
  completeUser: null
  comment: null | string
  projectId: string
  projectNo: string
  projectDate: number
  freezed: boolean
  systemId: string
  companyName: string
  itemCName: string
  serviceType: number
  itemSendSample: number
  submitUserName: string
  submitDate: string
  category: string
  attchmentFiles: string[]
  nextYear: boolean
}

export default defineUnlistedScript(async () => {
  const logger = new ConsoleLogger({
    prefix: '[xhr-interceptor]',
    showTimestamp: true,
    enabled: true,
    level: 'trace',
  })
  // 防止重复注入
  if (window.__xhr_intercepted) {
    return
  }
  window.__xhr_intercepted = true

  async function sleep(ms: number) {
    return new Promise((resolve) => setTimeout(resolve, ms))
  }

  // 拦截 XMLHttpRequest
  if (window.XMLHttpRequest && !window.XMLHttpRequest.prototype.__intercepted) {
    const originalXHROpen = XMLHttpRequest.prototype.open
    const originalXHRSend = XMLHttpRequest.prototype.send

    // @ts-ignore
    XMLHttpRequest.prototype.open = function (
      method,
      url,
      async,
      user,
      password
    ) {
      const originalUrl = typeof url === 'string' ? url : url.toString()
      if (!originalUrl.includes('/rest/flow/task/get/inspect?')) {
        // @ts-ignore
        return originalXHROpen.apply(this, arguments)
      }

      // URL 匹配则始终 hook 返回值
      this._should_intercept_response = true
      // @ts-ignore
      return originalXHROpen.apply(this, arguments)
    }

    XMLHttpRequest.prototype.send = function (_body) {
      if (this._should_intercept_response) {
        const self = this
        // 包装 onreadystatechange
        const originalOnReadyStateChange = this.onreadystatechange
        this.onreadystatechange = function (_event) {
          if (self.readyState === 4) {
            interceptResponse(self)
          }
          if (originalOnReadyStateChange) {
            // @ts-ignore
            originalOnReadyStateChange.apply(self, arguments)
          }
        }

        // 包装 onload
        const originalOnLoad = this.onload
        this.addEventListener('load', function () {
          interceptResponse(self)
          if (originalOnLoad) {
            // @ts-ignore
            originalOnLoad.apply(self, arguments)
          }
        })
      }
      // @ts-ignore
      return originalXHRSend.apply(this, arguments)
    }

    XMLHttpRequest.prototype.__intercepted = true
  }
  await sleep(1000)

  // 拦截并可选修改响应体
  function interceptResponse(xhr: XMLHttpRequest) {
    if (xhr._response_intercepted) return
    xhr._response_intercepted = true

    try {
      const rawText = xhr.responseText
      const data = JSON.parse(rawText)
      insertOriginalFilesNums(data)
    } catch (e) {
      logger.log('[Injected] Failed to read response:', e)
    }
  }

  async function insertOriginalFilesNums(data: QueryInspectTaskResponse) {
    const targets = document.getElementById('datagrid-row-r1-2-0')
      ?.parentElement?.children
    if (!targets) return
    
    for (let i = 0; i < targets.length; i++) {
      const row = targets[i]
      const attchmentFiles = row.children[4] as HTMLTableCellElement
      const projectNo = row.children[0]?.children[0].children[0].innerHTML
      const task = data.rows.find((item) => item?.projectNo === projectNo)
      if (!task) {
        continue
      }
      const originalFilesNums = await getOriginalFilesNums(
        task?.entrustId,
        task?.projectId
      )
      const originalFilesNumsDiv = document.createElement('div')
      originalFilesNumsDiv.className = 'datagrid-cell'
      originalFilesNumsDiv.style.whiteSpace = 'normal'
      originalFilesNumsDiv.style.height = 'auto'

      const originalFilesNumsDivAnchor = document.createElement('a')
      originalFilesNumsDivAnchor.href = `/document/entrust/originalfile/${task?.entrustId}`
      if (originalFilesNums === 0) {
        originalFilesNumsDivAnchor.style.color = 'red'
      }
      originalFilesNumsDivAnchor.innerText = '委: ' + originalFilesNums

      originalFilesNumsDiv.appendChild(originalFilesNumsDivAnchor)
      attchmentFiles.appendChild(originalFilesNumsDiv)
      await sleep(100)
    }
  }
  function countOccurrences(str: string, sub: string) {
    return str.split(sub).length - 1
  }

  async function getOriginalFilesNums(
    entrustId: string,
    pid: string
  ): Promise<number> {
    const host = getHost()
    const response = await fetch(
      `https://${host}/document/entrust/originalfile/${entrustId}`,
      {
        method: 'GET',
        credentials: 'include',
        headers: {
          referer: `https://${host}/document?pid=${pid}`,
        },
      }
    )
    if (!response.ok) {
      console.log(entrustId, 'response failed')
      return 0
    }
    return countOccurrences(await response.text(), '/document/view/wt/')
  }
})
