import { getQmsg } from "../share/qmsg"
import { getClipboardText, getLocalConfig, setProjectNoToClipText, sleep, waitForElement } from "../share/utils"
import { switchFaviconBySystemId } from "./modules/ui/favicon"
import '../assets/message.min.css'
import { ConsoleLogger } from "./modules/utils/logger"

export default defineContentScript({
  runAt: 'document_end',
  matches: ['https://*/inspect/batterytest?*'],
  allFrames: true,
  async main() {
    entrypoint()
  },
})

async function entrypoint() {
  const logger = new ConsoleLogger({
    prefix: '[InspectBatterytest Entrypoint]',
    showTimestamp: true,
    enabled: true,
    level: 'trace',
  });
  const Qmsg = getQmsg()
  const localConfig = await getLocalConfig()
  const projectNoElement = await waitForElement('#projectNo') as HTMLSpanElement// 等待页面内容加载
  const systemId = projectNoElement.innerHTML.slice(0, 5)
  const fromQuery =
    new URLSearchParams(window.location.search).get('from') === 'query'

  if (!(localConfig.setTitleWithProjectNo === false)) {
    if (projectNoElement) {
      document.title = '概要:' + projectNoElement.innerHTML
    }
  }

  if (localConfig.enableCopyProjectNoByClick) {
    if (projectNoElement) {
      if (projectNoElement.parentElement && localConfig.enableCopyProjectNoByClick) {
        projectNoElement.parentElement.addEventListener('click', () => {
          setProjectNoToClipText()
          Qmsg.success('已复制项目编号', { timeout: 500 })
        })
      }
    }
  }

  // 自定义图标
  if (localConfig.customIcon) {
    switchFaviconBySystemId(systemId, localConfig)
  }

  if (
    (localConfig.enableSaveHotKey || localConfig.enableImportHotKey) &&
    !fromQuery
  ) {
    // 监听 Ctrl + S 的按下事件
    document.addEventListener('keydown', function (event) {
      if (!event.ctrlKey) {
        return
      }
      // 检查是否按下了Ctrl+S
      if (event.key === 's' && localConfig.enableSaveHotKey) {
        event.preventDefault() // 阻止默认的保存行为
        myCustomSaveFunction()
      }

      if (event.key === 'd' && localConfig.enableImportHotKey) {
        event.preventDefault() // 阻止默认的保存行为
        importDocument()
      }
    })
  }

  function myCustomSaveFunction() {
    const button = document.getElementById('saveBtn0')
    if (button) {
      if (button.classList.contains('l-btn-disabled')) {
        Qmsg.error('保存失败，操作太快了')
        return
      }
      button.click()
      Qmsg.success('保存成功', { timeout: 500 })
    } else {
      logger.log('Button not found')
      Qmsg.error('保存失败')
    }
  }

  function modifyTestDateInput() {
    const testDateInput = document.getElementById('testDate') as HTMLInputElement
    if (!testDateInput) return

    // EasyUI 将原始 input 隐藏，在其后生成 .textbox span 包裹层
    const textboxSpan = testDateInput.nextElementSibling as HTMLElement
    if (!textboxSpan || !textboxSpan.classList.contains('textbox')) return

    const textboxText = textboxSpan.querySelector<HTMLInputElement>('.textbox-text')
    const textboxValue = textboxSpan.querySelector<HTMLInputElement>('.textbox-value')
    if (!textboxText || !textboxValue) return

    // 移除只读限制，允许直接键入日期
    textboxText.removeAttribute('readonly')

    function handleDateInput() {
      if (!textboxText || !textboxValue) return
      const val = textboxText.value.trim()
      if (!val) return

      const datePattern = /^\d{4}-\d{2}-\d{2}$/
      if (datePattern.test(val) && !isNaN(new Date(val).getTime())) {
        const hiddenInput = document.querySelector("#batteryInspectForm > div > div:nth-child(6) > table > tbody > tr:nth-child(1) > td:nth-child(5) > span > input.textbox-value") as HTMLInputElement
        if (hiddenInput) {
          hiddenInput.value = val
        }
        // 更新隐藏值字段
        textboxValue.value = val
        Qmsg.success('日期已更新', { timeout: 800 })
      } else {
        // 格式非法，恢复上一次有效值
        textboxText.value = textboxValue.value
        Qmsg.error('请输入正确的日期格式：YYYY-MM-DD')
      }
    }

    textboxText.addEventListener('change', handleDateInput)
  }

  function inserttestReportNoInput() {
    const searchButton = document.getElementById("searchBtn") as HTMLAnchorElement
    if (!searchButton?.parentElement?.parentElement) return

    const wrapperTd = document.createElement('td')
    wrapperTd.style.padding = '0'
    wrapperTd.style.whiteSpace = 'nowrap'

    const wrapperDiv = document.createElement('div')
    wrapperDiv.style.display = 'inline-flex'
    wrapperDiv.style.alignItems = 'center'
    wrapperDiv.style.gap = '0'

    const titleElement = document.createElement('span')
    titleElement.textContent = '测试报告编号:'

    const inputElementSpan = document.createElement('span')
    inputElementSpan.className = 'textbox'
    inputElementSpan.style.width = '138px'
    inputElementSpan.style.height = '20px'

    const inputElement = document.createElement('input')
    inputElement.type = 'text'
    inputElement.id = 'qTestReportNo'
    inputElement.className = 'textbox-text  textbox-value'
    inputElement.style.width = '130px'

    inputElementSpan.appendChild(inputElement)
    wrapperDiv.appendChild(titleElement)
    wrapperDiv.appendChild(inputElementSpan)
    wrapperTd.appendChild(wrapperDiv)

    searchButton.parentElement.parentElement.insertBefore(wrapperTd, searchButton.parentElement)
  }

  function injectXHRInterceptor() {
    // 检查是否已经注入过
    if ((window as any).__xhr_intercepted) {
      return;
    }

    const script = document.createElement('script');
    script.src = chrome.runtime.getURL('xhr-interceptor.js');
    script.onload = () => {
      (window as any).__xhr_intercepted = true;
      script.remove();
    };
    script.onerror = (e) => {
      logger.error('[XHR Hook] Failed to load interceptor script:', e);
    };

    try {
      const target = document.head || document.documentElement || document;
      target.appendChild(script);
    } catch (e) {
      logger.error('[XHR Hook] Failed to inject script:', e);
    }
  }

  async function autoFillProjectNo() {
    const importBtn = await waitForElement('#importBtn0') as HTMLButtonElement | null
    if (importBtn) {
      importBtn.addEventListener('click', fillProjectNo)
    }
  }

  async function fillProjectNo() {
    let projectNo = await getClipboardText()
    projectNo = projectNo.replace(/[^0-9A-Z]/g, '')
    const qProjectNo = document.getElementById('qProjectNo') as HTMLInputElement
    const projectNoSpan = document.getElementById('projectNo')
    const currentProjectNo = projectNoSpan?.innerText
    if (
      projectNo.length === 17 &&
      currentProjectNo !== projectNo
    ) {
      qProjectNo.value = projectNo
      const searchButton = document.getElementById(
        'searchBtn'
      ) as HTMLButtonElement
      if (searchButton) {
        await sleep(100)
        searchButton.click()
        await sleep(100)
        const resultRow1 = document.querySelector('#datagrid-row-r6-2-0') as HTMLElement
        if (resultRow1) {
          resultRow1.click()
          resultRow1.addEventListener('dblclick', () => {
            (document.querySelector("#assignSaveBtn") as HTMLAnchorElement)?.click()
          })
        } else {
          logger.log('resultRow1 not found')
        }
      }
    }
  }

  function importDocument() {
    const button = document.getElementById('importBtn0')
    if (button) {
      button.click()
    } else {
      logger.log('Button not found')
    }
  }

  // 启用日期直接编辑
  modifyTestDateInput()

  // 插入测试报告编号输入框
  inserttestReportNoInput()

  // 注入拦截器脚本
  injectXHRInterceptor()

  // 自动填充项目编号
  autoFillProjectNo()
}

