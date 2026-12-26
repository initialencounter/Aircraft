import Schema from 'schemastery'

interface ModelsWithFactory {
  model: string
  factory: string
}

export interface Config {
  autoClickUpload: boolean
  previewAttachment: boolean
  getOriginalFilesNums: boolean
  forbiddenSpace: boolean
  forbiddenSpaceIds: string[]
  consignorBlacklist: string
  manufacturerBlacklist: string
  testlabBlacklist: string
  clearManufacturer?: boolean
  assigneeDiff: boolean
  paymentCompanyInfo: string
  enablePPOCR: boolean
  showCalculationProcess: boolean
  summaryDataFillEnabled: boolean
  setTitleWithProjectNo: boolean
  markColorChangedInput: boolean
  changedInputBackgroundColor: string
  allInWebBrowser: boolean
  manualCheckStackEvaluation: boolean
  autoCheckStackEvaluation: boolean
  hundredRowsResult: boolean
  assignExperiment: boolean
  pekProjectNoColor?: string
  sekProjectNoColor?: string
  aekProjectNoColor?: string
  rekProjectNoColor?: string
  openInNewTab: boolean
  dangerousModels: string[]
  dangerousModelsWithFactory: ModelsWithFactory[]
  enableCopyProjectNoByClick?: boolean
  enableCopyProjectNoByCtrlDouble?: boolean
  enableCopyProjectName?: boolean
  enablePreventCloseBeforeSave?: boolean
  enableSaveHotKey?: boolean
  enableImportHotKey?: boolean
  enableSetImportProjectNo?: boolean
  autoProjectNoPreset?: boolean
  pekProjectNoPreset?: string
  sekProjectNoPreset?: string
  aekProjectNoPreset?: string
  rekProjectNoPreset?: string
  enableSetQueryProjectNo?: boolean
  enableSetImportClassification?: boolean
  enableDisplayEntrustEName?: boolean
  enableSetEntrust: boolean
  category?: 0 | 1 | 2 | 3 | 4
  moonPay?: boolean
  tagNextYear?: boolean
  customIcon?: boolean
  dataCompare?: boolean
  enableChecklist?: boolean
  onekeyAssign?: boolean
  onekeyRollback?: boolean
  nextYearColor?: string
  nextYearBgColor?: string
  verify?: boolean
  warmUp?: boolean
  verifyButtonOnMiddle?: boolean
  checkAssignUser?: boolean
  showInspectFormLink?: boolean
  freshHotkey?: boolean
  autoRefreshDuration?: number
  aircraftServer: string
  enableCheckAttachment: boolean
  enableLabelCheck: boolean
}

const ModelsWithFactoryList: Schema<ModelsWithFactory> = Schema.object({
  model: Schema.string().description('电池型号'),
  factory: Schema.string().description('电池厂家'),
})

export const Config: Schema<Config> = Schema.intersect([
  // 全局设置 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    hundredRowsResult: Schema.boolean()
      .description('每页默认显示100条结果')
      .default(true),
    allInWebBrowser: Schema.boolean()
      .description('所有功能都在浏览器中实现, 不依赖概要解析器')
      .default(true),
    setTitleWithProjectNo: Schema.boolean()
      .description('在检验单和概要页面标题显示项目编号')
      .default(true),
  }).description('全局设置'),
  // 业务受理 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    onekeyAssign: Schema.boolean().description('一键分配').default(true),
    assignExperiment: Schema.boolean().description('一键提交试验单').default(true),
    checkAssignUser: Schema.boolean()
      .description(
        '检查分配用户，如果未选择分配用户，则需要确认（强烈建议开启）'
      )
      .default(true),
    showInspectFormLink: Schema.boolean()
      .description(
        '在业务受理查看检验单（点击物品名称或点击操作栏的“检验单”超链接）'
      )
      .default(true),
  }).description('业务受理'),

  // 初验 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    enableDisplayEntrustEName: Schema.boolean()
      .description('显示委托方英文名称')
      .default(true),
    enableSetEntrust: Schema.boolean()
      .description(`自动设置初验的内容`)
      .default(true),
    paymentCompanyInfo: Schema.string().role('textarea').default('').description('付款方信息'),
  }).description('初验'),
  Schema.union([
    Schema.object({
      enableSetEntrust: Schema.const(true),
      category: Schema.union([
        Schema.const(0).description('化学品'),
        Schema.const(1).description('锂电池类'),
        Schema.const(2).description('钠离子电池类'),
        Schema.const(3).description('器械类'),
        Schema.const(4).description('磁性物质'),
      ])
        .description(`分类`)
        .default(1),
      moonPay: Schema.boolean().description(`月结`).default(true),
      tagNextYear: Schema.boolean()
        .description(`导入项目后，标记为下一年报告`)
        .default(false),
      clearManufacturer: Schema.boolean()
        .description(`剪切板中项目编号日期早于20260507，清空制造商, 重新检查一遍再输入`)
        .default(false),
    }),
    Schema.object({
      enableSetEntrust: Schema.const(false),
    }),
  ]),
  // 项目资料 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    autoClickUpload: Schema.boolean().description('如果未上传资料，则自动点击上传').default(true),
    previewAttachment: Schema.boolean().description('自动预览上传的资料').default(true),
  }).description('项目资料'),,
  // 样品检验 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({

    openInNewTab: Schema.boolean().description('在新标签页打开网页').default(false),
    getOriginalFilesNums: Schema.boolean().description('显示原始资料上传数量').default(false),
    onekeyRollback: Schema.boolean().description('一键回退').default(true),
    freshHotkey: Schema.boolean()
      .description('刷新快捷键(ctrl+d)')
      .default(true),
    autoRefreshDuration: Schema.number()
      .description('离开页面后，刷新列表的时间间隔，单位：毫秒')
      .default(10000),
  }).description('样品检验'),

  // 样品检验-主界面 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    assigneeDiff: Schema.boolean()
      .description('启用委托方对比 (在检验单查看委托书, 相同的委托方和厂家会高亮显示)')
      .default(true),
    showCalculationProcess: Schema.boolean()
      .description('显示净重计算过程（在每包装件的净重输入框右侧显示一个文本框，显示净重的计算过程）')
      .default(true),
    verify: Schema.boolean()
      .description(
        '表单验证（仅支持锂电池和钠离子电池），验证规则详见[rule](https://lims.initenc.cn/rule.html)，欢迎补充'
      )
      .default(true),
    warmUp: Schema.boolean()
      .description('预热附件解析引擎，加速验证，可能导致电脑卡顿')
      .default(true),
    dangerousModels: Schema.array(String)
      .default([
        '27100118P',
        '28100118',
        '624475ART',
        '506795',
        'INR18650-1.5Ah',
        'P13001L',
        '2998125',
        'BL-18EI',
      ])
      .description('危险电池型号'),
    dangerousModelsWithFactory: Schema.array(ModelsWithFactoryList)
      .default([{ model: '18650', factory: '东莞倍创利电子科技有限公司' }])
      .description('危险电池型号对应的厂家(常见的电池型号可以输入对应，只有型号和厂家都相同才会弹出提示)'),
    testlabBlacklist: Schema.string()
      .role('textarea').default('').description("未采信的实验室名单"),
    consignorBlacklist: Schema.string()
      .role('textarea').default('').description("委托方黑名单"),
    manufacturerBlacklist: Schema.string()
      .role('textarea').default('').description("制造商黑名单"),
    aircraftServer: Schema.string()
      .description('附件解析服务器地址（保留配置，以防万一 wasm 失效）')
      .default('http://127.0.0.1:25455'),
    enableCheckAttachment: Schema.boolean()
      .description('启用附件解析（已集成 WASM 引擎，无需外部服务器）')
      .default(true),
    enableLabelCheck: Schema.boolean()
      .description('启用标签检查（自动识别包装标签）')
      .default(true),
    enablePPOCR: Schema.boolean()
      .description('启用 PPOCR 识别包装标签的UN编号（模糊的，方向偏移太多的识别不出来，建议关闭）')
      .default(false),
    manualCheckStackEvaluation: Schema.boolean()
      .description('手动检查堆码评估单')
      .default(false),
    autoCheckStackEvaluation: Schema.boolean()
      .description('自动检查堆码评估单，需要将堆码评估单放在图片概要同一文件夹下')
      .default(false),
    verifyButtonOnMiddle: Schema.boolean()
      .description('验证按钮放在提交按钮旁边')
      .default(false),
    enableCopyProjectNoByClick: Schema.boolean()
      .description(
        `点击复制项目编号 （点击项目编号，即可将项目编号复制到剪切板）`
      )
      .default(true),
    enableCopyProjectNoByCtrlDouble: Schema.boolean()
      .description(
        `双击Ctrl复制项目编号 （双击 *Ctrl* 键，即可将项目编号复制到剪切板）`
      )
      .default(true),
    enableCopyProjectName: Schema.boolean()
      .description(
        `复制项目名称 （双击项目名称，或者按住 *Ctrl* 键并双击两次 *C* 键，即可将项目名称复制到剪切板）`
      )
      .default(true),
    enablePreventCloseBeforeSave: Schema.boolean()
      .description(
        `保存前阻止关闭 （当有未保存的数据时，关闭页面时会弹出提示）`
      )
      .default(true),
    markColorChangedInput: Schema.boolean().default(false).description('当输入框内容被修改后，改变输入框的背景颜色以提示用户'),
    forbiddenSpace: Schema.boolean()
      .description(`自动删除对应输入框ID的空格文本`)
      .default(true),
    forbiddenSpaceIds: Schema.array(String)
      .default([
        'pcpMeltingPoint',
        'pcpFlashPoint',
        'pcpBoilingPoint',
        'pcpDensity',
        'pcpPh',
        'pcpToxic1',
        'pcpToxic2',
        'pcpToxic3',
      ])
      .description('要删除空格文本的输入框ID'),
    changedInputBackgroundColor: Schema.string()
      .description(
        `更改已修改输入框的背景颜色`
      )
      .default('#76EEC6'),
    enableSaveHotKey: Schema.boolean()
      .description(`保存快捷键 （使用快捷键 *Ctrl + S* 将保存检验单）`)
      .default(true),
    enableImportHotKey: Schema.boolean()
      .description(`导入快捷键 （使用快捷键 *Ctrl + D* 将打开导入窗口）`)
      .default(true),
    dataCompare: Schema.boolean()
      .description(
        '启用海陆运数据对比功能（在检验单页面，点击表头即可将表单数据复制到剪切板, 再点击另一页面的对比按钮）'
      )
      .default(false),
    enableChecklist: Schema.boolean()
      .description('显示检查单提醒（在检验单页面右侧显示可勾选的检查项，按检验单编号分别保存进度）')
      .default(false),
    customIcon: Schema.boolean()
      .description('自定义空海运主题（用更显眼的图标或字体颜色来区分空海运）')
      .default(false),
  }).description('样品检验-主界面'),
  Schema.union([
    Schema.object({
      customIcon: Schema.const(true),
      pekProjectNoColor: Schema.string().description('空运编号字体颜色').default('#51a020'),
      sekProjectNoColor: Schema.string().description('海运编号字体颜色').default('#3e8ed0'),
      aekProjectNoColor: Schema.string().description('道路编号字体颜色').default('#8c1af6'),
      rekProjectNoColor: Schema.string().description('铁路编号字体颜色').default('#ea3323'),
    }),
    Schema.object({
      customIcon: Schema.const(false),
    })
  ]),

  Schema.object({
    summaryDataFillEnabled: Schema.boolean().default(true).description('启用概要数据填充（在电池试验概要页面，将概要 word 拖入）'),
  }).description('电池试验概要'),

  // 样品检验-导入 ++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    enableSetImportProjectNo: Schema.boolean()
      .description(`自动填充剪切板中的项目编号`)
      .default(true),
    enableSetImportClassification: Schema.boolean()
      .description(`根据品名，自动填充分类`)
      .default(true),
    autoProjectNoPreset: Schema.boolean()
      .description(`自动设置检验单编号前缀`)
      .default(false),
  }).description('样品检验-导入-查询'),
  Schema.union([
    Schema.object({
      autoProjectNoPreset: Schema.const(true),
      pekProjectNoPreset: Schema.string()
        .description(`手动设置空运检验单编号前缀`)
        .default('PEKGZ2024'),
      sekProjectNoPreset: Schema.string()
        .description(`手动设置海运检验单编号前缀`)
        .default('SEKGZ2024'),
      aekProjectNoPreset: Schema.string()
        .description(`手动设置空运检验单编号前缀`)
        .default('AEKGZ2024'),
      rekProjectNoPreset: Schema.string()
        .description(`手动设置空运检验单编号前缀`)
        .default('REKGZ2024'),
    }),
    Schema.object({
      autoProjectNoPreset: Schema.const(false),
    }),
  ]),

  // 样品检验单查询 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    enableSetQueryProjectNo: Schema.boolean()
      .description(`设置查询项目编号 （在查询窗口中，自动填充项目编号）`)
      .default(false),
  }).description('样品检验单查询'),

  // 主题设置 +++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++++
  Schema.object({
    nextYearColor: Schema.string()
      .description('下一年报告字体颜色')
      .default(''),
    nextYearBgColor: Schema.string()
      .description('下一年报告背景颜色')
      .default('#76EEC6'),
  }).description('主题设置'),
])
