//! 查找/替换策略：仅正文、跳过并报告跨段落/表格/节/域/图片/脚注引用等匹配。

use std::path::Path;

use regex::Regex;

use crate::document::Doc;
use crate::error::{Error, Result, err};
use crate::fib::{SLOT_PLCFBTECHPX, SLOT_PLCFBTEPAPX};
use crate::fkp::Bte;
use crate::piece_table::encode_cp1252;
use crate::text::{contains_structural, is_structural_char};

#[derive(Debug, Clone)]
pub struct SkippedMatch {
    pub cp: usize,
    pub reason: String,
}

#[derive(Debug, Default)]
pub struct ReplaceReport {
    pub replacements: usize,
    pub skipped: Vec<SkippedMatch>,
}

pub fn replace_in_document(
    input: &Path,
    output: &Path,
    find: &str,
    replace: &str,
    first_only: bool,
) -> Result<ReplaceReport> {
    let mut doc = Doc::load(input)?;
    let report = replace_all(&mut doc, find, replace, first_only)?;
    doc.save_copy(input, output)?;
    Ok(report)
}

pub fn replace_all(
    doc: &mut Doc,
    find: &str,
    replace: &str,
    first_only: bool,
) -> Result<ReplaceReport> {
    if find.is_empty() {
        return err("查找内容不能为空");
    }
    if contains_structural(replace) {
        return err("替换文本包含结构字符（段落/表格/节/域/图片/脚注引用等），不支持插入");
    }
    let needle: Vec<u16> = find.encode_utf16().collect();
    let repl_units: Vec<u16> = replace.encode_utf16().collect();
    let mut report = ReplaceReport::default();
    let mut cursor: u32 = 0;

    loop {
        let text = doc.main_text()?;
        if cursor as usize >= text.len() {
            break;
        }
        let Some(rel) = find_subsequence(&text[cursor as usize..], &needle) else {
            break;
        };
        let cp = cursor + rel as u32;
        match validate_match(doc, &text, cp, needle.len() as u32, replace) {
            Ok(()) => match doc.replace_at(cp, needle.len() as u32, replace) {
                Ok(()) => {
                    report.replacements += 1;
                    cursor = cp + repl_units.len() as u32;
                    if first_only {
                        break;
                    }
                }
                Err(e) => {
                    report.skipped.push(SkippedMatch {
                        cp: cp as usize,
                        reason: e.to_string(),
                    });
                    cursor = cp + needle.len() as u32;
                }
            },
            Err(reason) => {
                report.skipped.push(SkippedMatch {
                    cp: cp as usize,
                    reason,
                });
                cursor = cp + needle.len() as u32;
            }
        }
    }
    Ok(report)
}

/// 正则模式入口。与字面量模式一样，只改正文、只另存新文件。
pub fn replace_in_document_regex(
    input: &Path,
    output: &Path,
    pattern: &str,
    replace: &str,
    first_only: bool,
) -> Result<ReplaceReport> {
    let mut doc = Doc::load(input)?;
    let report = replace_all_regex(&mut doc, pattern, replace, first_only)?;
    doc.save_copy(input, output)?;
    Ok(report)
}

pub fn replace_all_regex(
    doc: &mut Doc,
    pattern: &str,
    replace: &str,
    first_only: bool,
) -> Result<ReplaceReport> {
    if pattern.is_empty() {
        return err("正则表达式不能为空");
    }
    let re = Regex::new(pattern).map_err(|e| Error(format!("正则表达式无效：{e}")))?;
    if contains_structural(replace) {
        return err("替换文本包含结构字符（段落/表格/节/域/图片/脚注引用等），不支持插入");
    }

    let mut report = ReplaceReport::default();
    let mut cursor: u32 = 0;

    loop {
        let text_u16 = doc.main_text()?;
        let text = String::from_utf16(&text_u16)
            .map_err(|_| Error("正文包含非法 UTF-16，无法使用正则模式".into()))?;
        let Some(found) = find_regex_match(&text, &re, replace, cursor)? else {
            break;
        };
        let len = found.end_cp - found.cp;
        if len == 0 {
            return err("正则表达式产生了空匹配，无法安全替换（请让匹配至少包含一个字符）");
        }
        match validate_match(doc, &text_u16, found.cp, len, &found.expanded) {
            Ok(()) => match doc.replace_at(found.cp, len, &found.expanded) {
                Ok(()) => {
                    report.replacements += 1;
                    cursor = found.cp + found.expanded.encode_utf16().count() as u32;
                    if first_only {
                        break;
                    }
                }
                Err(e) => {
                    report.skipped.push(SkippedMatch {
                        cp: found.cp as usize,
                        reason: e.to_string(),
                    });
                    cursor = found.end_cp;
                }
            },
            Err(reason) => {
                report.skipped.push(SkippedMatch {
                    cp: found.cp as usize,
                    reason,
                });
                cursor = found.end_cp;
            }
        }
    }
    Ok(report)
}

struct RegexMatch {
    cp: u32,
    end_cp: u32,
    expanded: String,
}

fn find_regex_match(
    text: &str,
    re: &Regex,
    template: &str,
    cursor: u32,
) -> Result<Option<RegexMatch>> {
    let map = Utf16Map::new(text);
    for caps in re.captures_iter(text) {
        let m = caps.get(0).unwrap();
        let cp = map.cp_at_byte(m.start());
        if cp < cursor {
            continue;
        }
        if m.start() == m.end() {
            return err("正则表达式产生了空匹配，无法安全替换（请让匹配至少包含一个字符）");
        }
        let end_cp = map.cp_at_byte(m.end());
        let mut expanded = String::new();
        caps.expand(template, &mut expanded);
        return Ok(Some(RegexMatch {
            cp,
            end_cp,
            expanded,
        }));
    }
    Ok(None)
}

/// 把 UTF-8 字节偏移映射到 UTF-16 代码单元偏移（Word 的 CP）。
struct Utf16Map {
    cp_by_char: Vec<u32>,
    char_by_byte: Vec<usize>,
}

impl Utf16Map {
    fn new(text: &str) -> Utf16Map {
        let mut cp_by_char = Vec::with_capacity(text.chars().count() + 1);
        let mut char_by_byte = vec![0usize; text.len() + 1];
        let mut cp = 0u32;
        let mut ci = 0usize;
        for (byte, ch) in text.char_indices() {
            char_by_byte[byte] = ci;
            cp_by_char.push(cp);
            cp += ch.len_utf16() as u32;
            ci += 1;
        }
        char_by_byte[text.len()] = ci;
        cp_by_char.push(cp);
        Utf16Map {
            cp_by_char,
            char_by_byte,
        }
    }

    fn cp_at_byte(&self, byte: usize) -> u32 {
        self.cp_by_char[self.char_by_byte[byte]]
    }
}

fn validate_match(
    doc: &Doc,
    text: &[u16],
    cp: u32,
    len: u32,
    replacement: &str,
) -> std::result::Result<(), String> {
    let start = cp as usize;
    let end = start + len as usize;
    if len == 0 || end > text.len() {
        return Err("匹配超出正文范围".into());
    }
    for &u in &text[start..end] {
        if is_structural_char(u) {
            return Err("匹配包含结构字符（段落/表格/节/域/图片/脚注引用等）".into());
        }
    }
    if start > 0 && is_low_surrogate(text[start]) && is_high_surrogate(text[start - 1]) {
        return Err("匹配切断了代理对".into());
    }
    if end < text.len() && is_low_surrogate(text[end]) && is_high_surrogate(text[end - 1]) {
        return Err("匹配切断了代理对".into());
    }

    let pt = doc.pieces().map_err(|e| e.to_string())?;
    let pi = pt
        .piece_index_at(cp)
        .ok_or_else(|| "匹配起点不在正文片段内".to_string())?;
    let piece = &pt.pieces[pi];
    if end as u32 > piece.cp_end {
        return Err("匹配跨越了片段边界".into());
    }
    if piece.compressed && encode_cp1252(replacement).is_none() {
        return Err("压缩片段无法表示替换文本中的字符".into());
    }

    let fib = doc.fib().map_err(|e| e.to_string())?;
    let fc_s = pt
        .cp_to_fc(cp)
        .ok_or_else(|| "无法映射匹配起点".to_string())?;
    let fc_e = fc_s + len as usize * piece.bytes_per_char();
    let text_end = pt.text_end();
    if fc_e > text_end {
        return Err("匹配不在正文文本区内".into());
    }
    for slot in [SLOT_PLCFBTECHPX, SLOT_PLCFBTEPAPX] {
        if let Some((fc, lcb)) = fib.pair_nonempty(slot) {
            let bte = Bte::parse(&doc.table, fc, lcb).map_err(|e| e.to_string())?;
            if bte
                .ensure_single_interval(fc_s as u32, fc_e as u32)
                .is_err()
            {
                return Err("匹配跨越了格式页边界".into());
            }
        }
    }
    Ok(())
}

fn is_high_surrogate(u: u16) -> bool {
    (0xD800..=0xDBFF).contains(&u)
}

fn is_low_surrogate(u: u16) -> bool {
    (0xDC00..=0xDFFF).contains(&u)
}

fn find_subsequence(haystack: &[u16], needle: &[u16]) -> Option<usize> {
    if needle.is_empty() || needle.len() > haystack.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|w| w == needle)
}
