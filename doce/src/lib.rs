//! 纯 Rust 的 Word 97-2003（.doc）正文查找/替换工具。
//!
//! 核心策略是"原地插入 + 全量索引修正"：把替换文本按目标片段的编码写回
//! WordDocument 流，正文之后的格式页（FKP）等结构整体按 512 字节对齐平移，
//! 并机械地修正所有受影响的 CP/FC 引用。

pub mod binary;
pub mod document;
pub mod error;
pub mod fib;
pub mod fkp;
pub mod piece_table;
pub mod plc;
pub mod replace;
pub mod text;

#[cfg(test)]
pub mod testutil;
