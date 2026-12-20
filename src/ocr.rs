// Copyright © 2026 鹤仙人
use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};
use std::io::Cursor;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

use tract_onnx::prelude::*;

use crate::image::Rgb;

const MODEL_BYTES: &[u8] = include_bytes!("../assets/models/ppocr_rec.onnx");
const KEYS_BYTES: &[u8] = include_bytes!("../assets/models/ocr_keys.txt");

static MODEL: OnceLock<Result<TypedRunnableModel<TypedModel>, String>> = OnceLock::new();
static KEYS: OnceLock<Vec<char>> = OnceLock::new();
static CACHE: Mutex<Option<(u64, Instant, String)>> = Mutex::new(None);

fn engine() -> Result<&'static TypedRunnableModel<TypedModel>, String> {
    let loaded = MODEL.get_or_init(|| {
        let mut cursor = Cursor::new(MODEL_BYTES);
        let model = tract_onnx::onnx()
            .model_for_read(&mut cursor)
            .map_err(|e| format!("OCR 模型解析失败：{e}"))?
            .into_optimized()
            .map_err(|e| format!("OCR 模型优化失败：{e}"))?
            .into_runnable()
            .map_err(|e| format!("OCR 模型初始化失败：{e}"))?;
        Ok(model)
    });
    loaded.as_ref().map_err(|e| e.clone())
}

fn keys() -> &'static Vec<char> {
    KEYS.get_or_init(|| {
        let text = String::from_utf8_lossy(KEYS_BYTES);
        text.chars().filter(|c| *c != '\n' && *c != '\r').collect()
    })
}

fn crop_pill(image: &Rgb) -> Rgb {
    image.crop(10, 6, 180, 36)
}

fn preprocess(crop: &Rgb) -> Vec<f32> {
    let target_h = 48usize;
    let target_w = ((target_h * crop.width + crop.height - 1) / crop.height).min(320);
    let resized = crop.resize_bilinear(target_w, target_h);
    let mut input = vec![0f32; 3 * 48 * 320];
    for y in 0..target_h {
        for x in 0..target_w {
            let (r, g, b) = resized.get(x, y);
            let base = y * 320 + x;
            input[base] = r as f32 / 127.5 - 1.0;
            input[48 * 320 + base] = g as f32 / 127.5 - 1.0;
            input[2 * 48 * 320 + base] = b as f32 / 127.5 - 1.0;
        }
    }
    input
}

pub fn recognize_line(crop: &Rgb) -> Result<String, String> {
    let input = preprocess(crop);
    let tensor = tract_ndarray::Array4::from_shape_vec((1, 3, 48, 320), input)
        .map_err(|e| format!("OCR 输入构造失败：{e}"))?;
    let model = engine()?;
    let result = model
        .run(tvec!(tensor.into_tensor().into()))
        .map_err(|e| format!("OCR 推理失败：{e}"))?;
    let out = result[0]
        .to_array_view::<f32>()
        .map_err(|e| format!("OCR 输出读取失败：{e}"))?;
    if out.ndim() != 3 || out.shape()[0] != 1 {
        return Err("OCR 输出形状异常".into());
    }
    let seq = out.shape()[1];
    let classes = out.shape()[2];
    let chars = keys();
    let mut text = String::new();
    let mut prev: i32 = -1;
    for t in 0..seq {
        let mut best = 0usize;
        let mut best_v = f32::NEG_INFINITY;
        for c in 0..classes {
            let v = out[[0, t, c]];
            if v > best_v {
                best_v = v;
                best = c;
            }
        }
        let best_i = best as i32;
        if best != 0 && best_i != prev {
            if best == chars.len() + 1 {
                text.push(' ');
            } else if best >= 1 && best <= chars.len() {
                text.push(chars[best - 1]);
            }
        }
        prev = best_i;
    }
    Ok(text)
}

pub fn pill_text(image: &Rgb) -> String {
    let crop = crop_pill(image);
    let mut hasher = DefaultHasher::new();
    crop.data.hash(&mut hasher);
    let key = hasher.finish();
    if let Ok(guard) = CACHE.lock() {
        if let Some((k, t, text)) = guard.as_ref() {
            if *k == key && t.elapsed() < Duration::from_secs(2) {
                return text.clone();
            }
        }
    }
    let text = match recognize_line(&crop) {
        Ok(text) => text,
        Err(err) => {
            eprintln!("{err}");
            String::new()
        }
    };
    if let Ok(mut guard) = CACHE.lock() {
        *guard = Some((key, Instant::now(), text.clone()));
    }
    text
}

pub fn text_is_done(text: &str) -> bool {
    (text.contains('已') || text.contains('己')) && text.contains("获得奖")
}
