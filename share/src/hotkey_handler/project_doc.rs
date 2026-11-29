use std::path::{Path, PathBuf};
use std::sync::Arc;

use aircraft_types::others::ProjectSalesRow;
use clipboard_win::get_clipboard_string;
use doce::document::Doc;
use doce::replace::replace_all;

use crate::hotkey_handler::copy2::check_project_no_format;
use crate::task_proxy::http_client::HttpClient;

type Result<T> = std::result::Result<T, Box<dyn std::error::Error + Send + Sync>>;

const TEMPLATE: &[u8] = include_bytes!("../../assets/1.doc");

pub(crate) fn select_item_name(rows: &[ProjectSalesRow], project_no: &str) -> Result<String> {
    rows.iter()
        .find(|r| r.project_no == project_no)
        .map(|r| r.item_c_name.clone())
        .ok_or_else(|| format!("未找到项目编号 {} 对应的记录", project_no).into())
}

fn parse_project_no(raw: &str) -> Result<String> {
    let project_no = raw.trim().to_string();
    if project_no.is_empty() {
        return Err("剪贴板内容为空".into());
    }
    if !check_project_no_format(&project_no) {
        return Err("剪贴板内容不符合项目编号格式".into());
    }
    Ok(project_no)
}

pub async fn project_doc_callback(folder: PathBuf, client: Arc<HttpClient>) -> Result<()> {
    let project_no = parse_project_no(&get_clipboard_string().unwrap_or_default())?;
    let result = client.get_project_info(&project_no).await?;
    let item_c_name = select_item_name(&result.rows, &project_no)?;
    let output = folder.join(format!("{}.doc", project_no));
    fill_template(TEMPLATE, &project_no, &item_c_name, &output)?;
    open_with_default_app(&output);
    Ok(())
}

fn open_with_default_app(path: &Path) {
    use std::os::windows::ffi::OsStrExt;
    use windows::core::{PCWSTR, w};
    use windows::Win32::UI::Shell::ShellExecuteW;
    use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let file: Vec<u16> = path
        .as_os_str()
        .encode_wide()
        .chain(std::iter::once(0))
        .collect();
    // SAFETY: 文件名以 NUL 结尾且在调用期间有效；ShellExecuteW 是文档化的 shell 调用。
    let _ = unsafe {
        ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(file.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        )
    };
}

fn fill_template(
    template: &[u8],
    project_no: &str,
    item_c_name: &str,
    output: &Path,
) -> Result<()> {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let temp = std::env::temp_dir().join(format!(
        "aircraft_project_doc_{}_{}.doc",
        std::process::id(),
        nanos
    ));
    let staged = output.with_extension("doc.tmp");

    let result = (|| -> Result<()> {
        std::fs::write(&temp, template)?;
        let mut doc = Doc::load(&temp)?;

        let project_report = replace_all(
            &mut doc,
            "项目编号：",
            &format!("项目编号：{}", project_no),
            false,
        )?;
        if project_report.replacements == 0 {
            return Err("模板中未找到“项目编号：”占位符".into());
        }

        let item_report = replace_all(
            &mut doc,
            "物品名称：",
            &format!("物品名称：{}", item_c_name),
            false,
        )?;
        if item_report.replacements == 0 {
            return Err("模板中未找到“物品名称：”占位符".into());
        }

        // 先写到同目录暂存文件，完整写入后再原子替换目标，
        // 避免 save_copy 内部“先复制输入再改写流”失败时把旧文件变成半成品。
        doc.save_copy(&temp, &staged)?;
        std::fs::rename(&staged, output)?;
        Ok(())
    })();

    let _ = std::fs::remove_file(&staged);
    let _ = std::fs::remove_file(&temp);
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(project_no: &str, item_c_name: &str) -> ProjectSalesRow {
        ProjectSalesRow {
            project_no: project_no.into(),
            item_c_name: item_c_name.into(),
        }
    }

    #[test]
    fn select_item_name_exact_match() {
        let rows = vec![
            row("SEKGZ202510240660", "电池/电芯"),
            row("SEKGZ202510240661", "包装件"),
        ];
        assert_eq!(
            select_item_name(&rows, "SEKGZ202510240661").unwrap(),
            "包装件"
        );
    }

    #[test]
    fn select_item_name_missing_is_error() {
        let rows = vec![row("SEKGZ202510240660", "电池/电芯")];
        assert!(select_item_name(&rows, "SEKGZ202510240999").is_err());
    }

    #[test]
    fn fill_template_writes_project_and_item_name() {
        let out = std::env::temp_dir().join(format!("aircraft_fill_{}.doc", std::process::id()));
        fill_template(
            include_bytes!("../../assets/1.doc"),
            "SEKGZ202510240660",
            "电池/电芯",
            &out,
        )
        .unwrap();
        let text = String::from_utf16(&Doc::load(&out).unwrap().main_text().unwrap()).unwrap();
        assert!(text.contains("项目编号：SEKGZ202510240660"), "{text}");
        assert!(text.contains("物品名称：电池/电芯"), "{text}");
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn fill_template_overwrites_existing_output() {
        let out = std::env::temp_dir().join(format!("aircraft_overwrite_{}.doc", std::process::id()));
        std::fs::write(&out, b"stale").unwrap();
        fill_template(
            include_bytes!("../../assets/1.doc"),
            "SEKGZ202510240660",
            "包装件",
            &out,
        )
        .unwrap();
        let text = String::from_utf16(&Doc::load(&out).unwrap().main_text().unwrap()).unwrap();
        assert!(text.contains("项目编号：SEKGZ202510240660"), "{text}");
        assert!(text.contains("物品名称：包装件"), "{text}");
        assert!(
            !out.with_extension("doc.tmp").exists(),
            "暂存文件应已清理"
        );
        let _ = std::fs::remove_file(&out);
    }

    #[test]
    fn parse_project_no_trims_whitespace() {
        assert_eq!(
            parse_project_no("  SEKGZ202510240660\r\n").unwrap(),
            "SEKGZ202510240660"
        );
    }

    #[test]
    fn parse_project_no_rejects_empty_and_invalid() {
        assert!(parse_project_no("   ").is_err());
        assert!(parse_project_no("abc").is_err());
    }

    #[test]
    fn fill_template_errors_when_placeholder_missing() {
        // 用 doce 改掉“项目编号：”，得到一个缺占位符但仍合法的模板
        let asset = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/1.doc"));
        let mut doc = Doc::load(asset).unwrap();
        replace_all(&mut doc, "项目编号：", "编号：", false).unwrap();
        let stripped =
            std::env::temp_dir().join(format!("aircraft_stripped_{}.doc", std::process::id()));
        doc.save_copy(asset, &stripped).unwrap();
        let bytes = std::fs::read(&stripped).unwrap();

        let out = std::env::temp_dir().join(format!("aircraft_missing_{}.doc", std::process::id()));
        let _ = std::fs::remove_file(&out);
        assert!(fill_template(&bytes, "SEKGZ202510240660", "电池/电芯", &out).is_err());
        assert!(!out.exists(), "缺占位符时不应产出文件");
        let _ = std::fs::remove_file(&stripped);
    }

    #[test]
    fn fill_template_keeps_existing_output_when_placeholder_missing() {
        let asset = Path::new(concat!(env!("CARGO_MANIFEST_DIR"), "/assets/1.doc"));
        let mut doc = Doc::load(asset).unwrap();
        replace_all(&mut doc, "项目编号：", "编号：", false).unwrap();
        let stripped = std::env::temp_dir()
            .join(format!("aircraft_stripped_keep_{}.doc", std::process::id()));
        doc.save_copy(asset, &stripped).unwrap();
        let bytes = std::fs::read(&stripped).unwrap();

        let out =
            std::env::temp_dir().join(format!("aircraft_keep_{}.doc", std::process::id()));
        std::fs::write(&out, b"keep-me").unwrap();
        assert!(fill_template(&bytes, "SEKGZ202510240660", "电池/电芯", &out).is_err());
        assert_eq!(std::fs::read(&out).unwrap(), b"keep-me");
        let _ = std::fs::remove_file(&out);
        let _ = std::fs::remove_file(&stripped);
    }
}
