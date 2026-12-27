export default defineUnlistedScript(() => {
  // 防止重复注入
  if ((window as any).__battery_test_intercepted) return
  ;(window as any).__battery_test_intercepted = true

  window.addEventListener('message', (event: MessageEvent)=>{
    if (event.source !== window || event.data?.type !== 'BATTERYTEST_NEW_TEST') return
    console.log('BATTERYTEST_NEW_TEST')
    // @ts-ignore
    const projectId = new URLSearchParams(window.location.search).get('projectId')
    if (projectId)
      window.open(`/inspect/batterytest?id=&projectId=${projectId}&from=inspect&color=&shape=`)
  })

  // 等待 EasyUI 和 #batteryTestGrid 初始化完成
  const timer = setInterval(() => {
    const $ = (window as any).$
    if (!$?.fn?.datagrid) return
    let opts: any
    try {
      opts = $('#batteryTestGrid').datagrid('options')
    } catch {
      return
    }
    if (!opts) return
    clearInterval(timer)

    // 保留页面原有回调，刷新完成/失败时通知 content script
    const prevOnLoadSuccess = opts.onLoadSuccess
    const prevOnLoadError = opts.onLoadError
    opts.onLoadSuccess = function (this: any, ...args: any[]) {
      window.postMessage({ type: 'BATTERYTEST_GRID_LOADED', success: true, args }, '*')
      return prevOnLoadSuccess?.apply(this, args)
    }
    opts.onLoadError = function (this: any, ...args: any[]) {
      window.postMessage({ type: 'BATTERYTEST_GRID_LOADED', success: false, args }, '*')
      return prevOnLoadError?.apply(this, args)
    }
  }, 50)


})
