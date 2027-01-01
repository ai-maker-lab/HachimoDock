# .hachiapp 创作与验证

`.hachiapp` 是单一交付格式。包内的 `component.json` 确定稳定组件 ID，`runtime/widget.json`、`buttons.json`、`negative-screen.json`、`share.json` 和素材沿用 PetUI 契约。`hachiapp.json` 由打包器写入。若使用 WASM，唯一允许的模块路径为 `runtime/app.wasm`，设备声明的 SHA-256 必须匹配实际内容。

## 设备运行清单

`runtime/widget.json` 需要 `schema_version: 1`、非空的 `states`、指向已声明状态的
`initial_state` 和 `dashboard` 对象。即使玩法全部在 WASM 中，设备也会先解析这份清单。
打包 WASM 组件时，源清单省略的 `engine` 会在包内补为 `p4-bounded-runtime-v4`，显式声明的值会保留。
PetUI 打包及客户端下发会为省略的 `vars`、`transitions`、`tick` 补上 `{}`、`[]`、`[]`。
显式写入这些字段时，使用正确的 JSON 类型。

## 封面

新组件和更新版本使用同一张包内图片 `pc/cover.png`。截取实际功能的代表画面，例如工具的主操作或游戏的一局；使用演示数据，移除个人信息及截图文本、定位元数据。从 640×480 原生画面导出 PNG 封面，上限 256 KiB。保持 4:3 比例，避免拉伸或裁掉主要内容。

在「我的组件」检查卡片上的构图，再将图片缩到 64×48，确认能凭主体形状和颜色认出用途。原生打包会检查设备用的 16 色 RGB565 缩图，透明、纯色或缩小后只剩一种颜色会阻止新交付。自动检查无法判定一张图是否代表这个组件，最终验收时应与实际运行画面对照。支持 `widgetCenterThumb=p4t-64x48-v1` 的设备由同步端从这张 PNG 派生缩图，作者无需制作或打包 `.p4t`。

历史组件仍可从「导入组件」打开并沿用已有预览；作者提交新版本时补上封面并重新打包。

## 社区发布

在「组件中心 → 发布作品」选择组件后，客户端会调用社区的组件包预检。组件 ID、版本、设备运行时、素材和按键等真实问题会在提交前提示。备用画面的装饰字段可以省略；打包器会用组件名称补齐空白的分享标题。社区仅在点击「提交审核」后创建审核申请。

社区从包内 PNG 生成列表首图。最多可另附两张玩法截图；更换首图时更新包内 PNG 并重新预检。下载包保留该 PNG 和包清单，封面变化也会改变包内容摘要。

## 声明式组件

按 PetUI 主流程完成素材和适用的玩法自测，再打包、校验和发布：

```sh
petui="$HOME/.claw-pet/authoring/petui"
"$petui" pack /path/to/component /path/to/output.hachiapp
"$petui" validate /path/to/output.hachiapp
"$petui" publish /path/to/output.hachiapp
```

## WASM 组件

[通用创作 SDK](creation.md) 提供可组合的绘图、手势、动画与数值序列接口。按需包含头文件，沿用现有 ABI 和设备协商。

先按 PetUI 主流程[预览并确认 UI](../SKILL.md#按需预览与验收)，再使用以下实现步骤。

1. 使用本技能的 `sdk/hachi.h`。用 C 实现 `hachi_init`、`hachi_event` 和 `hachi_frame`，检查模块、绘图和执行预算。WASM 导入受 SDK 白名单约束。需要联网时按组件契约选择 WiFi6 数据宿主或 PC 服务。
2. 用 Pet Manager 自带的工具运行 `"$HOME/.claw-pet/authoring/petui" build /path/to/game.c /path/to/component /path/to/game.hachiapp`。Windows 使用用户目录下的 `.claw-pet/authoring/petui.cmd`。也可在「创建组件 → 构建并试玩」里选取含 `app.c` 和 `package/` 的项目文件夹。组件目录含清单、按键和封面。更新时保持原 ID 与存档槽语义。
3. 运行 `petui validate <组件.hachiapp>`，用组件试玩验证实际输入、画面与玩法。
4. 运行 `petui publish <组件.hachiapp>`，确认「我的组件」出现该版本。客户端的「构建并试玩」会自动完成本地导入。
5. 上板前确认实际设备声明 `widgetWasm=hachi-wasm-v1`，由用户点击「保存并同步」。更新时保持组件 ID 和存档槽语义。

### 网页原型、组件试玩与设备画面

- 网页原型用于定视觉目标。交付前以打包后的同一个 `.hachiapp` 运行试玩并生成封面，核对标题、棋盘布局、图标及主色。4:3 屏幕可以重新排版，渐变、圆角和图标等视觉元素应在素材阶段预渲染，避免在 WASM 中每帧逐像素生成。
- 设备对每次 WASM 调用执行 160,000 指令上限。桌面浏览器的试玩使用浏览器 WASM 引擎，不能证明通过这项预算。分阶段或预处理缩放，复用固定尺寸的 RGB565 或调色板精灵。
- 实机若只显示 `negative-screen.json` 的兜底页，检查设备的 `pet_wasm` 日志中模块启动和 `trapped` 记录，并记录运行包版本和 SHA-256。仅同步成功或桌面试玩成功不足以确认真机可运行。

### 原生画布与文字层

全部组件使用 640×480 原生画布。WASM 组件引入 `hachi.h`，
在 `hachi_init` 调用 `hachi_canvas640()`。坐标、尺寸与触摸事件都使用 640×480
屏幕像素。原生画布每帧从黑色开始，`hachi_frame` 应绘制完整一帧。

```c
#include "hachi.h"

void hachi_init(void) { hachi_canvas640(); }
void hachi_event(int type, int x, int y) { (void)type; (void)x; (void)y; }
void hachi_frame(int elapsed_ms) {
    (void)elapsed_ms;
    static const char title[] = "你好，PetUI";
    hachi_rect(0, 0, HACHI_WIDTH, HACHI_HEIGHT, 0x20242b);
    hachi_text(28, 24, 26, 0xffebc8, title, sizeof(title) - 1);
}
```

`hachi_text(x, y, px, rgb, utf8, bytes)` 在 `hachi_frame` 内调用，左上角定位，颜色为
`0xRRGGBB`。每帧至多 40 行，单行 1–127 UTF-8 字节，字号 12–48，字符数乘字号平方
的总和最多 240000。宿主在图形上方按提交顺序合成文字，超过屏幕的部分裁切。
设备优先使用共享的 32 像素灰度字库。如果尚未同步字库或其中缺字，设备使用内置字形。两套字形沿用相同的字距。Pet Manager 的 WASM
试玩使用相同字模、布局指标、RGB565 混色，以及本次同步的实体按键映射。固定标签
和动态数字都可用同一个接口。

打包器从模块导入自动写入 `runtime/widget.json` 的 `hachiCanvas: "640x480-v1"`。
同步前分别核验 `widgetWasm=hachi-wasm-v1` 和 `widgetWasmCanvas=640x480-v1`。
旧组件升级时在 640×480 原生画布上重新绘制素材和布局，同步调整触点、文字及回放坐标。保留组件 ID 和存档格式。

支持 `widgetWasmFrameContinuation=hachi-frame-continuation-v1` 的固件允许原生画布模块分批完成一张画面。模块声明同名的 WASM 自定义节，节名后不附加数据。固件在 `hachi_frame` 的毫秒参数中额外置位 `HACHI_FRAME_CONTINUATION_FLAG`。模块读取耗时前应清除此位。

收到该位时，中间回调可直接返回并保留上一张完整画面。提交一张画面时，从黑色底图开始，绘制一整帧。需要提交纯黑时可绘制一个黑色矩形。每次回调的指令预算保持不变，连续分批回调次数由板端限制。旧固件传入普通毫秒参数，模块可继续按旧约定在每次回调绘制完整画面。

### Mirui 3D 渲染

需要分层模型、共享深度的地形与座舱、迷宫墙网格或程序星场时，使用
[Mirui 3D 渲染接口](mirui-3d.md)。它列出四个 WASM 导入、对应设备能力、
C/C++ 数据布局和 SSK1 资源配额。打包与测试使用链接了同一渲染器的 WAMR 检查器。

### WASM 执行预算验收

`petui tool-info` 公布 `wasmProfile: 1` 后可用 `petui profile-wasm <组件.hachiapp> --trace game.trace` 定位峰值。参见 [预算报告](creation.md#如何定位超限)。旧版继续用 `verify-wasm` 验收。

固件的 WAMR 对 `init`、每个事件和每帧分别计量，当前每次调用限 160,000 条
指令。新固件最多接收 192 KiB 的模块，线性内存允许固定两页（128 KiB）
或四页（256 KiB），不可增长。编译默认保留两页，静态数据和栈放不下时会重试四页。
同步前核对设备的 `widgetWasmMaxBytes` 和 `widgetWasmMemoryPages`，缺少字段的旧固件
按 64 KiB、两页处理。单个 `hachi_sprite` 资源仍限 64 KiB。

用 `petui sprite source.png sprite.h` 生成精灵。转换保留原始宽高，最多量化为
254 个 RGB565 色值，部分透明像素按 128 阈值处理。它用固件同源解码器核验
调色板、压缩索引、像素数量和资源长度，并生成可直接包含的 C 头文件。输出改用 .bin 扩展名时保留原始字节。超过
单资源限制时，可将素材切成多个精灵。

把复杂的静态素材预编码成宿主能直接绘制的格式，可以减少每帧执行量。

先检查初始化与首帧，再回放选曲、首次打开画面、密集输入和结算等峰值
场景。用原生 640×480 绘制。把昂贵的一次性工作限制在多个帧预算内；静态资源
优先用宿主已有接口。模块字节数、线性内存、绘图配额和执行预算分别检查。

在产品仓库使用目标固件的同一 WAMR 源码构建检查器：

```sh
WAMR_ROOT=/path/to/wamr cmake -S firmware/tools/wasm-host-check -B /tmp/petui-wasm-check
cmake --build /tmp/petui-wasm-check --config Release
```

客户端自带同源检查器。用 `petui verify-wasm game.hachiapp --trace game.trace` 检查最终包。
打包、导入和同步前检查初始化和连续 120 帧。构建时还会执行项目的交互回放。
项目根目录中的 `game.trace` 由构建自动读取，也可用 `--trace` 指定文件。
使用可选的本机 Python 构建脚本时，也可以用 `--checker` 和 `--trace` 在构建时验收。
回放文本每行写一个 `frame <毫秒>`、`event <类型> <参数一> <参数二>` 或
`text <应出现的完整文案>`。事件应
由当前包的实体映射转换，并记录关键页面和反馈。缺少同源检查器时，PetUI 会停止 WASM 构建和打包。

## 组件自己的凭据

在 `runtime/widget.json` 顶层声明 `"hachiCredentials": "component-vault-v1"`。
安装时设备须上报 `widgetCredentialStore=component-vault-v1`。声明式组件和 WASM
组件均可使用此能力。它与 `hachiNetwork` 独立，可以单独声明或同时使用。
WASM 包必须导入下表中至少一个接口，使用任一接口也必须声明此能力。

| SDK 接口 | 成功返回值 |
|---|---|
| `hachi_credential_write(slot, src, len)` | 复制并替换该槽内容，返回 0 |
| `hachi_credential_read(slot, dst, cap)` | 返回实际复制的字节数 |
| `hachi_credential_erase(slot)` | 清空槽后返回 0，空槽也返回 0 |

槽号为 0–7，读缓冲区容量和写入长度均为 1–512 字节。数据可以包含零字节。
读空槽返回 -1，参数无效或缓冲区太小返回 -2，失败、宿主不可用或当次入口调用超过
8 次返回 -3。失败的读取保留原缓冲区内容。设备按组件隔离保存，组件可以读回自己的原始字节。
预览只读写当前实例的临时内存，关闭预览即清空。包内只声明能力，凭据值由运行时写入。

### 声明式读写

在普通本地动作的主 transition 中添加一个 `credential`。例如把“保存”按钮绑定到 `save`，使用编辑中的文本草稿：

```json
{"on":"save","from":"*","credential":{"op":"write","slot":0,"var":"draft","result":"status"}}
```

读取用 `{"op":"read","slot":0,"var":"token","result":"status"}`，清除用
`{"op":"erase","slot":0,"result":"status"}`。对象只接受相应示例里的字段。
`slot` 取 0–7 的整数。`var` 引用本地字符串，`result` 引用普通本地整数。
表单可用文本字段或草稿。键盘、表单控制变量、程序输出和长文本派生计数各有专用写入方。
请选择单独的本地动作；表单、页签、程序和宿主接管的动作，以及内置 local、横版场景、切果、乐器、媒体处理器，均无法执行此操作。
`tick`、`then`、`else` 和 WASM 包的 transition 也不能放置此操作。

写入在主分支被选中时取值，随后才取消表单草稿并执行页面和变量变更。读取结果和操作状态在这些变更后写回。
文本使用无 NUL 的 UTF-8，长度为 1–63 字节，quota-v3 放宽到 127 字节。表单还受字段的 `max_bytes` 和编辑器字符限制。
写入和清除成功返回 0，读取成功返回字节数。错误码同上，声明式读取失败会清空目标字符串。
`result` 的范围须覆盖 −3 至 0，读取时上限还须覆盖目标的最大字节数。

凭据字符串及配对的表单字段和草稿都须以空串开始。任何分支的 `set` 只能给它们赋空串，`persist.vars` 不能包含这些变量。
设备状态、Dashboard、文本和表单表面绑定会隐藏这些值；可绑定状态整数向用户说明读写结果。

## 电脑输入

设备按键和触屏直接处理本地事件。仅在需要电脑输入时，在包含任何 SDK 头文件前定义 `HACHI_DESKTOP_INPUT`。值 1 接收敲击增量，2 接收用户在组件详情提交的文字，3 同时接收。编译器写入名为 `hachi-input-v1` 的 WASM 自定义节，正文为一个字节。未声明时不接收这些事件。

设备须支持 `widgetDesktopInput=hachi-input-v1`。保持桌面客户端运行，通过 USB 或已配对的 Wi-Fi 连接。支持自动连接的客户端会确认前台组件及其会话，值 1 和 3 无需进入详情页开关跟随。离开组件即停止接收，重新打开会建立新会话。仅声明文字时不启动敲击跟随。旧设备和离线环境仍可运行独立功能。

`HACHI_DESKTOP_ACTIVITY` 的 a 为 0 时只保活，1 至 8 表示这批新增的敲击次数。空闲时约每 2 秒保活。macOS 和 Windows 支持跨应用的匿名敲击增量。缺少系统计数的环境可在练习区试敲。增量不携带具体键位或输入内容。通常 b 为 0。启用 [受保护的键位反馈](#受保护的键位反馈) 后，兼容组件收到的 b 可为 `HACHI_ACTIVITY_HOST_EFFECT`，用来跳过重复绘制或播放。

需要具体键位时，在包含任何 SDK 头文件前定义 `HACHI_DESKTOP_KEYS 1`，将 `HACHI_DESKTOP_INPUT` 设为 2 或 3，再引入 `hachi_input.h`。编译器额外写入 `hachi-keys-v1` 自定义节，正文为一个值为 1 的字节。单独开启文字通道不会启用键名。

先将组件同步到设备，在设备前台打开与本机版本一致的组件，再查 `petui tool-info`。

- 有 `desktopWindowKeys: 1` 时，保持 HachimoDock 主窗口可见且处于前台，在「我的组件」或该组件详情页的普通空白处直接按键，无需专用输入框。桌面 0.1.318 起，桌宠伙伴、形象画廊、智能家居和其它设置的普通空白处也支持。编辑区、交互控件、其他组件详情和敏感页面不发送键名。输入法组字、长按自动重复和已被系统或页面拦截的快捷键也不发送键名。窗口失焦、隐藏、最小化或切换到其他应用时停止发送键名。
- 无此字段时，支持键位的旧客户端仍需用户主动聚焦组件详情的键位区，离开该区即停止。对不支持键位的客户端保留设备按键、触屏或匿名敲击等可用操作。

`HACHI_DESKTOP_TEXT` 共用同一通道传送键名和用户点击「发送文字」后提交的文字。用静态 `hachi_input_text_t` 组装跨帧的 UTF-8 字节块，单条最多 192 字节。字节块可能切开中文或 emoji。仅在 `hachi_input_text_push` 返回 1 后调用 `hachi_input_key`。

- 返回非空指针时，消息含一个物理键名及可选的修饰键前缀，如 `KeyA`、`shift+ArrowRight`。前缀按 `ctrl`、`alt`、`shift`、`meta` 的顺序出现。组合键由组件解释，不要记录按键序列或尝试还原文字。模式 3 用 `HACHI_DESKTOP_ACTIVITY` 的正增量累计次数，键名只用于定位键帽等反馈。两类事件可能分批到达，不要相加或逐条配对。
- 返回空指针时，按用户提交的普通文字处理。文字可含换行和制表符，开头须避开由制表符、`HACHI-KEY/1`、制表符组成的保留前缀。

若要分开处理主键与修饰键，调用 `hachi_input_key_code(&pending, &mods)`。例如合成消息 `ctrl+shift+KeyA` 返回 `KeyA`，并将 `mods` 设为 `HACHI_MOD_CTRL | HACHI_MOD_SHIFT`。按位检查 `HACHI_MOD_CTRL`（1）、`HACHI_MOD_ALT`（2）、`HACHI_MOD_SHIFT`（4）、`HACHI_MOD_META`（8），标志不区分左右。不需要标志时，第二个参数可传 `0`。返回值借用本条消息的缓冲区，须在接收下一条消息前用完。

普通文字、未完成的消息、重复或乱序的修饰键、未知键名均返回空指针，输出标志清零。需要同时处理普通文字时，用原有 `hachi_input_key` 区分保留前缀，忽略带标记但解析失败的输入。只点亮已确定的对应键帽。匿名增量只驱动节奏反馈，不猜测键位。

键名消息不重发，等待确认期间不缓存后续按键。设备回执仅确认接收，组件应自行更新处理状态。切换组件会丢弃未完成的传输。

下面的示例用合成回放检查 A 键反馈。单按时点亮 A，修饰键恰好为 Ctrl 和 Shift 时显示组合标志。显示时长与累计次数相互独立。

    #define HACHI_DESKTOP_INPUT 3
    #define HACHI_DESKTOP_KEYS 1
    #include "hachi_input.h"
    static hachi_activity_link_t link_state;
    static hachi_input_text_t pending;
    static unsigned now_ms, taps;
    static unsigned flash_ms, chord;
    void hachi_init(void) { hachi_canvas640(); }
    void hachi_event(int type, int a, int b) {
        int delta = hachi_activity_receive(&link_state, now_ms, type, a, b);
        if (delta > 0) taps += (unsigned)delta;
        if (type == HACHI_DESKTOP_TEXT && hachi_input_text_push(&pending, a, b)) {
            unsigned mods;
            const char *code = hachi_input_key_code(&pending, &mods);
            if (code && code[0] == 'K' && code[1] == 'e' && code[2] == 'y' &&
                code[3] == 'A' && !code[4]) {
                chord = mods == (HACHI_MOD_CTRL | HACHI_MOD_SHIFT);
                flash_ms = 160;
            }
        }
    }
    void hachi_frame(int dt) {
        unsigned elapsed = (unsigned)dt & ~HACHI_FRAME_CONTINUATION_FLAG;
        now_ms += elapsed;
        int online = hachi_activity_connected(&link_state, now_ms);
        hachi_rect(20, 20, 160, 40, flash_ms ? 0xffb649 : 0xdedede);
        if (flash_ms && chord) hachi_text(30, 30, 16, 0x202020, "Ctrl+Shift+A", 12);
        else hachi_text(30, 30, 16, 0x202020, "A", 1);
        flash_ms = flash_ms > elapsed ? flash_ms - elapsed : 0;
        if (online) {
            static char digits[10];
            unsigned value = taps, i = sizeof digits;
            do { digits[--i] = (char)('0' + value % 10); } while ((value /= 10));
            hachi_text(20, 80, 16, 0x202020, digits + i, sizeof digits - i);
        }
    }

`hachi_activity_receive` 返回 -1 时忽略，返回 0 时只更新连接。使用同一毫秒时钟，首次收到有效事件后显示已连接，连续 6.5 秒没有事件时恢复等待。累计、速度、连击、动画和声音由组件定义。需要随敲击发声时，每批按实际增量计数，只在正增量时触发短音。可选用 40 毫秒短音和 60 毫秒最短间隔，静音或已有优先音效时跳过，不累积补播。一次回调至多请求一次普通音效。默认组件音效强度 80%，保留用户的静音选择，不改变系统音量。

离线回放可逐行使用 `desktop-activity 0`、`desktop-activity 3`、`desktop-text 示例文字`，再用 `frame 33` 和实际显示断言校验。声明了键位时，另测一条 `desktop-text` 消息，正文依次写入制表符、`HACHI-KEY/1`、制表符和 `KeyA`。模式 3 应显示对应键位，累计仍为 3。确认保活不计数也不响，批量事件不丢计数，静音有效，停手不补响。另测原有按键和触屏。

在上例中将合成键名改成 `ctrl+shift+KeyA`，追加 `frame 33`、`text Ctrl+Shift+A` 和 `text 3`，确认组合反馈正确。等高亮结束后，分别回放带标记的 `shift+ctrl+KeyA`、`ctrl+ctrl+KeyA` 和没有标记的普通文字 `ctrl+shift+KeyA`，都不应触发组合反馈。

组件同时展示高亮和敲击动作时，用同一个物理键映射同时确定键帽与动作落点。用合成回放覆盖连续重复同键、左右区域交替、组合键，以及多个物理键共用一个键帽的情况。在同一帧检查亮起的键帽、动作落点和显示标签，确认动作落在点亮的键上。分别回放匿名增量先到和具体键位先到的顺序，确保同一次敲击只累计一次，音效不会因两条消息重复播放。只有匿名增量时仍可按节奏做动作和发声。

分别通过 USB、已配对的 Wi-Fi 实测。验证设备打开组件后自动跟随，在「我的组件」和当前详情的空白处按键有反馈。桌面 0.1.318 起，也在上述四个页面验证。再检查编辑框、交互控件、敏感页面、窗口失焦、其他应用、版本不一致及切换组件时均无键名，普通文字仅在主动发送后到达，断线重连不重放。按声明的输入模式和客户端能力选择适用项。

## 受保护的键位反馈

在组件包中声明每个物理键的显示位置和可选精灵。先核对 `petui tool-info` 的 `desktopKeyboardView: 1` 和设备握手的 `widgetKeyboardView`。用户可在 Mac 或 Windows 客户端的「其它设置 → 键盘检测」开启或关闭，授权在客户端重启后保留，对同一已授权设备自动恢复。Mac 还需系统输入监控权限。显示与播放经 USB 或配对 Wi-Fi 触发。设备前台组件、授权或传输会话切换时，旧效果会过期。组件仍以匿名增量计数。独立显示层的内容不进入组件脚本、逻辑截图或导出数据。

`keys[].usage` 是键盘输入适配器的匹配字段。适配器读取组件声明，把键位解析为具体的素材引用、位置、动作图层和采样选择，再交给通用播放器。播放器按收到的效果参数在设备上合成画面并播放采样，按键名称和物理键位留在输入适配器。以后增加输入来源时，可以为该来源单独实现适配器，复用同一素材播放机制。目前这套组件声明支持电脑键盘来源。

以下声明中，`usage: 44` 表示 USB HID Keyboard/Keypad 页的空格键。全部位置以设备 640×480 横向画布为准。键帽颜色用 RGB565，键帽标签可省略，或用最多 8 个可打印 ASCII 字符。每个键仍需独立的 HID usage。多个键可共享同一个键帽区域并指定不同的标签。

```json
{
  "durationMs": 180,
  "sprites": ["paw.png"],
  "audio": {
    "slot": 5,
    "banks": [{"firstSample": 5, "variants": 3}, null]
  },
  "keys": [
    {
      "usage": 44,
      "x": 243, "y": 423, "w": 211, "h": 25,
      "color": 65353,
      "sprite": {"index": 1, "x": 317, "y": 394}
    }
  ]
}
```

- `durationMs` 为 40 至 300 毫秒，最多声明 128 项。精灵用与声明同目录或其子目录的 PNG，最多 4 张，每张不超过 64×48。精灵编号从 1 开始，位置由组件指定，单个键可省略精灵。完整 WASM 上限为 192 KiB。
- `audio` 可省略，或声明最多 8 组包内 HAB1 采样。每组连续采样 1 至 4 个。用 `null` 表示静音组选项。一个组件存档槽（0–7）决定当前组，槽的值从 0 开始，超界和未保存时使用第 0 组。组件可通过设备摇杆等交互修改该槽，落点与音色资源由组件作者设计。沿用 `hachi_sample` 的音频资源契约，组件可用它提供主动试听。
- 在 `HACHI_DESKTOP_ACTIVITY` 中照常累计 `a`。当 `b == HACHI_ACTIVITY_HOST_EFFECT` 时，设备负责显示和播放，组件跳过自己的匿名反馈。保留旧设备或用户关闭键盘检测时的 `b == 0` 分支。

### 受保护的动作图层

设备报告 `widgetKeyboardViewProfile: 4` 时，声明 `motionLayers` 可为移动精灵配置停靠位置、落点和动作时长。每个图层显示一个活动姿态。同一图层收到新反馈时，新的落点替换上一个。键盘适配器从匹配项取出 `highlightSprite` 和对应位置，播放器直接绘制作者提供的素材。键帽外观和文字也在素材内制作。以下例子使用 211×25 的空格高亮贴图、62×42 的爪和 44×44 的笔刷。

```json
{
  "durationMs": 180,
  "sprites": ["space-lit.png", "paw.png", "arm.png"],
  "motionLayers": [
    {
      "homeSprite": 2, "brushSprite": 3, "brushSpacing": 6,
      "attackMs": 30, "holdMs": 75, "releaseMs": 120,
      "homeX": 347, "homeY": 362, "anchorX": 404, "anchorY": 292
    }
  ],
  "keys": [
    {
      "usage": 44, "x": 243, "y": 423, "w": 211, "h": 25,
      "highlightSprite": 1, "sprite": {"index": 2, "lane": 1, "x": 368, "y": 394}
    }
  ]
}
```

- 精灵和图层均从 1 开始编号。最多 64 个素材和 4 个动作图层。高亮精灵最多 255×64，尺寸须与键帽区域一致。停靠和落点精灵最多 64×56。可选笔刷最多 48×48，按声明间距 4 至 16 像素从锚点铺到移动精灵。无笔刷时可省略笔刷和间距。
- `attackMs` 为 20 至 120、`holdMs` 为 0 至 160、`releaseMs` 为 20 至 150 毫秒，三段合计不超过 300 毫秒。键帽各自按 `durationMs` 保持。纯高亮键可省略 `sprite`。
- 除同目录 PNG 外，v4 可用含 `wasmDataOffset`、`byteLength`、`width` 和 `height` 的对象复用已经编入模块的原精灵。文件偏移指向最终 WASM 中唯一 data 段的不可变 `hachi_sprite` 像素编码。重编后重新生成偏移。
- 收到 `a == 0` 的状态事件时，用 `b == HACHI_ACTIVITY_HOST_EFFECT` 切换图层归属。保护期间组件继续绘制背景、键盘底图和界面，移动元素交给动作图层，避免静止和移动两套精灵重叠。收到 `b == 0` 后恢复组件自身绘制。组件仅能获知当前模式和匿名活动量。

用技能随附的 Python 打包工具把声明和精灵打进编译好的 WASM。声明 JSON 和 PNG 放在组件打包目录外。打包前在组件中心准备本机 PetUI 工具。

```sh
python3 "<PetUI技能目录>/scripts/pack_hachiapp.py" /path/to/component /path/to/output.hachiapp \
  --wasm app.wasm --keyboard-view keyboard-view.json
"$petui" verify-wasm /path/to/output.hachiapp
```

合成回归覆盖未声明的键、不同键复用相同键帽、同一键连续敲击、卡在上次会话的输入、切换音色或静音，以及退出保护模式后的恢复。用真实 Mac 和 Windows 各验证前台、其他应用、桌面，并分别检查 USB 和配对 Wi-Fi。离线回放无法检验实体键盘权限、设备实际显示或声音。

## WASM 宿主能力

组件导入以下任一接口时，打包器自动写入 `hachiHost: "hachi-host-v1"`。
同步前核验设备声明 `widgetWasmHost=hachi-host-v1`。WASM 画布及基础运行时能力仍独立检查。

| SDK | 状态 | 输出 |
| --- | --- | --- |
| `hachi_clock_read(HACHI_CLOCK_LOCAL, &s)` | 等待校时 / 可用 | `time_ms` 为 UTC Unix 毫秒，`value` 为校时传入的 UTC 偏移分钟，`age_ms` 为距最后校时的毫秒 |
| `hachi_clock_read(HACHI_CLOCK_MONOTONIC, &s)` | 可用 | `time_ms` 为设备启动后的单调毫秒，其余为零 |
| `hachi_uv_read(&s)` | 不可用 / 可用 / 已过期 | `time_ms` 为样本 UTC Unix 毫秒，`value` 为 UV 指数 ×100，`age_ms` 为样本年龄 |
| `hachi_weather_read(&w)` | 不可用 / 可用 | `forecast_ms` 为预报时间（UTC 毫秒），`temperature_centi` 为摄氏度 ×100，`wind_dmps` 为米/秒 ×10，65535 表示缺少风速 |
| `hachi_random_u32()` | 无状态 | 宿主生成的无符号 32 位随机数，可在 `hachi_init` 给游戏随机算法设种子 |

天气由连接的客户端按需提供，使用已启用的共享位置和天气缓存。组件只读到预报，不接收位置。天气类型 `condition` 的 0 至 7 依次为未知、晴、多云、雨、雪、雾、雷暴、雨夹雪。旧固件、未配置位置或客户端断开且样本过期时，组件应继续提供离线玩法。可在测试回放中用 `weather 1700000000000 -275 4 0` 模拟 −2.75 °C、雪、无风，用 `weather 0 0 0 65535` 测试离线。

读快照仅能在 `hachi_frame` 内调用。状态值为 `HACHI_UNAVAILABLE=0`、
`HACHI_READY=1`、`HACHI_STALE=2`。不可用时输出清零，UV 0.00 是有效数据。

显示本地时间时，用 UTC Unix 毫秒加上 `(int64_t)s.value * 60000`，再转换
为当地日历、星期和时分秒。墙钟尚未校准时显示等待校时。持续供电时校准值随单调时间推进。WiFi6 可用 SNTP 及设备时区；Pico 可由 PC 校时。彻底断电后须重新获得有效时间，计算时长使用单调时间差。

UV 读取声明正在使用该数据。持续展示 UV 的组件至少每 6 秒读取一次。
Pet Manager 使用已授权的共享城市，按城市缓存 Open-Meteo 样本。
超过 30 分钟标记为过期，超过 60 分钟不可用。位置关闭、数据源未配置或没有
有效样本时显示「UV 暂不可用」。数据来自 Open-Meteo 的天气模型，组件页面应标注来源。
用于开发或非商业测试时，可在 Pet Manager 进程环境中设置
`HACHIMO_UV_OPEN_METEO_PUBLIC=1`。有商业 API 权限的部署设置
`HACHIMO_UV_OPEN_METEO_KEY`，通过 Open-Meteo 的客户接口取数。
密钥只由客户端进程读取。组件不携带密钥、网络地址或城市坐标。

浏览器实验室用本机时钟和随机数预览，UV 默认为不可用。测试可以注入不同
时间、UV 数据和状态，实机校时与精度仍需在设备端验收。

## WASM 数据快照

组件导入 `hachi_data_read` 时，打包器写入 `hachiData: "p4-wasm-data-v1"`。
同步前核验设备声明 `widgetWasmData=p4-wasm-data-v1`。`widgetWasmHost` 不能代替这项能力。

读取的是该组件在 `data.source` 声明的宿主快照，不是任意网址。返回 1 表示读到一行，0 表示越过末尾，-1 表示没有快照，-3 表示指针无效。过期行仍返回，并由 `stale` 标出。`fields` 最多 6 组键值，含义由数据源决定；没有对应键就不要显示示例值。

## WASM 离线语音

新增配套音效按[收尾音效](sound-effects.md)控制为合计30,000字节以内；下方512 KiB是兼容语音资源的格式上限，不是新音效的创作目标。现有语音包不因本次创作预算而失效。

用 `hachi_sample(cue)` 播放一次组件自带音频。可在按键或触屏事件中调用，也可在 `hachi_frame` 中因碰撞、得分或计时结束等状态变化调用一次。
`cue` 从 0 开始，`-1` 停止。每次事件或帧回调最多提交一次短音效和一次背景音乐请求。同一帧每个声道采用最后一项请求。
`hachi_music(cue)` 循环播放背景音乐，`hachi_music(-1)` 停止音乐。短音效会覆盖上一段短音效，可和背景音乐同时播放。
离开组件或设备接管音频时停止。语音使用设备音量，浏览器试玩需先打开声音。

包内固定资源 `assets/speech.hab` 最多 512 KiB，包含 1–64 段，每段不超过 8 秒。
格式是 `HAB1`、小端 u32 片段数、每段一对小端 u32 绝对偏移与字节数，随后按序
紧接各段 16 kHz 单声道 IMA 数据。每 166 字节块包含 320 个样本：小端 i16 首样本、
u8 步长索引（0–88）、一个零字节、小端 u16 样本数和 160 字节按低半字节优先的
IMA 编码。最后一个字节的高半字节为零。

打包器自动绑定 `hachiAudio: "hachi-audio-v2"` 与语音资源 SHA-256。同步前设备必须
宣告 `widgetWasmAudio=hachi-audio-v2` 及新版资源传输能力。语音资源不可与其他组件
音频、媒体或 PC 宿主服务混用。验收应覆盖进场、不同卡片、换牌和退出，并用目标设备
确认实际声音和语音对话的抢占行为。

## 历史包

在 Pet Manager 使用同一个「导入组件」入口选择旧 `.clawpkg`。导入沿用组件 ID 和原运行时声明，设备按原 ID 加载已有存档。


### 设备同步验收

Pet Manager 会按目标设备的握手能力检查下发资源。组件预览和本地包校验通过后，仍要在目标板上同步并确认设备清单出现新版本。旧固件的场景精灵图集是整份发送的，大小取决于解码后每像素三字节以及 USB 封包开销。需要较大的图集时，用支持 `p4-widget-files-v2` 的固件同步。

### 验收实体键和触屏

WASM 的动作名由设备 ABI 定义。`buttons.json.action` 使用 `lab.left`、`lab.right`、
`lab.up`、`lab.down`、`lab.a`、`lab.b`，显示文字写在 `label`。
用 `input button.sw1.short_press` 或 `input joystick.up` 从包里的映射开始回放。
新编译的小游戏逐个验证实体动作的结果。在输入前渲染一帧并用 `observe` 记录状态，
输入后再渲染一帧，然后检查 `appeared <刚出现的完整文案>`、
`pixel-changed <x> <y> <预期 RGB565 十六进制值>` 或 `slot-changed <槽位> <预期值>`。
旧回放中的数字键码必须对应一个实体绑定。固件派发实体动作事件（`event 4`）。

如果游戏提供触屏，给 `component.json` 增加 `"wasmTouch": true`，通过
`hachi_event` 处理画布触点。在 `game.trace` 中先用 `frame 0` 和 `text <首屏实际文案>`
检查首屏，再用 `observe`、`event 1 <x> <y>`、`event 3 <x> <y>`、`frame 0`
和上面的具体结果断言验证点按。静态画面可用 `unchanged` 检查非法触点。
拼图分别验证合法相邻图块、非法图块、撤回和通关。用最终包的实际首屏或关键画面制作封面。

回放开头可用 `seed-save <槽位> <值>` 模拟从已有存档启动。时钟默认未校时。
回放中用 `clock <UTC 毫秒> <时区偏移分钟>` 注入校时数据，用
`uv <状态 0/1/2> <UV 指数×100> <样本年龄毫秒>` 覆盖不可用、有效和过期样本。
桌面试玩可切换到未校时状态。WASM 音效为单声部，同次调用提交多个音符时播放最后一个。

## WASM 组件详情页通用配置（pc/wasm-config.json）

**核心原则：设备端独立运行仍是基础，PC 组件详情页配置是可选增强能力。**
组件必须自带默认值与设备端操作流程（如预设选项、设备端开关），即使完全不连电脑或旧固件未开启配置同步也能独立工作；对于小屏不方便编辑的详细参数（如自由输入中文昵称、多选短语、长文案、批量选项），可在 `runtime/widget.json` 声明 `"hachiCredentials": "component-vault-v1"`，并在包内新增独立文件 **`pc/wasm-config.json`**（**切勿写入 `runtime/widget.json`**，设备固件对 `widget.json` 顶层字段有严格白名单，且 `pc/*` 文件仅在 PC 端使用、安装时自动跳过，不占用设备 4KB 配置预算，完全兼容所有旧固件）：

```json
{
  "engine": "p4-wasm-config-v1",
  "title": "快捷配置（可选）",
  "note": "设备可独立运行；在此填写后保存将实时同步到设备。",
  "fields": [
    {"id": "nickname", "slot": 0, "type": "text", "label": "我的昵称", "maxBytes": 30},
    {"id": "phrases", "slot": 1, "type": "multi_select", "label": "常用语", "minSelect": 6, "maxSelect": 6,
     "options": [{"value": "0", "label": "想你了！"}]},
    {"id": "quiet", "slot": 2, "type": "toggle", "label": "勿扰模式", "default": false}
  ]
}
```

- 最多声明 8 个配置项，分别绑定组件专属 `component-vault-v1` 的 `slot`（`0–7`，每槽最多 512 字节 UTF-8）。
- 支持字段类型：`text`（明文 UTF-8，空字符串擦除槽位回退设备默认）、`select`（选项 `value`）、`multi_select`（逗号分隔 `value` 列表）、`toggle`（`"1"` / `"0"`）。
- PC 客户端在「组件详情页」自动按 `pc/wasm-config.json` 渲染通用表单，不按组件 ID 写特例；保存时先写本机缓存，并在设备通过 USB 或已配对 Wi-Fi 连接且宣告 `widgetWasmConfig="p4-wasm-config-v1"` 时实时下发到设备。
- WASM 在 `hachi_init` 与周期轮询中调用 `hachi_credential_read(slot, buf, cap)` 读取配置；设备端修改对应项时也可调用 `hachi_credential_write` 回写，保持双端同步。`pc/wasm-config.json` 不发送至设备，绝不阻断旧固件安装组件。


### 组件 USB 导航

先核对 `petui tool-info` 和目标设备 hello 的 `widgetUsbHid` 都为 `p4-confirmed-navigation-v1`。使用 ESP32-P4 原生 USB 数据口连接电脑。仅接 UART、Wi-Fi 或蓝牙时无法发送原生 HID 报告。

在 `buttons.json` 中声明单步操作，可参考下面的翻页器。

```json
[
  {"event":"button.sw1.short_press","control":"SW1","label":"上一页","action":"usb-hid.page-up"},
  {"event":"button.sw2.short_press","control":"SW2","label":"下一页","action":"usb-hid.page-down"}
]
```

只支持 SW1、SW2、SW3 的实体短按。全局返回键优先。每次请求都要等设备显示确认框，再短按 1 键或轻触确认。2 键或取消放弃请求。10 秒后、离开前台、切页或 USB 重连后重新请求。操作会作用于当前电脑焦点，先用空白文档或测试窗口验收。

允许的 `usb-hid.` 后缀为 `page-up`、`page-down`、`left`、`right`、`up`、`down`、`scroll-up`、`scroll-down`、`move-left`、`move-right`、`move-up`、`move-down`。方向键和翻页键单次按下后自动释放。滚轮每次一格，指针每次相对移动 12 单位。无任意按键、修饰键、文字、鼠标点击、按住连发或脚本接口。
