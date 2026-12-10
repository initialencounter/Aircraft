mod r#match;
mod rename;
use pdfium_render::prelude::*;
pub use rename::rename;
use std::path::Path;

#[derive(Debug)]
pub enum QrFromPdfError {
    Pdfium(PdfiumError),
    Decode(String),
    NoQrFound,
}

impl std::fmt::Display for QrFromPdfError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Pdfium(e) => write!(f, "pdfium error: {e}"),
            Self::Decode(e) => write!(f, "QR decode error: {e}"),
            Self::NoQrFound => write!(f, "no QR code found"),
        }
    }
}
impl std::error::Error for QrFromPdfError {}

pub fn read_qr_from_pdf_first_page(
    pdf_path: impl AsRef<Path>,
    password: Option<&str>,
) -> Result<String, QrFromPdfError> {
    // 1. 绑定 Pdfium（生产环境建议用 Pdfium::bind_to_library 显式指定路径）
    let pdfium = Pdfium::default();
    let document = pdfium
        .load_pdf_from_file(&pdf_path, password)
        .map_err(QrFromPdfError::Pdfium)?;

    // 2. 只取第一页
    let page = document.pages().get(0).map_err(QrFromPdfError::Pdfium)?;

    // 3. 直接整页渲染后裁右下角解码。渲染会正确应用 image mask/soft mask 和图形变换，
    //    而直接取内嵌图的原始位图可能带暗斑；实测渲染路径也更快。
    let (text, _width, _height) = decode_rendered_page(&page)?;
    Ok(text)
}

/// 整页渲染后裁出右下角二维码区域并解码。
fn decode_rendered_page(page: &PdfPage) -> Result<(String, u32, u32), QrFromPdfError> {
    // 按页面内最大内嵌图的实际 DPI 渲染，避免把 300 DPI 的扫描件降采样到 150 DPI。
    let dpi = page_image_dpi(page);
    let target_width = (page.width().value * dpi / 72.0).clamp(1240.0, 4000.0) as i32;
    let bitmap = page
        .render_with_config(&PdfRenderConfig::new().set_target_width(target_width))
        .map_err(QrFromPdfError::Pdfium)?;
    let rendered = bitmap.as_image().map_err(QrFromPdfError::Pdfium)?;
    let (x0, y0, width, height) = crop_bounds(rendered.width(), rendered.height());
    let luma = rendered.crop_imm(x0, y0, width, height).to_luma8();
    let text = decode_first_page_rqrr(luma.into_raw(), width, height)?;
    Ok((text, width, height))
}

/// 页面内最大内嵌图的有效 DPI（pdfium 按图像原始像素与页面尺寸计算）；
/// 取不到时退回 150 DPI。
fn page_image_dpi(page: &PdfPage) -> f32 {
    let mut best_area = 0u32;
    let mut dpi = 150.0;
    for object in page.objects().iter() {
        let Some(image) = object.as_image_object() else {
            continue;
        };
        let (Ok(width), Ok(height)) = (image.width(), image.height()) else {
            continue;
        };
        let area = (width as u32).saturating_mul(height as u32);
        if area <= best_area {
            continue;
        }
        if let Ok(value) = image.horizontal_dpi() {
            if value.is_finite() && value > 0.0 {
                best_area = area;
                dpi = value;
            }
        }
    }
    dpi
}

/// 固定阈值扫描的灰度阈值。低对比度扫描件的二维码模块是浅灰色，
/// 单一自适应阈值会把浅色模块判错，故用一组固定阈值分别尝试。
const FALLBACK_THRESHOLDS: [u8; 10] = [100, 110, 120, 130, 90, 140, 80, 150, 160, 170];

/// 对传入的、已裁好的二维码区域解码。
///
/// 先用快路径尝试：按固定阈值二值化，直接在 rqrr 位图上做最近邻放大
/// （先原尺寸、再 3 倍），省掉中间 GrayImage、Lanczos 放大和 rqrr 内部
/// 重复的自适应阈值。快路径全部失败时退回 `decode_lanczos`，保证原本
/// 能识别的图仍然能识别。
fn decode_first_page_rqrr(raw: Vec<u8>, width: u32, height: u32) -> Result<String, QrFromPdfError> {
    if width == 0 || height == 0 {
        return Err(QrFromPdfError::NoQrFound);
    }

    if let Some(text) = decode_fast(&raw, width, height) {
        return Ok(text);
    }
    decode_lanczos(raw, width, height)
}

/// 快路径：固定阈值二值化 + 最近邻放大，直接填充 rqrr 位图。
fn decode_fast(raw: &[u8], width: u32, height: u32) -> Option<String> {
    for threshold in FALLBACK_THRESHOLDS {
        if let Some(text) = decode_bitmap(raw, width, height, 1, threshold) {
            return Some(text);
        }
    }
    for threshold in FALLBACK_THRESHOLDS {
        if let Some(text) = decode_bitmap(raw, width, height, 3, threshold) {
            return Some(text);
        }
    }
    None
}

fn decode_bitmap(raw: &[u8], width: u32, height: u32, scale: u32, threshold: u8) -> Option<String> {
    let mut prepared = rqrr::PreparedImage::prepare_from_bitmap(
        (width * scale) as usize,
        (height * scale) as usize,
        |x, y| {
            let sx = (x as u32 / scale) as usize;
            let sy = (y as u32 / scale) as usize;
            raw[sy * width as usize + sx] < threshold
        },
    );
    for grid in prepared.detect_grids() {
        if let Ok((_meta, text)) = grid.decode() {
            if !text.is_empty() {
                return Some(text);
            }
        }
    }
    None
}

/// 兜底解码。
///
/// 这类 PDF 的二维码印刷尺寸小、扫描模糊，模块边缘发灰，自适应二值化会产生
/// 大量误判。改为：对传入的、已裁好的二维码区域按固定阈值二值化 → 3 倍 Lanczos
/// 放大 → 交给 rqrr 检测解码。调用方需先用 `crop_bounds` 裁出二维码区域。
fn decode_lanczos(raw: Vec<u8>, width: u32, height: u32) -> Result<String, QrFromPdfError> {
    for threshold in FALLBACK_THRESHOLDS {
        let binary = image::GrayImage::from_fn(width, height, |x, y| {
            let v = raw[(y * width + x) as usize];
            image::Luma([if v < threshold { 0u8 } else { 255u8 }])
        });
        let upscaled = image::imageops::resize(
            &binary,
            width * 3,
            height * 3,
            image::imageops::FilterType::Lanczos3,
        );
        let mut prepared = rqrr::PreparedImage::prepare(upscaled);
        for grid in prepared.detect_grids() {
            if let Ok((_meta, text)) = grid.decode() {
                if !text.is_empty() {
                    return Ok(text);
                }
            }
        }
    }
    Err(QrFromPdfError::NoQrFound)
}

/// 右下角二维码区域的裁切边界：返回左上角坐标与裁切宽高。
fn crop_bounds(width: u32, height: u32) -> (u32, u32, u32, u32) {
    // 裁剪区域尺寸（右下角的小矩形）：高度 0.2 * height，宽度 0.3 * width
    let crop_h = ((0.2 * height as f64).round() as u32).clamp(1, height);
    let crop_w = ((0.3 * width as f64).round() as u32).clamp(1, width);

    // 裁剪区域左上角（右下角与原图右下角对齐）
    (width - crop_w, height - crop_h, crop_w, crop_h)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Instant;

    #[test]
    fn scan() -> Result<(), QrFromPdfError> {
        let start = Instant::now();
        for _i in 0..100 {
            let text = read_qr_from_pdf_first_page(
                r"C:\Users\29115\Documents\lims-test-data\batch_rename\未识别到二维码\S55BW-0i26070910100_0012.pdf",
                None,
            )?;
            println!("{}", text)
        }
        let duration = start.elapsed();
        println!("耗时: {} 毫秒", duration.as_millis());
        Ok(())
    }

    /// 全样本扫描：输出未识别二维码的文件名，并把对应的裁切灰度图保存下来。
    /// 运行：cargo test -p share scan_unrecognized_samples --release -- --nocapture
    #[test]
    fn scan_unrecognized_samples() {
        let start = Instant::now();
        let dirs = [
            r"C:\Users\29115\Documents\lims-test-data\batch_rename\总样本",
            r"C:\Users\29115\Documents\lims-test-data\batch_rename\未识别到二维码",
            r"C:\Users\29115\Documents\lims-test-data\batch_rename",
        ];
        let out_dir = r"C:\Users\29115\Documents\lims-test-data\_extracted\unrecognized";
        std::fs::create_dir_all(out_dir).unwrap();

        let mut files = Vec::new();
        for dir in dirs {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_file()
                    && path
                        .extension()
                        .is_some_and(|e| e.eq_ignore_ascii_case("pdf"))
                {
                    files.push(path);
                }
            }
        }
        files.sort();

        let mut unrecognized = 0;
        for path in &files {
            let file_name = path.file_name().unwrap_or_default().to_string_lossy();
            let result = read_qr_from_pdf_first_page(path, None);
            if matches!(&result, Ok(text) if !text.is_empty()) {
                continue;
            }

            unrecognized += 1;
            println!("未识别: {file_name} ({result:?})");

            let pdfium = Pdfium::default();
            let Ok(document) = pdfium.load_pdf_from_file(path, None) else {
                println!("  无法重新打开 PDF，跳过灰度图保存");
                continue;
            };
            let Ok(page) = document.pages().get(0) else {
                println!("  PDF 没有第一页，跳过灰度图保存");
                continue;
            };
            let stem = path.file_stem().unwrap_or_default().to_string_lossy();
            for (index, object) in page.objects().iter().enumerate() {
                let Some(image) = object.as_image_object() else {
                    continue;
                };
                let Ok(decoded) = image.get_raw_image() else {
                    continue;
                };
                let (x0, y0, width, height) = crop_bounds(decoded.width(), decoded.height());
                let luma = decoded.crop_imm(x0, y0, width, height).to_luma8();
                let out_path = std::path::Path::new(out_dir)
                    .join(format!("{stem}_obj{index}_crop_{width}x{height}.png"));
                luma.save(&out_path).unwrap();
                println!("  已保存灰度图: {}", out_path.display());
                break;
            }
        }
        println!("共扫描 {} 份 PDF，未识别 {} 份", files.len(), unrecognized);
        let duration = start.elapsed();
        println!("耗时: {} 毫秒", duration.as_millis());
    }

    /// 保存第一页内嵌图片的灰度原图和裁切后的图，便于肉眼确认裁切区域。
    /// 运行：cargo test -p share save_cropped_image -- --nocapture
    #[test]
    fn save_cropped_image() {
        let start = Instant::now();
        let pdf_path = r"C:\Users\29115\Documents\lims-test-data\batch_rename\总样本\SEKGZ202207207852JJ710001 森鸿泰 602248 海运.pdf";
        let out_dir = r"C:\Users\29115\Documents\lims-test-data\_extracted";

        let pdfium = Pdfium::default();
        let document = pdfium.load_pdf_from_file(pdf_path, None).unwrap();

        std::fs::create_dir_all(out_dir).unwrap();
        let page = document
            .pages()
            .get(0)
            .map_err(QrFromPdfError::Pdfium)
            .unwrap();
        for (index, object) in page.objects().iter().enumerate() {
            let Some(image) = object.as_image_object() else {
                continue;
            };

            // get_raw_image_data 返回的是 PDF 内的编码数据（如 JPEG 流），不能按像素索引；
            // 需先解码成像素。裁切区域只占整图约 6%，先裁出右下角再转灰度，
            // 避免为整张图做 to_luma8；逐像素灰度值与「整图转灰度后再裁」完全一致。
            let decoded = image.get_raw_image().unwrap();
            let (x0, y0, width, height) = crop_bounds(decoded.width(), decoded.height());
            let luma = decoded.crop_imm(x0, y0, width, height).to_luma8();
            let raw = luma.into_raw();

            let full_path = format!(r"{out_dir}\page1_obj{index}_crop_full.png");
            decoded.to_luma8().save(&full_path).unwrap();

            let crop = image::GrayImage::from_raw(width, height, raw).unwrap();
            let crop_path = format!(r"{out_dir}\page1_obj{index}_crop_{width}x{height}.png");
            crop.save(&crop_path).unwrap();
            println!(
                "object {index}: full {}x{} -> {full_path}",
                decoded.width(),
                decoded.height()
            );
            println!("object {index}: crop {width}x{height} -> {crop_path}");
        }
        let duration = start.elapsed();
        println!("耗时: {} 毫秒", duration.as_millis());
    }
}
