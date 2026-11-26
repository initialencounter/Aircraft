use std::io::Read;
use std::path::{Path, PathBuf};

use doce::document::Doc;
use doce::fib::{SLOT_PLCFBTECHPX, SLOT_PLCFBTEPAPX, SLOT_PLCFSED};
use doce::fkp::{Bte, Fkp, FkpKind};
use doce::piece_table::PieceTable;
use doce::replace::{replace_in_document, replace_in_document_regex};

fn sample_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("1.doc")
}

fn temp_dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("doce_it_{}_{}", tag, std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn run_replace(
    tag: &str,
    find: &str,
    replace: &str,
    first_only: bool,
) -> (PathBuf, PathBuf, doce::replace::ReplaceReport) {
    let dir = temp_dir(tag);
    let input = dir.join("input.doc");
    let output = dir.join("output.doc");
    std::fs::copy(sample_path(), &input).unwrap();
    let report = replace_in_document(&input, &output, find, replace, first_only).unwrap();
    (input, output, report)
}

/// 独立于替换代码的结构一致性检查。
fn check_structure(path: &Path) -> Doc {
    let doc = Doc::load(path).unwrap();
    let fib = doc.fib().unwrap();
    assert!(fib.ccp_text >= 0);
    let pt = doc.pieces().unwrap();
    let text = doc.main_text().unwrap();
    assert_eq!(text.len(), fib.ccp_text as usize);
    assert!(pt.text_end() <= doc.word.len());
    assert_eq!(fib.cb_mac as usize, doc.word.len());

    for (slot, kind) in [
        (SLOT_PLCFBTECHPX, FkpKind::Chpx),
        (SLOT_PLCFBTEPAPX, FkpKind::Papx),
    ] {
        let (fc, lcb) = fib.pair_nonempty(slot).expect("缺少 bin table");
        let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
        assert_eq!(bte.a_fc.len(), bte.pn.len() + 1);
        for (i, &pn) in bte.pn.iter().enumerate() {
            assert_eq!(pn as usize * 512 % 512, 0);
            let fkp = Fkp::parse(&doc.word, pn, kind).unwrap();
            assert_eq!(fkp.rgfc[0], bte.a_fc[i]);
            assert_eq!(*fkp.rgfc.last().unwrap(), bte.a_fc[i + 1]);
            assert!(fkp.rgfc.windows(2).all(|w| w[0] < w[1]));
        }
    }

    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFSED).unwrap();
    let n = ((lcb as usize) - 4) / 16;
    let mut base = fc as usize + 4 * (n + 1);
    for _ in 0..n {
        let fc_sepx_raw = u32::from_le_bytes([
            doc.table[base + 2],
            doc.table[base + 3],
            doc.table[base + 4],
            doc.table[base + 5],
        ]);
        let fc_sepx = fc_sepx_raw as usize;
        if fc_sepx_raw != u32::MAX && fc_sepx != 0 {
            let cb = u16::from_le_bytes([doc.word[fc_sepx], doc.word[fc_sepx + 1]]) as usize;
            assert!(fc_sepx + 2 + cb <= doc.word.len());
        }
        base += 12;
    }
    doc
}

fn utf16(s: &str) -> Vec<u16> {
    s.encode_utf16().collect()
}

#[test]
fn same_length_replacement_keeps_stream_size() {
    let (_input, output, report) = run_replace("same_len", "Battery", "BatterX", false);
    assert_eq!(report.replacements, 1);
    assert!(report.skipped.is_empty());

    let doc = check_structure(&output);
    assert_eq!(doc.word.len(), 4659);
    let fib = doc.fib().unwrap();
    assert_eq!(fib.ccp_text, 66);
    assert_eq!(fib.cb_mac, 4659);
    let pt = doc.pieces().unwrap();
    assert_eq!(pt.pieces[0].cp_end, 127);
    assert_eq!(pt.pieces[0].byte_off, 2048);
    let text = doc.main_text().unwrap();
    let pos = text.windows(4).position(|w| w == utf16("Batt")).unwrap();
    assert_eq!(&text[pos..pos + 7], &utf16("BatterX")[..]);

    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTECHPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2300, 2302]);
    assert_eq!(bte.pn, vec![5, 6]);
}

#[test]
fn growth_inserts_text_and_realigns_fkps() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let (_input, output, report) = run_replace("grow", "电池/电芯", "电池/电芯组", false);
    assert_eq!(report.replacements, 1);

    let doc = check_structure(&output);
    assert_eq!(doc.word.len(), 4659 + 512);
    let fib = doc.fib().unwrap();
    assert_eq!(fib.ccp_text, 67);
    assert_eq!(fib.cb_mac, 4659 + 512);

    let pt = doc.pieces().unwrap();
    assert_eq!(pt.pieces.len(), 1);
    assert_eq!(pt.pieces[0].cp_end, 128);
    assert_eq!(pt.pieces[0].byte_off, 2048);

    let mut expected = original.clone();
    expected.splice(17..17, [0x7EC4u16]); // “组”
    assert_eq!(doc.main_text().unwrap(), expected);

    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTECHPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2302, 2304]);
    assert_eq!(bte.pn, vec![6, 7]);
    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTEPAPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2180, 2304]);
    assert_eq!(bte.pn, vec![8, 9]);

    let fkp = Fkp::parse(&doc.word, 6, FkpKind::Chpx).unwrap();
    assert_eq!(fkp.rgfc[0], 2048);
    assert_eq!(*fkp.rgfc.last().unwrap(), 2302);

    let (fc, _lcb) = fib.pair_nonempty(SLOT_PLCFSED).unwrap();
    assert_eq!(
        u32::from_le_bytes(doc.table[fc as usize..fc as usize + 4].try_into().unwrap()),
        0
    );
    assert_eq!(
        u32::from_le_bytes(
            doc.table[fc as usize + 4..fc as usize + 8]
                .try_into()
                .unwrap()
        ),
        128
    );
    let fc_sepx = u32::from_le_bytes(
        doc.table[fc as usize + 10..fc as usize + 14]
            .try_into()
            .unwrap(),
    );
    assert_eq!(fc_sepx, 5120);
    let cb = u16::from_le_bytes([doc.word[5120], doc.word[5121]]) as usize;
    assert_eq!(cb, 49);
}

#[test]
fn shrink_keeps_stream_size_and_pages() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let (_input, output, report) = run_replace("shrink", "Battery / Cell:", "Cell:", false);
    assert_eq!(report.replacements, 1);

    let doc = check_structure(&output);
    assert_eq!(doc.word.len(), 4659);
    let fib = doc.fib().unwrap();
    assert_eq!(fib.ccp_text, 56);
    assert_eq!(fib.cb_mac, 4659);

    let pt = doc.pieces().unwrap();
    assert_eq!(pt.pieces[0].cp_end, 117);
    assert_eq!(pt.pieces[0].byte_off, 2048);

    let expected: Vec<u16> = original[..17]
        .iter()
        .copied()
        .chain(utf16("Cell:"))
        .chain(original[32..].iter().copied())
        .collect();
    assert_eq!(doc.main_text().unwrap(), expected);

    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTECHPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2280, 2282]);
    assert_eq!(bte.pn, vec![5, 6]);

    let (fc, _lcb) = fib.pair_nonempty(SLOT_PLCFSED).unwrap();
    let fc_sepx = u32::from_le_bytes(
        doc.table[fc as usize + 10..fc as usize + 14]
            .try_into()
            .unwrap(),
    );
    assert_eq!(fc_sepx, 4608);
}

#[test]
fn replace_all_and_first_only() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let (_input, output, report) = run_replace("all", "：", ";", false);
    assert_eq!(report.replacements, 2);
    assert!(report.skipped.is_empty());
    let doc = check_structure(&output);
    let expected: Vec<u16> = original
        .iter()
        .map(|&u| if u == 0xFF1A { ';' as u16 } else { u })
        .collect();
    assert_eq!(doc.main_text().unwrap(), expected);
    assert_eq!(doc.word.len(), 4659);

    let (_input, output, report) = run_replace("first", "：", ";", true);
    assert_eq!(report.replacements, 1);
    let doc = check_structure(&output);
    let text = doc.main_text().unwrap();
    assert_eq!(text.iter().filter(|&&u| u == 0xFF1A).count(), 1);
    assert_eq!(text.iter().filter(|&&u| u == ';' as u16).count(), 1);
}

#[test]
fn skips_match_with_structural_characters() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let (_input, output, report) = run_replace("skip", "编号：\r物品", "X", false);
    assert_eq!(report.replacements, 0);
    assert_eq!(report.skipped.len(), 1);
    assert_eq!(report.skipped[0].cp, 2);
    assert!(report.skipped[0].reason.contains("结构字符"));

    let doc = check_structure(&output);
    assert_eq!(doc.main_text().unwrap(), original);
}

#[test]
fn no_match_writes_valid_copy() {
    let (_input, output, report) = run_replace("nomatch", "不存在的字符串", "X", false);
    assert_eq!(report.replacements, 0);
    assert!(report.skipped.is_empty());
    let doc = check_structure(&output);
    assert_eq!(doc.word.len(), 4659);
    assert_eq!(doc.fib().unwrap().ccp_text, 66);
}

#[test]
fn rejects_empty_find() {
    let dir = temp_dir("empty_find");
    let input = dir.join("input.doc");
    let output = dir.join("output.doc");
    std::fs::copy(sample_path(), &input).unwrap();
    let err = replace_in_document(&input, &output, "", "X", false).unwrap_err();
    assert!(err.to_string().contains("查找内容不能为空"), "{err}");
    assert!(!output.exists());
}

#[test]
fn refuses_to_overwrite_input() {
    let dir = temp_dir("overwrite");
    let input = dir.join("input.doc");
    std::fs::copy(sample_path(), &input).unwrap();
    let err = replace_in_document(&input, &input, "Battery", "X", false).unwrap_err();
    assert!(err.to_string().contains("不能与输入文件相同"), "{err}");
}

#[test]
fn preserves_other_streams() {
    let (input, output, report) = run_replace("streams", "电池", "电池组", false);
    assert_eq!(report.replacements, 1);

    let mut a = cfb::open(&input).unwrap();
    let mut b = cfb::open(&output).unwrap();
    for name in [
        "/\u{5}SummaryInformation",
        "/\u{5}DocumentSummaryInformation",
        "/Data",
        "/WpsCustomData",
    ] {
        let mut ba = Vec::new();
        let mut bb = Vec::new();
        a.open_stream(name).unwrap().read_to_end(&mut ba).unwrap();
        b.open_stream(name).unwrap().read_to_end(&mut bb).unwrap();
        assert_eq!(ba, bb, "流 {name:?} 被意外修改");
    }
}

#[test]
fn multiple_growth_replacements_accumulate() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let (_input, output, report) = run_replace("multi", "：", "：=", false);
    assert_eq!(report.replacements, 2);
    assert!(report.skipped.is_empty());

    let doc = check_structure(&output);
    assert_eq!(doc.word.len(), 4659 + 1024);
    let fib = doc.fib().unwrap();
    assert_eq!(fib.ccp_text, 68);
    assert_eq!(fib.cb_mac, 4659 + 1024);

    let expected: Vec<u16> = original
        .iter()
        .flat_map(|&u| {
            if u == 0xFF1A {
                vec![0xFF1A, '=' as u16]
            } else {
                vec![u]
            }
        })
        .collect();
    assert_eq!(doc.main_text().unwrap(), expected);

    let pt = doc.pieces().unwrap();
    assert_eq!(pt.pieces[0].cp_end, 129);
    assert_eq!(pt.text_end(), 2306);

    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTECHPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2304, 2306]);
    assert_eq!(bte.pn, vec![7, 8]);
    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTEPAPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2182, 2306]);
    assert_eq!(bte.pn, vec![9, 10]);
}

#[test]
fn deletion_shrinks_and_deduplicates_runs() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let (_input, output, report) = run_replace("delete", "物品名称：", "", false);
    assert_eq!(report.replacements, 1);
    assert!(report.skipped.is_empty());

    let doc = check_structure(&output);
    assert_eq!(doc.word.len(), 4659);
    let fib = doc.fib().unwrap();
    assert_eq!(fib.ccp_text, 61);
    assert_eq!(fib.cb_mac, 4659);

    let pt = doc.pieces().unwrap();
    assert_eq!(pt.pieces[0].cp_end, 122);
    assert_eq!(pt.pieces[0].byte_off, 2048);

    let expected: Vec<u16> = original[..6]
        .iter()
        .copied()
        .chain(original[11..].iter().copied())
        .collect();
    assert_eq!(doc.main_text().unwrap(), expected);

    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTECHPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2290, 2292]);
    assert_eq!(bte.pn, vec![5, 6]);
    let fkp = Fkp::parse(&doc.word, 5, FkpKind::Chpx).unwrap();
    assert_eq!(fkp.crun, 18);

    let (fc, lcb) = fib.pair_nonempty(SLOT_PLCFBTEPAPX).unwrap();
    let bte = Bte::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(bte.a_fc, vec![2048, 2168, 2292]);
    assert_eq!(bte.pn, vec![7, 8]);
}

#[test]
fn regex_capture_group_replacement() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let dir = temp_dir("regex_caps");
    let input = dir.join("input.doc");
    let output = dir.join("output.doc");
    std::fs::copy(sample_path(), &input).unwrap();
    let report =
        replace_in_document_regex(&input, &output, r"(电池)/(电芯)", "${2}-${1}", false).unwrap();
    assert_eq!(report.replacements, 1);
    assert!(report.skipped.is_empty());

    let doc = check_structure(&output);
    let expected: Vec<u16> = original[..12]
        .iter()
        .copied()
        .chain(utf16("电芯-电池"))
        .chain(original[17..].iter().copied())
        .collect();
    assert_eq!(doc.main_text().unwrap(), expected);
    assert_eq!(doc.word.len(), 4659);
}

#[test]
fn regex_growth_updates_indexes() {
    let original = Doc::load(&sample_path()).unwrap().main_text().unwrap();
    let dir = temp_dir("regex_grow");
    let input = dir.join("input.doc");
    let output = dir.join("output.doc");
    std::fs::copy(sample_path(), &input).unwrap();
    let report =
        replace_in_document_regex(&input, &output, "Battery", "Battery 电池", false).unwrap();
    assert_eq!(report.replacements, 1);

    let doc = check_structure(&output);
    assert_eq!(doc.word.len(), 4659 + 512);
    let fib = doc.fib().unwrap();
    assert_eq!(fib.ccp_text, 69);

    let expected: Vec<u16> = original[..24]
        .iter()
        .copied()
        .chain(utf16(" 电池"))
        .chain(original[24..].iter().copied())
        .collect();
    assert_eq!(doc.main_text().unwrap(), expected);
}

#[test]
fn regex_first_only() {
    let dir = temp_dir("regex_first");
    let input = dir.join("input.doc");
    let output = dir.join("output.doc");
    std::fs::copy(sample_path(), &input).unwrap();
    let report = replace_in_document_regex(&input, &output, "：", ";", true).unwrap();
    assert_eq!(report.replacements, 1);
    let doc = check_structure(&output);
    let text = doc.main_text().unwrap();
    assert_eq!(text.iter().filter(|&&u| u == 0xFF1A).count(), 1);
    assert_eq!(text.iter().filter(|&&u| u == ';' as u16).count(), 1);
}

#[test]
fn regex_skips_match_with_structural_characters() {
    let dir = temp_dir("regex_skip");
    let input = dir.join("input.doc");
    let output = dir.join("output.doc");
    std::fs::copy(sample_path(), &input).unwrap();
    let report = replace_in_document_regex(&input, &output, "编号：.物品", "X", false).unwrap();
    assert_eq!(report.replacements, 0);
    assert_eq!(report.skipped.len(), 1);
    assert!(report.skipped[0].reason.contains("结构字符"));
    let doc = check_structure(&output);
    assert_eq!(doc.fib().unwrap().ccp_text, 66);
}

#[test]
fn regex_invalid_and_empty_patterns_are_rejected() {
    let dir = temp_dir("regex_bad");
    let input = dir.join("input.doc");
    std::fs::copy(sample_path(), &input).unwrap();

    let out1 = dir.join("out1.doc");
    let err = replace_in_document_regex(&input, &out1, "(", "X", false).unwrap_err();
    assert!(err.to_string().contains("正则表达式无效"), "{err}");
    assert!(!out1.exists());

    let out2 = dir.join("out2.doc");
    let err = replace_in_document_regex(&input, &out2, "a*", "X", false).unwrap_err();
    assert!(err.to_string().contains("空匹配"), "{err}");
    assert!(!out2.exists());
}

#[test]
fn structural_characters_in_replacement_are_rejected() {
    let dir = temp_dir("repl_structural");
    let input = dir.join("input.doc");
    std::fs::copy(sample_path(), &input).unwrap();

    let out1 = dir.join("out1.doc");
    let err = replace_in_document(&input, &out1, "Battery", "X\rY", false).unwrap_err();
    assert!(err.to_string().contains("结构字符"), "{err}");
    assert!(!out1.exists());

    let out2 = dir.join("out2.doc");
    let err = replace_in_document_regex(&input, &out2, "Battery", "X\rY", false).unwrap_err();
    assert!(err.to_string().contains("结构字符"), "{err}");
    assert!(!out2.exists());
}

#[test]
fn piece_table_reparses_consistently() {
    let (_input, output, _) = run_replace("piece", "电池", "电池组", false);
    let doc = Doc::load(&output).unwrap();
    let fib = doc.fib().unwrap();
    let (fc, lcb) = fib.pair_nonempty(doce::fib::SLOT_CLX).unwrap();
    let pt = PieceTable::parse(&doc.table, fc, lcb).unwrap();
    assert_eq!(pt.text_end(), 2304);
    assert_eq!(pt.cp_to_fc(0), Some(2048));
}
