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
    for (_index, object) in page.objects().iter().enumerate() {
        let Some(image) = object.as_image_object() else {
            continue;
        };

        // get_raw_image_data 返回的是 PDF 内的编码数据（如 JPEG 流），不能按像素索引；
        // 需先解码成像素，再转灰度。
        let luma = image.get_raw_image().unwrap().to_luma8();
        let (width, height) = luma.dimensions();
        // 先裁出右下角二维码区域，再把整张裁好的图送进 rqrr 管线（函数内部不再二次裁剪）。
        let (raw, width, height) = crop_bottom_right(luma.into_raw(), width, height, 1usize);
        let text = decode_first_page_rqrr(raw, width, height)?;
        println!("{}-{}-{}", text, width, height);
        if text.is_empty() {
            continue;
        }
        return Ok(text);
    }

    Err(QrFromPdfError::NoQrFound)
}

/// 固定阈值扫描的灰度阈值。低对比度扫描件的二维码模块是浅灰色，
/// 单一自适应阈值会把浅色模块判错，故用一组固定阈值分别尝试。
const FALLBACK_THRESHOLDS: [u8; 10] = [100, 110, 120, 130, 90, 140, 80, 150, 160, 170];

/// rxing 全部宽度失败后的兜底解码。
///
/// 这类 PDF 的二维码印刷尺寸小、扫描模糊，模块边缘发灰，自适应二值化会产生
/// 大量误判。改为：对传入的、已裁好的二维码区域按固定阈值二值化 → 3 倍 Lanczos
/// 放大 → 交给 rqrr 检测解码。调用方需先用 `crop_bottom_right` 裁出二维码区域。
///
fn decode_first_page_rqrr(raw: Vec<u8>, width: u32, height: u32) -> Result<String, QrFromPdfError> {
    if width == 0 || height == 0 {
        return Err(QrFromPdfError::NoQrFound);
    }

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

pub fn crop_bottom_right(
    raw: Vec<u8>,
    width: u32,
    height: u32,
    channels: usize,
) -> (Vec<u8>, u32, u32) {
    assert_eq!(
        raw.len(),
        width as usize * height as usize * channels,
        "raw 长度必须等于 width * height * channels"
    );

    // 裁剪区域尺寸（右下角的小矩形）
    // 距离底部 0.1 * height  -> 区域高度
    let crop_h = ((0.2 * height as f64).round() as u32).clamp(1, height);
    // 距离右边 0.05 * width  -> 区域宽度
    let crop_w = ((0.3 * width as f64).round() as u32).clamp(1, width);

    // 裁剪区域左上角（右下角与原图右下角对齐）
    let x0 = width - crop_w; // ≈ 0.95 * width  <- 这就是你说的 "right_margin 应该是 0.95*width"
    let y0 = height - crop_h; // ≈ 0.9  * height

    let row_bytes = width as usize * channels;
    let mut img = Vec::with_capacity(crop_w as usize * crop_h as usize * channels);

    for y in y0..height {
        let row_start = y as usize * row_bytes;
        let start = row_start + x0 as usize * channels;
        let end = row_start + row_bytes;
        img.extend_from_slice(&raw[start..end]);
    }

    (img, crop_w, crop_h)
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

    /// 保存第一页内嵌图片的灰度原图和裁切后的图，便于肉眼确认裁切区域。
    /// 运行：cargo test -p share save_cropped_image -- --nocapture
    #[test]
    fn save_cropped_image() {
        let pdf_path = r"C:\Users\29115\Documents\lims-test-data\batch_rename\未识别到二维码\S55BW-0i26070910100_0012.pdf";
        let out_dir = r"C:\Users\29115\Documents\lims-test-data\_extracted";

        let pdfium = Pdfium::default();
        let document = pdfium.load_pdf_from_file(pdf_path, None).unwrap();
        let page = document.pages().get(0).unwrap();

        std::fs::create_dir_all(out_dir).unwrap();

        for (index, object) in page.objects().iter().enumerate() {
            let Some(image) = object.as_image_object() else {
                continue;
            };

            let luma = image.get_raw_image().unwrap().to_luma8();
            let (width, height) = luma.dimensions();

            let full_path = format!(r"{out_dir}\page1_obj{index}_full_{width}x{height}.png");
            luma.save(&full_path).unwrap();

            let (raw, cw, ch) = crop_bottom_right(luma.into_raw(), width, height, 1);
            let crop = image::GrayImage::from_raw(cw, ch, raw).unwrap();
            let crop_path = format!(r"{out_dir}\page1_obj{index}_crop_{cw}x{ch}.png");
            crop.save(&crop_path).unwrap();

            println!("object {index}: full {width}x{height} -> {full_path}");
            println!("object {index}: crop {cw}x{ch} -> {crop_path}");
        }
    }
}
