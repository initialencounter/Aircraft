//! 文档级编排：读取 CFB、定位片段、执行一次区间替换并修正全部索引。
//!
//! 一次替换的字节布局变换（设匹配占 [fc_s, fc_e)，正文区终点 text_end）：
//!
//! ```text
//! [0, fc_s) + 新文本 + [fc_e, text_end) + 填充(S-B) + [text_end, EOF)
//! ```
//!
//! 其中 B 是新旧文本的字节增量，S = ceil(B/512)*512。这样正文之后的 FKP
//! 等结构整体平移 S（保持 512 对齐，只需把 pn 加上 S/512），而正文内
//! 插入点之后的文本只平移 B。

use std::fs;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use crate::error::{Error, Result, err};
use crate::fib::{
    Fib, SLOT_CLX, SLOT_PLCFANDREF, SLOT_PLCFASUMY, SLOT_PLCFATNBKF, SLOT_PLCFATNBKL, SLOT_PLCFBKF,
    SLOT_PLCFBKL, SLOT_PLCFBTECHPX, SLOT_PLCFBTEPAPX, SLOT_PLCFCOOKIEOLD, SLOT_PLCFENDREF,
    SLOT_PLCFFLDMOM, SLOT_PLCFFNDREF, SLOT_PLCFGRAM, SLOT_PLCFLAD, SLOT_PLCFSED, SLOT_PLCFSPL,
    SLOT_PLCFUIM, SLOT_PLCSPAMOM,
};
use crate::fkp::{Bte, Fkp, FkpKind};
use crate::piece_table::PieceTable;
use crate::plc;

const FC_MAX: usize = 0x3FFF_FFFF;

pub struct Doc {
    pub word: Vec<u8>,
    pub table: Vec<u8>,
    pub table_is_1: bool,
}

impl Doc {
    pub fn load(path: &Path) -> Result<Doc> {
        let mut cf = cfb::open(path)?;
        let word = read_stream(&mut cf, "/WordDocument")?;
        let fib = Fib::parse(&word)?;
        let table_is_1 = fib.uses_1_table();
        let table = read_stream(&mut cf, if table_is_1 { "/1Table" } else { "/0Table" })?;
        Ok(Doc {
            word,
            table,
            table_is_1,
        })
    }

    pub fn from_parts(word: Vec<u8>, table: Vec<u8>, table_is_1: bool) -> Doc {
        Doc {
            word,
            table,
            table_is_1,
        }
    }

    /// 把当前内容另存为 output：先复制输入文件，再原地改写两个流，
    /// 这样能完整保留其它流（摘要、图片、嵌入对象等）与 CFB 元数据。
    pub fn save_copy(&self, input: &Path, output: &Path) -> Result<()> {
        ensure_distinct(input, output)?;
        fs::copy(input, output)?;
        let mut cf = cfb::open_rw(output)?;
        write_stream(&mut cf, "/WordDocument", &self.word)?;
        write_stream(
            &mut cf,
            if self.table_is_1 {
                "/1Table"
            } else {
                "/0Table"
            },
            &self.table,
        )?;
        cf.flush()?;
        Ok(())
    }

    pub fn fib(&self) -> Result<Fib> {
        Fib::parse(&self.word)
    }

    pub fn pieces(&self) -> Result<PieceTable> {
        let fib = self.fib()?;
        let (fc, lcb) = fib
            .pair(SLOT_CLX)
            .ok_or_else(|| Error("FIB 缺少 Clx 偏移".into()))?;
        PieceTable::parse(&self.table, fc, lcb)
    }

    pub fn main_text(&self) -> Result<Vec<u16>> {
        let fib = self.fib()?;
        if fib.ccp_text < 0 {
            return err("ccpText 为负，文档无效");
        }
        let pt = self.pieces()?;
        pt.decode_main(&self.word, fib.ccp_text as u32)
    }

    /// 把正文 CP 区间 [cp, cp+match_len) 替换成 replacement。
    pub fn replace_at(&mut self, cp: u32, match_len: u32, replacement: &str) -> Result<()> {
        if match_len == 0 {
            return err("匹配长度不能为 0");
        }
        if crate::text::contains_structural(replacement) {
            return err("替换文本包含结构字符（段落/表格/节/域/图片/脚注引用等），不支持插入");
        }
        let cp_end = cp
            .checked_add(match_len)
            .ok_or_else(|| Error("CP 范围溢出".into()))?;

        let fib = self.fib()?;
        let pt = self.pieces()?;
        let pi = pt
            .piece_index_at(cp)
            .ok_or_else(|| Error("替换起点不在正文片段内".into()))?;
        let piece = &pt.pieces[pi];
        if cp_end > piece.cp_end {
            return err("匹配跨越片段，已跳过");
        }
        let fc_s = pt
            .cp_to_fc(cp)
            .ok_or_else(|| Error("无法把 CP 映射到字节偏移".into()))?;
        let fc_e = fc_s
            .checked_add(match_len as usize * piece.bytes_per_char())
            .ok_or_else(|| Error("匹配字节范围溢出".into()))?;
        if fc_s > FC_MAX || fc_e > FC_MAX {
            return err("匹配的 FC 超出 30 位范围");
        }
        let text_end = pt.text_end();
        if fc_e > text_end || text_end > self.word.len() {
            return err("匹配不在正文文本区内");
        }
        if crate::piece_table::encode_cp1252(replacement).is_none() && piece.compressed {
            return err("替换文本包含压缩片段无法表示的字符");
        }
        let repl_bytes = pt.encode_for_piece(pi, replacement)?;
        let repl_cp_len = replacement.encode_utf16().count();
        if repl_cp_len > u32::MAX as usize {
            return err("替换文本过长");
        }

        let d = repl_cp_len as i64 - match_len as i64;
        let b = repl_bytes.len() as i64 - (fc_e - fc_s) as i64;
        let s = ceil_multiple_512(b);
        if s < b {
            return err("内部错误：结构区平移量小于文本字节增量");
        }

        let new_len = self.word.len() as i64 + s;
        if !(0..=u32::MAX as i64).contains(&new_len) {
            return err("WordDocument 尺寸修正后越界");
        }
        let new_ccp = fib.ccp_text as i64 + d;
        if !(0..=i32::MAX as i64).contains(&new_ccp) {
            return err("ccpText 修正后越界");
        }
        let new_cb_mac = fib.cb_mac as i64 + s;
        if !(0..=u32::MAX as i64).contains(&new_cb_mac) {
            return err("cbMac 修正后越界");
        }

        let (chpx_fc, chpx_lcb) = fib
            .pair_nonempty(SLOT_PLCFBTECHPX)
            .ok_or_else(|| Error("缺少 PlcfBteChpx".into()))?;
        let (papx_fc, papx_lcb) = fib
            .pair_nonempty(SLOT_PLCFBTEPAPX)
            .ok_or_else(|| Error("缺少 PlcfBtePapx".into()))?;
        let chpx = Bte::parse(&self.table, chpx_fc, chpx_lcb)?;
        let papx = Bte::parse(&self.table, papx_fc, papx_lcb)?;
        chpx.ensure_single_interval(fc_s as u32, fc_e as u32)?;
        papx.ensure_single_interval(fc_s as u32, fc_e as u32)?;

        // 先在工作副本上完成全部修改；任一步失败都不会污染原文档。
        let mut word = self.word.clone();
        let mut table = self.table.clone();

        for (bte, kind, allow_remove) in
            [(&chpx, FkpKind::Chpx, true), (&papx, FkpKind::Papx, false)]
        {
            for &pn in &bte.pn {
                let mut fkp = Fkp::parse(&word, pn, kind)?;
                fkp.apply_range(fc_s as u32, fc_e as u32, b, allow_remove)?;
                fkp.rewrite(&mut word)?;
            }
        }

        chpx.apply(&mut table, fc_s as u32, fc_e as u32, b, s, text_end)?;
        papx.apply(&mut table, fc_s as u32, fc_e as u32, b, s, text_end)?;

        pt.shift_cps(&mut table, cp, cp_end, d as i32)?;
        pt.shift_pcd_fc(&mut table, fc_s, text_end, b, s)?;

        if let Some((fc, lcb)) = fib.pair_nonempty(SLOT_PLCFSED) {
            plc::shift_sed_plc(
                &mut table, fc, lcb, cp, cp_end, d as i32, fc_s, text_end, b, s,
            )?;
        }
        if fib.pair_nonempty(10).is_some() {
            return err("文档包含自动图文集（PlcfGlsy），暂不支持");
        }
        if fib.pair_nonempty(54).is_some() {
            return err("主控文档（PlcfWKB）暂不支持");
        }
        shift_global_cp_plcs(&fib, &mut table, cp, cp_end, d as i32)?;

        fib.set_ccp_text(&mut word, new_ccp as i32)?;
        fib.set_cb_mac(&mut word, new_cb_mac as u32)?;

        let new_word = splice(&word, fc_s, fc_e, text_end, &repl_bytes, s, b)?;
        self.word = new_word;
        self.table = table;
        Ok(())
    }
}

/// 需要随全局 CP 平移的 PLC（均为"CP 相对主文档/全局 CP 空间"的结构）。
/// (FibRgFcLcb 槽位, 数据元素字节数, 名称)
const GLOBAL_CP_PLCS: &[(usize, usize, &str)] = &[
    (SLOT_PLCFFNDREF, 2, "PlcffndRef"),
    (SLOT_PLCFANDREF, 30, "PlcfandRef"),
    (SLOT_PLCFFLDMOM, 2, "PlcfldMom"),
    (SLOT_PLCFBKF, 4, "Plcfbkf"),
    (SLOT_PLCFBKL, 0, "Plcfbkl"),
    (SLOT_PLCSPAMOM, 26, "PlcfSpaMom"),
    (SLOT_PLCFATNBKF, 4, "PlcfAtnBkf"),
    (SLOT_PLCFATNBKL, 0, "PlcfAtnBkl"),
    (SLOT_PLCFENDREF, 2, "PlcfendRef"),
    (SLOT_PLCFSPL, 2, "Plcfspl"),
    (SLOT_PLCFASUMY, 4, "PlcfAsumy"),
    (SLOT_PLCFGRAM, 2, "Plcfgram"),
    (93, 4, "PlcfTch"),
    (SLOT_PLCFLAD, 2, "Plcflad"),
    (SLOT_PLCFCOOKIEOLD, 16, "PlcfcookieOld"),
    (SLOT_PLCFUIM, 20, "Plcfuim"),
    (115, 4, "PlcfBkfFactoid"),
    (116, 10, "Plcfcookie"),
    (117, 4, "PlcfBklFactoid"),
    (121, 4, "PlcfBkfFcc"),
    (122, 4, "PlcfBklFcc"),
    (124, 4, "PlcfbkfBPRepairs"),
    (125, 0, "PlcfbklBPRepairs"),
    (132, 2, "Plcffactoid"),
    (138, 4, "PlcfBkfSdt"),
    (139, 4, "PlcfBklSdt"),
    (142, 4, "PlcfBkfProt"),
    (143, 4, "PlcfBklProt"),
    (166, 4, "PlcfBkfMoveFrom"),
    (167, 4, "PlcfBklMoveFrom"),
    (169, 4, "PlcfBkfMoveTo"),
    (170, 4, "PlcfBklMoveTo"),
    (175, 4, "PlcfBkfArto"),
    (176, 4, "PlcfBklArto"),
];

fn shift_global_cp_plcs(
    fib: &Fib,
    table: &mut [u8],
    cp_start: u32,
    cp_end: u32,
    delta: i32,
) -> Result<()> {
    for &(slot, data_size, name) in GLOBAL_CP_PLCS {
        if let Some((fc, lcb)) = fib.pair_nonempty(slot) {
            plc::shift_cp_plc_range(table, fc, lcb, data_size, cp_start, cp_end, delta, name)?;
        }
    }
    Ok(())
}

fn ceil_multiple_512(v: i64) -> i64 {
    const M: i64 = 512;
    if v >= 0 {
        ((v + M - 1) / M) * M
    } else {
        -(((-v) / M) * M)
    }
}

fn splice(
    word: &[u8],
    fc_s: usize,
    fc_e: usize,
    text_end: usize,
    repl: &[u8],
    s: i64,
    b: i64,
) -> Result<Vec<u8>> {
    let pad = s - b;
    if pad < 0 {
        return err("内部错误：填充长度为负");
    }
    let new_len = word.len() as i64 + s;
    if new_len < 0 {
        return err("内部错误：新流长度为负");
    }
    let new_len = new_len as usize;
    let mut out = Vec::with_capacity(new_len);
    out.extend_from_slice(&word[..fc_s]);
    out.extend_from_slice(repl);
    out.extend_from_slice(&word[fc_e..text_end]);
    out.resize(out.len() + pad as usize, 0);
    out.extend_from_slice(&word[text_end..]);
    if out.len() != new_len {
        return err("内部错误：拼接后的 WordDocument 长度不符");
    }
    Ok(out)
}

fn read_stream<F: Read + Seek>(cf: &mut cfb::CompoundFile<F>, name: &str) -> Result<Vec<u8>> {
    let mut out = Vec::new();
    cf.open_stream(name)?.read_to_end(&mut out)?;
    Ok(out)
}

fn write_stream<F: Read + Write + Seek>(
    cf: &mut cfb::CompoundFile<F>,
    name: &str,
    data: &[u8],
) -> Result<()> {
    let mut stream = cf.open_stream(name)?;
    stream.set_len(data.len() as u64)?;
    stream.seek(SeekFrom::Start(0))?;
    stream.write_all(data)?;
    stream.flush()?;
    Ok(())
}

fn canonical_or_absolute(p: &Path) -> Result<PathBuf> {
    if let Ok(c) = fs::canonicalize(p) {
        return Ok(c);
    }
    let parent = p
        .parent()
        .filter(|x| !x.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    let parent = fs::canonicalize(parent)?;
    let name = p
        .file_name()
        .ok_or_else(|| Error("输出路径缺少文件名".into()))?;
    Ok(parent.join(name))
}

fn ensure_distinct(input: &Path, output: &Path) -> Result<()> {
    let a = canonical_or_absolute(input)?;
    let b = canonical_or_absolute(output)?;
    let same = if cfg!(windows) {
        a.to_string_lossy().to_lowercase() == b.to_string_lossy().to_lowercase()
    } else {
        a == b
    };
    if same {
        return err("输出文件不能与输入文件相同（绝不覆盖输入）");
    }
    Ok(())
}
