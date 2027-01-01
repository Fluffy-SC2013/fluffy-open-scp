//! All image targets accept native file-manager drops. Decoding, ownership,
//! cropping and persistence stay in the existing file-picker handlers.
use super::*;
use std::path::PathBuf;

#[derive(Clone, Copy)]
pub(super) enum ImageSlot {
    Gallery(usize),
    Artwork,
    Png,
    PngJpeg,
    Image,
    Raster,
}

impl ImageSlot {
    fn validate(self, paths: &[PathBuf], l: Locale) -> Result<(), &'static str> {
        if paths.is_empty() {
            return Err(l.t("请从本机拖入图片文件。", "Drop an image file from your computer."));
        }
        match self {
            Self::Gallery(used) if paths.len() > 32usize.saturating_sub(used) => {
                return Err(l.t(
                    "图库最多可添加 32 张图片。",
                    "The gallery holds up to 32 images.",
                ));
            }
            Self::Gallery(_) => {}
            _ if paths.len() != 1 => {
                return Err(l.t("请一次拖入一张图片。", "Drop one image at a time."));
            }
            _ => {}
        }
        for path in paths {
            let ext = path
                .extension()
                .and_then(|s| s.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase();
            let jpeg = matches!(ext.as_str(), "png" | "jpg" | "jpeg");
            match self {
                Self::Png if ext != "png" => {
                    return Err(l.t("请拖入 PNG 图片。", "Drop a PNG image."));
                }
                Self::PngJpeg if !jpeg => {
                    return Err(l.t("请拖入 PNG 或 JPEG 图片。", "Drop a PNG or JPEG image."));
                }
                Self::Gallery(_) | Self::Artwork if !jpeg && ext != "webp" => {
                    return Err(l.t(
                        "请拖入 PNG、JPEG 或 WebP 图片。",
                        "Drop PNG, JPEG or WebP images.",
                    ));
                }
                Self::Raster if ext == "json" => {}
                Self::Image | Self::Raster
                    if image::ImageFormat::from_extension(&ext).is_none() =>
                {
                    return Err(l.t("请拖入支持的图片文件。", "Drop a supported image file."));
                }
                _ => {}
            }
        }
        Ok(())
    }
}

pub(super) trait ImageDrop: InteractiveElement {
    fn image_drop(
        self,
        slot: ImageSlot,
        cx: &Context<Studio>,
        apply: impl Fn(&mut Studio, Vec<PathBuf>, &mut Window, &mut Context<Studio>) + 'static,
    ) -> Self {
        let p = *cx.global::<Palette>();
        self.drag_over::<gpui::ExternalPaths>(move |style, _, _, _| {
            style
                .bg(rgb(p.hover))
                .border_1()
                .border_color(rgb(p.primary))
        })
        .on_drop(cx.listener(move |s, files: &gpui::ExternalPaths, w, cx| {
            cx.stop_propagation();
            let paths = files.paths();
            if s.shell.working || crate::ui::path_dialog::active(cx) {
                return;
            }
            match slot.validate(paths, s.language) {
                Ok(()) => apply(s, paths.to_vec(), w, cx),
                Err(reason) => {
                    s.failed = Some(reason.into());
                    cx.notify();
                }
            }
        }))
    }
}
impl<T: InteractiveElement> ImageDrop for T {}

#[cfg(test)]
mod tests {
    use super::*;

    #[::core::prelude::v1::test]
    fn gallery_accepts_batches_and_rejects_invalid_batches_before_import() {
        let files = ["图片.JPEG", "2.PNG", "3.webp"].map(PathBuf::from);
        assert!(
            ImageSlot::Gallery(29)
                .validate(&files, Locale(false))
                .is_ok()
        );
        assert!(
            ImageSlot::Gallery(30)
                .validate(&files, Locale(false))
                .is_err()
        );
        assert!(ImageSlot::Artwork.validate(&files, Locale(true)).is_err());
        assert!(
            ImageSlot::Artwork
                .validate(&files[2..], Locale(true))
                .is_ok()
        );
        let mixed = ["valid.png", "invalid.txt"].map(PathBuf::from);
        for (locale, prefix) in [(Locale(true), "Drop"), (Locale(false), "请拖入")] {
            let err = ImageSlot::Gallery(0).validate(&mixed, locale).unwrap_err();
            assert!(err.starts_with(prefix));
        }
    }

    #[::core::prelude::v1::test]
    fn individual_slots_follow_their_own_import_formats() {
        let accepts = |slot: ImageSlot, name: &str| {
            slot.validate(&[PathBuf::from(name)], Locale(true)).is_ok()
        };
        assert!(accepts(ImageSlot::Png, "地图.PNG"));
        assert!(!accepts(ImageSlot::Png, "地图.jpg"));
        assert!(accepts(ImageSlot::PngJpeg, "a.jpg"));
        assert!(!accepts(ImageSlot::PngJpeg, "a.webp"));
        assert!(accepts(ImageSlot::Raster, "lot.JSON"));
        assert!(!accepts(ImageSlot::Image, "lot.JSON"));
        assert!(accepts(ImageSlot::Image, "snapshot.png"));
    }
}
