use std::ffi::OsString;
use std::path::{Path, PathBuf};

use doce::error::{Result, err};
use doce::replace::{replace_in_document, replace_in_document_regex};

fn main() {
    if let Err(e) = run() {
        eprintln!("错误：{e}");
        std::process::exit(1);
    }
}

fn run() -> Result<()> {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.is_empty() {
        print_help();
        return Ok(());
    }

    let mut positional: Vec<String> = Vec::new();
    let mut output: Option<PathBuf> = None;
    let mut first_only = false;
    let mut regex_mode = false;
    let mut only_positional = false;
    let mut i = 0;
    while i < args.len() {
        let a = &args[i];
        if only_positional {
            positional.push(a.clone());
        } else {
            match a.as_str() {
                "--" => only_positional = true,
                "-h" | "--help" => {
                    print_help();
                    return Ok(());
                }
                "--first" => first_only = true,
                "-r" | "--regex" => regex_mode = true,
                "-o" | "--output" => {
                    i += 1;
                    let v = args
                        .get(i)
                        .ok_or_else(|| doce::error::Error("选项 -o 缺少输出路径".into()))?;
                    output = Some(PathBuf::from(v));
                }
                _ if a.starts_with('-') && a != "-" => {
                    return Err(doce::error::Error(format!("未知选项：{a}")));
                }
                _ => positional.push(a.clone()),
            }
        }
        i += 1;
    }

    if positional.len() != 3 {
        return err(
            "需要 3 个参数：<输入.doc> <查找> <替换>（可用 -o 指定输出，--first 只替换第一处，--regex 使用正则）",
        );
    }
    let input = PathBuf::from(&positional[0]);
    let find = &positional[1];
    let replace = &positional[2];
    let output = match output {
        Some(p) => p,
        None => default_output(&input),
    };

    let report = if regex_mode {
        replace_in_document_regex(&input, &output, find, replace, first_only)?
    } else {
        replace_in_document(&input, &output, find, replace, first_only)?
    };

    println!("输出文件：{}", output.display());
    println!(
        "替换 {} 处{}",
        report.replacements,
        if first_only {
            "（--first：仅第一处有效匹配）"
        } else {
            ""
        }
    );
    if report.replacements == 0 && report.skipped.is_empty() {
        println!("未找到匹配。");
    }
    if !report.skipped.is_empty() {
        println!("跳过 {} 处：", report.skipped.len());
        for s in &report.skipped {
            println!("  CP {}：{}", s.cp, s.reason);
        }
    }
    Ok(())
}

fn default_output(input: &Path) -> PathBuf {
    let mut name = OsString::new();
    match input.file_stem() {
        Some(stem) => name.push(stem),
        None => name.push("output"),
    }
    name.push(".replaced");
    if let Some(ext) = input.extension() {
        name.push(".");
        name.push(ext);
    }
    input.with_file_name(name)
}

fn print_help() {
    println!(
        "\
doce — 纯 Rust 的 Word 97-2003 (.doc) 正文查找/替换

用法:
  doce <输入.doc> <查找> <替换> [-o <输出.doc>] [--first] [--regex]

说明:
  - 默认替换正文中所有匹配；--first 只替换第一处有效匹配。
  - 加 --regex 时，<查找> 按 Rust regex 语法解释；替换串支持
    $0、$1、${{name}} 捕获组（$$ 表示字面 $）。正则不支持
    lookaround 和模式内反向引用；空匹配会被拒绝。
  - 仅作用于正文。匹配跨越段落/表格单元格/节，或匹配中含域标记、
    图片锚点、脚注引用等结构字符时，会跳过并逐条报告。
  - 替换文本本身不能包含段落标记、单元格标记、域字符等结构字符。
  - 输出总是另存为新文件，绝不覆盖输入。未指定 -o 时输出为
    <输入名>.replaced.doc。
  - 替换文本继承插入点的字符/段落格式；图片、嵌入对象、摘要等
    其它流原样保留。"
    );
}
