/**
 * 检查单条目
 *
 * 按自己的检验流程修改下面这个数组即可：
 * - id:       唯一标识，用于保存勾选状态（改动 id 会让本单已勾选状态失效）
 * - section:  分组标题，按首次出现的顺序渲染
 * - label:    显示的文字
 * - field:    可选，表单字段的 name。点击文字会定位到该字段
 */
export interface ChecklistItem {
  id: string
  section: string
  label: string
  field?: string
}

export const checklistItems: ChecklistItem[] = [
  // 页面外 / 需要人判断的动作
  { id: 'entrust', section: '核对', label: '委托方' },
  { id: 'appearance', section: '核对', label: '颜色/形状/尺寸' },
  { id: 'btyCount', section: '核对', label: '电池数量' },
  { id: 'btyWeight', section: '核对', label: '电池净重' },
  { id: 'deviceName', section: '核对', label: '设备名称' },
  { id: 'deviceModel', section: '核对', label: '设备型号' },
  { id: 'deviceWithBattery', section: '核对', label: '设备电池数量' },
  { id: 'deviceCount', section: '核对', label: '设备数量' },

  // 判定
  { id: 'dropStack', section: '判定', label: '跌落堆码'},
  { id: 'type', section: '判定', label: '电池类型' },
  { id: 'conclusion', section: '判定', label: '结论' },
  { id: 'unno', section: '判定', label: 'UN编号' },

  // 收尾
  { id: 'attachment', section: '收尾', label: '附件已上传（资料/电池报告）' },
  { id: 'conclusions', section: '收尾', label: '注意事项已填写'},
]
