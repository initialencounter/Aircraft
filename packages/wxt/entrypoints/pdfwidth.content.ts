import { getLocalConfig, waitForElement } from '../share/utils'
import { ConsoleLogger } from './modules/utils/logger'

export default defineContentScript({
  runAt: 'document_end',
  matches: [
    'https://*/document/project/*',
    'https://*/document/entrust/originalfile/*',
  ],
  allFrames: true,
  async main() {
    await entrypoint()
  },
})

async function entrypoint() {
  const logger = new ConsoleLogger({
    prefix: '[pdfwidth]',
    showTimestamp: true,
    enabled: true,
    level: 'trace',
  })
  const localConfig = await getLocalConfig()
  if (localConfig.previewAttachment) {
    openPreview()
  }
  if (localConfig.autoClickUpload) {
    openUpload()
  }
  async function openUpload() {
    const noData = (await waitForElement(
      'body > div.wrapper.wrapper-content.animated.fadeInRight > div > div > div > div.ibox-content > div > div > div.file-preview > div > div.file-preview-thumbnails > div > div > div > div'
    )) as HTMLDivElement
    if (noData && noData.innerText === '无数据') {
      const uploadButton = (await waitForElement(
        '#upload'
      )) as HTMLButtonElement
      if (uploadButton) {
        uploadButton.click()
      }
    }
  }
  async function openPreview() {
    const previewButton = (await waitForElement(
      'body > div.wrapper.wrapper-content.animated.fadeInRight > div > div > div > div.ibox-content > div > div > div.file-preview > div > div.file-preview-thumbnails > div > div.file-thumbnail-footer > div.file-actions > div > button.kv-file-zoom.btn.btn-sm.btn-kv.btn-default.btn-outline-secondary'
    )) as HTMLButtonElement
    if (previewButton) {
      previewButton.click()
    }
    const preview = (await waitForElement(
      '#kvFileinputModal > div > div > div.modal-body > div.kv-zoom-body.file-zoom-content.krajee-default > embed'
    )) as HTMLDivElement
    if (!preview) return
    logger.log('Found preview, setting width to 100%...', preview)
    const button = (await waitForElement(
      '#kvFileinputModal > div > div > div.modal-header > div > button.btn.btn-sm.btn-kv.btn-default.btn-outline-secondary.btn-borderless'
    )) as HTMLButtonElement
    if (button) {
      logger.log('Found button, clicking...', button)
      button.click()
    }
  }
}
