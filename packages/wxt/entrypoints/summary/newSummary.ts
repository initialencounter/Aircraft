import { sleep, waitForElement } from '../../share/utils'

export async function openSummary() {
  const summaryPanel = (await waitForElement(
    'body > div:nth-child(9)'
  )) as HTMLAnchorElement
  if (!summaryPanel) {
    return
  }
  const summaryButton = (await waitForElement(
    '#batteryInspectForm > div > div:nth-child(1) > table > tbody > tr > td > a:nth-child(7)'
  )) as HTMLAnchorElement
  if (summaryButton) {
    summaryButton.addEventListener('click', async () => {
      const summaryPanelDisplay = summaryPanel.style.display !== 'none'
      console.log('点击了概要', summaryPanelDisplay)
      if (!summaryPanelDisplay) {
        chrome.runtime.sendMessage({ action: 'clickBatteryTestToolbarButton' })
      }
    })
  }
}
