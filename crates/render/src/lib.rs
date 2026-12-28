use egui::{ColorImage, Context, TextureHandle, TextureOptions};
use std::collections::{HashMap, VecDeque};
use std::sync::Arc;
use uuid::Uuid;
use yuicut_media::RgbaFrame;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct FrameKey {
    pub asset_id: Uuid,
    /// Quantized timestamp bucket (e.g., 100ms steps) for high cache hit rate during scrubbing.
    pub bucket: i64,
    pub max_width: u32,
}

impl FrameKey {
    pub fn from_time_us(asset_id: Uuid, time_us: i64, max_width: u32) -> Self {
        Self {
            asset_id,
            bucket: (time_us.max(0) / 16_667), // ~60 fps scrub/step granularity
            max_width,
        }
    }
}

pub fn rgba_frame_to_color_image(frame: &RgbaFrame) -> ColorImage {
    ColorImage::from_rgba_unmultiplied(
        [frame.width as usize, frame.height as usize],
        &frame.data,
    )
}

/// Fast-path conversion for opaque video frames (alpha == 255), skipping per-pixel
/// unmultiplied-to-premultiplied alpha conversion.
pub fn rgba_frame_to_color_image_opaque(frame: &RgbaFrame) -> ColorImage {
    ColorImage::from_rgba_premultiplied(
        [frame.width as usize, frame.height as usize],
        &frame.data,
    )
}

/// Memory-bounded LRU frame cache to keep RAM low while making timeline scrubbing instant.
pub struct FrameCache {
    entries: HashMap<FrameKey, Arc<ColorImage>>,
    order: VecDeque<FrameKey>,
    current_bytes: usize,
    max_bytes: usize,
}

impl FrameCache {
    pub fn new(max_mb: usize) -> Self {
        Self {
            entries: HashMap::new(),
            order: VecDeque::new(),
            current_bytes: 0,
            max_bytes: max_mb.max(16) * 1024 * 1024,
        }
    }

    pub fn get(&mut self, key: &FrameKey) -> Option<Arc<ColorImage>> {
        if let Some(img) = self.entries.get(key) {
            let cloned = Arc::clone(img);
            if self.order.back() != Some(key) {
                if let Some(pos) = self.order.iter().position(|k| k == key) {
                    self.order.remove(pos);
                }
                self.order.push_back(*key);
            }
            return Some(cloned);
        }
        None
    }

    pub fn insert(&mut self, key: FrameKey, image: Arc<ColorImage>) {
        let bytes = image.pixels.len() * 4;
        if let Some(old) = self.entries.remove(&key) {
            self.current_bytes = self.current_bytes.saturating_sub(old.pixels.len() * 4);
            if let Some(pos) = self.order.iter().position(|k| k == &key) {
                self.order.remove(pos);
            }
        }

        while self.current_bytes + bytes > self.max_bytes {
            let Some(oldest) = self.order.pop_front() else {
                break;
            };
            if let Some(removed) = self.entries.remove(&oldest) {
                self.current_bytes = self.current_bytes.saturating_sub(removed.pixels.len() * 4);
            }
        }

        self.current_bytes += bytes;
        self.entries.insert(key, image);
        self.order.push_back(key);
    }

    pub fn current_mb(&self) -> f32 {
        self.current_bytes as f32 / (1024.0 * 1024.0)
    }

    pub fn remove_asset(&mut self, asset_id: Uuid) {
        self.entries.retain(|k, img| {
            if k.asset_id == asset_id {
                self.current_bytes = self.current_bytes.saturating_sub(img.pixels.len() * 4);
                false
            } else {
                true
            }
        });
        self.order.retain(|k| k.asset_id != asset_id);
    }

    pub fn clear(&mut self) {
        self.entries.clear();
        self.order.clear();
        self.current_bytes = 0;
    }
}

/// Manages a reusable GPU texture handle for a preview viewport layer.
pub struct PreviewTexture {
    handle: Option<TextureHandle>,
    texture_name: String,
    last_key: Option<FrameKey>,
    last_color: (i16, i16, i16),
    last_blur: (u8, u16),
    has_frame: bool,
}

impl Default for PreviewTexture {
    fn default() -> Self {
        Self {
            handle: None,
            texture_name: format!("yuicut_preview_{}", Uuid::new_v4()),
            last_key: None,
            last_color: (0, 1000, 1000),
            last_blur: (0, 0),
            has_frame: false,
        }
    }
}

impl PreviewTexture {
    pub fn update(&mut self, ctx: &Context, key: FrameKey, image: Arc<ColorImage>) {
        self.update_with_effects(ctx, key, (0, 1000, 1000), (0, 0), image);
    }

    pub fn is_up_to_date(
        &self,
        key: FrameKey,
        color_key: (i16, i16, i16),
        blur_key: (u8, u16),
    ) -> bool {
        self.last_key == Some(key)
            && self.last_color == color_key
            && self.last_blur == blur_key
            && self.handle.is_some()
            && self.has_frame
    }

    pub fn update_with_color(
        &mut self,
        ctx: &Context,
        key: FrameKey,
        color_key: (i16, i16, i16),
        image: Arc<ColorImage>,
    ) {
        self.update_with_effects(ctx, key, color_key, (0, 0), image);
    }

    pub fn update_with_effects(
        &mut self,
        ctx: &Context,
        key: FrameKey,
        color_key: (i16, i16, i16),
        blur_key: (u8, u16),
        image: impl Into<egui::ImageData>,
    ) {
        if self.is_up_to_date(key, color_key, blur_key) {
            return;
        }
        match &mut self.handle {
            Some(tex) => tex.set(image, TextureOptions::LINEAR),
            None => {
                self.handle = Some(ctx.load_texture(
                    &self.texture_name,
                    image,
                    TextureOptions::LINEAR,
                ));
            }
        }
        self.last_key = Some(key);
        self.last_color = color_key;
        self.last_blur = blur_key;
        self.has_frame = true;
    }

    pub fn update_streaming(&mut self, ctx: &Context, image: ColorImage) {
        match &mut self.handle {
            Some(tex) => tex.set(image, TextureOptions::LINEAR),
            None => {
                self.handle = Some(ctx.load_texture(
                    &self.texture_name,
                    image,
                    TextureOptions::LINEAR,
                ));
            }
        }
        self.last_key = None;
        self.last_color = (0, 1000, 1000);
        self.last_blur = (0, 0);
        self.has_frame = true;
    }

    pub fn current_key(&self) -> Option<FrameKey> {
        self.last_key
    }

    pub fn current_color_key(&self) -> (i16, i16, i16) {
        self.last_color
    }

    pub fn current_blur_key(&self) -> (u8, u16) {
        self.last_blur
    }

    pub fn clear(&mut self) {
        self.last_key = None;
        self.last_color = (0, 1000, 1000);
        self.last_blur = (0, 0);
        self.has_frame = false;
    }

    pub fn take_handle(&mut self) -> Option<TextureHandle> {
        self.last_key = None;
        self.last_color = (0, 1000, 1000);
        self.last_blur = (0, 0);
        self.has_frame = false;
        self.handle.take()
    }

    pub fn texture(&self) -> Option<&TextureHandle> {
        if self.has_frame {
            self.handle.as_ref()
        } else {
            None
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_frame_cache_remove_asset() {
        let mut cache = FrameCache::new(16);
        let a1 = Uuid::new_v4();
        let a2 = Uuid::new_v4();

        let img1 = Arc::new(ColorImage::new([10, 10], egui::Color32::RED));
        let img2 = Arc::new(ColorImage::new([10, 10], egui::Color32::BLUE));
        cache.insert(FrameKey::from_time_us(a1, 0, 0), Arc::clone(&img1));
        cache.insert(FrameKey::from_time_us(a1, 50_000, 0), img1);
        cache.insert(FrameKey::from_time_us(a2, 0, 0), img2);

        let per_img_bytes = 10 * 10 * 4;
        assert_eq!(cache.current_bytes, per_img_bytes * 3);

        cache.remove_asset(a1);
        assert_eq!(cache.current_bytes, per_img_bytes);
        assert!(cache.get(&FrameKey::from_time_us(a1, 0, 0)).is_none());
        assert!(cache.get(&FrameKey::from_time_us(a2, 0, 0)).is_some());
    }

    #[test]
    fn test_frame_cache_clear() {
        let mut cache = FrameCache::new(16);
        let a1 = Uuid::new_v4();
        let a2 = Uuid::new_v4();
        let k1 = FrameKey::from_time_us(a1, 0, 0);
        let k2 = FrameKey::from_time_us(a2, 50_000, 0);

        let img1 = Arc::new(ColorImage::new([10, 10], egui::Color32::RED));
        let img2 = Arc::new(ColorImage::new([10, 10], egui::Color32::BLUE));
        cache.insert(k1, img1);
        cache.insert(k2, img2);

        assert_eq!(cache.entries.len(), 2);
        assert_eq!(cache.order.len(), 2);
        assert_eq!(cache.current_bytes, 10 * 10 * 4 * 2);

        cache.clear();

        assert!(cache.get(&k1).is_none());
        assert!(cache.get(&k2).is_none());
        assert_eq!(cache.entries.len(), 0);
        assert_eq!(cache.order.len(), 0);
        assert_eq!(cache.current_bytes, 0);
    }
}
