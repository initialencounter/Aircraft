//! Clx / PlcPcd（片段表）解析与原地修正。
//!
//! Clx 位于 Table 流，里面可能有若干 Prc（0x01）后跟一个 Pcdt（0x02）。
//! Pcdt 是 PlcPcd：aCP 数组 + PCD 数组。每个 PCD 的 bit30 表示该片段是否为
//! 压缩的 8 位文本；压缩时 PCD.fc 存的是字节偏移的两倍。

use crate::binary::{put_u32le, u16le, u32le};
use crate::error::{Error, Result, err};

const PCD_SIZE: usize = 8;
const F_COMPRESSED: u32 = 0x4000_0000;
const FC_MASK: u32 = 0x3FFF_FFFF;

#[derive(Debug, Clone)]
pub struct Piece {
    pub cp_start: u32,
    pub cp_end: u32,
    pub compressed: bool,
    pub byte_off: usize,
    pub prm: u16,
    /// PCD.fc 字段在 Table 流中的绝对偏移，便于原地改写。
    fc_field_off: usize,
}

impl Piece {
    pub fn bytes_per_char(&self) -> usize {
        if self.compressed { 1 } else { 2 }
    }

    pub fn byte_len(&self) -> usize {
        (self.cp_end - self.cp_start) as usize * self.bytes_per_char()
    }
}

#[derive(Debug, Clone)]
pub struct PieceTable {
    pub pieces: Vec<Piece>,
    pub a_cp_off: usize,
    pub pcd_off: usize,
}

impl PieceTable {
    pub fn parse(table: &[u8], fc: u32, lcb: u32) -> Result<PieceTable> {
        let end = (fc as usize)
            .checked_add(lcb as usize)
            .ok_or_else(|| Error("Clx 偏移溢出".into()))?;
        let clx = table
            .get(fc as usize..end)
            .ok_or_else(|| Error("Clx 超出 Table 流".into()))?;

        let mut pos = 0usize;
        loop {
            let clxt = *clx
                .get(pos)
                .ok_or_else(|| Error("Clx 中没有 Pcdt".into()))?;
            pos += 1;
            match clxt {
                0x01 => {
                    let cb = u16le(clx, pos).ok_or_else(|| Error("Prc 越界".into()))? as usize;
                    pos = pos
                        .checked_add(2 + cb)
                        .ok_or_else(|| Error("Prc 越界".into()))?;
                }
                0x02 => {
                    let plc_lcb =
                        u32le(clx, pos).ok_or_else(|| Error("Pcdt 长度越界".into()))? as usize;
                    pos += 4;
                    let plc = clx
                        .get(pos..pos + plc_lcb)
                        .ok_or_else(|| Error("PlcPcd 超出 Clx".into()))?;
                    return Self::parse_plcpcd(table, fc as usize + pos, plc);
                }
                other => {
                    return Err(Error(format!("未知的 Clx 记录类型 0x{other:02X}")));
                }
            }
        }
    }

    fn parse_plcpcd(table: &[u8], plc_off: usize, plc: &[u8]) -> Result<PieceTable> {
        if plc.len() < 4 || !(plc.len() - 4).is_multiple_of(12) {
            return err("PlcPcd 长度不是 12n+4");
        }
        let n = (plc.len() - 4) / 12;
        let a_cp_off = plc_off;
        let pcd_off = plc_off + 4 * (n + 1);
        let mut cp = Vec::with_capacity(n + 1);
        for i in 0..=n {
            cp.push(u32le(table, a_cp_off + 4 * i).ok_or_else(|| Error("aCP 越界".into()))?);
        }
        let mut pieces = Vec::with_capacity(n);
        for i in 0..n {
            let base = pcd_off + PCD_SIZE * i;
            let _flags = u16le(table, base).ok_or_else(|| Error("PCD 越界".into()))?;
            let fcraw = u32le(table, base + 2).ok_or_else(|| Error("PCD.fc 越界".into()))?;
            let prm = u16le(table, base + 6).ok_or_else(|| Error("PCD.prm 越界".into()))?;
            let compressed = fcraw & F_COMPRESSED != 0;
            let fc30 = fcraw & FC_MASK;
            if compressed && !fc30.is_multiple_of(2) {
                return err("压缩片段的 PCD.fc 不是偶数");
            }
            let byte_off = if compressed {
                (fc30 / 2) as usize
            } else {
                fc30 as usize
            };
            if cp[i + 1] < cp[i] {
                return err("片段表的 aCP 不是单调递增的");
            }
            pieces.push(Piece {
                cp_start: cp[i],
                cp_end: cp[i + 1],
                compressed,
                byte_off,
                prm,
                fc_field_off: base + 2,
            });
        }
        Ok(PieceTable {
            pieces,
            a_cp_off,
            pcd_off,
        })
    }

    pub fn piece_index_at(&self, cp: u32) -> Option<usize> {
        let idx = self.pieces.partition_point(|p| p.cp_end <= cp);
        let p = self.pieces.get(idx)?;
        if p.cp_start <= cp && cp < p.cp_end {
            Some(idx)
        } else {
            None
        }
    }

    pub fn cp_to_fc(&self, cp: u32) -> Option<usize> {
        let idx = self.piece_index_at(cp)?;
        let p = &self.pieces[idx];
        Some(p.byte_off + (cp - p.cp_start) as usize * p.bytes_per_char())
    }

    /// 文本流区在 WordDocument 中的结束偏移（所有片段物理末尾的最大值）。
    pub fn text_end(&self) -> usize {
        self.pieces
            .iter()
            .map(|p| p.byte_off + p.byte_len())
            .max()
            .unwrap_or(0)
    }

    pub fn decode_main(&self, word: &[u8], ccp_text: u32) -> Result<Vec<u16>> {
        let mut out = Vec::with_capacity(ccp_text as usize);
        for p in &self.pieces {
            if p.cp_start >= ccp_text {
                break;
            }
            if p.cp_end == p.cp_start {
                continue;
            }
            let start = p.cp_start;
            let end = p.cp_end.min(ccp_text);
            let bpc = p.bytes_per_char();
            let off = p.byte_off + (start - p.cp_start) as usize * bpc;
            let len = (end - start) as usize * bpc;
            let bytes = word
                .get(off..off + len)
                .ok_or_else(|| Error("片段文本超出 WordDocument 流".into()))?;
            if p.compressed {
                out.extend(decode_cp1252(bytes));
            } else {
                for chunk in bytes.chunks_exact(2) {
                    out.push(u16::from_le_bytes([chunk[0], chunk[1]]));
                }
            }
        }
        if out.len() != ccp_text as usize {
            return Err(Error(format!(
                "正文 CP 数与片段表不一致：ccpText={ccp_text}，解得 {}",
                out.len()
            )));
        }
        Ok(out)
    }

    /// 修正 aCP：范围 (cp_start, cp_end) 内部的边界收拢到 cp_start，
    /// 范围之后的边界加 delta。
    pub fn shift_cps(
        &self,
        table: &mut [u8],
        cp_start: u32,
        cp_end: u32,
        delta: i32,
    ) -> Result<()> {
        for i in 0..=self.pieces.len() {
            let off = self.a_cp_off + 4 * i;
            let cp = u32le(table, off).ok_or_else(|| Error("aCP 越界".into()))?;
            let new = if cp <= cp_start {
                cp
            } else if cp < cp_end {
                cp_start
            } else {
                let v = cp as i64 + delta as i64;
                if !(0..=u32::MAX as i64).contains(&v) {
                    return err("平移后的 aCP 超出范围");
                }
                v as u32
            };
            if new != cp {
                put_u32le(table, off, new).ok_or_else(|| Error("写回 aCP 失败".into()))?;
            }
        }
        Ok(())
    }

    /// 按物理位置修正各片段 PCD.fc。
    ///
    /// - 片段起点 >= text_end：位于正文区之后，随结构区平移 s；
    /// - 起点在 (ins_fc, text_end)：位于插入点之后的正文，平移 b；
    /// - 其余不变。
    pub fn shift_pcd_fc(
        &self,
        table: &mut [u8],
        ins_fc: usize,
        text_end: usize,
        b: i64,
        s: i64,
    ) -> Result<()> {
        for p in &self.pieces {
            let old = p.byte_off as i64;
            let new = if old >= text_end as i64 {
                old + s
            } else if old > ins_fc as i64 {
                old + b
            } else {
                old
            };
            if new < 0 {
                return err("片段偏移修正后为负");
            }
            let stored = if p.compressed {
                let doubled = new
                    .checked_mul(2)
                    .filter(|v| *v <= FC_MASK as i64)
                    .ok_or_else(|| Error("压缩片段偏移超出 30 位".into()))?;
                doubled as u32 | F_COMPRESSED
            } else {
                if new > FC_MASK as i64 {
                    return err("片段偏移超出 30 位");
                }
                new as u32
            };
            put_u32le(table, p.fc_field_off, stored)
                .ok_or_else(|| Error("写回 PCD.fc 失败".into()))?;
        }
        Ok(())
    }

    pub fn encode_for_piece(&self, idx: usize, text: &str) -> Result<Vec<u8>> {
        let p = self
            .pieces
            .get(idx)
            .ok_or_else(|| Error("片段索引越界".into()))?;
        if p.compressed {
            encode_cp1252(text).ok_or_else(|| {
                Error("替换文本包含压缩片段无法表示的字符（非 Windows-1252）".into())
            })
        } else {
            let mut out = Vec::with_capacity(text.len() * 2);
            for u in text.encode_utf16() {
                out.extend_from_slice(&u.to_le_bytes());
            }
            Ok(out)
        }
    }
}

/// Windows-1252 的 0x80..0x9F 映射；未定义的字节按控制字符处理。
const CP1252_HIGH: [u16; 32] = [
    0x20AC, 0x0081, 0x201A, 0x0192, 0x201E, 0x2026, 0x2020, 0x2021, 0x02C6, 0x2030, 0x0160, 0x2039,
    0x0152, 0x008D, 0x017D, 0x008F, 0x0090, 0x2018, 0x2019, 0x201C, 0x201D, 0x2022, 0x2013, 0x2014,
    0x02DC, 0x2122, 0x0161, 0x203A, 0x0153, 0x009D, 0x017E, 0x0178,
];

pub fn decode_cp1252(bytes: &[u8]) -> Vec<u16> {
    bytes
        .iter()
        .map(|&b| {
            if (0x80..=0x9F).contains(&b) {
                CP1252_HIGH[(b - 0x80) as usize]
            } else {
                b as u16
            }
        })
        .collect()
}

pub fn encode_cp1252(text: &str) -> Option<Vec<u8>> {
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        let u = ch as u32;
        if u <= 0x7F || (0xA0..=0xFF).contains(&u) {
            out.push(u as u8);
        } else if u <= 0xFFFF {
            let u = u as u16;
            let pos = CP1252_HIGH.iter().position(|&v| v == u)?;
            out.push(0x80 + pos as u8);
        } else {
            return None;
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sample_streams;

    fn sample_table(wd: &[u8], tbl: &[u8]) -> PieceTable {
        let fib = crate::fib::Fib::parse(wd).unwrap();
        let (fc, lcb) = fib.pair(crate::fib::SLOT_CLX).unwrap();
        PieceTable::parse(tbl, fc, lcb).unwrap()
    }

    #[test]
    fn parses_sample_piece_table() {
        let (wd, tbl) = sample_streams();
        let pt = sample_table(&wd, &tbl);
        assert_eq!(pt.pieces.len(), 1);
        let p = &pt.pieces[0];
        assert_eq!(p.cp_start, 0);
        assert_eq!(p.cp_end, 127);
        assert_eq!(p.byte_off, 2048);
        assert!(!p.compressed);
        assert_eq!(pt.text_end(), 2302);
    }

    #[test]
    fn decodes_main_text() {
        let (wd, tbl) = sample_streams();
        let pt = sample_table(&wd, &tbl);
        let text = pt.decode_main(&wd, 66).unwrap();
        assert_eq!(text.len(), 66);
        assert_eq!(&text[..5], &[0x9879, 0x76EE, 0x7F16, 0x53F7, 0xFF1A]);
        assert_eq!(text[5], 0x000D);
    }

    #[test]
    fn maps_cp_to_byte_offset() {
        let (wd, tbl) = sample_streams();
        let pt = sample_table(&wd, &tbl);
        assert_eq!(pt.cp_to_fc(0), Some(2048));
        assert_eq!(pt.cp_to_fc(12), Some(2072));
        assert_eq!(pt.cp_to_fc(126), Some(2300));
        assert_eq!(pt.cp_to_fc(127), None);
    }

    #[test]
    fn shifts_piece_cps() {
        let (wd, tbl) = sample_streams();
        let pt = sample_table(&wd, &tbl);
        let mut t = tbl.clone();
        pt.shift_cps(&mut t, 12, 17, 1).unwrap();
        let pt2 = sample_table(&wd, &t);
        assert_eq!(pt2.pieces[0].cp_start, 0);
        assert_eq!(pt2.pieces[0].cp_end, 128);
    }

    #[test]
    fn shifts_pcd_fc_by_position() {
        let (wd, tbl) = sample_streams();
        let pt = sample_table(&wd, &tbl);
        let mut t = tbl.clone();
        // 插入点 2072，正文终点 2302；片段起点 2048 在插入点之前，不变。
        pt.shift_pcd_fc(&mut t, 2072, 2302, 2, 512).unwrap();
        let pt2 = sample_table(&wd, &t);
        assert_eq!(pt2.pieces[0].byte_off, 2048);
    }

    #[test]
    fn parses_and_decodes_compressed_piece() {
        // 构造最小 Clx：Pcdt + 1 个压缩片段，byte_off=100，CP 0..3。
        let mut tbl = vec![0u8; 21];
        tbl[0] = 0x02;
        tbl[1..5].copy_from_slice(&16u32.to_le_bytes());
        tbl[5..9].copy_from_slice(&0u32.to_le_bytes());
        tbl[9..13].copy_from_slice(&3u32.to_le_bytes());
        // PCD @ 13: flags=0, fc=0x40000000 | 200, prm=0
        tbl[13..15].copy_from_slice(&0u16.to_le_bytes());
        tbl[15..19].copy_from_slice(&(F_COMPRESSED | 200).to_le_bytes());
        tbl[19..21].copy_from_slice(&0u16.to_le_bytes());

        let pt = PieceTable::parse(&tbl, 0, 21).unwrap();
        assert_eq!(pt.pieces.len(), 1);
        assert!(pt.pieces[0].compressed);
        assert_eq!(pt.pieces[0].byte_off, 100);

        let mut wd = vec![0u8; 200];
        wd[100..103].copy_from_slice(b"abc");
        assert_eq!(
            pt.decode_main(&wd, 3).unwrap(),
            vec![b'a' as u16, b'b' as u16, b'c' as u16]
        );
        assert_eq!(pt.encode_for_piece(0, "abc").unwrap(), b"abc");
        assert!(pt.encode_for_piece(0, "电池").is_err());
    }

    #[test]
    fn cp1252_roundtrips_specials() {
        for s in ["ASCII", "café", "€uro", "“quoted”", "™"] {
            let enc = encode_cp1252(s).unwrap();
            let dec: String = decode_cp1252(&enc)
                .into_iter()
                .map(|u| char::from_u32(u as u32).unwrap())
                .collect();
            assert_eq!(dec, s);
        }
        assert!(encode_cp1252("电池").is_none());
    }
}
