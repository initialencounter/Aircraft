import { waitForElement } from "../share/utils";

export default defineContentScript({
  runAt: 'document_end',
  matches: ['https://*/inspect/batterytest/project/main*'],
  allFrames: true,
  async main() {
    entrypoint()
  },
})

async function entrypoint() {
  injectBatteryTestInterceptor()
  // 首次打开, 不需要点刷新
  const reloaded = waitForGridReload()
  const args = await reloaded
  console.log('[BatteryTest] 刷新结果:', args)
  if (args?.[0]?.total === 0){
    window.postMessage({ type: 'BATTERYTEST_NEW_TEST'}, '*')
  }

  chrome.runtime.onMessage.addListener(async (request) => {
    if (request.action !== 'clickBatteryTestToolbarButton') return
    const button = await waitForElement(
      '#toolbar > p > a:nth-child(2)'
    ) as HTMLElement | null
    if (!button) return
    const reloaded = waitForGridReload() // 先挂监听再点击，避免竞态
    button.click()
    const args = await reloaded
    console.log('[BatteryTest] 刷新结果:', args)
    if (args?.[0]?.total === 0){
      window.postMessage({ type: 'BATTERYTEST_NEW_TEST'}, '*')
    }
  })
  const projectId = new URLSearchParams(window.location.search).get("projectId")
  if (!projectId) return

  function insertOpenSummaryButton() {
    for (let i = 0; i <= 2; i++) {
      const tableRow = document.querySelector(`#datagrid-row-r1-2-${i}`) as HTMLTableRowElement
      if (!tableRow) return
      const oprateField = tableRow.children[4] as HTMLTableCellElement
      if (!oprateField) return
      const existingCell = oprateField.children[0] as HTMLElement
      if (!existingCell) return
      if (existingCell.dataset.summaryInserted) continue // 已经插入过按钮了
      const summaryId = existingCell.children?.[0]?.getAttribute("onclick")?.match(/preview\('(\w+)'\)/)?.[1]
      if (!summaryId) return
      const separator = document.createTextNode(" | ")
      const openSummaryAnchor = document.createElement("a")
      openSummaryAnchor.href = "javascript:void(0)"
      openSummaryAnchor.addEventListener("click", () => {
        window.open(`/inspect/batterytest?id=${summaryId}&projectId=${projectId}&from=query`)
      })
      openSummaryAnchor.innerText = "打开概要"
      existingCell.appendChild(separator)
      existingCell.appendChild(openSummaryAnchor)
      existingCell.dataset.summaryInserted = "true"
    }
  }

  setInterval(() => {
    insertOpenSummaryButton()
  }, 200)

}

function injectBatteryTestInterceptor() {
  if ((window as any).__battery_test_intercepted) return

  const script = document.createElement('script')
  script.src = chrome.runtime.getURL('batteryTest-interceptor.js')
  script.onload = () => {
    ;(window as any).__battery_test_intercepted = true
    script.remove()
  }
  script.onerror = (e) => {
    console.error('[BatteryTest Hook] Failed to load interceptor script:', e)
  }

  try {
    const target = document.head || document.documentElement || document
    target.appendChild(script)
  } catch (e) {
    console.error('[BatteryTest Hook] Failed to inject script:', e)
  }
}

function waitForGridReload(timeout = 10000) {
  return new Promise<Array<{total: number}>>((resolve) => {
    const onMessage = (event: MessageEvent) => {
      if (event.source !== window || event.data?.type !== 'BATTERYTEST_GRID_LOADED') return
      window.removeEventListener('message', onMessage)
      clearTimeout(timer)
      resolve(event.data.args)
    }
    const timer = setTimeout(() => {
      window.removeEventListener('message', onMessage)
      resolve([{total: 0}])
    }, timeout)
    window.addEventListener('message', onMessage)
  })
}

