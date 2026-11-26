//! FKP（Formatted Disk Page）与 BTE（bin table）的解析和修正。
//!
//! CHPX FKP 与 PAPX FKP 都是 512 字节的页，页偏移必须是 512 的倍数。
//! 页内结构：rgfc（crun+1 个 u32 边界）+ rgb/rgbx（crun 个负载），
//! 最后一个字节（偏移 511）是 crun。
//!
//! 正文插入/删除后：
//! - 匹配范围之后的 rgfc 边界整体平移 B（正文字节增量）；
//! - 匹配范围内部的 CHPX 边界删除（对应的 run 合并）；
//! - FKP 页所在的物理位置若在正文之后，则随结构区平移 S，并更新 pn。

use crate::binary::{put_u32le, u32le};
use crate::error::{Error, Result, err};

pub const FKP_SIZE: usize = 512;
const CRUN_OFF: usize = 511;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FkpKind {
    Chpx,
    Papx,
}

#[derive(Debug, Clone)]
pub struct Bte {
    pub a_fc: Vec<u32>,
    pub pn: Vec<u32>,
    a_fc_off: usize,
    pn_off: usize,
}

impl Bte {
    pub fn parse(table: &[u8], fc: u32, lcb: u32) -> Result<Bte> {
        if lcb < 4 || !(lcb - 4).is_multiple_of(8) {
            return Err(Error(format!("PlcBte 长度非法：lcb={lcb}")));
        }
        let n = ((lcb - 4) / 8) as usize;
        let start = fc as usize;
        let end = start
            .checked_add(lcb as usize)
            .ok_or_else(|| Error("PlcBte 偏移溢出".into()))?;
        if end > table.len() {
            return err("PlcBte 超出 Table 流");
        }
        let a_fc_off = start;
        let pn_off = start + 4 * (n + 1);
        let mut a_fc = Vec::with_capacity(n + 1);
        for i in 0..=n {
            a_fc.push(u32le(table, a_fc_off + 4 * i).unwrap());
        }
        let mut pn = Vec::with_capacity(n);
        for i in 0..n {
            pn.push(u32le(table, pn_off + 4 * i).unwrap());
        }
        for w in a_fc.windows(2) {
            if w[0] > w[1] {
                return err("PlcBte 的 aFC 不是升序");
            }
        }
        Ok(Bte {
            a_fc,
            pn,
            a_fc_off,
            pn_off,
        })
    }

    /// 匹配范围必须完整落在某一个 FKP 覆盖区间内。
    pub fn ensure_single_interval(&self, fc_s: u32, fc_e: u32) -> Result<usize> {
        for i in 0..self.pn.len() {
            if self.a_fc[i] <= fc_s && fc_e <= self.a_fc[i + 1] {
                return Ok(i);
            }
        }
        err("匹配跨越了格式页边界，已跳过")
    }

    pub fn apply(
        &self,
        table: &mut [u8],
        fc_s: u32,
        fc_e: u32,
        b: i64,
        s: i64,
        text_end: usize,
    ) -> Result<()> {
        if s.rem_euclid(FKP_SIZE as i64) != 0 {
            return err("内部错误：结构区平移量不是 512 的倍数");
        }
        self.ensure_single_interval(fc_s, fc_e)?;
        let page_delta = s / FKP_SIZE as i64;

        for (i, &v) in self.a_fc.iter().enumerate() {
            let new = if v > fc_s {
                let n = v as i64 + b;
                if !(0..=u32::MAX as i64).contains(&n) {
                    return err("aFC 修正后越界");
                }
                n as u32
            } else {
                v
            };
            put_u32le(table, self.a_fc_off + 4 * i, new)
                .ok_or_else(|| Error("写回 aFC 失败".into()))?;
        }

        for (i, &pn) in self.pn.iter().enumerate() {
            let page_off = pn as i64 * FKP_SIZE as i64;
            let new_pn = if page_off >= text_end as i64 {
                let n = pn as i64 + page_delta;
                if n < 0 || n > u32::MAX as i64 {
                    return err("FKP 页号修正后越界");
                }
                n as u32
            } else if page_off < fc_s as i64 {
                pn
            } else {
                return Err(Error(format!(
                    "格式页 pn={pn} 落在正文区域内（页偏移 {page_off}），无法安全修正"
                )));
            };
            put_u32le(table, self.pn_off + 4 * i, new_pn)
                .ok_or_else(|| Error("写回 pn 失败".into()))?;
        }
        Ok(())
    }
}

#[derive(Debug, Clone)]
pub struct Fkp {
    pub kind: FkpKind,
    pub page_off: usize,
    pub pn: u32,
    pub crun: usize,
    pub rgfc: Vec<u32>,
    /// CHPX：每个 run 的 rgb（1 字节偏移）。
    pub rgb: Vec<u8>,
    /// PAPX：每个 run 的 rgbx（1 字节 bOffset + 12 字节 PHE）。
    pub rgbx: Vec<[u8; 13]>,
}

impl Fkp {
    pub fn parse(word: &[u8], pn: u32, kind: FkpKind) -> Result<Fkp> {
        let page_off = (pn as usize)
            .checked_mul(FKP_SIZE)
            .ok_or_else(|| Error(format!("FKP pn={pn} 页偏移溢出")))?;
        let page_end = page_off
            .checked_add(FKP_SIZE)
            .ok_or_else(|| Error(format!("FKP pn={pn} 页偏移溢出")))?;
        let page = word
            .get(page_off..page_end)
            .ok_or_else(|| Error(format!("FKP pn={pn} 超出 WordDocument 流")))?;
        let crun = page[CRUN_OFF] as usize;
        let payload_len = match kind {
            FkpKind::Chpx => crun,
            FkpKind::Papx => 13 * crun,
        };
        let arrays_end = 4 * (crun + 1) + payload_len;
        if arrays_end > CRUN_OFF {
            return Err(Error(format!("FKP pn={pn} 的数组越界：crun={crun}")));
        }
        let mut rgfc = Vec::with_capacity(crun + 1);
        for i in 0..=crun {
            rgfc.push(u32le(word, page_off + 4 * i).unwrap());
        }
        for w in rgfc.windows(2) {
            if w[0] > w[1] {
                return err("FKP 的 rgfc 不是升序");
            }
        }
        let mut rgb = Vec::new();
        let mut rgbx = Vec::new();
        match kind {
            FkpKind::Chpx => {
                rgb.extend_from_slice(&page[4 * (crun + 1)..4 * (crun + 1) + crun]);
            }
            FkpKind::Papx => {
                let base = 4 * (crun + 1);
                for i in 0..crun {
                    let mut e = [0u8; 13];
                    e.copy_from_slice(&page[base + 13 * i..base + 13 * i + 13]);
                    rgbx.push(e);
                }
            }
        }
        Ok(Fkp {
            kind,
            page_off,
            pn,
            crun,
            rgfc,
            rgb,
            rgbx,
        })
    }

    /// 把匹配范围 [fc_s, fc_e) 的修正应用到边界与负载上。
    ///
    /// `allow_remove` 为 true 时删除落在范围内部的 run（CHPX）；否则报错（PAPX）。
    pub fn apply_range(
        &mut self,
        fc_s: u32,
        fc_e: u32,
        b: i64,
        allow_remove: bool,
    ) -> Result<usize> {
        if fc_e <= fc_s {
            return err("内部错误：匹配范围为空");
        }
        match self.kind {
            FkpKind::Chpx => {
                let (rgfc, rgb) =
                    process_boundaries(&self.rgfc, &self.rgb, fc_s, fc_e, b, allow_remove)?;
                self.crun = rgfc.len().saturating_sub(1);
                self.rgfc = rgfc;
                self.rgb = rgb;
                self.rgbx.clear();
            }
            FkpKind::Papx => {
                let (rgfc, rgbx) =
                    process_boundaries(&self.rgfc, &self.rgbx, fc_s, fc_e, b, allow_remove)?;
                self.crun = rgfc.len().saturating_sub(1);
                self.rgfc = rgfc;
                self.rgbx = rgbx;
                self.rgb.clear();
            }
        }
        if self.crun > 255 {
            return err("FKP 的 run 数超过 255");
        }
        Ok(self.rgfc.len().saturating_sub(1))
    }

    pub fn rewrite(&self, word: &mut [u8]) -> Result<()> {
        if self.rgfc.len() != self.crun + 1 {
            return err("内部错误：FKP rgfc 数量与 crun 不符");
        }
        let payload_len = match self.kind {
            FkpKind::Chpx => self.crun,
            FkpKind::Papx => 13 * self.crun,
        };
        if 4 * (self.crun + 1) + payload_len > CRUN_OFF {
            return err("FKP 数组超出页范围");
        }
        for (i, &v) in self.rgfc.iter().enumerate() {
            put_u32le(word, self.page_off + 4 * i, v)
                .ok_or_else(|| Error("写回 rgfc 失败".into()))?;
        }
        let base = self.page_off + 4 * (self.crun + 1);
        match self.kind {
            FkpKind::Chpx => {
                if self.rgb.len() != self.crun {
                    return err("内部错误：CHPX rgb 数量与 crun 不符");
                }
                word.get_mut(base..base + self.crun)
                    .ok_or_else(|| Error("写回 rgb 失败".into()))?
                    .copy_from_slice(&self.rgb);
            }
            FkpKind::Papx => {
                if self.rgbx.len() != self.crun {
                    return err("内部错误：PAPX rgbx 数量与 crun 不符");
                }
                for (i, e) in self.rgbx.iter().enumerate() {
                    let off = base + 13 * i;
                    word.get_mut(off..off + 13)
                        .ok_or_else(|| Error("写回 rgbx 失败".into()))?
                        .copy_from_slice(e);
                }
            }
        }
        word[self.page_off + CRUN_OFF] = self.crun as u8;
        Ok(())
    }
}

fn shift_boundary(fc: u32, b: i64) -> Result<u32> {
    let n = fc as i64 + b;
    if !(0..=u32::MAX as i64).contains(&n) {
        return err("FC 修正后越界");
    }
    Ok(n as u32)
}

fn process_boundaries<T: Clone>(
    rgfc: &[u32],
    payload: &[T],
    fc_s: u32,
    fc_e: u32,
    b: i64,
    allow_remove: bool,
) -> Result<(Vec<u32>, Vec<T>)> {
    if rgfc.len() != payload.len() + 1 {
        return err("内部错误：FKP 边界与负载数量不匹配");
    }
    let crun = payload.len();
    let mut runs: Vec<(u32, T)> = Vec::with_capacity(crun);
    for i in 0..crun {
        let f = rgfc[i];
        if f > fc_s && f < fc_e {
            if allow_remove {
                continue;
            }
            return err("匹配跨越了段落边界，已跳过");
        }
        let nf = if f >= fc_e { shift_boundary(f, b)? } else { f };
        // 删除操作可能让后一个 run 的起点与前一个重合：保留后出现的 run。
        while matches!(runs.last(), Some((s, _)) if *s == nf) {
            runs.pop();
        }
        runs.push((nf, payload[i].clone()));
    }
    let last = rgfc[crun];
    if last > fc_s && last < fc_e {
        return err("匹配超出了格式页覆盖范围");
    }
    let new_end = if last >= fc_e {
        shift_boundary(last, b)?
    } else {
        last
    };
    while matches!(runs.last(), Some((s, _)) if *s == new_end) {
        runs.pop();
    }
    if runs.is_empty() {
        return err("替换后格式页不含任何 run，已中止");
    }
    let mut new_rgfc: Vec<u32> = runs.iter().map(|(s, _)| *s).collect();
    new_rgfc.push(new_end);
    if !new_rgfc.windows(2).all(|w| w[0] < w[1]) {
        return err("格式页边界修正后不是严格升序");
    }
    let new_payload = runs.into_iter().map(|(_, p)| p).collect();
    Ok((new_rgfc, new_payload))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sample_streams;

    #[test]
    fn parses_sample_bte() {
        let (wd, tbl) = sample_streams();
        let fib = crate::fib::Fib::parse(&wd).unwrap();
        let (fc, lcb) = fib.pair(crate::fib::SLOT_PLCFBTECHPX).unwrap();
        let bte = Bte::parse(&tbl, fc, lcb).unwrap();
        assert_eq!(bte.a_fc, vec![2048, 2300, 2302]);
        assert_eq!(bte.pn, vec![5, 6]);

        let (fc, lcb) = fib.pair(crate::fib::SLOT_PLCFBTEPAPX).unwrap();
        let bte = Bte::parse(&tbl, fc, lcb).unwrap();
        assert_eq!(bte.a_fc, vec![2048, 2178, 2302]);
        assert_eq!(bte.pn, vec![7, 8]);
    }

    #[test]
    fn parses_sample_fkps() {
        let (wd, _) = sample_streams();
        let chpx = Fkp::parse(&wd, 5, FkpKind::Chpx).unwrap();
        assert_eq!(chpx.crun, 19);
        assert_eq!(chpx.rgfc[0], 2048);
        assert_eq!(chpx.rgfc[19], 2300);
        assert_eq!(chpx.rgb[0], 252);
        assert_eq!(chpx.rgb[18], 60);

        let papx = Fkp::parse(&wd, 7, FkpKind::Papx).unwrap();
        assert_eq!(papx.crun, 7);
        assert_eq!(
            papx.rgfc,
            vec![2048, 2060, 2072, 2122, 2124, 2150, 2152, 2178]
        );
        assert_eq!(papx.rgbx[0][0], 250);
    }

    #[test]
    fn shifts_boundaries_after_match() {
        let rgfc = vec![0, 100, 200, 300];
        let rgb = vec![1u8, 2, 3];
        let (new_rgfc, new_rgb) = process_boundaries(&rgfc, &rgb, 100, 200, 4, true).unwrap();
        assert_eq!(new_rgfc, vec![0, 100, 204, 304]);
        assert_eq!(new_rgb, vec![1u8, 2, 3]);
    }

    #[test]
    fn removes_boundaries_inside_replaced_range() {
        let rgfc = vec![0, 100, 200, 300];
        let rgb = vec![1u8, 2, 3];
        let (new_rgfc, new_rgb) = process_boundaries(&rgfc, &rgb, 100, 300, 0, true).unwrap();
        assert_eq!(new_rgfc, vec![0, 100, 300]);
        assert_eq!(new_rgb, vec![1u8, 2]);
    }

    #[test]
    fn collapses_zero_length_run_on_deletion() {
        let rgfc = vec![0, 100, 200, 300];
        let rgb = vec![1u8, 2, 3];
        // 删除 [100,200)，replacement 为空 => B = -100
        let (new_rgfc, new_rgb) = process_boundaries(&rgfc, &rgb, 100, 200, -100, true).unwrap();
        assert_eq!(new_rgfc, vec![0, 100, 200]);
        assert_eq!(new_rgb, vec![1u8, 3]);
    }

    #[test]
    fn papx_rejects_internal_boundary() {
        let rgfc = vec![0, 100, 200, 300];
        let rgb = vec![1u8, 2, 3];
        assert!(process_boundaries(&rgfc, &rgb, 100, 300, 0, false).is_err());
    }

    #[test]
    fn bte_updates_afc_and_pn() {
        let (wd, tbl) = sample_streams();
        let fib = crate::fib::Fib::parse(&wd).unwrap();
        let (fc, lcb) = fib.pair(crate::fib::SLOT_PLCFBTECHPX).unwrap();
        let bte = Bte::parse(&tbl, fc, lcb).unwrap();
        assert_eq!(bte.ensure_single_interval(2072, 2082).unwrap(), 0);
        let mut t = tbl.clone();
        bte.apply(&mut t, 2072, 2082, 2, 512, 2302).unwrap();
        let bte2 = Bte::parse(&t, fc, lcb).unwrap();
        assert_eq!(bte2.a_fc, vec![2048, 2302, 2304]);
        assert_eq!(bte2.pn, vec![6, 7]);
    }

    #[test]
    fn rewrite_roundtrips_fkp() {
        let (wd, _) = sample_streams();
        let mut word = wd.clone();
        let mut fkp = Fkp::parse(&word, 5, FkpKind::Chpx).unwrap();
        fkp.apply_range(2072, 2082, 2, true).unwrap();
        fkp.rewrite(&mut word).unwrap();
        let fkp2 = Fkp::parse(&word, 5, FkpKind::Chpx).unwrap();
        assert_eq!(fkp2.crun, fkp.crun);
        assert_eq!(fkp2.rgfc, fkp.rgfc);
        assert_eq!(fkp2.rgb, fkp.rgb);
    }
}
