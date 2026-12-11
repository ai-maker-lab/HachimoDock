# PC 数据与设备表单

使用前请核对设备声明的能力。

## PC Fetch

`pc/application.json` 使用 `schemaVersion:1, engine:"pc-fetch-v1", service:"fetch"`，声明 `content`（1–4 个 source）和可选 `actions`。source 包含 `id,url,interval_sec,map`，可选 `method:"GET",headers,ttl_sec,max_bytes`。只接受 HTTPS 443、无账号密码、无 fragment、无凭证 query，响应最多 64 KiB，间隔至少 60 秒。

`map:{vars:{name:"/json/pointer"}}` 映射宿主变量，要求 `host:true`、通用变量绑定、无 tick/persist。每个宿主变量只允许一个来源写入；映射错误不以假数值替代。`map:{rows:{items:"/items",id:"/id",label:"/label",value:"/value"}}` 映射最多 20 行，runtime.data.source 为 `fetch.<id>`。id 截断后去重，文字按 UTF-8 字节边界截断。可选行字段是 value/detail/meta/tone。

包声明主机只代表请求权限。用户在现有 PC 应用面板的“网络来源白名单”表单配置精确主机；授权保存于包外组件状态目录的 `fetch-hosts.json`，空列表禁止联网。每次轮询和缓存输出复核授权，拒绝重定向、系统代理、非公网 DNS 解析，连接固定到已检查地址。没有包内脚本或凭证存储。

Rust `pc_fetch::parse_declaration` 做导入期结构检查；`pc_fetch::host::request` 接入 `component_app::request_validated` 的 fetch 分支。后台 worker 独立于串口 reader；最多 8 个实际 worker，取消但未退出的阻塞请求仍占一个槽位。必须有用户实际写入的 enabled=true 设置和允许主机；默认安装状态不构成后台启用，不扫描目录 autostart。隐藏/切组件/断线仅停止设备实例发布，PC 继续有界轮询与缓存；重新打开绑定新 epoch 并复用缓存。关闭应用面板不终止服务。显式停用、删除状态或包、声明/runtime 变更、主机授权失效或 PC 客户端真正退出才取消任务。阻塞请求取消后最多等待当前 HTTP 请求返回，不会把迟到结果写入新实例。DNS 系统解析本身不保证 15 秒内返回，因此工作线程槽位直到实际退出才释放。

结果提供 variables、data、values、ui。设备变量通过 `publish_fetch` 在实例校验后发送 app/snapshot，数据通过 widget/data；PC 面板轮询同一缓存。成功映射原子替换缓存；失败保留旧缓存，TTL 后不再提供旧变量并把行快照标记过期。手动 refresh 仍遵守网络最小间隔。

共享 Wi-Fi 快照通道可以承载已获准发布的 `fetch.*` 行快照。支持配对应用通道的双端还可通过 WiFi6 交换交互式实例事件与 `app/snapshot`。设备发起的 PC `data.refresh` 仍依赖 USB。设备直接刷新 `wifi.feed` 则由固件数据宿主处理。

## 页面、表单与展示

应用壳 `p4-app-shell-v1` 使用 quota v3 的 12 页。page 0、4、11 都是普通页，省略 page 才是所有页；legacy 包保留 page 4 通用语义。当前拒绝 shell+canvas，直到 canvas 内部页码统一。tab.next/tab.prev 或点击标签会切换根页并清空导航历史。

导航 `app-navigation-v1.json` revision 2 将深度从 8 增至 16；C、WASM bridge、JS 与 Python 同步。能力字符串不区分 revision，旧固件不能据此被宣传支持 16 层。

表单 v3 支持 1–4 个 ≤63 字节文本字段，numeric/latin/pinyin 键盘。预览执行同源 `pet_p4_form_v3.c` WASM，PC 文本输入只替换草稿，确认才提交。仅表单拥有的字段/草稿/键盘字符串按 63 字节约束；其他变量按 quota（v1 8/63、v2 16/63、v3 32/127）验证和保留。C v3 core 的索引空间为 32，实际表单角色最多 15 个。

`data-rows-v1` 支持过滤、选择和 selected-row 文本投影。`longtext-v1` 使用确定性中英文换行与 page_var/count_var；figure 投影为图片+说明。AppSurface 的真实入口已接入这些投影。`notify-v1` 的 USB reader→Tauri component-notify→AppSurface toast 已接入，设备入站 widget/notify 原有泡泡路径保留。固件已解析 runtime.notify 和 transition/tick.then 的 notify:true，成功执行后的通知在现有 host_process 阶段排出；失败分支、不可见实例、重载不发送。出站每组件 30 秒最多一条，传输失败不重放。统一构建及设备 HIL 尚未完成。
