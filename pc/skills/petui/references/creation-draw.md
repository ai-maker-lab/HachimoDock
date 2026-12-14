# WASM 原生画布绘图

`sdk/hachi_draw.h` 用现有的 `hachi_rect` 和 `hachi_blit` 绘制几何形状与数据曲线。适合可滚动的仪表面板、进度刻度、触控绘图和随数据变化的图层。按 [WASM 组件](hachiapp.md#原生画布与文字层) 在 `hachi_init` 里调用 `hachi_canvas640()`，同步前核验 `widgetWasm` 与 `widgetWasmCanvas`。无需新增设备字段。精细静态背景和角色仍优先预制为素材。

## 组合图层

在每次 `hachi_frame` 开始创建一份上下文，所有图层共用它。以下函数接收已经取得的样本。无数据时只绘制底板，调用方可用 `hachi_text` 标注缺测。趋势线使用静态工作区，避免占用 16 KiB 栈。

```c
#include "hachi_draw.h"

static int panel(hachi_draw_t *d, const int16_t *samples, int count, int marker_x) {
    static uint16_t scratch[96 * 24];
    if (!hachi_draw_round_rect(d, 24, 48, 264, 112, 12, 0x153443)) return 0;
    if (count < 2) return 1;
    if (!hachi_draw_sparkline(d, 40, 68, 96, 24, samples, count,
                              scratch, 96 * 24, 0x51efbb, 0x153443)) return 0;
    hachi_draw_clip(d, 40, 112, 232, 16);
    int ok = hachi_draw_rect(d, 40, 119, 232, 2, 0x52748a) &&
             hachi_draw_disk(d, marker_x, 120, 6, 0xffbf66);
    hachi_draw_clip(d, 0, 0, HACHI_WIDTH, HACHI_HEIGHT);
    return ok;
}
```

在帧函数内用 `hachi_draw_t d = hachi_draw_begin();` 初始化，再调用 `panel(&d, samples, count, marker_x)`。坐标使用原生 640×480 像素，颜色使用 `0xRRGGBB`，屏幕最终显示 RGB565。各次调用按顺序覆盖，文字层由宿主最后合成。

## 接口与边界

下表省略第一个参数 `hachi_draw_t *d`。各图形返回 1 表示已提交或全部被裁掉，返回 0 表示参数无效或当前绘图预算不足。失败的单个图形不会提交一部分，先前画好的图形仍在。组合多个操作时应处理失败，并在回放中覆盖最密集的画面。

| 接口 | 约束与成本 |
|---|---|
| `hachi_draw_clip(x,y,w,h)` | 以屏幕为界替换裁切区，左、上闭合，右、下不含。无效尺寸返回 0 并置空。恢复全屏用 `0,0,640,480`。只影响本上下文后续图形。 |
| `hachi_draw_rect(x,y,w,h,rgb)` | 正宽高的实心矩形。可见时 1 次调用。 |
| `hachi_draw_round_rect(x,y,w,h,r,rgb)` | 实心圆角矩形，半径 0–63，宽高都要大于 `2*r`。相邻等宽行会合并，最多 `2*r+1` 次。 |
| `hachi_draw_disk(cx,cy,r,rgb)` | 实心圆，半径 0–63，覆盖从中心距离不超过 r 的整数像素。半径 0 可画单点。 |
| `hachi_draw_line(x0,y0,x1,y1,rgb)` | 单像素直线，含两端，端点坐标为有符号 16 位整数。水平、垂直线各用 1 次，斜线按可见短轴跨度加 1 计次。斜向整屏长线可能超过 128 次，应改用预制素材或局部缓冲。 |
| `hachi_draw_gradient(x,y,w,h,top,bottom,bands)` | 竖直线性色带，2–64 档且不超过高度。每个可见色带 1 次，裁切时保留色带位置。 |
| `hachi_draw_sparkline(x,y,w,h,values,count,scratch,capacity,fg,bg)` | 单次提交不透明的趋势图。宽 2–256，高 2–128，总面积至多 4096 像素。传入 2 到 w 个等间隔 `int16_t` 样本，最高点在顶端，最低点在底端，常量序列居中。按本组极值自动缩放。 |

趋势图的 `scratch` 为调用方提供的连续 `uint16_t` 数组，`capacity` 单位为像素，至少容纳裁切后可见面积。建议按 `w*h` 分配。样本与工作区不能重叠。两次调用之间可以复用同一工作区。需要固定纵轴或叠加透明折线时，先按自己的值域映射坐标，再逐段调用 `hachi_draw_line`。

## 验收

固件每次回调最多接受 128 次图形操作，重复覆盖的面积累计计算，上限 1,228,800 像素。`d.ops` 与 `d.area` 记录这份上下文已用和已预留的数量。混用精灵、3D 或原始绘图接口时，先用 `hachi_draw_reserve(&d, 次数, 像素数)` 预留这些直接调用的成本，返回 0 时不要下发。不要重置上下文绕过计数。

每次回调还受 160,000 条指令约束。趋势图即使仅提交 1 次也要逐像素生成。先从 96×24 开始，按需要增大，检查最坏数据与快速输入下的最终模块。使用 [同源 WAMR 检查和回放](hachiapp.md#wasm-执行预算验收)，真机另核对像素、流畅度和触点。
