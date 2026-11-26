//! 小端序读写辅助。Word 二进制格式全部使用小端序。

pub fn u16le(b: &[u8], off: usize) -> Option<u16> {
    let s = b.get(off..off.checked_add(2)?)?;
    Some(u16::from_le_bytes([s[0], s[1]]))
}

pub fn u32le(b: &[u8], off: usize) -> Option<u32> {
    let s = b.get(off..off.checked_add(4)?)?;
    Some(u32::from_le_bytes([s[0], s[1], s[2], s[3]]))
}

pub fn i32le(b: &[u8], off: usize) -> Option<i32> {
    u32le(b, off).map(|v| v as i32)
}

pub fn put_u16le(b: &mut [u8], off: usize, v: u16) -> Option<()> {
    let s = b.get_mut(off..off.checked_add(2)?)?;
    s.copy_from_slice(&v.to_le_bytes());
    Some(())
}

pub fn put_u32le(b: &mut [u8], off: usize, v: u32) -> Option<()> {
    let s = b.get_mut(off..off.checked_add(4)?)?;
    s.copy_from_slice(&v.to_le_bytes());
    Some(())
}

pub fn put_i32le(b: &mut [u8], off: usize, v: i32) -> Option<()> {
    put_u32le(b, off, v as u32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_little_endian_values() {
        let b = [0x01, 0x02, 0x03, 0x04, 0x05];
        assert_eq!(u16le(&b, 0), Some(0x0201));
        assert_eq!(u32le(&b, 0), Some(0x04030201));
        assert_eq!(i32le(&b, 0), Some(0x04030201));
        assert_eq!(u16le(&b, 4), None);
        assert_eq!(u32le(&b, 2), None);
    }

    #[test]
    fn writes_little_endian_values() {
        let mut b = [0u8; 6];
        assert_eq!(put_u16le(&mut b, 0, 0x0201), Some(()));
        assert_eq!(put_u32le(&mut b, 2, 0x06050403), Some(()));
        assert_eq!(b, [0x01, 0x02, 0x03, 0x04, 0x05, 0x06]);
        assert_eq!(put_u32le(&mut b, 3, 0), None);
    }
}
