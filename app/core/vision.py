from __future__ import annotations

from enum import Enum
from functools import lru_cache
import logging
import time

import cv2
import numpy as np
from PIL import Image

from . import winctl
from .paths import resource_path

logger = logging.getLogger("sanguo.vision")

CANON_W = 488
CANON_H = 866

CHEST_POINT = (30.0, 352.0)
CLAIM_3X_POINT = (244.0, 619.0)
AD_CLOSE_POINT = (445.0, 28.0)
AD_ABORT_CONTINUE_POINT = (320.0, 477.0)
INTEL_CLAIM_POINT = (245.0, 583.0)

_MAIN_NAV_ROI = (slice(755, 866), slice(40, 145))
_MAIN_NAV_MIN_BRIGHTNESS = 70.0
_MAIN_NAV_MIN_CORR = 0.80
_BUTTON_3X_SEARCH = (slice(583, 659), slice(117, 373))
_BUTTON_ICON_SEARCH = (slice(575, 632), slice(150, 240))
_AD_DONE_SEARCH = (slice(4, 56), slice(4, 290))
_INTEL_BADGE_ROI = (slice(778, 812), slice(326, 360))
_INTEL_POPUP_SEARCH = (slice(148, 206), slice(180, 309))
_CHEST_BADGE_ROI = (slice(326, 348), slice(36, 62))
_ROLE_ICON_ROI = (slice(22, 52), slice(4, 32))


class Role(str, Enum):
    BIG = "大号"
    SMALL = "小号"
    UNKNOWN = "待确认"


class CaptureError(RuntimeError):
    pass


@lru_cache(maxsize=None)
def _template(name: str) -> np.ndarray:
    path = resource_path("assets", "templates", name)
    image = cv2.imread(str(path), cv2.IMREAD_GRAYSCALE)
    if image is None:
        raise FileNotFoundError(f"缺少模板文件：{path}")
    return image


def _corr(a: np.ndarray, b: np.ndarray) -> float:
    a_f = a.astype(np.float32)
    b_f = b.astype(np.float32)
    a_f -= a_f.mean()
    b_f -= b_f.mean()
    denom = float(np.sqrt((a_f * a_f).sum() * (b_f * b_f).sum()))
    if denom < 1e-6:
        return 0.0
    return float((a_f * b_f).sum() / denom)


def canonicalize(image: Image.Image, titlebar_px: int) -> np.ndarray:
    array = cv2.cvtColor(np.array(image.convert("RGB")), cv2.COLOR_RGB2BGR)
    content = array[titlebar_px:, :]
    if content.size == 0:
        raise CaptureError("窗口内容区为空")
    if content.shape[1] != CANON_W or content.shape[0] != CANON_H:
        content = cv2.resize(content, (CANON_W, CANON_H), interpolation=cv2.INTER_AREA)
    return content


def capture_canonical(hwnd: int) -> np.ndarray:
    image, ok = winctl.capture_client(hwnd)
    if not ok:
        raise CaptureError("PrintWindow 截图失败")
    return canonicalize(image, winctl.titlebar_height(hwnd))


def map_canonical_point(
    point: tuple[float, float], client_w: int, client_h: int, titlebar_px: int
) -> tuple[int, int]:
    content_height = max(1, client_h - titlebar_px)
    x = round(point[0] * client_w / CANON_W)
    y = titlebar_px + round(point[1] * content_height / CANON_H)
    return int(x), int(y)


def canonical_to_client(hwnd: int, point: tuple[float, float]) -> tuple[int, int]:
    width, height = winctl.get_client_size(hwnd)
    return map_canonical_point(point, width, height, winctl.titlebar_height(hwnd))


def classify_role(image: np.ndarray) -> Role:
    roi = image[_ROLE_ICON_ROI]
    b = roi[:, :, 0].astype(np.int32)
    g = roi[:, :, 1].astype(np.int32)
    r = roi[:, :, 2].astype(np.int32)
    purple_ratio = float(((b > 90) & (b > g + 30) & (r > g + 15)).mean())
    if purple_ratio > 0.04:
        return Role.BIG
    return Role.SMALL


def main_screen_score(image: np.ndarray) -> float:
    gray = cv2.cvtColor(image, cv2.COLOR_BGR2GRAY)
    return _corr(_template("bottom_nav.png"), gray[_MAIN_NAV_ROI])


def is_main_screen(image: np.ndarray) -> bool:
    if main_screen_score(image) <= _MAIN_NAV_MIN_CORR:
        return False
    brightness = float(image[_MAIN_NAV_ROI].mean())
    return brightness > _MAIN_NAV_MIN_BRIGHTNESS


def has_3x_button(image: np.ndarray) -> bool:
    search_roi = image[_BUTTON_3X_SEARCH].astype(np.int32)
    b = search_roi[:, :, 0]
    g = search_roi[:, :, 1]
    r = search_roi[:, :, 2]
    search_mask = ((g > 150) & (g - r > 50) & (g - b > 50)).astype(np.float32)
    template = (_template("button_3x.png") > 127).astype(np.float32)
    if search_mask.shape[0] < template.shape[0] or search_mask.shape[1] < template.shape[1]:
        return False
    result = cv2.matchTemplate(search_mask, template, cv2.TM_CCOEFF_NORMED)
    return float(result.max()) > 0.70


def _white_text_mask(image: np.ndarray) -> np.ndarray:
    low = image.min(axis=2)
    chroma = image.max(axis=2) - low
    return ((low > 180) & (chroma < 70)).astype(np.float32)


def ad_done_metrics(image: np.ndarray) -> tuple[float, float]:
    template_raw = _template("ad_done.png")
    template = cv2.GaussianBlur(template_raw.astype(np.float32) / 255.0, (0, 0), 1.0)
    white_mask = _white_text_mask(image)
    search = cv2.GaussianBlur(white_mask, (0, 0), 1.0)[_AD_DONE_SEARCH]
    result = cv2.matchTemplate(search, template, cv2.TM_CCOEFF_NORMED)
    _, max_val, _, max_loc = cv2.minMaxLoc(result)
    x = max_loc[0] + 4
    y = max_loc[1] + 4
    left_white = float(white_mask[y + 4 : y + 20, max(0, x - 22) : x].sum())
    return float(max_val), left_white


def ad_done_score(image: np.ndarray) -> float:
    return ad_done_metrics(image)[0]


_OCR_ENGINE = None
_OCR_CACHE_KEY = None
_OCR_CACHE_TIME = 0.0
_OCR_CACHE_TEXT = ""


def _ocr_engine():
    global _OCR_ENGINE
    if _OCR_ENGINE is None:
        from rapidocr_onnxruntime import RapidOCR
        _OCR_ENGINE = RapidOCR()
    return _OCR_ENGINE


def _ocr_text_is_done(text: str) -> bool:
    return ("已" in text or "己" in text) and ("获得奖" in text)


def _ocr_pill_text(image: np.ndarray) -> str:
    global _OCR_CACHE_KEY, _OCR_CACHE_TIME, _OCR_CACHE_TEXT
    crop = image[4:52, 40:270]
    key = hash(crop.tobytes())
    now = time.monotonic()
    if key == _OCR_CACHE_KEY and now - _OCR_CACHE_TIME < 2.0:
        return _OCR_CACHE_TEXT
    upscaled = cv2.resize(crop, None, fx=3, fy=3, interpolation=cv2.INTER_CUBIC)
    try:
        result, _ = _ocr_engine()(upscaled)
        text = "".join(item[1] for item in result).replace(" ", "") if result else ""
    except Exception as exc:
        logger.warning("OCR 识别失败：%s", exc)
        text = ""
    _OCR_CACHE_KEY = key
    _OCR_CACHE_TIME = now
    _OCR_CACHE_TEXT = text
    return text


def is_ad_done(image: np.ndarray) -> bool:
    if is_main_screen(image):
        return False
    return _ocr_text_is_done(_ocr_pill_text(image))


def find_close_button(image: np.ndarray) -> tuple[float, float] | None:
    crop = image[0:60, 350:488]
    upscaled = cv2.resize(crop, None, fx=3, fy=3, interpolation=cv2.INTER_CUBIC)
    try:
        result, _ = _ocr_engine()(upscaled)
    except Exception as exc:
        logger.warning("OCR 识别关闭按钮失败：%s", exc)
        return None
    if not result:
        return None
    for box, text, _conf in result:
        if "关" in text and "闭" in text:
            xs = [point[0] / 3 + 350 for point in box]
            ys = [point[1] / 3 for point in box]
            return ((min(xs) + max(xs)) / 2.0, (min(ys) + max(ys)) / 2.0)
    return None


def is_ad_abort_dialog(image: np.ndarray) -> bool:
    if is_main_screen(image):
        return False
    gray = cv2.cvtColor(image, cv2.COLOR_BGR2GRAY)
    template = _template("ad_abort_dialog.png")
    search = gray[340:530, 80:410]
    if search.shape[0] < template.shape[0] or search.shape[1] < template.shape[1]:
        return False
    result = cv2.matchTemplate(search, template, cv2.TM_CCOEFF_NORMED)
    return float(result.max()) > 0.70


def is_ad_playing(image: np.ndarray) -> bool:
    return not is_main_screen(image) and not has_3x_button(image)


def intel_badge_score(image: np.ndarray) -> int:
    roi = image[_INTEL_BADGE_ROI]
    hsv = cv2.cvtColor(roi, cv2.COLOR_BGR2HSV)
    hue = hsv[:, :, 0].astype(np.int32)
    saturation = hsv[:, :, 1].astype(np.int32)
    value = hsv[:, :, 2].astype(np.int32)
    b = roi[:, :, 0].astype(np.int32)
    g = roi[:, :, 1].astype(np.int32)
    r = roi[:, :, 2].astype(np.int32)
    mask = (
        (hue <= 7)
        & (saturation >= 150)
        & (value >= 35)
        & (r > 1.7 * g + 8)
        & (r > 1.7 * b + 8)
    )
    return int(mask.sum())


def has_intel_badge(image: np.ndarray) -> bool:
    score = intel_badge_score(image)
    return 60 < score < 450


def button_3x_variant(image: np.ndarray) -> str | None:
    search_roi = image[_BUTTON_ICON_SEARCH].astype(np.int32)
    b = search_roi[:, :, 0]
    g = search_roi[:, :, 1]
    r = search_roi[:, :, 2]
    search_mask = ((r > 130) & (g > 170) & (b < 120)).astype(np.float32)
    scores = {}
    for variant in ("video", "share"):
        template = (_template(f"button_3x_{variant}.png") > 127).astype(np.float32)
        if search_mask.shape[0] < template.shape[0] or search_mask.shape[1] < template.shape[1]:
            return None
        result = cv2.matchTemplate(search_mask, template, cv2.TM_CCOEFF_NORMED)
        scores[variant] = float(result.max())
    if max(scores.values()) < 0.70:
        return None
    return "video" if scores["video"] >= scores["share"] else "share"


def intel_popup_score(image: np.ndarray) -> float:
    gray = cv2.cvtColor(image, cv2.COLOR_BGR2GRAY)
    template = _template("intel_popup_title.png")
    search = gray[_INTEL_POPUP_SEARCH]
    if search.shape[0] < template.shape[0] or search.shape[1] < template.shape[1]:
        return 0.0
    result = cv2.matchTemplate(search, template, cv2.TM_CCOEFF_NORMED)
    return float(result.max())


def is_intel_reward_popup(image: np.ndarray) -> bool:
    if is_main_screen(image):
        return False
    return intel_popup_score(image) > 0.65


def has_chest(image: np.ndarray) -> bool:
    roi = image[_CHEST_BADGE_ROI].astype(np.int32)
    b = roi[:, :, 0]
    g = roi[:, :, 1]
    r = roi[:, :, 2]
    red = int(((r > 190) & (g < 80) & (b < 80)).sum())
    return red > 20
