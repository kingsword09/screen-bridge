//! Bounded raw framebuffer preparation and geometry for the candidate connector window.
//! Bytes are full-range sRGB RGBA8. GDI receives top-down opaque BGRA without YUV conversion.

pub(super) const MAX_FRAME_BYTES: usize = 64 * 1024 * 1024;

pub(super) struct DibFrame {
    pub width: u32,
    pub height: u32,
    pub bgra: Vec<u8>,
}

impl DibFrame {
    pub fn from_rgba(
        width: u32,
        height: u32,
        stride: u32,
        bytes: &[u8],
    ) -> Result<Self, &'static str> {
        let row = (width as usize)
            .checked_mul(4)
            .ok_or("远程画面行大小溢出。")?;
        let source_size = (stride as usize)
            .checked_mul(height as usize)
            .ok_or("远程画面大小溢出。")?;
        let packed_size = row
            .checked_mul(height as usize)
            .ok_or("远程画面大小溢出。")?;
        if width == 0
            || height == 0
            || width > i32::MAX as u32
            || height > i32::MAX as u32
            || (stride as usize) < row
            || source_size != bytes.len()
            || source_size > MAX_FRAME_BYTES
            || packed_size > MAX_FRAME_BYTES
        {
            return Err("远程画面尺寸、行跨度或数据长度无效。");
        }
        let mut bgra = Vec::new();
        bgra.try_reserve_exact(packed_size)
            .map_err(|_| "无法分配远程画面缓冲。")?;
        for source_row in bytes.chunks_exact(stride as usize) {
            for pixel in source_row[..row].chunks_exact(4) {
                bgra.extend_from_slice(&[pixel[2], pixel[1], pixel[0], 255]);
            }
        }
        Ok(Self {
            width,
            height,
            bgra,
        })
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct FitRect {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
}

pub(super) fn fit(client: (i32, i32), video: (u32, u32)) -> Option<FitRect> {
    let (cw, ch) = client;
    let (vw, vh) = video;
    if cw <= 0 || ch <= 0 || vw == 0 || vh == 0 {
        return None;
    }
    let (cw, ch, vw, vh) = (cw as u64, ch as u64, vw as u64, vh as u64);
    let (width, height) = if cw * vh > ch * vw {
        ((ch * vw / vh).max(1), ch)
    } else {
        (cw, (cw * vh / vw).max(1))
    };
    Some(FitRect {
        x: ((cw - width) / 2) as i32,
        y: ((ch - height) / 2) as i32,
        width: width as i32,
        height: height as i32,
    })
}

pub(super) fn source_pixel(
    rect: FitRect,
    video: (u32, u32),
    point: (i32, i32),
    clamp: bool,
) -> Option<(u32, u32)> {
    if rect.width <= 0 || rect.height <= 0 || video.0 == 0 || video.1 == 0 {
        return None;
    }
    let (x, y) = (
        point.0 as i64 - rect.x as i64,
        point.1 as i64 - rect.y as i64,
    );
    if !clamp && (x < 0 || y < 0 || x >= rect.width as i64 || y >= rect.height as i64) {
        return None;
    }
    let x = x.clamp(0, rect.width as i64 - 1) as u64;
    let y = y.clamp(0, rect.height as i64 - 1) as u64;
    Some((
        (x * (video.0 as u64 - 1) / (rect.width as u64 - 1).max(1)) as u32,
        (y * (video.1 as u64 - 1) / (rect.height as u64 - 1).max(1)) as u32,
    ))
}

/// Win32 key-message scan field (bits 16–23), with the extended E0 bit. Pause has no normal
/// key-up on Windows; the window emits its E1 make/break pair together on key-down.
pub(super) fn set1_code(vk: u16, message_bits: usize, fallback: u32) -> Option<u32> {
    if vk == 0x13 {
        return Some(0xe145);
    } // VK_PAUSE
    if vk == 0x2c {
        return Some(0xe037);
    } // VK_SNAPSHOT
    let scan = ((message_bits >> 16) & 0xff) as u32;
    let code = if scan == 0 {
        fallback
    } else {
        scan | if message_bits & (1 << 24) != 0 {
            0xe000
        } else {
            0
        }
    };
    (matches!(code & 0xff00, 0 | 0xe000 | 0xe100)
        && code <= 0xffff
        && (1..=0x7f).contains(&(code & 0xff)))
    .then_some(code)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rgba_channel_order_padding_and_top_down_rows() {
        let frame = DibFrame::from_rgba(
            1,
            2,
            8,
            &[255, 0, 0, 9, 1, 2, 3, 4, 0, 0, 255, 0, 4, 3, 2, 1],
        )
        .unwrap();
        assert_eq!(frame.bgra, [0, 0, 255, 255, 255, 0, 0, 255]);
    }

    #[test]
    fn rejects_invalid_or_unbounded_frames_before_allocating() {
        for (w, h, stride, bytes) in [
            (0, 1, 4, &[0; 4][..]),
            (1, 0, 4, &[][..]),
            (2, 1, 4, &[0; 4][..]),
            (1, 1, 4, &[0; 5][..]),
            (u32::MAX, u32::MAX, u32::MAX, &[][..]),
            (4096, 4097, 16384, &[][..]),
        ] {
            assert!(DibFrame::from_rgba(w, h, stride, bytes).is_err());
        }
    }

    #[test]
    fn aspect_fit_maps_client_pixels_and_excludes_letterbox() {
        let rect = fit((1000, 1000), (1920, 1080)).unwrap();
        assert_eq!(
            rect,
            FitRect {
                x: 0,
                y: 219,
                width: 1000,
                height: 562
            }
        );
        assert_eq!(
            source_pixel(rect, (1920, 1080), (500, 500), false),
            Some((960, 540))
        );
        assert_eq!(source_pixel(rect, (1920, 1080), (500, 10), false), None);
        assert_eq!(
            source_pixel(rect, (1920, 1080), (-2, -2), true),
            Some((0, 0))
        );
        assert_eq!(
            source_pixel(rect, (1920, 1080), (2000, 2000), true),
            Some((1919, 1079))
        );
        assert_eq!(
            source_pixel(rect, (1920, 1080), (999, 780), false),
            Some((1919, 1079))
        );
        let pixel = fit((1, 1), (1920, 1080)).unwrap();
        assert_eq!(
            source_pixel(pixel, (1920, 1080), (0, 0), false),
            Some((0, 0))
        );
        assert!(fit((0, 10), (100, 100)).is_none());
    }

    #[test]
    fn key_message_keeps_set1_prefix_and_special_keys() {
        assert_eq!(set1_code(0x41, 0x001e0000, 0), Some(0x1e));
        assert_eq!(set1_code(0xa3, 0x011d0000, 0), Some(0xe01d));
        assert_eq!(set1_code(0x13, 0x00450000, 0), Some(0xe145));
        assert_eq!(set1_code(0x2c, 0, 0), Some(0xe037));
        assert_eq!(set1_code(0xa3, 0, 0xe01d), Some(0xe01d));
        assert_eq!(set1_code(0, 0, 0), None);
        assert_eq!(set1_code(0, 0, 0x1001e), None);
    }
}
