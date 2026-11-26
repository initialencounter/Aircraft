//! 正文文本层的公共判定。

/// 结构字符：图片/脚注引用/批注引用/表格单元格/图形锚点/换行/分节/段落/
/// 域开始/分隔/结束。
///
/// 匹配中出现任何一个就跳过并报告；替换文本中出现任何一个则拒绝，
/// 因为这些字符需要配套的 PLC/FKP 结构，不能作为普通文字插入。
pub fn is_structural_char(u: u16) -> bool {
    matches!(u, 0x0001..=0x0008 | 0x000B..=0x000D | 0x0013..=0x0015)
}

pub fn contains_structural(s: &str) -> bool {
    s.encode_utf16().any(is_structural_char)
}
