//! 通用 PLC（Plc）的 CP 平移，以及 PlcfSed（节属性）的特殊修正。
//!
//! PLC 布局：aCP（n+1 个 u32）+ 数据数组（n * data_size）。纯 CP 数组
//! （data_size=0）的 lcb = 4*(n+1)。插入/删除只影响严格大于插入点的 CP。

use crate::binary::{put_u32le, u16le, u32le};
use crate::error::{Error, Result, err};

pub fn cp_count(lcb: u32, data_size: usize, name: &str) -> Result<usize> {
    let lcb = lcb as usize;
    if data_size == 0 {
        if lcb < 4 || !lcb.is_multiple_of(4) {
            return Err(Error(format!("{name} 长度非法：lcb={lcb}")));
        }
        Ok(lcb / 4 - 1)
    } else {
        let stride = 4 + data_size;
        if lcb < 4 || !(lcb - 4).is_multiple_of(stride) {
            return Err(Error(format!(
                "{name} 长度与数据元素大小不匹配：lcb={lcb}, data={data_size}"
            )));
        }
        Ok((lcb - 4) / stride)
    }
}

/// 修正 PLC 的 CP：范围 (cp_start, cp_end) 内部的边界收拢到 cp_start，
/// 范围之后的边界加 delta，其余不变。
#[allow(clippy::too_many_arguments)]
pub fn shift_cp_plc_range(
    table: &mut [u8],
    fc: u32,
    lcb: u32,
    data_size: usize,
    cp_start: u32,
    cp_end: u32,
    delta: i32,
    name: &str,
) -> Result<usize> {
    let n = cp_count(lcb, data_size, name)?;
    let start = fc as usize;
    let end = start
        .checked_add(lcb as usize)
        .ok_or_else(|| Error(format!("{name} 偏移溢出")))?;
    if end > table.len() {
        return Err(Error(format!("{name} 超出 Table 流")));
    }
    for i in 0..=n {
        let off = start + 4 * i;
        let cp = u32le(table, off).unwrap();
        let new = if cp <= cp_start {
            cp
        } else if cp < cp_end {
            cp_start
        } else {
            let v = cp as i64 + delta as i64;
            if !(0..=u32::MAX as i64).contains(&v) {
                return Err(Error(format!("{name} 的 CP 修正后越界")));
            }
            v as u32
        };
        if new != cp {
            put_u32le(table, off, new).ok_or_else(|| Error(format!("写回 {name} 失败")))?;
        }
    }
    Ok(n)
}

/// 按字节位置决定结构偏移的修正量。
pub fn shift_offset(off: u32, ins_fc: usize, text_end: usize, b: i64, s: i64) -> Result<u32> {
    if off == u32::MAX {
        return Ok(off);
    }
    let o = off as i64;
    let new = if o >= text_end as i64 {
        o + s
    } else if o > ins_fc as i64 {
        o + b
    } else {
        o
    };
    if !(0..=u32::MAX as i64).contains(&new) {
        return err("结构偏移修正后越界");
    }
    Ok(new as u32)
}

/// PlcfSed：aCP 随插入平移；SED 里的 fcSepx 按物理位置平移。
/// SED 结构（12 字节）：fn(2), fcSepx(4), fUnused(2), fSpec(4)。
#[allow(clippy::too_many_arguments)]
pub fn shift_sed_plc(
    table: &mut [u8],
    fc: u32,
    lcb: u32,
    cp_start: u32,
    cp_end: u32,
    delta: i32,
    ins_fc: usize,
    text_end: usize,
    b: i64,
    s: i64,
) -> Result<()> {
    let n = cp_count(lcb, 12, "PlcfSed")?;
    let start = fc as usize;
    let end = start
        .checked_add(lcb as usize)
        .ok_or_else(|| Error("PlcfSed 偏移溢出".into()))?;
    if end > table.len() {
        return err("PlcfSed 超出 Table 流");
    }
    for i in 0..=n {
        let off = start + 4 * i;
        let cp = u32le(table, off).unwrap();
        let new = if cp <= cp_start {
            cp
        } else if cp < cp_end {
            cp_start
        } else {
            let v = cp as i64 + delta as i64;
            if !(0..=u32::MAX as i64).contains(&v) {
                return err("PlcfSed 的 CP 修正后越界");
            }
            v as u32
        };
        if new != cp {
            put_u32le(table, off, new).ok_or_else(|| Error("写回 PlcfSed aCP 失败".into()))?;
        }
    }
    let sed_base = start + 4 * (n + 1);
    for i in 0..n {
        let base = sed_base + 12 * i;
        // 校验 SED 尾部字段可读。
        let _fn = u16le(table, base).ok_or_else(|| Error("SED 越界".into()))?;
        let fc_sepx = u32le(table, base + 2).ok_or_else(|| Error("SED.fcSepx 越界".into()))?;
        let new = shift_offset(fc_sepx, ins_fc, text_end, b, s)?;
        put_u32le(table, base + 2, new).ok_or_else(|| Error("写回 SED.fcSepx 失败".into()))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testutil::sample_streams;

    #[test]
    fn shifts_sample_section_plc() {
        let (wd, tbl) = sample_streams();
        let fib = crate::fib::Fib::parse(&wd).unwrap();
        let (fc, lcb) = fib.pair(crate::fib::SLOT_PLCFSED).unwrap();
        let mut t = tbl.clone();
        shift_sed_plc(&mut t, fc, lcb, 12, 17, 1, 2072, 2302, 2, 512).unwrap();
        // aCP[0,127] -> [0,128]
        assert_eq!(u32le(&t, fc as usize).unwrap(), 0);
        assert_eq!(u32le(&t, fc as usize + 4).unwrap(), 128);
        // SED.fn(2) + fcSepx(4) @ fc+8+2
        let fc_sepx_off = fc as usize + 8 + 2;
        assert_eq!(u32le(&t, fc_sepx_off).unwrap(), 5120);
    }

    #[test]
    fn shifts_generic_plc_cps() {
        // n=1, data_size=2: lcb = 4*2 + 2 = 10
        let mut t = vec![0u8; 16];
        t[0..4].copy_from_slice(&0u32.to_le_bytes());
        t[4..8].copy_from_slice(&10u32.to_le_bytes());
        t[8..10].copy_from_slice(&0x1234u16.to_le_bytes());
        shift_cp_plc_range(&mut t, 0, 10, 2, 5, 7, 3, "test").unwrap();
        assert_eq!(u32le(&t, 0).unwrap(), 0);
        assert_eq!(u32le(&t, 4).unwrap(), 13);
        assert_eq!(u16le(&t, 8).unwrap(), 0x1234);
    }

    #[test]
    fn shifts_pure_cp_array() {
        // 3 个 CP，lcb=12
        let mut t = vec![0u8; 12];
        t[0..4].copy_from_slice(&1u32.to_le_bytes());
        t[4..8].copy_from_slice(&5u32.to_le_bytes());
        t[8..12].copy_from_slice(&9u32.to_le_bytes());
        shift_cp_plc_range(&mut t, 0, 12, 0, 5, 9, 2, "pure").unwrap();
        assert_eq!(u32le(&t, 0).unwrap(), 1);
        assert_eq!(u32le(&t, 4).unwrap(), 5);
        assert_eq!(u32le(&t, 8).unwrap(), 11);
    }

    #[test]
    fn clamps_cps_inside_replaced_range() {
        let mut t = vec![0u8; 16];
        for (i, v) in [1u32, 5, 6, 9].iter().enumerate() {
            t[i * 4..i * 4 + 4].copy_from_slice(&v.to_le_bytes());
        }
        shift_cp_plc_range(&mut t, 0, 16, 0, 5, 8, -2, "clamp").unwrap();
        let cps: Vec<u32> = (0..4).map(|i| u32le(&t, i * 4).unwrap()).collect();
        assert_eq!(cps, vec![1, 5, 5, 7]);
    }

    #[test]
    fn rejects_inconsistent_lcb() {
        let mut t = vec![0u8; 32];
        assert!(shift_cp_plc_range(&mut t, 0, 11, 2, 0, 1, 1, "bad").is_err());
        assert!(shift_cp_plc_range(&mut t, 0, 10, 0, 0, 1, 1, "bad").is_err());
    }
}
