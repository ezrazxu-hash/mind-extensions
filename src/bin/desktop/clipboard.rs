use arboard::{Clipboard, ImageData};
use image::{DynamicImage, ImageFormat, RgbaImage};
use serde::Serialize;
use serde_json::{json, Value};
use shinian::{flash, library::Settings, uuid, Result};

#[derive(Serialize)]
pub struct Snapshot {
    pub data: Value,
    pub code: &'static str,
    time: String,
    #[serde(skip)]
    png: Option<Vec<u8>>,
}

pub fn copy_image(png: &[u8]) -> Result<()> {
    let pixels = image::load_from_memory_with_format(png, image::ImageFormat::Png)
        .map_err(|_| "READ_FAILED")?
        .into_rgba8();
    let image = ImageData {
        width: pixels.width() as usize,
        height: pixels.height() as usize,
        bytes: pixels.into_raw().into(),
    };
    Clipboard::new()
        .and_then(|mut c| c.set_image(image))
        .map_err(|_| "CLIPBOARD")
}

impl Snapshot {
    pub fn read(source: Option<String>, selected: bool) -> Result<Self> {
        let mut clipboard = Clipboard::new().map_err(|_| "剪贴板暂时不可用")?;
        let mut data = json!({"request_id":uuid()});
        if let Some(name) = source {
            data["source"] = json!({"app":name});
        }
        let files = selected.then(|| clipboard.get().file_list().ok()).flatten();
        let plain = selected.then(|| clipboard.get_text().ok()).flatten();
        let rich = if selected && files.is_none() {
            clipboard.get().html().ok().and_then(|html| {
                super::selection::markdown(
                    &html,
                    &super::selection::normalize(plain.as_deref().unwrap_or("")),
                )
            })
        } else {
            None
        };
        let pixels = if let Some(markdown) = rich {
            data["content"] = json!(markdown);
            data["format"] = json!("markdown");
            None
        } else if let Ok(image) = clipboard.get_image() {
            data["content"] = json!(format!("图片 · {} × {}", image.width, image.height));
            let buf = RgbaImage::from_raw(
                image.width as u32,
                image.height as u32,
                image.bytes.into_owned(),
            )
            .ok_or("图片格式不正确")?;
            Some(DynamicImage::ImageRgba8(buf))
        } else if let Some(files) = files {
            let [file] = files.as_slice() else {
                return Err("请选择单张图片");
            };
            if !matches!(
                ImageFormat::from_path(file),
                Ok(ImageFormat::Png | ImageFormat::Jpeg | ImageFormat::WebP | ImageFormat::Bmp)
            ) {
                return Err("请选择 PNG、JPEG、BMP 或 WebP 图片");
            }
            if file.to_string_lossy().starts_with(r"\\") {
                return Err("仅支持本地图片");
            }
            let mut reader = image::ImageReader::open(file).map_err(|_| "无法打开图片")?;
            let mut limits = image::Limits::default();
            limits.max_alloc = Some(128 * 1024 * 1024);
            reader.limits(limits);
            data["content"] = json!(file.file_name().unwrap_or_default().to_string_lossy());
            Some(reader.decode().map_err(|_| "图片过大或无法解码")?)
        } else {
            let text = plain
                .or_else(|| clipboard.get_text().ok())
                .ok_or("没有可保存的文本或图片")?;
            let text = if selected {
                super::selection::normalize(&text)
            } else {
                text
            };
            if text.trim().is_empty() {
                return Err("剪贴板文本为空");
            }
            data["content"] = json!(text);
            None
        };
        let png = if let Some(image) = pixels {
            let mut bytes = std::io::Cursor::new(Vec::new());
            image
                .write_to(&mut bytes, ImageFormat::Png)
                .map_err(|_| "图片编码失败")?;
            Some(bytes.into_inner())
        } else {
            None
        };
        Ok(Self {
            data,
            png,
            code: "",
            time: chrono::Local::now().format("%H:%M:%S").to_string(),
        })
    }

    pub fn is_text(&self) -> bool {
        self.png.is_none()
    }

    pub fn save(&self, c: &Settings) -> Result<Value> {
        let res = flash(&mut c.open()?, self.data.clone(), self.png.as_deref());
        if res.is_ok() {
            super::backup_worker::notify_local_write();
        }
        res
    }

    pub fn recover(&self) -> Result<()> {
        match &self.png {
            Some(png) => copy_image(png),
            None => super::copy(self.data["content"].as_str().ok_or("INVALID_INPUT")?),
        }
    }
}
