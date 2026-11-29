import { waitForElement } from '../share/utils'
import { ConsoleLogger } from './modules/utils/logger'

export default defineContentScript({
  runAt: 'document_end',
  matches: ['https://*/document/project/*'],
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
  const previewbButton = await waitForElement("body > div.wrapper.wrapper-content.animated.fadeInRight > div > div > div > div.ibox-content > div > div > div.file-preview > div > div.file-preview-thumbnails > div > div.file-thumbnail-footer > div.file-actions > div > button.kv-file-zoom.btn.btn-sm.btn-kv.btn-default.btn-outline-secondary") as HTMLButtonElement
  if (previewbButton) {
    previewbButton.click()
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
