"""A recording owns one accessible editor until release. No global key injection."""
import json
import sys
import uuid
from collections import deque

import gi

gi.require_version("Atspi", "2.0")
from gi.repository import Atspi

APPLICATIONS = {
    "codex": {"codex", "chatgpt"},
    "claude-code": {"claude", "claude desktop"},
    "trae": {"trae", "trae cn"},
    "qoder": {"qoder cn", "qoder"},
    "mimocode": {"xiaomi mimo"},
    "antigravity": {"antigravity"},
    "deepseek-harness": {"deepseek harness", "deepseek"},
    "devin": {"devin"},
}
EDITORS = ("message", "prompt", "chat input", "ask anything", "发送消息", "输入消息", "输入问题")
SEND = {"send", "send message", "send prompt", "发送", "发送消息"}


class ComposerError(Exception):
    pass


def children(node):
    for index in range(min(node.get_child_count(), 256)):
        child = node.get_child_at_index(index)
        if child is not None:
            yield child


def descendants(root):
    pending = deque([root])
    seen = set()
    while pending:
        node = pending.popleft()
        if node in seen:
            continue
        seen.add(node)
        if len(seen) > 1800:
            raise ComposerError("当前窗口内容过多，无法唯一定位输入框")
        yield node
        pending.extend(children(node))


def state(node, flag):
    return node.get_state_set().contains(flag)


def agent_windows(agent):
    names = APPLICATIONS.get(agent, set())
    return [w for app in children(Atspi.get_desktop(0))
            if (app.get_name() or "").strip().lower() in names
            for w in children(app)
            if w.get_role() in (Atspi.Role.FRAME, Atspi.Role.WINDOW)
            and state(w, Atspi.StateType.SHOWING)]


def editor_for(window):
    matches = []
    for node in descendants(window):
        if not state(node, Atspi.StateType.EDITABLE) or not state(node, Atspi.StateType.SHOWING):
            continue
        if node.get_role() not in (Atspi.Role.ENTRY, Atspi.Role.TEXT, Atspi.Role.PARAGRAPH):
            continue
        label = ((node.get_name() or "") + " " + (node.get_description() or "")).casefold()
        if any(key in label for key in EDITORS) and node.get_text_iface() and node.get_editable_text_iface():
            matches.append(node)
    if len(matches) != 1:
        raise ComposerError("请在当前 Agent 打开一个带消息输入框的对话")
    return matches[0]


class Recording:
    def __init__(self, agent, title, session):
        windows = agent_windows(agent)
        if session:
            windows = [w for w in windows if title and w.get_name() == title]
        current = [w for w in windows if state(w, Atspi.StateType.ACTIVE)]
        if len(current or windows) != 1:
            raise ComposerError("无法唯一确认当前 Agent 的对话窗口")
        self.window = (current or windows)[0]
        self.editor = editor_for(self.window)
        self.title = self.window.get_name()
        self.editor.grab_focus()
        self.verify()
        self.base = self.text()
        self.expected = self.base
        self.revision = -1
        self.anchor = {"agent": agent, "editor": str(uuid.uuid4())}

    def verify(self):
        if (self.window.get_name() != self.title or not state(self.window, Atspi.StateType.ACTIVE)
                or not state(self.editor, Atspi.StateType.FOCUSED)
                or state(self.editor, Atspi.StateType.DEFUNCT)):
            raise ComposerError("当前会话或输入焦点已变化，语音草稿已停止写入")

    def text(self):
        self.verify()
        return Atspi.Text.get_text(self.editor, 0, -1)

    def write(self, value):
        if self.text() != self.expected:
            raise ComposerError("输入框草稿已被修改，请核对后再继续")
        if value != self.expected:
            if not self.editor.set_text_contents(value) or self.text() != value:
                raise ComposerError("输入框没有确认草稿写入")
            self.expected = value

    def send(self):
        buttons = [n for n in descendants(self.window)
                   if n.get_role() == Atspi.Role.PUSH_BUTTON and state(n, Atspi.StateType.SHOWING)
                   and state(n, Atspi.StateType.SENSITIVE) and (n.get_name() or "").casefold().strip() in SEND]
        if len(buttons) != 1 or self.text() != self.expected:
            raise ComposerError("无法唯一确认此对话的发送按钮")
        button = buttons[0]
        actions = [i for i in range(button.get_n_actions())
                   if (button.get_action_name(i) or "").casefold() in {"click", "press", "activate"}]
        if len(actions) != 1 or not button.do_action(actions[0]):
            raise ComposerError("Agent 未确认发送操作，请核对原会话")
        return {"phase": "submitted", "submission": "send"}

    def handle(self, request):
        kind = request["kind"]
        if kind == "inspect_task_draft":
            return {"snapshot": {"target": self.anchor, "text": self.text()}}
        if kind == "cancel":
            if self.text() == self.expected:
                self.write(self.base)
            return {"phase": "cancelled"}
        value = request["text"]
        if not isinstance(value, str) or len(value) > 16384:
            raise ComposerError("语音草稿超出长度上限")
        if kind == "dispatch":
            snapshot = request.get("draftSnapshot", {"target": self.anchor, "text": ""})
            if snapshot != {"target": self.anchor, "text": self.text()}:
                raise ComposerError("当前会话或草稿已变化")
            self.write(value)
            return self.send()
        if kind not in ("update", "confirm") or request["revision"] < self.revision:
            raise ComposerError("语音片段已过期")
        self.revision = request["revision"]
        self.write(self.base + value)
        return self.send() if kind == "confirm" else {"phase": "updated"}


def main():
    Atspi.set_timeout(1200, 2000)
    recording = None
    dispatched = False
    for line in sys.stdin:
        try:
            request = json.loads(line)
            kind = request["kind"]
            if dispatched and kind != "release":
                raise ComposerError("这次派发已结束，请先释放输入框")
            if kind == "dispatch":
                # Even an unacknowledged native send must never be replayed.
                dispatched = True
            if kind == "frontmost":
                reply = {"active": any(state(w, Atspi.StateType.ACTIVE) for w in agent_windows(request["agent"]))}
            elif kind == "begin":
                recording = Recording(request["agent"], request["title"], request["session"])
                reply = {"phase": "ready"}
            elif kind == "release":
                reply = {"phase": "released"}
            else:
                reply = recording.handle(request)
            print(json.dumps({"ok": True, **reply}), flush=True)
            if kind in ("release", "frontmost", "confirm"):
                break
        except ComposerError as error:
            print(json.dumps({"ok": False, "error": str(error)}), flush=True)
            if not dispatched:
                break
        except Exception:
            print(json.dumps({"ok": False, "error": "Linux 辅助功能服务无法确认当前操作"}), flush=True)
            if not dispatched:
                break


if __name__ == "__main__":
    main()
