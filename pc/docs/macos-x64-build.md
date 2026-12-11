# macOS x64（Intel）本地构建说明

## 为什么需要单独提供 FFmpeg 哈希

`pc/scripts/prepare-desktop-resources.mjs` 对正式发行平台（`macos-arm64`、`windows-x64`）强制校验已审计的 LGPL-only FFmpeg 8.1.3 二进制 SHA-256。在 Intel Mac 上直接执行构建时，因为仓库默认未内置 `macos-x64` 审计哈希，会提示缺少该目标的 FFmpeg 哈希。

本文给出与当前主线一致的 **FFmpeg 8.1.3（LGPL-only）** 可复现本地构建配方及 Intel Mac 自建步骤。正式发布包仍须由维护者独立审计并登记哈希，不得跳过 LGPL 源码包校验。

## 1. 本地复现 FFmpeg 8.1.3 运行时（LGPL-only）

```bash
# 下载锁定提交的官方 FFmpeg 8.1.3 源码包并核对 SHA-256
curl -L -o ffmpeg-8.1.3.tar.xz \
  https://api.github.com/repos/FFmpeg/FFmpeg/tarball/1041abdc962f4cc4f394aa8de9dc5236c0c3b9e7
shasum -a 256 ffmpeg-8.1.3.tar.xz
# 期望：99b393871f64a2d860587bcf0f9bdbf68b28693100b51c9dfdf3f37b604896a9

mkdir ffmpeg-8.1.3-src && tar xf ffmpeg-8.1.3.tar.xz -C ffmpeg-8.1.3-src --strip-components=1
cd ffmpeg-8.1.3-src
./configure --disable-gpl --disable-nonfree --enable-videotoolbox \
  --disable-ffplay --disable-doc --disable-debug --disable-x86asm
make -j4
shasum -a 256 ./ffmpeg
```

- 如已安装 `nasm`，可去掉 `--disable-x86asm` 启用汇编优化；不同 Xcode/clang 或编译参数会改变二进制哈希。
- 产出的 `./ffmpeg` 为 `Mach-O 64-bit executable x86_64`，包含 `h264_videotoolbox` 编码器，且不启用 GPL/nonfree。
- 同步准备 `ffmpeg.README`（记录上述 `--disable-gpl`、`--disable-nonfree`、`--enable-videotoolbox` 配置与 `h264_videotoolbox` 说明）以及源码包内的 `COPYING.LGPLv2.1`。

## 2. 构建 Intel Mac 桌面端

```bash
cd pc
export PET_MANAGER_TARGET_ARCH=x64
export PET_MANAGER_FFMPEG_BIN=/path/to/ffmpeg
export PET_MANAGER_FFMPEG_README=/path/to/ffmpeg.README
export PET_MANAGER_FFMPEG_LICENSE=/path/to/COPYING.LGPLv2.1
export PET_MANAGER_FFMPEG_SOURCE_ARCHIVE=/path/to/ffmpeg-8.1.3.tar.xz
# 填入上一步自行构建并核对的 64 位小写 SHA-256（仅对未入库审计表的 macos-x64 本地构建生效）
export PET_MANAGER_FFMPEG_LOCAL_SHA256=<你的64位sha256>

npm install
npm run build:mac
```

> 说明：`PET_MANAGER_FFMPEG_LOCAL_SHA256` 不会覆盖已登记审计哈希的 `macos-arm64` 或 `windows-x64`，且源码包 SHA-256、LGPL 元数据及 `Mach-O x86_64` 架构检查仍全程生效。
