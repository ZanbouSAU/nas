//! 下载内联预览的保守内容类型判断。
//!
//! 类型判断优先使用文件魔数而不是扩展名；可能执行脚本的 HTML、SVG、XML 等内容
//! 一律降级为纯文本，并配合全局 `nosniff` 响应头。

use std::path::Path;

pub fn safe_inline_content_type_from_bytes(bytes: &[u8], path: &Path) -> &'static str {
    if let Some(kind) = infer::get(bytes) {
        return match kind.mime_type() {
            "image/jpeg" => "image/jpeg",
            "image/png" => "image/png",
            "image/gif" => "image/gif",
            "image/webp" => "image/webp",
            "image/avif" => "image/avif",
            "image/bmp" => "image/bmp",
            "image/x-icon" | "image/vnd.microsoft.icon" => "image/x-icon",
            "application/pdf" => "application/pdf",
            "audio/mpeg" => "audio/mpeg",
            "audio/ogg" => "audio/ogg",
            "audio/flac" => "audio/flac",
            "audio/wav" | "audio/x-wav" => "audio/wav",
            "video/mp4" => "video/mp4",
            "video/webm" => "video/webm",
            "video/quicktime" => "video/quicktime",
            _ => "application/octet-stream",
        };
    }

    if looks_like_utf8_text(bytes) {
        let extension = path
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase();
        return match extension.as_str() {
            "json" => "application/json; charset=utf-8",
            "csv" => "text/csv; charset=utf-8",
            "xml" => "text/plain; charset=utf-8",
            // HTML/SVG/XML 等主动内容故意降级为纯文本，阻断存储型 XSS。
            _ => "text/plain; charset=utf-8",
        };
    }
    match path
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or_default()
        .to_ascii_lowercase()
        .as_str()
    {
        "aif" | "aiff" | "aifc" => "audio/aiff",
        "heic" | "heif" => "image/heic",
        "mov" => "video/quicktime",
        _ => "application/octet-stream",
    }
}

fn looks_like_utf8_text(bytes: &[u8]) -> bool {
    !bytes.contains(&0) && std::str::from_utf8(bytes).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn binary_data_is_not_text() {
        assert!(!looks_like_utf8_text(b"abc\0def"));
        assert!(!looks_like_utf8_text(&[0xff, 0xfe]));
        assert!(looks_like_utf8_text("安全文本".as_bytes()));
    }
}
