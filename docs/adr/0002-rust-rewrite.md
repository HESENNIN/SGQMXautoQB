# Rust 重写与纯 Rust OCR

Python/PySide6 + PyInstaller 的单文件 exe 约 125 MB，主要体积来自 PySide6、onnxruntime、OpenCV 与 NumPy。为把分发包压到 30 MB 以内，主分支改写为 Rust：界面使用原生 Win32 控件，窗口控制直接调用 Win32 API，OCR 使用 `tract-onnx` 纯 Rust 推理并内嵌固定输入形状的 PP-OCRv4 识别模型（约 11 MB），不再附带 ONNX Runtime DLL。最终单文件 exe 约 22 MB，识别模板、图标与模型全部内嵌。

代价：
- 界面是经典 Win32 控件外观，不再有 PySide6 的现代样式。
- OCR 只对广告完成状态栏的固定裁剪区域做识别模型推理（不做通用文字检测），并保留 2 秒同帧缓存。该裁剪对全部既有实测 fixture 与缩放画面有效；若未来广告状态栏版式发生大改，需要更新裁剪坐标或换回带检测模型的方案。
- 关闭广告使用固定的规范化坐标 `(460, 24)`（已确认位于全部既有广告关闭胶囊内），不再运行时 OCR 定位关闭按钮；若未来广告右上角布局改变，需要调整该坐标。

旧 Python 实现完整保留在 `legacy-python` 分支与旧 Release 中，可随时对照或回退。
