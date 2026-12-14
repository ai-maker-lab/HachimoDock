# 只读数值源与离线显示

`hachi_source.h` 使用设备现有的时钟、UV、天气和用量快照。每个字段持有一份清零的记录，只在 `hachi_frame` 中读取。打包工具会根据实际导入自动声明 `hachiHost`。同步前核验 `widgetWasmHost=hachi-host-v1`，并分别检查基础运行时、画布及数据源是否可用。这些接口不申请额外权限，也不接触位置坐标、密钥或服务请求。

## 一个带状态的数值标签

```c
#include "hachi_source.h"
#include "hachi_data.h"

static hachi_source_t temperature;

static void show_temperature(void) {
    int status = hachi_source_poll(&temperature, HACHI_SOURCE_TEMPERATURE, 0);
    if (status != HACHI_READY) {
        hachi_text(24, 24, 22, 0xd5dae5, "暂无实时数据", sizeof("暂无实时数据") - 1);
        return;
    }
    hachi_label_t line = {0};
    if (hachi_label_fixed(&line, temperature.value, temperature.decimals)
        && hachi_label_append(&line, " °C", sizeof(" °C") - 1))
        hachi_text(24, 24, 22, 0xf7fbff, line.bytes, line.length);
}
```

## 字段定义

下表省略 `HACHI_SOURCE_` 前缀。`value` 是 64 位有符号整数，`decimals` 给出显示的小数位数，`unit` 是 `HACHI_UNIT_*` 枚举。`received_ms` 为最后一次成功读取时设备的单调毫秒数，`time_ms` 见下表。两种时间不能直接相减。

| 字段 | value 与单位 | time_ms |
|---|---|---|
| UTC / OFFSET | Unix 毫秒 / 时区偏移分钟 | UTC 毫秒 |
| UPTIME | 本次启动后毫秒，允许为零 | 未提供 |
| UV | UV 指数 ×100，零有效 | 样本 UTC 毫秒 |
| TEMPERATURE / WIND | 摄氏度 ×100 / 米每秒 ×10，缺失风速不会显示为零 | 预报 UTC 毫秒 |
| CONDITION | 0–7 依次为未知、晴、多云、雨、雪、雾、雷暴、雨夹雪 | 预报 UTC 毫秒 |
| USAGE_TODAY / USAGE_MINUTE | 电脑当地日期内已知 token 总量 / 最近 60 秒增量 | 未提供 |

- 使用 `hachi_source_poll(&field, kind, keep_ms)`，返回 `HACHI_READY`、`HACHI_STALE` 或 `HACHI_UNAVAILABLE`。检查状态后再消费数据。仅把新鲜样本加入统计序列，同一时间戳的样本应去重。滑动窗口增量不能每帧累加。计数超过 `INT64_MAX` 时本接口拒绝转换，确需完整无符号范围时用 `hachi_agent_usage_read`。
- 默认传 0，宿主不可用时清除内容，`has_value` 为零。无法区分断网、授权撤销和数据缺失时用此方式。需要独立离线展示且已获相应授权时才传正数，单位为毫秒。仅当宿主明确返回不可用时，期限内会保留上次有效值，返回 `HACHI_STALE` 并置 `offline=1`，界面必须明确标注历史值。期限从上次成功读取算起，离线重复轮询不会续期。切换字段、时间倒退、无效值或已知风速缺失时不沿用缓存。退出或授权变化时调用 `hachi_source_forget(&field)`。没有自动写入存档。
- `hachi_source_age(&field, now_ms)` 的第二个参数是当前单调毫秒数。UV 从样本时间计龄，UTC 和 OFFSET 从上次校时计龄，其他字段从本地读取计龄。缺失、时间倒退或溢出返回 `UINT32_MAX`。天气的预报时间不等于实际采集时间，宿主没提供的样本时间无法从读取时间推断。
- 天气与 UV 依赖客户端已启用的位置共享及有效数据。持续展示时可每 1–5 秒读一次，未授权时保留本地控件与操作。UV 来自 Open-Meteo 的天气模型，展示时标明来源。UV 超过 30 分钟为过期，超过 60 分钟不可用，包括离线保留时段。

回放用 `weather 1700000000000 -275 4 0` 检查负温度和无风，用 `weather 0 0 0 65535` 检查离线。配合 `clock` 和 `uv` 验证零值、过期与恢复。真实连接、位置授权与时钟精度仍须实机核验。
