//! 测试辅助：读取仓库根目录下的真实样本 1.doc。

use std::io::Read;
use std::path::PathBuf;

pub fn sample_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("1.doc")
}

fn read_stream(cf: &mut cfb::CompoundFile<std::fs::File>, name: &str) -> Vec<u8> {
    let mut out = Vec::new();
    cf.open_stream(name)
        .unwrap_or_else(|e| panic!("打开流 {name} 失败: {e}"))
        .read_to_end(&mut out)
        .unwrap();
    out
}

/// 返回样本的 (WordDocument, 0Table)。
pub fn sample_streams() -> (Vec<u8>, Vec<u8>) {
    let mut cf = cfb::open(sample_path()).expect("样本 1.doc 无法按 CFB 打开");
    let wd = read_stream(&mut cf, "/WordDocument");
    let tbl = read_stream(&mut cf, "/0Table");
    (wd, tbl)
}
