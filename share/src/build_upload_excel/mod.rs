use std::{fs, io, path::Path, sync::atomic::Ordering, time::Duration};

use crate::{batch_rename::read_qr_from_pdf_first_page, task_proxy::{LOGIN_STATUS, get_http_client}};
use aircraft_types::project::ProjectModel;
use lazy_static::lazy_static;
use regex::Regex;
use rust_xlsxwriter::{Format, Workbook, XlsxError};
use tokio::time::sleep;

lazy_static! {
    static ref PROJECT_NO_REGEX: Regex = Regex::new(r"[P|S|A|R]EK.{2}\d{12}").unwrap();
}

pub fn write_upload_excel(
    projects: Vec<ProjectModel>,
    output_dir: impl AsRef<Path>,
) -> Result<(), XlsxError> {
    let mut workbook = Workbook::new();
    let worksheet = workbook.add_worksheet();

    let header_format = Format::new()
        .set_bold()
        .set_font_name("宋体")
        .set_font_size(11)
        .set_align(rust_xlsxwriter::FormatAlign::VerticalCenter);
    let text_format = Format::new()
        .set_num_format("@")
        .set_font_name("宋体")
        .set_font_size(11);

    let headers = [
        "产品名称",
        "鉴定报告编号",
        "货物运输条件鉴定报告",
        "UN38.3检测报告",
        "跌落试验报告",
        "有效截止日期",
    ];
    let widths = [80.00, 30.00, 35.00, 27.88, 26.6, 25.32];
    for (col, (header, width)) in headers.iter().zip(widths).enumerate() {
        let col = col as u16;
        worksheet.write_string_with_format(0, col, *header, &header_format)?;
        worksheet.set_column_width(col, width)?;
    }

    for (i, project) in projects.iter().enumerate() {
        let row = i as u32 + 1;
        let report_no = project.report_no.as_deref().unwrap_or("");
        worksheet.write_string(row, 0, &project.item_c_name)?;
        worksheet.write_string(row, 1, report_no)?;
        if !report_no.is_empty() {
            worksheet.write_string(row, 2, format!("{report_no}.pdf"))?;
        }
        worksheet.write_string_with_format(row, 5, "2027-12-31", &text_format)?;
    }

    let output_dir: &Path = output_dir.as_ref();
    workbook.save(output_dir.join("excel.xlsx"))?;
    Ok(())
}

pub async fn get_reset_project_and_rename_file(dir: &str) -> io::Result<Vec<ProjectModel>> {
    let Some(client) = get_http_client() else {
        return Err(io::Error::other("HTTP 客户端未就绪，跳过批量重命名"));
    };
    let mut upload_list: Vec<ProjectModel> = Vec::new();
    // 查询项目信息依赖登录态，未登录时直接退出，等登录成功后再触发扫描
    if !LOGIN_STATUS.load(Ordering::Relaxed) {
        client
            .log("INFO", "[构建批量上传EXCEL] 未登录，跳过本次扫描")
            .await;
        return Ok(upload_list);
    }
    client
        .log("INFO", &format!("[构建批量上传EXCEL] 开始扫描目录: {dir}"))
        .await;

    for entry in fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file() {
            continue;
        }
        let file_name = entry.file_name().to_string_lossy().to_string();
        if !file_name.ends_with(".pdf") {
            continue;
        }
        let qr_text = match read_qr_from_pdf_first_page(&path, None) {
            Ok(text) => text,
            Err(e) => {
                client
                    .log(
                        "ERROR",
                        &format!("[构建批量上传EXCEL] {file_name} 读取二维码失败: {e}"),
                    )
                    .await;
                continue;
            }
        };
        // 二维码文本可能短于 17 字节或第 17 字节不在字符边界上，不能直接切片
        let project_no = qr_text.get(..17).unwrap_or(&qr_text).to_string();

        let rest_project: Vec<ProjectModel> = match client.get_rest_project(&project_no).await {
            Ok(data) => data,
            Err(e) => {
                client
                    .log(
                        "ERROR",
                        &format!("[构建批量上传EXCEL] 文件: {file_name} 项目追踪失败{e}"),
                    )
                    .await;
                continue;
            }
        };
        sleep(Duration::from_millis(300)).await;
        if rest_project.len() > 1 {
            client
                .log(
                    "WARN",
                    &format!("[构建批量上传EXCEL] 文件: {file_name} 含有多个报告编号, 已跳过"),
                )
                .await;
            continue;
        }
        match &rest_project[0].report_no {
            Some(report_no) => {
                let target = path.with_file_name(format!("{report_no}.pdf"));
                match fs::rename(&path, &target) {
                    Ok(_) => {
                        upload_list.push(rest_project[0].clone());
                    }
                    Err(e) => {
                        client
                            .log(
                                "ERROR",
                                &format!("[构建批量上传EXCEL] 文件: {file_name} 重命名失败: {e}"),
                            )
                            .await;
                        continue;
                    }
                };
            }
            None => {
                client
                    .log(
                        "ERROR",
                        &format!("[构建批量上传EXCEL] 文件: {file_name} 找不到报告编号"),
                    )
                    .await;
                continue;
            }
        }
    }
    Ok(upload_list)
}

pub async fn build_excel(dir: &str) -> io::Result<()> {
    let Some(client) = get_http_client() else {
        return Err(io::Error::other("HTTP 客户端未就绪，跳过批量重命名"));
    };
    match get_reset_project_and_rename_file(dir).await {
        Ok(upload_list) => match write_upload_excel(upload_list, dir) {
            Ok(_) => {
                client
                    .log("SUCCESS", &format!("构建批量上传EXCEL成功{dir}"))
                    .await
            }
            Err(e) => {
                client
                    .log("ERROR", &format!("[构建批量上传EXCEL] 失败{dir}{e}"))
                    .await
            }
        },
        Err(e) => {
            client
                .log("ERROR", &format!("[构建批量上传EXCEL] 失败{dir}{e}"))
                .await;
        }
    }
    Ok(())
}
