use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::atomic::Ordering,
    time::Duration,
};

use tokio::time::sleep;

use aircraft_types::project::ProjectInfoWithPrincipal;

use crate::batch_rename::{r#match::get_name, read_qr_from_pdf_first_page};
use crate::task_proxy::{get_http_client, LOGIN_STATUS};

fn is_pdf(path: &Path) -> bool {
    path.extension()
        .and_then(|ext| ext.to_str())
        .map_or(false, |ext| ext.eq_ignore_ascii_case("pdf"))
}

/// 扫描目录，读取 PDF 二维码得到项目编号，查询项目信息后重命名。
pub async fn rename(dir: &str) -> io::Result<()> {
    let Some(client) = get_http_client() else {
        return Err(io::Error::other("HTTP 客户端未就绪，跳过批量重命名"));
    };
    // 查询项目信息依赖登录态，未登录时直接退出，等登录成功后再触发扫描
    if !LOGIN_STATUS.load(Ordering::Relaxed) {
        client
            .log("INFO", "[批量重命名] 未登录，跳过本次扫描")
            .await;
        return Ok(());
    }
    client
        .log("INFO", &format!("[批量重命名] 开始扫描目录: {dir}"))
        .await;

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.starts_with("S55BW-") {
            continue;
        }
        if !is_pdf(&path) {
            continue;
        }

        let qr_text = match read_qr_from_pdf_first_page(&path, None) {
            Ok(text) => text,
            Err(e) => {
                client
                    .log(
                        "ERROR",
                        &format!("[批量重命名] {file_name} 读取二维码失败: {e}"),
                    )
                    .await;
                continue;
            }
        };
        // 二维码文本可能短于 17 字节或第 17 字节不在字符边界上，不能直接切片
        let project_number = qr_text.get(..17).unwrap_or(&qr_text).to_string();

        let info = client.get_scan_project_info(&project_number).await;
        // 逐个文件查询项目信息，限制请求频率，避免短时间内请求过多拖垮服务
        sleep(Duration::from_millis(300)).await;
        let info = match info {
            Ok(info) => info,
            Err(e) => {
                client
                    .log(
                        "ERROR",
                        &format!("[批量重命名] 项目 {project_number} 查询项目信息失败: {e}"),
                    )
                    .await;
                continue;
            }
        };

        let base_name = rename_with_info(project_number, &info)?;
        let ext = path
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or("pdf");
        // 目标名称已存在时追加 (1)、(2)…，避免覆盖已有文件
        let target = unique_target_path(&path, &base_name, ext);
        client
            .log(
                "INFO",
                &format!(
                    "重命名: {} -> {}.{}, {}",
                    file_name,
                    base_name,
                    ext,
                    target.display()
                ),
            )
            .await;
        fs::rename(&path, &target)?;
        client
            .log(
                "INFO",
                &format!(
                    "[批量重命名] {file_name} -> {}",
                    target.file_name().unwrap_or_default().to_string_lossy()
                ),
            )
            .await;
    }
    Ok(())
}

/// 在源文件所在目录中找一个不冲突的目标路径。
fn unique_target_path(source: &Path, base_name: &str, ext: &str) -> PathBuf {
    let dir = source.parent().unwrap_or_else(|| Path::new("."));
    let mut target = dir.join(format!("{base_name}.{ext}"));
    let mut index = 1;
    while target.exists() {
        target = dir.join(format!("{base_name}({index}).{ext}"));
        index += 1;
    }
    target
}

pub fn rename_with_info(
    project_number: String,
    info: &ProjectInfoWithPrincipal,
) -> io::Result<String> {
    let ship_type = match project_number.chars().next() {
        Some(s) => match s {
            'P' => "空运",
            'S' => "海运",
            'A' => "陆运ADR",
            'R' => "铁路",
            _ => " ",
        },
        None => " ",
    };

    let mut package_type = 0;

    if info.item_c_name.contains("包装在一起") {
        package_type = 1;
    }

    if info.item_c_name.contains("内置") {
        package_type = 2;
    }

    let good_name = get_name(
        &package_type.to_string(),
        &info.item_c_name,
        info.model.clone(),
    );
    // LIMS 返回的委托方名称可能带前导/尾随空格，直接拼接会让文件名以空格开头
    let principal_name = info
        .principal_name
        .trim()
        .replace("科技有限公司", "")
        .replace("有限公司", "");
    let new_file_name = format!(
        "{}-{}-{}-{}",
        project_number.trim(),
        principal_name.trim(),
        good_name.trim(),
        ship_type
    );
    Ok(sanitize_file_name(&new_file_name))
}

/// 清洗文件名：替换 Windows 不允许出现在文件名中的字符和控制字符，
/// 并去掉结尾的点和空格（Windows 会静默丢弃它们，导致目标路径与预期不一致）。
fn sanitize_file_name(name: &str) -> String {
    let cleaned: String = name
        .chars()
        .map(|c| match c {
            '\\' | '/' | ':' | '*' | '?' | '"' | '<' | '>' | '|' => '_',
            c if c.is_control() => '_',
            c => c,
        })
        .collect();
    cleaned.trim_end_matches([' ', '.']).to_string()
}

#[cfg(test)]
mod tests {
    use crate::batch_rename::QrFromPdfError;
    use serde_json;

    use super::*;

    #[test]
    fn sanitize_replaces_invalid_chars() {
        assert_eq!(
            sanitize_file_name(r#"A/B\C:D*E?F"G<H>I|J"#),
            "A_B_C_D_E_F_G_H_I_J"
        );
    }

    #[test]
    fn sanitize_replaces_control_chars() {
        assert_eq!(sanitize_file_name("A\tB\nC"), "A_B_C");
    }

    #[test]
    fn sanitize_trims_trailing_dots_and_spaces() {
        assert_eq!(sanitize_file_name("名称 . . "), "名称");
    }

    #[tokio::test]
    async fn scan_1() -> Result<(), QrFromPdfError> {
        rename(r"C:\Users\29115\Documents\lims-test-data\麦克韦尔 43份\")
            .await
            .unwrap();
        Ok(())
    }
    #[cfg(test)]
    #[test]
    fn test_get_name() {
        let json_str = r#"
{
  "principalName": "  广东力科新能源有限公司",
  "itemCName": "可充式锂离子电池 C1060A1 7.2V 2450mAh 17.64Wh（与智能门锁 XMZNMSEU2LD包装在一起）",
  "itemEName": "Rechargeable Li-ion Battery C1060A1 7.2V 2450mAh 17.64Wh（Packed with Smart Lock XMZNMSEU2LD）",
  "model": "C1060A1",
  "otherDescribeCAddition": "（注：单块电池的重量约为112g。设备：智能门锁；型号：XMZNMSEU2LD。每台设备与1块电池包装在一起，每包装件内含16台设备。）"
}
"#;
        let info = serde_json::from_str::<ProjectInfoWithPrincipal>(json_str).unwrap();
        let name = rename_with_info("PEKGZ".to_string(), &info).unwrap();
        println!("{}", name);
    }
}
