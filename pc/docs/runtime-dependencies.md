# 原生运行时依赖 / Native runtime dependencies

请先按 [PC 构建说明](../README.md)准备四套固件和两份 npm 依赖。以下命令在 `pc/` 下执行。构建过程不需要云服务 Key。运行语音识别或形象生成时，用户可自行在客户端配置服务。

## 取得可分发的运行时

打包脚本按可执行文件的 SHA-256 校验[官方 Node.js 26.13.1](https://nodejs.org/dist/v26.13.1/) 和 FFmpeg 8.1.3。请使用目标平台的可重定位文件。依赖本机 Homebrew 库的 Node 无法随应用分发。

macOS arm64 和 Windows x64 可直接复用 [v0.1.372 公开安装包](https://github.com/ai-maker-lab/HachimoDock/releases/tag/v0.1.372) 内的运行时。请在干净目录解包，先按[发布清单](../../latest-release.json)或该版本 Release 的摘要校验下载文件，无需启动旧客户端。只取下表所列文件，其他内容使用当前源码和锁文件生成。Intel Mac 的 FFmpeg 另见 [x64 构建说明](macos-x64-build.md)。

- macOS 挂载 DMG，资源根目录为 `Hachimodock.app/Contents/Resources`。
- Windows 使用已安装客户端的程序目录，或用 7-Zip 解开定制 NSIS 安装器，取解包目录中的 `$PLUGINSDIR/payload`。PowerShell 和 shell 中请按字面量保留 `$`。

| 构建环境变量 | 相对资源根目录的路径 |
| --- | --- |
| `PET_MANAGER_NODE_BIN` | `bridge/runtime/node` 或 `bridge/runtime/node.exe` |
| `PET_MANAGER_FFMPEG_BIN` | `tools/ffmpeg` 或 `tools/ffmpeg.exe` |
| `PET_MANAGER_FFMPEG_README` | `tools/ffmpeg.README` |
| `PET_MANAGER_FFMPEG_LICENSE` | `tools/ffmpeg.LICENSE` |
| `PET_MANAGER_FFMPEG_SOURCE_ARCHIVE` | `tools/source/ffmpeg-8.1.3.tar.xz` |
| `PET_MANAGER_ZLIB_LICENSE` | `tools/zlib.LICENSE`，仅 Windows |

`prepare-desktop-resources.mjs` 会检查二进制架构、摘要、授权说明、源码归档和依赖清单。生成文件位于 `src-tauri/generated-runtime/`。自建 FFmpeg 请按随包 README 使用对应源码和完整构建参数，独立核对 LGPL 配置和产物，再更新审核摘要。保留来源与许可校验。

## macOS 与交叉构建的资源设置

先把 `RESOURCES` 设为上面目标平台的资源根目录绝对路径，`TARGET` 设为 `macos` 或 `windows`。以下示例适用于 macOS shell。

```sh
export PETUI_MIRUI_STACK=1
export PET_MANAGER_FFMPEG_README="$RESOURCES/tools/ffmpeg.README"
export PET_MANAGER_FFMPEG_LICENSE="$RESOURCES/tools/ffmpeg.LICENSE"
export PET_MANAGER_FFMPEG_SOURCE_ARCHIVE="$RESOURCES/tools/source/ffmpeg-8.1.3.tar.xz"
if [ "$TARGET" = windows ]; then
  export PET_MANAGER_NODE_BIN="$RESOURCES/bridge/runtime/node.exe"
  export PET_MANAGER_FFMPEG_BIN="$RESOURCES/tools/ffmpeg.exe"
  export PET_MANAGER_ZLIB_LICENSE="$RESOURCES/tools/zlib.LICENSE"
else
  export PET_MANAGER_NODE_BIN="$RESOURCES/bridge/runtime/node"
  export PET_MANAGER_FFMPEG_BIN="$RESOURCES/tools/ffmpeg"
fi
```

`PETUI_MIRUI_STACK=1` 会让 [PetUI 工具准备脚本](../scripts/prepare-petui-runtime.mjs) 构建与固件配套的 WASM 检查器及 `mirui-pack-stack`。首次构建会下载固定版本的 WASI SDK、WAMR、Mirui 和目标所需运行库。请准备 CMake、tar、Python 3.12+ 和 rustup 管理的 Rust 1.97.0。需要指定 Python 时设置 `PETUI_PYTHON`。预置的 H.264 形象、声音和内置组件来自本次源码。

构建 Apple silicon 版请安装 Xcode Command Line Tools 并运行 `npm run build:mac`。默认产物在 `src-tauri/target/release/bundle/` 下。此步骤不包含 Apple 公证。

### 在 macOS 生成定制 Windows 安装器

请准备 `cargo-xwin` 及可用的 Windows SDK 与 MSVC 库、LLVM 的 `clang-cl` 与 `lld-link`、MinGW-w64 的 x86_64 工具链、PowerShell 7 和 NSIS 3。Windows 主程序使用 MSVC 目标，交叉编译的 PetUI 检查器使用 GNU 目标。运行下面的命令前还需完成以下设置。

- `PET_MANAGER_WINDOWS_ACL_CXX` 指向 `clang-cl`。为它配置 Windows SDK 与 MSVC 的 `INCLUDE` 和 `LIB`，以生成独立的 ACL 校验工具。
- `HACHIMODOCK_NET48_NUPKG` 指向 [Microsoft.NETFramework.ReferenceAssemblies.net48 1.0.3](https://api.nuget.org/v3-flatcontainer/microsoft.netframework.referenceassemblies.net48/1.0.3/microsoft.netframework.referenceassemblies.net48.1.0.3.nupkg) 本地归档。语音辅助库的[编译脚本](../scripts/build-voice-uia.ps1)会验证归档摘要。请在编译 Windows 主程序之前生成该库，以便把对应的 DLL 摘要写进主程序。
- `pwsh` 与 `makensis` 不在 PATH 时可设置 `HACHIMODOCK_PWSH` 与 `MAKENSIS_BIN`。若已有核实过的 Microsoft WebView2 引导程序，可设置 `PET_MANAGER_WEBVIEW2_BOOTSTRAPPER` 指向本地文件，否则打包时从 Microsoft 下载。

```sh
rustup target add x86_64-pc-windows-msvc
rustup target add --toolchain 1.97.0 x86_64-pc-windows-gnu
npm run build:win:portable
npm run bundle:win:cross
```

第一条 npm 命令负责编译应用和辅助工具。确认成功后再执行第二条，它将生成定制 NSIS 安装器，默认输出到 `src-tauri/target/x86_64-pc-windows-msvc/release/bundle/nsis/`。如果设置了 `CARGO_TARGET_DIR`，两步请使用相同的绝对路径。

## 在 Windows x64 本机构建

使用已加载 MSVC x64 编译环境的开发者 PowerShell，安装 WebView2 和 .NET Framework 4.x 相关工具。在 PowerShell 里将 `$Resources` 设为 Windows 资源根目录绝对路径，再执行以下命令。

```powershell
$env:PETUI_MIRUI_STACK = '1'
$env:PET_MANAGER_NODE_BIN = Join-Path $Resources 'bridge/runtime/node.exe'
$env:PET_MANAGER_FFMPEG_BIN = Join-Path $Resources 'tools/ffmpeg.exe'
$env:PET_MANAGER_FFMPEG_README = Join-Path $Resources 'tools/ffmpeg.README'
$env:PET_MANAGER_FFMPEG_LICENSE = Join-Path $Resources 'tools/ffmpeg.LICENSE'
$env:PET_MANAGER_FFMPEG_SOURCE_ARCHIVE = Join-Path $Resources 'tools/source/ffmpeg-8.1.3.tar.xz'
$env:PET_MANAGER_ZLIB_LICENSE = Join-Path $Resources 'tools/zlib.LICENSE'
npm run build:win
```

此命令使用 Tauri 自带的 NSIS 和 MSI 打包流程。验证正式版 Windows 的升级、独立安装目录和卸载行为时，请使用上一节的定制安装器。

## 定制 NSIS 安装器的资源与行为

Windows cross NSIS 安装包还需携带 DeepSeek Harness 集成资源 `dsh-bridge/`。
Windows 安装器使用带资源摘要的图标文件创建桌面与开始菜单快捷方式，升级后通知 Explorer 刷新这些路径。

Windows 交叉打包的 NSIS 安装器会在写入前校验整包清单，写入后核对文件摘要。程序文件、安装记录和新包中的 Node 及联动资源完全一致时，原地升级会保留这些运行文件。

安装时会检查当前用户会话中的桌面实例和安装目录下的程序。即使选了不同安装目录，旧客户端仍在托盘运行时也需要先从托盘退出，再点击「重试」。关闭窗口可能让客户端继续在后台运行。安装器不会强制终止进程。

客户端退出后，如文件仍被占用或安装记录损坏，安装器可改用当前用户程序目录下的新目录，保留旧文件和用户数据。新版通过校验后才切换安装记录、快捷方式和归属明确的开机启动项。安装完成页启动前会再次核对运行状态、安装目录和版本。若任务栏固定图标仍指向旧版，请从开始菜单打开新版并核对左上角版本号。

独立安装需要额外磁盘空间。磁盘空间不足、写入受限或包校验失败时，安装器会报告失败。卸载只处理当前登记的目录，占用解除后可重试。缺少 WebView2 运行时时，需要联网完成引导安装或提前安装 WebView2。

`scripts/build-windows-nsis-cross.mjs` 直接读取 `src-tauri/tauri.conf.json` 的
逐文件映射，完整复制桥接代码、Windows ACL 辅助脚本、内置 js-yaml 及其许可，
不复制整个集成源码目录或测试、用户配置。打包前检查全部映射源文件存在，
复制后逐字节核对，并把所有目标文件纳入必要资源检查；缺失或不一致会阻止封包。
以后新增 DSH 随包文件应更新 Tauri 映射，cross NSIS 会自动采用同一清单。

电脑状态组件使用 `sysinfo`（锁定版本见 Cargo.lock），只启用 system/network 功能；只刷新 CPU、内存与网络计数，不枚举进程、用户名、主机名或文件。上游接口说明见 [System](https://docs.rs/sysinfo/0.39.6/sysinfo/struct.System.html) 与 [Networks](https://docs.rs/sysinfo/0.39.6/sysinfo/struct.Networks.html)。其 MIT 版权声明随 macOS / Windows 安装资源的 `licenses/sysinfo-LICENSE.txt` 一起保留。

Windows 交叉打包会先按工厂配置核对暂存目录的内置组件，拒绝缺失项、多余项和标识不符的包。生成 NSIS 安装器前还会核对四个 OTA 文件、各板版本、构建号及目标批次的 SHA-256。
