# macOS 蓝牙桌面无线通道（BLE Desktop Link）

Wi-Fi 6 设备的蓝牙快捷键盘和蓝牙数据连接共用系统配对。R320 支持免码首次连接。打开任一用途后，在一分钟内连接 HachimiDock；系统如提示配对，点击连接即可。关闭开关会保留配对记录，已配对电脑可在重启后回连。

- 在「键盘配置 → 蓝牙快捷键」开启键盘。电脑订阅键盘输入后，设备按键和摇杆发送所配置的快捷键；断开时恢复设备操作。
- 在 macOS 客户端「其它设置」的 Wi-Fi 模块下方开启「蓝牙数据连接」。首次设置可通过 USB 或已授权 Wi-Fi 选择设备。数据连接和蓝牙快捷键各有独立开关。
- 客户端同步优先使用 USB，其次是已配对且在线的 Wi-Fi，最后使用蓝牙数据连接。设备自身的 Wi-Fi 联网独立运行。

## 通道能力范围

### 支持通过蓝牙（BLE）运行
- **Agent 状态与会话同步**：支持 Codex、Claude、Antigravity（AGY）、OpenClaw 等已配置 Agent 的跟随切换、状态与气泡文案转发。
- **主机时间与定时组件**：连接成功即下发并每 2 秒维持 `system/heartbeat`，附带本机 `clock`（时间戳/时区/毫秒）与 `wasmUv`，保证盼头列车等时间类组件正常校准。
- **抗锯齿气泡字库与文本渲染**：支持 `resources/bubble-font`（`bubble32-v1.fpk`，首次写入 `/spiffs/` 后常驻）与 `ui/text-pixels` 传输，保持清晰字形。
- **设备管理与扩展**：主音量查询/设置（`audio/volume`）、蓝牙键盘快捷键配置（`keyboard/config`）、按键映射配置（`input/config`）、测试消息回执（`ui/test-message`）、组件列表/激活/安装/卸载、以及小体积形象分块同步（需固件声明 `bleAppearanceChunks`）。
- **防后台断连**：macOS 启动时声明 `NSActivityUserInitiatedAllowingIdleSystemSleep` 防止 App Nap 挂起蓝牙回调，并将 `CBCentralManager` 运行在独立串行 GCD 队列；窗口切回前台时即时刷新状态。

### 明确限制为 USB / Wi-Fi 专用
- **语音输入（PTT）与实时语音对话**：受 BLE 带宽与实时性限制，板端在纯蓝牙模式按下语音键将提示「语音需要 USB 连接」，桌面端同步拦截 `audio_bridge` / 语音流。
- **固件 OTA 升级（`firmware/*`）**：使用 USB，或在固件支持时使用已授权的 Wi-Fi。**Wi-Fi 信任授权（`lan/trust`）**需要物理 USB。
- **音乐流媒体播放（`media/*`）**：仅限 USB 或 Wi-Fi。
