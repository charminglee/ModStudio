use std::io::Cursor;

use image::codecs::gif::GifEncoder;
use image::{Delay, Rgba, RgbaImage};

use super::*;

#[test]
fn gif_preserves_frames_delays_and_bgra_colors() {
    let mut data = Vec::new();
    {
        let mut encoder = GifEncoder::new(&mut data);
        for (color, ms) in [([255, 0, 0, 255], 40), ([0, 0, 255, 255], 90)] {
            let pixels = RgbaImage::from_pixel(1, 1, Rgba(color));
            encoder
                .encode_frame(Frame::from_parts(pixels, 0, 0, Delay::from_numer_denom_ms(ms, 1)))
                .unwrap();
        }
    }
    let cached = decode_gif(Cursor::new(data)).unwrap();
    let image = cached.image;
    assert_eq!(image.frame_count(), 2);
    assert_eq!(image.delay(0).numer_denom_ms(), (40, 1));
    assert_eq!(image.delay(1).numer_denom_ms(), (90, 1));
    assert_eq!(image.as_bytes(0).unwrap(), [0, 0, 255, 255]);
    assert_eq!(image.as_bytes(1).unwrap(), [255, 0, 0, 255]);
}
