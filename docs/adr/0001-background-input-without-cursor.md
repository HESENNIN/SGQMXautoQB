# 后台消息输入代替真实光标操作

程序必须能在用户继续使用鼠标和键盘时后台运行。因此对《三国全明星》微信小程序窗口的截图使用 `PrintWindow(PW_RENDERFULLCONTENT)`，点击使用定向到该窗口的 `PostMessage(WM_MOUSEMOVE/WM_LBUTTONDOWN/WM_LBUTTONUP)`，而非会移动真实光标、抢占焦点的 `SendInput` / `SetCursorPos`。已实测该小程序窗口接受后台消息点击（光标与前台窗口保持不变）。代价是若未来微信更换窗口内核导致后台消息失效，不能退回会抢鼠标的输入方式，只能停下来重新选择方案。
