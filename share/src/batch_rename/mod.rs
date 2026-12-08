mod rename;
mod r#match;
pub use rename::rename;
use std::path::Path;
use once_cell::sync::Lazy;
use rxing::{
    common::HybridBinarizer,
    qrcode::QRCodeReader,
    BinaryBitmap,
    Luma8LuminanceSource,
    ImmutableReader,
    DecodeHintValue,
    DecodeHints,
};
use pdfium_render::prelude::*;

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

// 全局单例，线程安全，避免重复构造 reader
static QR_READER: Lazy<QRCodeReader> = Lazy::new(QRCodeReader::default);

/// 依次尝试的渲染宽度。低分辨率优先：像素少、更快，且降采样能抹平压缩扫描件的噪点；
/// 小宽度失败（如二维码本身很小）时再逐步提高分辨率。
const RENDER_WIDTHS: [i32; 8] = [600, 700, 800, 900, 1000, 500, 1200, 2000];

/// 读取 PDF 第一页中的第一个二维码文本。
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
    let page = document
        .pages()
        .get(0)
        .map_err(QrFromPdfError::Pdfium)?;

    // 3. 单个固定宽度并不可靠：JPEG 压缩过的扫描件在较大渲染宽度下，
    //    背景水印和压缩噪点会干扰二值化导致解码失败，而降采样到较小宽度反而能成功。
    //    且成功率随宽度非单调变化，因此按多个宽度依次尝试，取第一个成功的结果。
    let mut last_err = QrFromPdfError::NoQrFound;
    for width in RENDER_WIDTHS {
        match decode_first_page(&page, width) {
            Ok(text) => return Ok(text),
            Err(e) => last_err = e,
        }
    }
    Err(last_err)
}

/// 按指定页面宽度渲染第一页，并解码其中的第一个二维码。
fn decode_first_page(page: &PdfPage<'_>, target_width: i32) -> Result<String, QrFromPdfError> {
    // 渲染配置：2000px 上限保证高分辨率回退时 QR 模块足够清晰
    let render_config = PdfRenderConfig::new()
        .set_target_width(target_width)
        .set_maximum_height(2000);

    let bitmap = page
        .render_with_config(&render_config)
        .map_err(QrFromPdfError::Pdfium)?;

    let width = bitmap.width() as usize;
    let height = bitmap.height() as usize;

    // 直接从 BGRA 缓冲原地提取 Luma（Rec.709 权重，与 image::to_luma8 一致），
    // 跳过 DynamicImage 的 RGBA 转换和第二次分配。
    // BGRA 每像素 4 字节，stride 恒为 width*4；写入位置始终落后于读取位置，
    // 因此原地压缩不会覆盖尚未读取的像素。
    let mut raw = bitmap.as_raw_bytes();
    drop(bitmap); // 像素已拷出，尽早释放 pdfium 位图缓冲

    let pixels = width * height;
    for i in 0..pixels {
        let b = raw[4 * i] as u32;
        let g = raw[4 * i + 1] as u32;
        let r = raw[4 * i + 2] as u32;
        raw[i] = ((2126 * r + 7152 * g + 722 * b) / 10000) as u8;
    }
    raw.truncate(pixels);

    // 构造 rxing 解码管线
    let source = Luma8LuminanceSource::new(raw, width as u32, height as u32)
        .map_err(|e| QrFromPdfError::Decode(format!("{e:?}")))?;
    let binarizer = HybridBinarizer::new(source);
    let mut bitmap = BinaryBitmap::new(binarizer);

    // immutable_decode 不需要 mut reader，适合静态复用
    // TRY_HARDER：默认检测策略对这类小尺寸二维码识别率低，开启后可在同一分辨率下稳定解码
    let hints = DecodeHints::default().with(DecodeHintValue::TryHarder(true));
    let result = QR_READER
        .immutable_decode_with_hints(&mut bitmap, &hints)
        .map_err(|e| QrFromPdfError::Decode(format!("{e:?}")))?;

    let text = result.getText().to_string();
    if text.is_empty() {
        return Err(QrFromPdfError::NoQrFound);
    }
    Ok(text)
}




#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn scan() -> Result<(), QrFromPdfError> {
        let project_no = read_qr_from_pdf_first_page(r"C:\Users\29115\Documents\lims-test-data\aa\S55BW-0i26120716120_0002.pdf", None)?;
        println!("projectNo: {project_no}");
        Ok(())
    }
}