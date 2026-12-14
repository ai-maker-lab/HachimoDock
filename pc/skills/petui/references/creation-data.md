# WASM 数值序列和中文标签

`sdk/hachi_data.h` 用固定大小内存处理已经取得的数据。它不会自动联网、读取传感器或写入存档。数据来源与权限按对应设备能力确认。

## 环形窗口

```c
#include "hachi_data.h"
#include "hachi_draw.h"

static hachi_series_t series;

/* 仅在取得新样本时调用。示例选择在断流时清空，避免跨缺口连线。 */
void record_sample(int ready, int32_t hundredths) {
    if (ready) hachi_series_push(&series, hundredths);
    else hachi_series_clear(&series);
}

/* 在 hachi_frame 里传入同一绘图上下文。 */
int draw_measurement(hachi_draw_t *d) {
    static uint16_t pixels[96 * 24];
    int16_t points[HACHI_SERIES_CAPACITY];
    hachi_stats_t stats;
    if (!hachi_series_stats(&series, 12, &stats)) return 0;
    hachi_label_t label = {0};
    if (!hachi_label_append(&label, "均值 ", sizeof("均值 ") - 1) ||
        !hachi_label_fixed(&label, stats.mean, 2)) return 0;
    hachi_text(40, 60, 22, 0xf6fbff, label.bytes, label.length);
    int n = hachi_series_plot(&series, points, HACHI_SERIES_CAPACITY);
    return n < 2 || hachi_draw_sparkline(d, 40, 104, 96, 24, points, n,
                                        pixels, 96 * 24, 0x35dda2, 0x14233e);
}
```

- 零初始化的 `hachi_series_t` 保存 64 个有符号 32 位数，满时覆盖最旧项。`hachi_series_get(&series, index, &value)` 的 0 指最旧项，越界返回 0，不写结果。
- `hachi_series_stats` 取最近 n 个样本，未满则取已有项。空序列或 n 为 0 返回 0。结果含 `min`、`max`、`mean` 和 64 位的 `sum`、`change`（末项减首项）。均值向零取整。该窗口按样本数统计，时间间隔由调用者决定。
- `hachi_series_plot` 取不超过输出容量的最新数据，按从旧到新顺序归一化到 0–32767，常量序列输出全零。返回写入项数。曲线相对当前窗口缩放，固定量程图应按业务范围自行映射。
- `hachi_label_t` 每行最多 127 字节，另保留结尾零。`hachi_label_append` 接受有明确长度的单行 UTF-8，拒绝空输入、非法编码、ASCII 控制字符及超长写入。`hachi_label_fixed` 接收有符号 64 位整数和 0–9 位小数，例如 -75 和 2 输出 -0.75。失败时整次追加不生效，检查结果后再提交非空行。编码有效不代表板载字库覆盖。
