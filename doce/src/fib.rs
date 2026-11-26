//! Word 97-2003 的 File Information Block（FIB）解析。
//!
//! FIB 位于 WordDocument 流偏移 0。我们只读取原地改字需要的最小字段：
//! 版本、Table 流选择位、各故事 ccp、cbMac，以及 FibRgFcLcb 的 fc/lcb 表。

use crate::binary::{i32le, put_i32le, put_u32le, u16le, u32le};
use crate::error::{Error, Result, err};

pub const W_IDENT: u16 = 0xA5EC;

// FibRgFcLcb97 中与本工具相关的槽位（0 起）。
pub const SLOT_PLCFFNDREF: usize = 2;
pub const SLOT_PLCFANDREF: usize = 4;
pub const SLOT_PLCFSED: usize = 6;
pub const SLOT_PLCFHDD: usize = 11;
pub const SLOT_PLCFBTECHPX: usize = 12;
pub const SLOT_PLCFBTEPAPX: usize = 13;
pub const SLOT_PLCFFLDMOM: usize = 16;
pub const SLOT_PLCFBKF: usize = 22;
pub const SLOT_PLCFBKL: usize = 23;
pub const SLOT_PLCSPAMOM: usize = 40;
pub const SLOT_PLCFATNBKF: usize = 42;
pub const SLOT_PLCFATNBKL: usize = 43;
pub const SLOT_PLCFENDREF: usize = 46;
pub const SLOT_PLCFSPL: usize = 55;
pub const SLOT_PLCFASUMY: usize = 89;
pub const SLOT_PLCFGRAM: usize = 90;
pub const SLOT_PLCFLAD: usize = 98;
pub const SLOT_PLCFCOOKIEOLD: usize = 101;
pub const SLOT_PLCFUIM: usize = 110;
pub const SLOT_CLX: usize = 33;

#[derive(Debug, Clone)]
pub struct Fib {
    pub n_fib: u16,
    pub flags: u16,
    pub cb_mac: u32,
    pub ccp_text: i32,
    pub ccp_ftn: i32,
    pub ccp_hdd: i32,
    pub ccp_mcr: i32,
    pub ccp_atn: i32,
    pub ccp_edn: i32,
    pub ccp_txbx: i32,
    pub ccp_hdr_txbx: i32,
    pairs: Vec<(u32, u32)>,
    declared_pairs: usize,
    cb_mac_off: usize,
    ccp_text_off: usize,
}

impl Fib {
    pub fn parse(wd: &[u8]) -> Result<Fib> {
        if wd.len() < 34 {
            return err("WordDocument 流太短，无法容纳 FIB");
        }
        let w_ident = u16le(wd, 0).unwrap();
        if w_ident != W_IDENT {
            return Err(Error(format!(
                "不是 Word 二进制文档：wIdent=0x{w_ident:04X}，期望 0x{W_IDENT:04X}"
            )));
        }
        let n_fib = u16le(wd, 2).unwrap();
        let flags = u16le(wd, 0x0A).unwrap();

        let mut pos = 32usize;
        let csw = u16le(wd, pos).unwrap() as usize;
        pos = pos
            .checked_add(2 + csw * 2)
            .ok_or_else(|| Error("FIB csw 越界".into()))?;
        let cslw = u16le(wd, pos).ok_or_else(|| Error("FIB 缺少 cslw".into()))? as usize;
        pos += 2;
        if cslw < 8 {
            return err("FIB FibRgLw97 字段过少");
        }
        let lw_off = pos;
        let cb_mac_off = lw_off;
        let ccp_text_off = lw_off + 3 * 4;
        let need = lw_off
            .checked_add(cslw * 4)
            .ok_or_else(|| Error("FIB FibRgLw97 越界".into()))?;
        if wd.len() < need + 2 {
            return err("FIB FibRgLw97 超出流长度");
        }
        let cb_mac = u32le(wd, cb_mac_off).unwrap();
        let ccp_text = i32le(wd, ccp_text_off).unwrap();
        let ccp_ftn = i32le(wd, lw_off + 4 * 4).unwrap();
        let ccp_hdd = i32le(wd, lw_off + 5 * 4).unwrap();
        let ccp_mcr = i32le(wd, lw_off + 6 * 4).unwrap();
        let ccp_atn = i32le(wd, lw_off + 7 * 4).unwrap();
        let ccp_edn = i32le(wd, lw_off + 8 * 4).unwrap();
        let ccp_txbx = i32le(wd, lw_off + 9 * 4).unwrap();
        let ccp_hdr_txbx = i32le(wd, lw_off + 10 * 4).unwrap();
        pos = need;

        let declared_pairs =
            u16le(wd, pos).ok_or_else(|| Error("FIB 缺少 cbRgFcLcb".into()))? as usize;
        pos += 2;
        let pairs_bytes = declared_pairs
            .checked_mul(8)
            .ok_or_else(|| Error("FIB cbRgFcLcb 溢出".into()))?;
        if wd.len() < pos + pairs_bytes {
            return err("FIB FibRgFcLcb 超出流长度");
        }
        let mut pairs = Vec::with_capacity(declared_pairs);
        for i in 0..declared_pairs {
            let off = pos + i * 8;
            pairs.push((u32le(wd, off).unwrap(), u32le(wd, off + 4).unwrap()));
        }

        Ok(Fib {
            n_fib,
            flags,
            cb_mac,
            ccp_text,
            ccp_ftn,
            ccp_hdd,
            ccp_mcr,
            ccp_atn,
            ccp_edn,
            ccp_txbx,
            ccp_hdr_txbx,
            pairs,
            declared_pairs,
            cb_mac_off,
            ccp_text_off,
        })
    }

    /// fWhichTblStm：true 表示使用 1Table，false 表示 0Table。
    pub fn uses_1_table(&self) -> bool {
        self.flags & 0x0200 != 0
    }

    /// 该 nFib 下规范定义的 fc/lcb 槽位数（用于忽略非本版本的扩展字段）。
    pub fn valid_pair_count(&self) -> usize {
        let by_version = match self.n_fib {
            0x00C1 => 0x005D,
            0x00D9 => 0x006C,
            0x0101 => 0x0088,
            0x010C => 0x00A4,
            0x0112 => 0x00B7,
            _ => self.declared_pairs,
        };
        by_version.min(self.declared_pairs)
    }

    pub fn pair(&self, idx: usize) -> Option<(u32, u32)> {
        if idx >= self.valid_pair_count() {
            return None;
        }
        self.pairs.get(idx).copied()
    }

    pub fn pair_nonempty(&self, idx: usize) -> Option<(u32, u32)> {
        match self.pair(idx) {
            Some((fc, lcb)) if lcb != 0 => Some((fc, lcb)),
            _ => None,
        }
    }

    pub fn max_ccp(&self) -> i64 {
        self.ccp_text as i64
            + self.ccp_ftn as i64
            + self.ccp_hdd as i64
            + self.ccp_mcr as i64
            + self.ccp_atn as i64
            + self.ccp_edn as i64
            + self.ccp_txbx as i64
            + self.ccp_hdr_txbx as i64
    }

    pub fn set_ccp_text(&self, wd: &mut [u8], value: i32) -> Result<()> {
        put_i32le(wd, self.ccp_text_off, value).ok_or_else(|| Error("写回 ccpText 失败".into()))
    }

    pub fn set_cb_mac(&self, wd: &mut [u8], value: u32) -> Result<()> {
        put_u32le(wd, self.cb_mac_off, value).ok_or_else(|| Error("写回 cbMac 失败".into()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sample_streams;

    #[test]
    fn parses_sample_fib() {
        let (wd, _) = sample_streams();
        let fib = Fib::parse(&wd).unwrap();
        assert_eq!(fib.n_fib, 0x00C1);
        assert!(!fib.uses_1_table());
        assert_eq!(fib.ccp_text, 66);
        assert_eq!(fib.ccp_ftn, 0);
        assert_eq!(fib.ccp_hdd, 60);
        assert_eq!(fib.cb_mac, 4659);
        assert_eq!(fib.pair(SLOT_PLCFSED), Some((4075, 20)));
        assert_eq!(fib.pair(SLOT_PLCFHDD), Some((4095, 56)));
        assert_eq!(fib.pair(SLOT_PLCFBTECHPX), Some((1664, 20)));
        assert_eq!(fib.pair(SLOT_PLCFBTEPAPX), Some((1684, 20)));
        assert_eq!(fib.pair(SLOT_CLX), Some((1704, 21)));
    }

    #[test]
    fn ignores_pairs_beyond_version_count() {
        let (wd, _) = sample_streams();
        let fib = Fib::parse(&wd).unwrap();
        // 文件声称 164 个槽位，但 nFib=0xC1 只定义前 93 个。
        assert_eq!(fib.valid_pair_count(), 93);
        assert!(fib.pair(113).is_none());
    }

    #[test]
    fn writes_back_ccp_and_cbmac() {
        let (mut wd, _) = sample_streams();
        let fib = Fib::parse(&wd).unwrap();
        fib.set_ccp_text(&mut wd, 67).unwrap();
        fib.set_cb_mac(&mut wd, 5171).unwrap();
        let fib2 = Fib::parse(&wd).unwrap();
        assert_eq!(fib2.ccp_text, 67);
        assert_eq!(fib2.cb_mac, 5171);
    }

    #[test]
    fn rejects_non_word_stream() {
        let wd = vec![0u8; 64];
        assert!(Fib::parse(&wd).is_err());
    }
}
