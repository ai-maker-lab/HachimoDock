# 固件构建与烧录 / Firmware build and flashing

各固件版本以 [platformio.ini](platformio.ini) 中对应目标的 `custom_p4_project_version` 为准。核对已发布镜像时同时检查构建身份和 SHA-256。设备功能、输入、分区和出厂组件见 [固件说明](README.md)，字段契约见 [protocol.md](protocol.md)。

## 选择构建目标

| 环境 | 芯片修订范围 | 日常串口 |
| --- | --- | --- |
| `esp32_p4_evboard` | 0.1–1.99 | 4 Mbaud |
| `esp32_p4_evboard_v3` | 3.0–3.99 | 4 Mbaud |
| `esp32_p4_evboard_windows` | v1 兼容命令别名 | 与默认 v1 环境相同 |
| `esp32_p4_wifi6_system_settings_v1` | Wi‑Fi 6，P4 0.1–1.99 | 4 Mbaud |
| `esp32_p4_wifi6_system_settings_v3` | Wi‑Fi 6，P4 3.0–3.99 | 4 Mbaud |

固件按芯片区分，不按电脑系统区分。macOS 与 Windows 对同一芯片使用相同应用镜像。编译器、平台和 SDK 以 [platformio.ini](platformio.ini) 及锁文件为准；不要混用不同环境的 sdkconfig、芯片门槛或分区表。v1 保持 360 MHz，v3 使用 400 MHz。

微雪 ESP32-P4-WIFI6-M 的 M 表示焊接排针，不能据此判断芯片版本。**v1 与 v3 的镜像不可互刷，具体版本可以咨询客服进行确认。** 也不要通过修改最低芯片版本或强制烧录绕过检查。每次切换环境均使用对应的 `sdkconfig.<环境名>`，不要复制另一个环境的 sdkconfig。

Wi‑Fi 6 的发布目标覆盖普通版 C6 与 DB 版 C5 的 P4 主控构建。维护者构建和验收前请核对 [Wi‑Fi 6 芯片、无线兼容与 v1.3 启动回归](docs/wifi6-compatibility.md)。实验标志的能力以编译条件、资源配额和实机验证为准。

## 获取与构建

只想使用设备，无需编译：下载与芯片匹配的 [完整烧录包](https://github.com/YizhengWw/HachimoDock/releases/latest)。包内工具要求 Python **3.10+**，使用 **esptool 5.4.0**，检查芯片后才擦除。不要用 `--force` 绕过检查。

可选 Mirui 构建需 Python 3.12+、Rust 1.97.0 和 RISC-V 目标，参见 [Mirui 构建说明](native/sprite-stack/README.md)。

自行构建需要 Git、Python 3.10+、PlatformIO Core **6.1.19**、pytest 和 Pillow。Core 6.1.18 不支持当前 v3 平台。素材保存在普通 Git 中，不需要 Git LFS。建议使用独立 Python 环境：

```sh
python -m pip install platformio==6.1.19 pytest Pillow
# 仓库根目录
python firmware/tools/build_builtin_bundle.py --check
# 完整主机检查还需真实 v1/v3 SDK 编译上下文，见下文。
python -m pytest firmware/tests
cd firmware
python -m platformio run -e esp32_p4_evboard
python -m platformio run -e esp32_p4_evboard_v3
```

首次构建会下载锁定平台、ESP-IDF 与工具链。Windows 建议纯 ASCII 的短工作路径，并使用 PowerShell；`tools/p4.ps1` 的默认目标为 v1，`setup` 和 `doctor` 可检查工具环境。测试依赖缺失应按实际报错处理，不要以空文件跳过资源检查。

### Wi-Fi 6 v1 构建附加环境变量

v1 Wi-Fi 6 目标（`esp32_p4_wifi6_system_settings_v1`）依赖一个兼容 v3 硬件循环重定位的链接器。构建前须设置：

```sh
export PET_P4_PRE_V3_LINKER_DIR=/path/to/ld-v3   # 包含 ld 可执行文件的目录
# Windows PowerShell：
$env:PET_P4_PRE_V3_LINKER_DIR = 'D:\pio\ld-v3'
```

`scripts/platformio_add_p4_toolchain.py` 会自动把工具链 `bin` 目录和链接器目录注入进程 PATH，构建时无需额外手动设置 PATH。

### 切换 PLATFORMIO_CORE_DIR 或工具链后必须清除构建缓存

CMakeCache.txt 会记住工具链的绝对路径。切换 `PLATFORMIO_CORE_DIR`、工具链版本或首次在新机器上构建时，必须清除目标环境的构建目录再重配：

```sh
# 清除特定环境的 cmake 缓存（以 v1 为例）
rm -r firmware/.pio/build/esp32_p4_wifi6_system_settings_v1/CMakeCache.txt \
      firmware/.pio/build/esp32_p4_wifi6_system_settings_v1/CMakeFiles
# 再重新构建
python -m platformio run -e esp32_p4_wifi6_system_settings_v1
```

不清缓存强行构建会导致 ldgen/objdump 路径错误，表现为 `sections.ld` 生成失败。

## 气泡字库与升级

R302 起，完整烧录工具把 32 px MiSans 灰度字库写入组件资源分区。桌面客户端通过 USB 或已授权的配对 Wi-Fi 完成 OTA，确认新固件启动后再核对字库。目标设备缺少字库时，客户端会分块下发，设备校验 SHA-256 并加载成功后确认完成。断线后可重新连接，在固件升级栏重试字库同步。整个过程只写固定的字库文件，保留配对、组件和存档。

## ST7701S、ST7102 与 NV3049F 屏幕配置

Wi‑Fi 6 和 Pico 的 v1/v3 使用各自底板对应的通用镜像，空板首次启动默认自动选屏。常规安装无需选择屏型。

| 模组 | 显示链路 | 识别依据 |
| --- | --- | --- |
| ST7701S 老款 | 原有单通道 RGB565 | 自动模式下缺少有效模组证据时沿用老屏驱动，诊断显示 `legacy-default` |
| BOE 2.83 英寸 ST7102 In-cell | 两条 DSI 数据通道，每条 600 Mbps，40 MHz 像素时钟，480×640 RGB565 | W280BF055I-20Z V0.2B 实测显示 ID 为 `80 A0 FB`，启动时交叉核对 `0x04` 与 `DA/DB/DC`。也可通过 ST7123 的运行状态、尺寸、触点数、稳定的版本字段和扫描计数识别该装配 |
| NV3049F | 两条 DSI 数据通道，每条 500 Mbps，RGB888 | 通过显示排线读取 `30 49 03` 并逐字节复核，或通过已验证的 CST328 识别；带和不带触摸线共用显示驱动 |

启动时以已核实的显示 ID 为先，其次采用唯一匹配的触控模组证据，再使用已有配置。两种触控同时匹配时跳过触控判定。单个地址应答、全零、全 FF 和读超时均不足以确定显示控制器。对于已知装配且读不到识别信息的设备，维护人员可通过 USB 保存 `st7102` 或 `nv3049` 供后续启动使用。应用 OTA 保留配置，整片擦除会清空。见[设备协议](protocol.md#display-profile)。

两种 NV3049F 共用面板初始化。固件先开启 DSI 高速时钟，等待 30 ms，再发无参数的退出休眠命令。等待 220 ms 后写入厂商寄存器表，最后发无参数的显示开启命令，等待 50 ms 再启动视频。当复位原因为上电时，NV3049F 先执行一次控制器配置，再发送关闭显示和休眠命令、核对休眠状态，随后按正常唤醒顺序配置并启动视频。若休眠未确认，会记录警告并尝试正常初始化。此步骤只在本次主控启动内执行，无需再次重启主控。触摸接口只参与屏型识别和输入。ST7701S 使用自己的寄存器表和上电时序。

### HD28142C22 转接屏的完整烧录

整片擦写时 P4 运行 ROM 烧录程序，应用无法维持 DSI 视频输出。此转接板的 LCD_RST 由板上 RC 上拉，背光 CTRL 接 ESP_3V3。使用包内 Mac / Windows 烧录工具、且运行中的固件声明支持时，工具向同一设备发送 `system/prepare-display-flash`。固件依次关闭面板显示、进入休眠，两次读回 `0x08` 后才允许工具复位主控并开始烧录。休眠准备失败会中止烧录；若确认休眠后工具退出、主控仍在应用中，设备约 15 秒后会自动重启并重新初始化面板。只有已识别的 NV3049F 使用这套命令。

Mac 和 Windows 烧录入口自动选择屏幕保护方式。用户保持屏幕连接，选择串口并确认清空设备即可。工具优先读取运行中固件的底板信息和休眠能力；空板或厂商固件无法报告底板时，仅需核对主板丝印。对 Wi‑Fi 6 v1.3、v3.2 的 NV3049F，工具可直接通过显示排线在下载模式识别面板并确认休眠。完整重刷先擦除 32 MiB Flash，再读回整片摘要与全 FF 的摘要比对，通过后才写镜像。`factory-blank` 用于已擦空的板，只验空、不重复整片擦除。

- 应用在同一条 `debug/identity` 回复中报告 `lcdPanel=ST7102`，且 `lcdSelection` 为 `verified-touch` 或 `verified-panel-id` 时，工具跳过应用和 ROM 两处 NV 休眠。`configured` 表示使用已保存的配置；该值、缺失或未知的选择原因均沿用原有屏幕保护流程。工具核对请求号和设备 ID，并在擦写前核对 ROM MAC。已验证的 ST7102 报告与 NV 能力或 NV 报告冲突时停止。
- ROM 中，`0x04` 与 `DA/DB/DC` 同时匹配 `30 49 03` 才命中实测 NV3049F 模组。两组均匹配实测的 `80 A0 FB` 时走 ST7102 流程；若与应用报告的 NV3049F 冲突则中止。首次 `0x04` 回复已读尽但报告传输错误时，整组复读，仅接受干净且一致的已知响应。身份无响应、短读或冲突时整组复读一次。仍无法识别或没有对应 RAM 模块时，沿用既有老屏回退，不据此记录具体屏型。有 NV 证据时禁止该回退。Wi‑Fi 6 v1.3、v3.2 在应用确认休眠后仍须通过 ROM 复核。
- 两组 ID 均为全 FF 时，工具按电源状态处理，型号保持未知。`0x0A` 初读为 `9C` 或 `98` 时，工具发 `28` 关闭显示，读回 `98` 后发 `10` 进入休眠。初读为 `08` 时直接复核。两条路径都需连续两次读回 `08` 才继续擦写，无需 NV 声明或用户选屏。全 FF 配合无应答或无效初始电源状态仍按身份未知处理。DSI 传输错误和休眠复核失败均会中止。ST7701S 的模组 ID 复位默认为全 FF。[Sitronix ST7701S v1.4，§12.2.3](https://dl.espressif.com/AE/esp-iot-solution/ST7701S_SPEC_%20V1.4.pdf)

供应商的 `ESP32P4-IDF_ST7102-MIPI-2LANE_BOE2.83Incell_480x640_LVGL_V9.zip`（SHA-256 `ffb0f929acaa1a123ded72541a1a70cb1ccdd66b307c184c7af7faaaf6af296b`）中，`esp_lcd_st7102_mipi.c` 读取并打印 `0x04` 的三个字节，未校验预期值。`main/main.c` 的 `0x99 71 02 …` 是初始化写入序列，ST7123 是该示例使用的 I²C 触摸驱动。仅凭这些资料无法在裸 ROM 中可靠区分 ST7102 和 ST7701S。烧录工具不写面板厂商寄存器。

Wi‑Fi 6 v1.3 无触摸实机对照中，提前让面板休眠后，原版 R299 整片烧录首启只有背光。只补发唤醒可以出图，但出现错位。提前开启高速时钟并按上述顺序初始化后，同板两次带屏整片烧录的首帧和动画均正常，未见闪烁或白边。两次均在擦除前主动让面板休眠，配套烧录脚本会在进入 ROM 前执行该步骤。第三方工具直接烧录 BIN 时，需要另行验证其是否执行屏幕保护。

Wi‑Fi 6 v1.3 搭配带触摸的 NV3049F 模组、仅接显示排线时，按显示 ID 自动识别后，在同一应用槽重写同一镜像约 185 秒。实机观察到烧录期间仅有背光或暗屏，自动重启后首屏与动画直接出图，位置和颜色正常，无明显闪烁或白边。该次写入保留了设置与另一 OTA 槽。 同板此前在整机冷启动时曾只亮背光；增加上电初始化后，带屏写入首屏正常，连续三次断电冷启动均直接出图。

Wi‑Fi 6 v3.2 带屏首刷实测覆盖整片 32 MiB 验空后的冷上电。包内工具自动进入 ROM，通过同一条串口命令连续发送两个 DSI 包头，核对面板 ID 和休眠状态后写入完整镜像。实测写入期间仅见暗屏或背光，校验后自动重启。首启按显示 ID 选中 NV3049F，实体屏直接出图，首屏与宠物动画正常，未见闪烁或白边。

各板型验收时使用对应镜像，分别检查冷启动、宠物动画、带触摸版的四角点击与滑动，以及无触摸版的实体键。NV3049F 还需观察白底静态页面和持续动画，旧基线曾在亮色区域闪烁。

## 配套桌面资源

将各板型和芯片修订的应用镜像放入 `pc/src-tauri/firmware/esp32-p4/`。macOS 和 Windows 使用同一套镜像及文件名。

- `firmware.bin` 对应 Wi‑Fi 6 v1。
- `firmware-v3.bin` 对应 Wi‑Fi 6 v3。
- `firmware-pico-v1.bin` 对应 Pico v1。
- `firmware-pico-v3.bin` 对应 Pico v3，含 v3.2 原底板。

桌面准备脚本检查版本与芯片范围。仅应用分区镜像可用于 OTA。默认出厂形象及 27 个组件按 `factory-config.json` 生成。三款新增 WASM 的完整模块随出厂存储镜像和桌面客户端提供，OTA 保留轻量目录。

## 完整出厂镜像

```sh
# firmware 目录；v1 将环境名替换为 esp32_p4_evboard
python -m platformio run -e esp32_p4_evboard_v3 -t factory
# 回到仓库根目录
cd ..
node pc/scripts/package-factory-release.mjs \
  --build-dir firmware/.pio/build/esp32_p4_evboard_v3 \
  --output /path/to/empty-output-directory
```

完整包包含 Bootloader、分区表、应用、OTA 元数据、默认形象与组件、校验清单和双平台烧录入口。仅有 `firmware.bin` 不是完整烧录包。发布前分别检查 v1/v3 文件、芯片范围和实际 SHA-256；保持两端桌面安装包与对应固件资源一致。

## 升级、分区与接线

日常使用客户端 OTA：仅更新应用分区，保留用户数据，不修改分区表。新设备或恢复出厂使用完整烧录包，**会清除设备设置、自定义形象与组件**。要保留数据，应先备份；不要仅覆盖分区表或直接回写不匹配的 SPIFFS 镜像。

当前 32 MiB 布局为双 OTA 各 3 MiB、storage 8.875 MiB、appearance0/1 各 8.5 MiB，详见 [partitions.csv](partitions.csv)。旧设备普通 OTA 不会获得新的分区容量。应用镜像继续要求至少 128 KiB OTA 余量；分区增加不代替运行时堆、DMA、栈和帧耗时检查。

屏幕接 **DSI**，不是 CSI；插拔排线前断电。原生 USB 和 USB-UART 的选择取决于板卡切换电路，见 [USB 连接方式](README.md#usb-连接方式)。不确定板卡型号或芯片修订时先核对硬件资料。

## 验证与发布边界

- 主机测试验证模型与协议逻辑；目标编译验证芯片配置、链接资源和静态预算。
- 硬件验证分别检查输入/触控、资源显示、USB 连续传输、OTA/恢复、帧耗时、堆与栈水位。
- 音量、提示音、录放音、AEC 共存与真实听感需要设备和人工声学验证。
- 任何未运行、跳过或缺硬件的项目均不表示通过；不要把诊断配置的单次结果作为默认发布包或全部设备的保证。

修改传输代码时，区分明确拒绝与结果未知。超时不允许自动重放变更、自动清除旧事务或把重新连接当作提交成功；先通过只读状态与身份核对确定后续操作。

## 完整主机检查的 SDK 与 WASM 输入

CI 使用 Python 3.12、Node.js 22、PlatformIO Core 6.1.19，以及 LLVM/LLD **20.1.8**。
`CLANG` 指定该版本的 clang，配套 wasm-ld 位于其工具目录。生成的 WASM 与技能镜像
按字节检查，不应使用其他编译器版本重写产物来绕过检查。

完整测试会读取锁定 SDK 的真实源码、目标编译器和每个环境的编译数据库。
`tools/prepare_ci_sdk.py` 在 GitHub Actions 中分别准备 v1 与 v3 的 PlatformIO core，
通过 `compiledb` 生成真实上下文，并将路径写入 `GITHUB_ENV`。它不连接或烧录设备。
本机运行时，同样需要准备两个目标环境，将 `PET_P4_V1_COMPILE_COMMANDS`、
`PET_P4_V3_COMPILE_COMMANDS` 指向各自的编译数据库，并按测试要求提供对应的 SDK 路径。
不要用手写数据库或空 SDK 文件替代这些输入。

WiFi6 v1 和 v3 的 ESP-Hosted RPC 按数字标签编解码。构建时会从锁定的供应商源文件生成
protobuf-c 的精简描述表，以节省 OTA 空间。升级 ESP-Hosted 后须复核描述表生成器，
并运行 `firmware/tests/hosted_descriptor_size_test.py` 核对消息、枚举及编解码结果。

## 四板 OTA 预算与真机长稳

同一批四板构建使用相同的 `./build firmware BOARD FAMILY --build-id ID` 批次标识。
有正式固件基线时，每板完成后会显示四板实测大小、相对最近正式版的变化、距 128 KiB 硬门槛的距离，以及是否达到 192 KiB 建议余量。缺席的板型显示 pending。
在工作区根目录可随时重算，路径由 `./build paths --build-id ID` 给出。

```sh
python3 source/firmware/tools/ota_matrix.py --release-index releases/latest-release.json \
  --reports "$reports" --images "$images" --require-complete
```

四板使用 ESP-IDF 的 silent assertions。断言失败仍触发中止，使用同批 ELF 和故障 PC 定位。SDK 的 ESP_RETURN_ON_* 等检查仍执行错误返回，相应调用点的格式化报错文本已精简。通用凭证读写继续沿用原绑定与格式。WiFi6 固件和组件工具均已撤下旧 GitHub 账号卡专用声明。

按板型、芯片、屏幕和候选 ELF 记录长稳及升级恢复结果。[四板实机验收](docs/board-soak.md)
