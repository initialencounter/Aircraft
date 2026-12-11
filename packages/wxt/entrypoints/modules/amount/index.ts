import type { EntrustFormData } from './types'

// 获取当前初验单的数据
export function getFormData() {
  const formElement = document.forms[0] as HTMLFormElement
  if (!formElement) return
  // 获取表单数据
  const formData = new FormData(formElement)
  const data: Partial<EntrustFormData> = {}

  // 遍历 FormData 并构建数据对象
  formData.forEach((value, name) => {
    if (data[name as keyof Partial<EntrustFormData>]) {
      // 如果已存在该字段，添加逗号并附加新值
      data[name as keyof Partial<EntrustFormData>] = (data[
        name as keyof Partial<EntrustFormData>
      ] + `,${value}`) as EntrustFormData[keyof EntrustFormData]
    } else {
      // 如果是新字段，直接赋值
      data[name as keyof Partial<EntrustFormData>] =
        value as EntrustFormData[keyof EntrustFormData]
    }
  })
  if (!data) return
  return data as EntrustFormData
}
