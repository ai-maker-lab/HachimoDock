# Agent 接入与兼容说明

本页区分状态接收、设备气泡、语音草稿、确认发送和桌面对话切换。它描述当前适配实现，不表示每个 Agent 版本、操作系统与硬件组合均已完成实机验收。

| Agent | 状态与气泡 | 按键语音路径 | 集成说明 |
| --- | --- | --- | --- |
| ChatGPT（Codex） | 日志事件及独立会话显示 | macOS / Windows 可见输入框 | 目标为当前可见且可写的编辑器；统计事件不冒充新回复 |
| Claude | 日志和 Hook；授权请求另走独立通道 | macOS / Windows 可见桌面输入框 | 权限气泡与状态 Hook 分开处理；默认不代替用户批准工具操作 |
| MiMoCode | 插件提供标题、内容与状态 | macOS 当前终端光标；Windows 尚未实现 | Windows 不支持该语音路径；检测到程序不表示可输入 |
| OpenClaw | 网关事件 | 已有 Agent Bus 路由 | 显示可取得的会话状态，心跳不刷新气泡时间，断开连接不残留旧气泡 |
| WorkBuddy | 独立 Hook 和会话状态 | macOS / Windows 当前可见输入框 | 追加语音草稿、确认发送及 Skill 安装；不读取私有历史数据库 |
| Cursor | 独立 Hook 上报当前会话状态和工具进度 | 长按录入草稿，确认后由本机 Cursor Agent CLI 发送到所跟随的会话 | 语音需要已安装并登录 CLI，并已有可识别的会话；工具审批仍由 Cursor 处理 |
| DeepSeek Harness | 插件提供会话状态；与桌面输入通道独立 | macOS / Windows 当前可见输入框 | 无需输入配对码；需在 DeepSeek 打开目标对话；输入不可用或目标不唯一时停止 |
| OpenCode（V2） | 本地或远程事件流监控脚本上报会话状态 | 暂不支持按键语音输入 | 仅支持 OpenCode V2 事件流，可通过反向 SSH 隧道上报远程 Linux 会话 |
| Pi Coding Agent | 本机最近活跃会话的状态提示 | 只读，无语音输入或发送 | 每日 Token 纳入组件的 `agent.usage`，不提供订阅剩余百分比 |

### Pi 本地跟随

使用 Pi 默认的会话保存方式即可。生成本地会话后，在桌宠伙伴中重新扫描并跟随 Pi。桌面端支持 macOS、Windows、Linux，默认目录为 `~/.pi/agent/sessions`。自定义目录需为桌面端进程提供绝对路径环境变量 `PI_CODING_AGENT_DIR`，它指向包含 `sessions` 的目录。

跟随后 Rust 增量解析会话的 JSONL 记录，按电脑本地日期汇总 Pi 报告的用量。气泡只显示处理、调用工具、完成或错误等固定状态，不显示提示词、回复、路径和工具参数。组件取得所有来源的汇总值。取消跟随后停止监听。没有写入日志的会话无法跟随。

## 远程 Linux 接入（反向 SSH 隧道）

当 Claude Code 或 OpenCode V2 运行在远程 Linux 服务器、而 Pet Manager 与 ESP32-P4 连接在本地 macOS/Windows 时，可通过反向 SSH 隧道只上报**会话状态与气泡**。语音草稿注入与确认发送依赖本机桌面输入框，在远程模式下不可用；工具审批默认仍留在远程会话本地处理。

### 1. 准备最小权限凭据与 SSH 隧道

Pet Manager 启动后会在本机生成 `~/.claw-pet/bridge-runtime/hook.json`（含当前 `hookPort`，默认为 `23333`）与 `client.json`。**只复制 `hook.json`（切勿复制 `client.json`）**到远程 Linux 的同路径并限制权限为 `0600`：

```bash
# 本地查看实际 hookPort（通常为 23333）
node -p 'require(require("os").homedir()+"/.claw-pet/bridge-runtime/hook.json").hookPort'

# 将 hook.json 复制到远程 Linux 并收紧权限（每次重启桌面端重新生成新 epoch 时需同步一次）
ssh user@linux-host 'mkdir -p ~/.claw-pet/bridge-runtime && chmod 700 ~/.claw-pet/bridge-runtime'
scp ~/.claw-pet/bridge-runtime/hook.json user@linux-host:~/.claw-pet/bridge-runtime/hook.json
ssh user@linux-host 'chmod 600 ~/.claw-pet/bridge-runtime/hook.json'

# 建立反向 SSH 隧道（将远端 127.0.0.1:<hookPort> 转发回本机 Pet Manager）
ssh -N -R 23333:127.0.0.1:23333 user@linux-host
```

### 2. 复制两个适配器的公共依赖

从随包的 `bridge` 目录复制以下文件，保留相对目录结构。Linux 也要复制 `windows-acl.js`，公共模块会在启动时加载它。下列命令在本机的 `bridge` 目录执行，远端使用已安装 Node.js 的个人账户。

```bash
tar -cf - hooks/clawd-hook.js hooks/opencode-remote-monitor.js hooks/remote-bridge-config.js hooks/server-config.js hooks/process-tree.js packages/agent-session-bus/src/local-capability.js packages/agent-session-bus/src/adapters/windows-acl.js | ssh user@linux-host 'umask 077 && mkdir -p ~/.claw-pet/bridge && tar -C ~/.claw-pet/bridge -xf -'
```

### 3. 远程 Linux Claude Code Hook 接入

在远端 `~/.claude/settings.json` 的 Hook 命令中加上 `CLAWD_REMOTE=1`（可选 `CLAWD_BRIDGE_PORT=23333` 与 `CLAWD_HOST_PREFIX=devbox`）：

```bash
CLAWD_REMOTE=1 CLAWD_HOST_PREFIX=devbox node ~/.claw-pet/bridge/hooks/clawd-hook.js UserPromptSubmit
```

`CLAWD_REMOTE=1` 会跳过本机进程树 PID 采集、改用主机前缀标识远端会话；远程请求的单次超时参数为 1000 ms。隧道断开时，远端会话仍可继续。

### 4. OpenCode V2 事件流接入（本地或远程）

在运行 OpenCode V2 的机器上启动零依赖监控脚本（默认订阅 `http://127.0.0.1:4096/event`，支持 `--url`、`--port`、`--once` 与 `OPENCODE_SERVER_URL`）：

```bash
CLAWD_REMOTE=1 OPENCODE_SERVER_URL=http://127.0.0.1:4096/event \
  node ~/.claw-pet/bridge/hooks/opencode-remote-monitor.js
```

随后在 Pet Manager 首页的 Agent 列表中开启 **OpenCode** 即可在设备屏幕上跟随状态与气泡。

## 输入与确认

语音松开后先形成草稿，用户确认才请求发送。桌面辅助功能必须能定位目标窗口和真实编辑器；检测到程序、状态事件正常或系统权限已授予，都不能单独证明编辑器可写。

录音固定本次目标。编辑器不可用、目标变化、写入或提交结果未知时，本次操作停止，不自动重放，也不改用最近历史会话。下一次新录音独立处理。界面读到的占位提示不属于用户输入。

WorkBuddy 与 DeepSeek 的设备气泡选择不会切换其桌面对话；请先在应用中打开目标对话。MiMoCode Windows 的语音尚未实现，设备实时对话属于另一条能力路径。详见 [WorkBuddy](workbuddy.md)、[DSH](../../integrations/dsh-hachimodock/README.md)。

## 权限边界

确认发送语音不等于批准 Agent 的工具操作。Claude 默认权限 Hook 将决定权留给 Claude；只有显式配置的允许/拒绝策略才能返回相应决定，未知策略不会回退为允许。协议依据见 [Claude PermissionRequest 文档](https://code.claude.com/docs/en/hooks#permissionrequest-decision-control)。

状态摘要来自各适配器可取得的事件；缺失信息不应伪装成完整回复。反馈时说明 Agent 版本、系统、目标对话是否可见以及失败阶段，不公开会话正文、路径或凭据。

### MiMo Desktop 和 Hermes Agent

MiMo Desktop 和 MiMoCode 共用设备上的跟随选项。跟随桌面版时，客户端只读本机当前轮的公开回复，气泡依次显示「正在思考」、工具动作或进度文字、生成中的回复片段和最终回答摘要。没有可显示的最终正文时显示「已完成」。不显示内部推理、工具参数、执行结果或其他轮次的旧回答。命令行版继续通过 MiMoCode 插件提供状态、标题和内容，首次同步插件后需重新启动命令行会话。

Hermes Agent 在本地数据库建立后可选择状态跟随。自定义数据目录可通过启动环境中的 `HERMES_HOME` 指定。状态桥只读会话和消息的状态字段。
