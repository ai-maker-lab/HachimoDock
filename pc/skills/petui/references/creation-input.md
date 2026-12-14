# WASM 单指操作与实体键

用 `sdk/hachi_input.h` 把拖动、滚动、滑动切页或按住后松开用于工具、数据面板、画布等组件。使用前按 [WASM 组件](hachiapp.md#wasm-组件) 初始化 640×480 画布，检查 `widgetWasm` 和 `widgetWasmCanvas`。触控需要实际设备的 `widgetPointer="p4-pointer-v1"` 与 `touchInput.ready=true`。在 `component.json` 声明 `"wasmTouch": true` 并提供触点回放。这个字段让构建工具检查回放，不能据此判断目标设备有触控。保留必要的实体键操作路径。不要把这套 C 接口写进声明式 surface。

## 滑杆和步进

一块画布用一份清零的 `hachi_input_t`。传入当前坐标命中的正整数控件 ID，空白传 0。矩形按左闭右开、上闭下开判断，重叠时优先判断最上层可交互控件。按下时捕获 ID，拖过其他控件不会改选。下例把整个 201×48 区域的横轴映射到 0–100。用 `buttons.json` 把左右键分别绑定到 `lab.left` 和 `lab.right`。

```c
#include "hachi_input.h"

static hachi_input_t pointer;
static int value;

void hachi_event(int type, int a, int b) {
    int hit = hachi_input_hit(a, b, 40, 60, 201, 48) ? 1 : 0;
    int action = hachi_input_event(&pointer, type, a, b, hit);
    if (action == HACHI_INPUT_KEY) {
        int by = pointer.key == HACHI_LEFT ? -1 : pointer.key == HACHI_RIGHT ? 1 : 0;
        value = hachi_input_step(value, by, 0, 100);
    } else if (pointer.id == 1 && (action == HACHI_INPUT_TAP || action == HACHI_INPUT_HOLD ||
                                  action == HACHI_INPUT_DROP || action == HACHI_INPUT_SWIPE)) {
        value = hachi_input_value(pointer.x, 40, 201, 0, 100);
    }
}

/* 在 hachi_frame 开头调用，用返回值绘制滑杆。 */
static int slider_frame(int elapsed_ms) {
    hachi_input_tick(&pointer, elapsed_ms);
    return pointer.active && pointer.id == 1
        ? hachi_input_value(pointer.x, 40, 201, 0, 100) : value;
}
```

`hachi_input_value(pixel, origin, length, first, last)` 对齐首尾像素并夹紧越界值，按最近整数舍入，恰好一半时向 last 舍入。首尾可反向，例如纵向温度条从上到下映射到 50 至 −20。长度不足两像素时返回 first。`hachi_input_step` 对加减结果限幅。

## 选择动作

每个事件只返回一个动作。下表省略 `HACHI_INPUT_` 前缀。

| 动作 | 行为 |
|---|---|
| PRESS | 在有效控件上按下。记录原值、滚动偏移等起点。 |
| DRAG | 相对按下点的横向或纵向位移达到 8 px，之后即使移回原点也保持拖动态。 |
| TAP / HOLD | 未进入拖动且在原控件松手。按住累计达到 500 ms 返回 HOLD，其余返回 TAP。 |
| SWIPE / DROP | 拖动后松手。300 ms 内主轴位移至少 48 px 且至少为副轴的 1.5 倍时返回 SWIPE，`direction` 是 `HACHI_LEFT/RIGHT/UP/DOWN` 之一，其余返回 DROP。 |
| CANCEL | 触控取消、坐标越界、未拖动而在别处松手、已有捕获时重新按下空白。丢弃预览。 |
| KEY | 已绑定的 `HACHI_KEY_DOWN`，读取 `key`（1–6）。不依赖实体松键事件或 SELECT。 |
| NONE | 无捕获的移动或松手、尚未达到拖动阈值的移动、其他事件。 |

- 滚动列表在 PRESS 保存偏移 `base`。预览和松手均使用 `hachi_input_scroll(base, pointer.dy, content_height, view_height)`，指向上拖时偏移增大。横向改用 `dx`。内容不足一屏或视口长度非正时返回 0。只在 DROP 或 SWIPE 提交偏移，TAP 可打开原行。布局和裁切由组件负责。
- `x/y` 是当前位置，`dx/dy` 一直相对按下点，松手仍有效。P4 会合并重复 MOVE，队列忙时可能丢事件。用 UP 所带的末次坐标计算结果，不能只靠累加 MOVE。没有中间事件也可能直接得到 SWIPE 或 DROP。
- 切换页面、控件消失或数据重排前调用 `hachi_input_cancel(&pointer)`。新的有效 DOWN 或实体动作会直接替换旧捕获。按压效果、拖动位置等预览应由 `active` 派生，取消或丢失松手时不能靠超时提交。危险操作需要另行确认。
- 每个 `hachi_frame` 调用一次 `hachi_input_tick`，会去掉分批绘制标志。`ms` 按帧累计，最大 65535。P4 和回放器每次最多传入 80 ms，不能用作精确墙钟。按住时可用 `active && !dragging && ms >= HACHI_INPUT_HOLD_MS` 显示提示，松手时才判断 HOLD。

[输入回放](hachiapp.md#验收实体键和触屏) 至少覆盖点按、跨控件拖动、取消和实体键替代操作。长按测试在 DOWN 与 UP 间插入多次 `frame 80`，单条 `frame 500` 不足以触发。实机另验触点精度和响应速度。
