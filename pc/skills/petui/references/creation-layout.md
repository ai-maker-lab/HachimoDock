# P4 自适应布局、中文排版与控件

在 C/WASM 中包含 `hachi_layout.h`。它依赖 `hachi_input.h`、`hachi_data.h` 与基础 `hachi.h`，使用现有原生画布和输入事件。使用 0.1.295 测试版时，把前三个扩展头文件一起放到 `app.c` 旁。下面的列表示例还用到了 `hachi_draw.h`。需要触屏时按[触控要求](creation-input.md)核验设备与回放。

## 可见行与选择

这个接入示例用 192 像素高的区域查看 15 项，拖动只预览，抬手才提交偏移。点击或 A 确认，方向键上下移动一项，左右翻一屏。实体键映射到 `lab.up`、`lab.down`、`lab.left`、`lab.right`、`lab.a`，按设备可用按键配置。动态内容变化时只需更换取数和行绘制逻辑。

```c
#include "hachi_layout.h"
#include "hachi_draw.h"

static hachi_list_t list;
static int chosen;

void hachi_init(void) {
    hachi_canvas640();
    hachi_list_set(&list, (hachi_box_t){16, 64, 608, 192}, 48, 15);
}

void hachi_event(int type, int a, int b) {
    int id = hachi_list_event(&list, type, a, b);
    if (id) chosen = id;
}

void hachi_frame(int ms) {
    hachi_input_tick(&list.input, ms);
    hachi_draw_t d = hachi_draw_begin();
    hachi_draw_rect(&d, 0, 0, 640, 480, 0x101826);
    hachi_box_t v = list.view;
    hachi_draw_clip(&d, v.x, v.y, v.w, v.h);
    int first, end;
    if (!hachi_list_range(&list, &first, &end)) return;
    if (!list.count) hachi_text(36, 76, 20, 0xffffff, "暂无项目", 12);
    for (int i = first; i < end; ++i) {
        hachi_box_t row;
        if (!hachi_list_row(&list, i, &row)) continue;
        hachi_draw_rect(&d, row.x, row.y, row.w, row.h - 2,
                        list.focus == i ? 0x275895 : 0x26354c);
        if (row.y < v.y || row.y + row.h > v.y + v.h) continue;
        hachi_label_t label = {0};
        if (hachi_label_append(&label, "项目 ", 7) && hachi_label_fixed(&label, i + 1, 0))
            hachi_text(row.x + 20, row.y + 10, 20, 0xffffff, label.bytes, label.length);
    }
    hachi_label_t result = {0};
    if (chosen && hachi_label_append(&result, "已选 ", 7) && hachi_label_fixed(&result, chosen, 0))
        hachi_text(36, 280, 20, 0xffdf97, result.bytes, result.length);
}
```

- 状态从零初始化。`hachi_list_set` 在初始化或重新绑定数据时调用，清除未完成的触点，尽量保留当前行。换页、重排、同位置内容变化时应重新绑定，重算业务选中项。用 `hachi_list_focus(&list, index)` 显示指定行。空表焦点为 −1。
- 行号从 0 起，激活的 ID 为行号加 1。列表参数允许 0–65535 行、行高 1 至视口高度。只记录视口、焦点、偏移和一份触控状态，实际条目由组件提供。数据量仍受模块和内存限制。
- `hachi_list_offset` 返回预览或已提交的偏移。`hachi_list_range` 返回含首不含尾的可见范围，包括露出一部分的行。`hachi_list_row` 返回原始行矩形。图形用裁切框约束，文字由宿主另行合成，只提交完全可见的文字。拖动结束若没有完整可见行，会将最近的行移入视口。
- 对话框等覆盖层出现前调用 `hachi_input_cancel(&list.input)`，每个事件交给最上层的一个交互对象。长按默认不确认。危险操作另加确认。

## 分配空间和管理焦点

`hachi_box_t` 的字段顺序为 `x,y,w,h`。布局区域必须完整落在 640×480 屏幕内。`hachi_box_hit(box, x, y)` 采用左闭右开、上闭下开。同一份矩形用于绘制和命中。下例把顶部和底部高度固定，中间自动占剩余空间，再生成两列三行的按钮位置。

```c
#include "hachi_layout.h"

int make_buttons(hachi_box_t *buttons, hachi_controls_t *group) {
    const hachi_track_t tracks[] = {{48, 0}, {120, 1}, {48, 0}};
    hachi_box_t panels[3];
    if (!hachi_flex((hachi_box_t){16, 16, 608, 448}, HACHI_COLUMN, 8, tracks, 3, panels))
        return 0;
    for (int i = 0; i < 6; ++i)
        if (!hachi_grid(panels[1], 2, 3, 8, i, &buttons[i])) return 0;
    return hachi_controls_set(group, 6, 2, 0x3b); /* 暂停第三项 */
}
```

- `hachi_flex` 支持 `HACHI_ROW` 横排、`HACHI_COLUMN` 纵排，1–32 段。每段先分配最小尺寸 `min_px`（至少 1），其余空间按 `grow` 权重分配。全为零权重时靠前排列。输出数组由调用方提供，每段一个矩形。空间不足返回 0，输出保持不变。
- `hachi_grid` 传入列数、行数、间距和从零起的行优先索引。按累计边界分配余数。格子可以再次作为布局区域。
- `hachi_controls_t` 从零初始化。绑定时传入控件数、列数和可用位掩码，最低位对应第一项。禁用项不会激活或接收焦点。`hachi_controls_event(&group, type, a, b, hit)` 的 `hit` 为命中的一基 ID，空白为 0。按方向键在本行或本列跳过禁用项。点击或 A 返回激活 ID，其余返回 0。每帧用 `hachi_input_tick(&group.input, ms)` 推进。`hachi_controls_flags(&group, index)` 可组合 `HACHI_PRESSED`、`HACHI_FOCUSED` 和 `HACHI_DISABLED` 供按钮、选项卡与开关绘制。业务值由组件保存。

## 中文测宽、换行与省略

- `hachi_text_width(src, bytes, px)` 返回排版宽度，失败返回 −1。采用当前 P4 WASM 绘制路径的 16 像素字形推进量、相邻字距和字号缩放，最后向上取整。字号 12–48，单次输入最多 256 字节。测量的是画笔移动量，边缘抗锯齿另留少量空间，字库覆盖须另验。
- `hachi_text_fit(&label, src, bytes, px, width)` 将单行文字放进 `hachi_label_t`。完整返回 1，尾部替换为 `...` 返回 2。无可用宽度、输入为空、超过 256 字节或 UTF-8 无效时返回 0，标签不变。每次最多输出 127 字节。
- `hachi_text_wrap(&label, src, bytes, px, width)` 读取下一行，返回消费的字节数，包含遇到的 LF 或 CRLF。若结果为 0 请停止并处理无效输入或过窄行。正数结果允许空行，空行只增加纵坐标。按 Unicode 码点切分并尽量避免常用中文标点出现在行首。组合字形及复杂文字须另行预排。
- 传入的 `bytes` 必须是当前可读的实际字节数，不包含终止零。`width` 范围为 1–640。长文按页预排并缓存，不要每帧扫描所有行。每次回调最多 40 条文字，字符数乘字号平方的累计值不超过 240000，仍须验收指令预算。

## 同一滚动交互的声明式写法

对于条目已知、离散步进的页面，可直接用既有 `surface` 视口。这里仅展示上述第 5 项的定义，其他项按行高继续排布。向上滑动和向下按键都可把 `scroll` 增加 48，反向减少 48，范围 0–528。把 `item.5` 在运行清单中声明为对应的选择动作。

```json
{
  "engine": "p4-app-surface-v1",
  "graphics": "p4-app-graphics-v1",
  "bindings": "p4-variable-bindings-v1",
  "background": 0,
  "viewport": {"engine":"p4-app-viewport-v1","x":16,"y":64,"w":608,"h":192,"content_height":720,"offset_var":"scroll"},
  "elements": [
    {"type":"button","in_view":true,"x":0,"y":192,"w":608,"h":48,"color":8620,"foreground":65535,"font_size":20,"text":"项目 5","action":"item.5"}
  ]
}
```

需同时核验 `widgetAppViewport`、图形、变量绑定、`p4-input-v1`，声明 `scroll` 整数变量及对应的 transition、滑动和按键动作。路径和配额见随包 PetUI 的 `references/app-viewport.md`、`references/input-policy.md`。要让方向键改变表单焦点并确认/取消草稿，按 `references/app-form.md` 协商表单能力。声明式页面使用实际声明的节点，不会自动执行 C 控件或动态创建额外节点。
