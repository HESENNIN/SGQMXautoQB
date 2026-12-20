// Copyright © 2026 鹤仙人
#[derive(Clone, Debug)]
pub struct Rgb {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

#[derive(Clone, Debug)]
pub struct Gray {
    pub width: usize,
    pub height: usize,
    pub data: Vec<u8>,
}

pub fn rgb_to_gray(r: u8, g: u8, b: u8) -> u8 {
    ((r as u32 * 299 + g as u32 * 587 + b as u32 * 114 + 500) / 1000) as u8
}

impl Rgb {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width * height * 3],
        }
    }

    pub fn from_rgb8(img: image::RgbImage) -> Self {
        let (width, height) = (img.width() as usize, img.height() as usize);
        Self {
            width,
            height,
            data: img.into_raw(),
        }
    }

    pub fn load_png(path: &std::path::Path) -> Result<Self, String> {
        let img = image::ImageReader::open(path)
            .map_err(|e| e.to_string())?
            .decode()
            .map_err(|e| e.to_string())?
            .to_rgb8();
        Ok(Self::from_rgb8(img))
    }

    pub fn from_image_bytes(bytes: &[u8]) -> Result<Self, String> {
        let img = image::load_from_memory(bytes)
            .map_err(|e| e.to_string())?
            .to_rgb8();
        Ok(Self::from_rgb8(img))
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> (u8, u8, u8) {
        let idx = (y * self.width + x) * 3;
        (self.data[idx], self.data[idx + 1], self.data[idx + 2])
    }

    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Rgb {
        let x0 = x0.min(self.width);
        let x1 = x1.min(self.width).max(x0);
        let y0 = y0.min(self.height);
        let y1 = y1.min(self.height).max(y0);
        let w = x1 - x0;
        let h = y1 - y0;
        let mut out = Rgb::new(w, h);
        for y in 0..h {
            let src = ((y0 + y) * self.width + x0) * 3;
            let dst = y * w * 3;
            out.data[dst..dst + w * 3].copy_from_slice(&self.data[src..src + w * 3]);
        }
        out
    }

    pub fn grayscale(&self) -> Gray {
        let mut data = vec![0u8; self.width * self.height];
        for (i, px) in self.data.chunks_exact(3).enumerate() {
            data[i] = rgb_to_gray(px[0], px[1], px[2]);
        }
        Gray {
            width: self.width,
            height: self.height,
            data,
        }
    }

    pub fn resize_area(&self, nw: usize, nh: usize) -> Rgb {
        if nw == 0 || nh == 0 || self.width == 0 || self.height == 0 {
            return Rgb::new(nw, nh);
        }
        if self.width == nw && self.height == nh {
            return self.clone();
        }
        if self.width < nw || self.height < nh {
            return self.resize_bilinear(nw, nh);
        }
        let sx = self.width as f64 / nw as f64;
        let sy = self.height as f64 / nh as f64;
        let mut out = Rgb::new(nw, nh);
        for dy in 0..nh {
            let fy0 = dy as f64 * sy;
            let fy1 = (dy + 1) as f64 * sy;
            let iy0 = fy0.floor() as usize;
            let iy1 = (fy1.ceil() as usize).min(self.height);
            for dx in 0..nw {
                let fx0 = dx as f64 * sx;
                let fx1 = (dx + 1) as f64 * sx;
                let ix0 = fx0.floor() as usize;
                let ix1 = (fx1.ceil() as usize).min(self.width);
                let mut acc = [0.0f64; 3];
                let mut wsum = 0.0f64;
                for sy_i in iy0..iy1 {
                    let wy = ((sy_i + 1) as f64).min(fy1) - (sy_i as f64).max(fy0);
                    if wy <= 0.0 {
                        continue;
                    }
                    for sx_i in ix0..ix1 {
                        let wx = ((sx_i + 1) as f64).min(fx1) - (sx_i as f64).max(fx0);
                        if wx <= 0.0 {
                            continue;
                        }
                        let w = wx * wy;
                        let idx = (sy_i * self.width + sx_i) * 3;
                        acc[0] += self.data[idx] as f64 * w;
                        acc[1] += self.data[idx + 1] as f64 * w;
                        acc[2] += self.data[idx + 2] as f64 * w;
                        wsum += w;
                    }
                }
                let idx = (dy * nw + dx) * 3;
                if wsum > 0.0 {
                    out.data[idx] = (acc[0] / wsum).round().clamp(0.0, 255.0) as u8;
                    out.data[idx + 1] = (acc[1] / wsum).round().clamp(0.0, 255.0) as u8;
                    out.data[idx + 2] = (acc[2] / wsum).round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    }

    pub fn resize_bilinear(&self, nw: usize, nh: usize) -> Rgb {
        if nw == 0 || nh == 0 || self.width == 0 || self.height == 0 {
            return Rgb::new(nw, nh);
        }
        if self.width == nw && self.height == nh {
            return self.clone();
        }
        let sx = self.width as f64 / nw as f64;
        let sy = self.height as f64 / nh as f64;
        let mut out = Rgb::new(nw, nh);
        let max_x = self.width as i64 - 1;
        let max_y = self.height as i64 - 1;
        for dy in 0..nh {
            let fy = (dy as f64 + 0.5) * sy - 0.5;
            let y0 = fy.floor() as i64;
            let wy = fy - y0 as f64;
            let y0c = y0.clamp(0, max_y) as usize;
            let y1c = (y0 + 1).clamp(0, max_y) as usize;
            for dx in 0..nw {
                let fx = (dx as f64 + 0.5) * sx - 0.5;
                let x0 = fx.floor() as i64;
                let wx = fx - x0 as f64;
                let x0c = x0.clamp(0, max_x) as usize;
                let x1c = (x0 + 1).clamp(0, max_x) as usize;
                let p00 = (y0c * self.width + x0c) * 3;
                let p01 = (y0c * self.width + x1c) * 3;
                let p10 = (y1c * self.width + x0c) * 3;
                let p11 = (y1c * self.width + x1c) * 3;
                let dst = (dy * nw + dx) * 3;
                for c in 0..3 {
                    let top = self.data[p00 + c] as f64 * (1.0 - wx) + self.data[p01 + c] as f64 * wx;
                    let bottom = self.data[p10 + c] as f64 * (1.0 - wx) + self.data[p11 + c] as f64 * wx;
                    let val = top * (1.0 - wy) + bottom * wy;
                    out.data[dst + c] = val.round().clamp(0.0, 255.0) as u8;
                }
            }
        }
        out
    }
}

impl Gray {
    pub fn new(width: usize, height: usize) -> Self {
        Self {
            width,
            height,
            data: vec![0; width * height],
        }
    }

    pub fn from_image_bytes(bytes: &[u8]) -> Result<Self, String> {
        let rgb = Rgb::from_image_bytes(bytes)?;
        Ok(rgb.grayscale())
    }

    pub fn from_png_bytes(bytes: &[u8]) -> Result<Self, String> {
        Self::from_image_bytes(bytes)
    }

    #[inline]
    pub fn get(&self, x: usize, y: usize) -> u8 {
        self.data[y * self.width + x]
    }

    pub fn to_rgb(&self) -> Rgb {
        let mut out = Rgb::new(self.width, self.height);
        for (i, &g) in self.data.iter().enumerate() {
            out.data[i * 3] = g;
            out.data[i * 3 + 1] = g;
            out.data[i * 3 + 2] = g;
        }
        out
    }

    pub fn crop(&self, x0: usize, y0: usize, x1: usize, y1: usize) -> Gray {
        let x0 = x0.min(self.width);
        let x1 = x1.min(self.width).max(x0);
        let y0 = y0.min(self.height);
        let y1 = y1.min(self.height).max(y0);
        let w = x1 - x0;
        let h = y1 - y0;
        let mut out = Gray::new(w, h);
        for y in 0..h {
            let src = (y0 + y) * self.width + x0;
            let dst = y * w;
            out.data[dst..dst + w].copy_from_slice(&self.data[src..src + w]);
        }
        out
    }
}
