from __future__ import annotations

import unittest
from pathlib import Path

import cv2
import numpy as np

from app.core import vision
from app.core.vision import Role

FIXTURES = Path(__file__).resolve().parent / "fixtures"


def load(name: str) -> np.ndarray:
    image = cv2.imread(str(FIXTURES / name))
    if image is None:
        raise FileNotFoundError(name)
    return image


class DetectorTests(unittest.TestCase):
    @classmethod
    def setUpClass(cls) -> None:
        cls.main_small = load("main_small.png")
        cls.main_big = load("main_big.png")
        cls.main_victory = load("main_small_victory.png")
        cls.chest_page = load("chest_page_small.png")
        cls.chest_page2 = load("chest_page_small2.png")
        cls.ad_countdown = load("ad_countdown_small.png")
        cls.ad_done_a = load("ad_done_a.png")
        cls.ad_done_b = load("ad_done_b.png")
        cls.ad_done_clock = load("ad_done_c_clock.png")
        cls.ad_done_orange = load("ad_done_orange.png")
        cls.ad_countdown_bright = load("ad_countdown_bright.png")
        cls.intel_false_transition = load("intel_false_transition.png")
        cls.ad_colorful_green = load("ad_colorful_green.png")
        cls.intel_popup = load("intel_reward_popup.png")
        cls.main_small_intel_real = load("main_small_intel_real.png")
        cls.chest_page_video = load("chest_page_video.png")
        cls.chest_page_share = load("chest_page_share.png")
        cls.ad_done_scaled = load("ad_done_scaled.png")
        cls.ad_abort_dialog = load("ad_abort_dialog.png")
        cls.ad_bright_white = load("ad_bright_white.png")
        cls.ad_snow_bright = load("ad_snow_bright.png")
        cls.ad_done_snowy = load("ad_done_snowy.png")
        cls.ad_done_grassy = load("ad_done_grassy.png")
        cls.ad_countdown_snow = load("ad_countdown_snow.png")
        cls.ad_done_small_font = load("ad_done_small_font.png")
        cls.ad_done_small_topbar = load("ad_done_small_topbar.png")
        cls.main_small_tan = load("main_small_tan.png")
        cls.main_big_live = load("main_big_live.png")

    def test_role_detection(self) -> None:
        self.assertEqual(vision.classify_role(self.main_big), Role.BIG)
        self.assertEqual(vision.classify_role(self.main_big_live), Role.BIG)
        self.assertEqual(vision.classify_role(self.main_small), Role.SMALL)
        self.assertEqual(vision.classify_role(self.main_small_tan), Role.SMALL)

    def test_main_screen(self) -> None:
        self.assertTrue(vision.is_main_screen(self.main_small))
        self.assertTrue(vision.is_main_screen(self.main_big))
        self.assertTrue(vision.is_main_screen(self.main_victory))
        self.assertFalse(vision.is_main_screen(self.chest_page))
        self.assertFalse(vision.is_main_screen(self.ad_countdown))
        self.assertFalse(vision.is_main_screen(self.ad_done_a))

    def test_threefold_button(self) -> None:
        self.assertTrue(vision.has_3x_button(self.chest_page))
        self.assertTrue(vision.has_3x_button(self.chest_page2))
        self.assertTrue(vision.has_3x_button(self.chest_page_video))
        self.assertTrue(vision.has_3x_button(self.chest_page_share))
        self.assertFalse(vision.has_3x_button(self.main_small))
        self.assertFalse(vision.has_3x_button(self.ad_countdown))
        self.assertFalse(vision.has_3x_button(self.ad_done_a))
        self.assertFalse(vision.has_3x_button(self.ad_colorful_green))

    def test_threefold_variant(self) -> None:
        self.assertEqual(vision.button_3x_variant(self.chest_page), "video")
        self.assertEqual(vision.button_3x_variant(self.chest_page2), "video")
        self.assertEqual(vision.button_3x_variant(self.chest_page_video), "video")
        self.assertEqual(vision.button_3x_variant(self.chest_page_share), "share")
        self.assertIsNone(vision.button_3x_variant(self.main_small))
        self.assertIsNone(vision.button_3x_variant(self.ad_done_a))

    def test_ad_done(self) -> None:
        self.assertTrue(vision.is_ad_done(self.ad_done_a))
        self.assertTrue(vision.is_ad_done(self.ad_done_b))
        self.assertTrue(vision.is_ad_done(self.ad_done_clock))
        self.assertTrue(vision.is_ad_done(self.ad_done_orange))
        self.assertTrue(vision.is_ad_done(self.ad_done_scaled))
        self.assertTrue(vision.is_ad_done(self.ad_done_snowy))
        self.assertTrue(vision.is_ad_done(self.ad_done_grassy))
        self.assertTrue(vision.is_ad_done(self.ad_done_small_font))
        self.assertFalse(vision.is_ad_done(self.ad_countdown_snow))
        self.assertFalse(vision.is_ad_done(self.ad_snow_bright))
        self.assertFalse(vision.is_ad_done(self.ad_bright_white))
        self.assertFalse(vision.is_ad_done(self.ad_countdown))
        self.assertFalse(vision.is_ad_done(self.ad_countdown_bright))
        self.assertFalse(vision.is_ad_done(self.main_small))
        self.assertFalse(vision.is_ad_done(self.main_big))
        self.assertFalse(vision.is_ad_done(self.chest_page))

    def test_ad_playing(self) -> None:
        self.assertTrue(vision.is_ad_playing(self.ad_countdown))
        self.assertTrue(vision.is_ad_playing(self.ad_done_a))
        self.assertFalse(vision.is_ad_playing(self.main_small))
        self.assertFalse(vision.is_ad_playing(self.chest_page))

    def test_intel_badge(self) -> None:
        self.assertTrue(vision.has_intel_badge(self.main_big))
        self.assertFalse(vision.has_intel_badge(self.main_small))
        self.assertFalse(vision.has_intel_badge(self.chest_page))
        self.assertFalse(vision.has_intel_badge(self.ad_done_a))
        self.assertFalse(vision.has_intel_badge(self.intel_false_transition))
        dimmed_big = (self.main_big * 0.2).astype(np.uint8)
        self.assertTrue(vision.has_intel_badge(dimmed_big))
        synthetic_small = self.main_small.copy()
        synthetic_small[784:806, 332:358] = self.main_big[784:806, 332:358]
        self.assertTrue(vision.has_intel_badge(synthetic_small))
        self.assertTrue(vision.is_main_screen(synthetic_small))
        self.assertTrue(vision.has_intel_badge(self.main_small_intel_real))
        self.assertEqual(vision.classify_role(self.main_small_intel_real), Role.SMALL)
        red_ad = self.main_small.copy()
        red_ad[778:812, 326:360] = (0, 0, 255)
        self.assertFalse(vision.has_intel_badge(red_ad))

    def test_close_button_locator(self) -> None:
        for image in (self.ad_done_a, self.ad_done_small_font, self.ad_done_small_topbar):
            point = vision.find_close_button(image)
            self.assertIsNotNone(point)
            self.assertGreater(point[0], 430)
            self.assertLess(point[1], 50)

    def test_ad_abort_dialog(self) -> None:
        self.assertTrue(vision.is_ad_abort_dialog(self.ad_abort_dialog))
        self.assertFalse(vision.is_ad_done(self.ad_abort_dialog))
        for negative in (
            self.main_small,
            self.main_big,
            self.chest_page,
            self.ad_done_a,
            self.ad_done_scaled,
            self.ad_countdown,
            self.ad_countdown_bright,
            self.ad_bright_white,
            self.ad_snow_bright,
            self.intel_popup,
        ):
            self.assertFalse(vision.is_ad_abort_dialog(negative))

    def test_intel_reward_popup(self) -> None:
        self.assertTrue(vision.is_intel_reward_popup(self.intel_popup))
        self.assertFalse(vision.is_main_screen(self.intel_popup))
        self.assertFalse(vision.has_3x_button(self.intel_popup))
        self.assertFalse(vision.is_ad_done(self.intel_popup))
        for negative in (
            self.main_small,
            self.main_big,
            self.main_small_intel_real,
            self.chest_page,
            self.ad_done_a,
            self.ad_countdown,
            self.ad_colorful_green,
            self.intel_false_transition,
        ):
            self.assertFalse(vision.is_intel_reward_popup(negative))

    def test_chest_available(self) -> None:
        self.assertTrue(vision.has_chest(self.main_small))
        self.assertTrue(vision.has_chest(self.main_big))
        self.assertFalse(vision.has_chest(self.ad_done_a))

    def test_point_mapping(self) -> None:
        self.assertEqual(
            vision.map_canonical_point(vision.CHEST_POINT, 488, 910, 44),
            (30, 396),
        )
        self.assertEqual(
            vision.map_canonical_point(vision.CLAIM_3X_POINT, 488, 910, 44),
            (244, 663),
        )
        self.assertEqual(
            vision.map_canonical_point(vision.AD_CLOSE_POINT, 488, 910, 44),
            (445, 72),
        )
        self.assertEqual(
            vision.map_canonical_point(vision.CHEST_POINT, 469, 878, 44),
            (29, 383),
        )
        self.assertEqual(
            vision.map_canonical_point(vision.AD_ABORT_CONTINUE_POINT, 488, 910, 44),
            (320, 521),
        )

    def test_scaled_window_canonicalization(self) -> None:
        from PIL import Image

        for name in (
            "main_small.png",
            "chest_page_small.png",
            "chest_page_share.png",
            "ad_done_c_clock.png",
            "intel_reward_popup.png",
            "main_small_intel_real.png",
        ):
            content = load(name)
            scaled = cv2.resize(content, (610, 1082), interpolation=cv2.INTER_CUBIC)
            canvas = np.zeros((44 + 1082, 610, 3), dtype=np.uint8)
            canvas[:44] = 255
            canvas[44:] = scaled
            canonical = vision.canonicalize(Image.fromarray(cv2.cvtColor(canvas, cv2.COLOR_BGR2RGB)), 44)
            self.assertEqual(canonical.shape[:2], (866, 488))
            if name == "main_small.png":
                self.assertTrue(vision.is_main_screen(canonical))
                self.assertEqual(vision.classify_role(canonical), Role.SMALL)
            elif name == "chest_page_small.png":
                self.assertTrue(vision.has_3x_button(canonical))
                self.assertEqual(vision.button_3x_variant(canonical), "video")
            elif name == "chest_page_share.png":
                self.assertTrue(vision.has_3x_button(canonical))
                self.assertEqual(vision.button_3x_variant(canonical), "share")
            elif name == "intel_reward_popup.png":
                self.assertTrue(vision.is_intel_reward_popup(canonical))
            elif name == "main_small_intel_real.png":
                self.assertTrue(vision.is_main_screen(canonical))
                self.assertTrue(vision.has_intel_badge(canonical))
            else:
                self.assertTrue(vision.is_ad_done(canonical))


if __name__ == "__main__":
    unittest.main()
