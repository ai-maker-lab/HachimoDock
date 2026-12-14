# WASM 时间轴、关键帧与平滑过渡

用 `sdk/hachi_motion.h` 驱动位置、仪表、调色、精灵帧或页面切换。它在组件内部做整数计算，沿用 [WASM 画布和预算](hachiapp.md#wasm-执行预算验收)，无需额外宿主导入、堆内存或固件字段。声明式场景的 [运动规则](motion.md) 单独协商。

## 让多个属性共用一个时钟

下面的片段用同一条时间轴控制位置和颜色。每趟 900 ms，前 200 ms 加速，后 700 ms 减速，到端点折返。一个回调只推进同一条时间轴一次。按[实体键约定](hachiapp.md#验收实体键和触屏)绑定 `lab.a` 暂停或继续、`lab.b` 反向。

```c
#include "hachi_motion.h"

static hachi_timeline_t line;
static const hachi_keyframe_t x_keys[] = {
    {  0,  24, HACHI_EASE_IN},
    {200, 144, HACHI_EASE_OUT},
    {900, 552, HACHI_EASE_LINEAR}
};

void hachi_init(void) {
    hachi_canvas640();
    hachi_timeline_start(&line, 900, HACHI_MOTION_PINGPONG);
}

void hachi_event(int type, int key, int unused) {
    (void)unused;
    if (type != HACHI_KEY_DOWN) return;
    if (key == HACHI_A) hachi_timeline_pause(&line, !line.paused);
    if (key == HACHI_B) hachi_timeline_reverse(&line);
}

void hachi_frame(int elapsed_ms) {
    uint32_t dt = hachi_motion_elapsed(elapsed_ms);
    uint32_t t = hachi_timeline_advance(&line, dt);
    uint32_t rgb = hachi_lerp_rgb(0x1976cf, 0xff8938, hachi_ease(HACHI_EASE_SMOOTH, t));
    int32_t x;
    if (hachi_keyframes(x_keys, 3, line.time_ms, &x))
        hachi_rect(x, 216, 64, 48, (int)rgb);
}
```

- `HACHI_MOTION_ONCE` 到端点停止，`hachi_timeline_finished(&line)` 可判断是否完成。`HACHI_MOTION_LOOP` 按周期取余，正好走完一圈时回到 0。需看见终点时选单次、往返或在循环末尾加一段保持。零时长直接完成，进度为 65536，时间位置为 0。
- `hachi_timeline_pause(&line, 1)` 暂停，传 0 继续。`hachi_timeline_reverse(&line)` 在当前点切换方向，暂停状态不变。`hachi_timeline_seek(&line, ms)` 定位到指定毫秒，超出时长会定位到末端，不改变暂停状态。用 `hachi_timeline_progress(&line)` 读取当前进度。
- `hachi_motion_elapsed` 只用于解码帧参数，会移除续帧标志。P4 与同源检查器单次最多传入 80 ms，长帧后动画可能慢于真实时间。分批绘图要让各批共享同一次采样结果。需要精确计时时另核对并使用 [单调时钟](hachiapp.md#wasm-宿主能力)，直接把非负毫秒差传给推进函数。
- 进度范围为 0 到 `HACHI_MOTION_ONE`（65536）。`hachi_lerp(a, b, t)` 插值有符号 32 位数，四舍五入，半单位向远离零的方向取整。`hachi_lerp_rgb` 分别插值 `0xRRGGBB` 三个通道。
- 每次采样接受 1 到 32 个关键帧，时间按毫秒严格递增。长时间轴可按段选取关键帧表，多条轨道可共享同一位置。每次调用会核对整个传入表，复杂组合须实测回调预算。每项依次写时间、整数值、到下一帧的曲线。支持 LINEAR 匀速、IN 加速、OUT 减速、SMOOTH 平滑启停、STEP 保持到下一个点，均带 `HACHI_EASE_` 前缀。轨道外保持最近端点。传入真实数组长度，数量、顺序或曲线非法时返回 0 且不写输出。

## 目标频繁变化时

在数据到达、滑杆更新或按钮事件中调用 `hachi_tween_to`。新目标从当前显示值起步，重复传同一目标保留已有过渡。时长设为 0 可直接设置初始值或立即到达目标。

```c
static hachi_tween_t meter;  /* 静态变量初始值为零 */

/* 在输入或数据更新时设定经过校验的目标。 */
void meter_update(int32_t target) {
    hachi_tween_to(&meter, target, 240, HACHI_EASE_OUT);
}

/* 在 hachi_frame 内调用一次，使用返回值绘制。 */
int32_t meter_frame(uint32_t dt) {
    return hachi_tween_advance(&meter, dt);
}
```

需要重复读取当前值时调用 `hachi_tween_value(&meter)`。让业务状态保存真实目标，显示值仅用于过渡。用最终 WASM 回放首帧、暂停、反向和过渡中改目标，检查关键像素与执行预算；实机另验流畅度。
