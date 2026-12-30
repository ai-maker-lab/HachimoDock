"""Offline author checks are independent of community acceptance and hardware."""
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys

import pytest

PC = Path(__file__).resolve().parents[1]
SKILL = PC / "skills/petui"
SCRIPTS = SKILL / "scripts"
SMOKE = SCRIPTS / "smoke_test_widget_game.py"
GAME = PC / "builtin-clawpkgs/snake-turn"
BOOK = SKILL / "examples/local-notebook"
sys.path.insert(0, str(SCRIPTS))
import smoke_test_widget_game as smoke
from validate_generated_widget import load_capabilities


def test_missing_node_cannot_pass_or_print_playable(tmp_path):
    env = {**os.environ, "PATH": str(tmp_path)}
    def run(*args):
        return subprocess.run([sys.executable, SMOKE, GAME, *args], capture_output=True, text=True, env=env)
    result = run()
    assert result.returncode == 2 and not result.stdout
    assert "NOT_RUN" in result.stderr and "Node.js" in result.stderr
    author = json.loads(run("--strict", "--json").stdout)
    assert not author["ok"] and author["smokeStatus"] == "not-run"
    review = json.loads(run("--community-publication", "--json").stdout)
    assert review["ok"] and review["smokeStatus"] == "not-run" and review["warnings"]


def test_unsupported_and_simulator_failures_are_not_passes(monkeypatch):
    monkeypatch.setattr(smoke, "smoke_test_game", lambda _: {"ok":True, "skipped":True, "reason":"no model"})
    result = smoke.run_smoke_test(BOOK)
    assert not result["ok"] and result["smokeStatus"] == "not-run" and result["errors"] == ["no model"]

    def timeout(_):
        raise subprocess.TimeoutExpired("simulator", 30)
    monkeypatch.setattr(smoke, "smoke_test_game", timeout)
    assert smoke.run_smoke_test(BOOK)["smokeStatus"] == "not-run"


def test_author_initial_screen_must_match(tmp_path):
    package = tmp_path / "notebook"
    shutil.copytree(BOOK, package)
    path = package / "negative-screen.json"
    screen = json.loads(path.read_text(encoding="utf-8"))
    screen["dashboard"]["title"] = "Incorrect"
    path.write_text(json.dumps(screen), encoding="utf-8")
    assert not smoke.run_smoke_test(package)["ok"]
    review = smoke.run_smoke_test(package, community_publication=True)
    assert review["ok"] and any("初始预览" in w for w in review["warnings"])


@pytest.mark.parametrize("board", ["pico-v1", "pico-v3", "wifi6-v1", "wifi6-v3"])
def test_shipped_profile_never_upgrades_explicit_capabilities(board):
    result = smoke.run_smoke_test(BOOK, board=board)
    assert result["ok"] and result["explorationStates"] == 8
    assert not result["deviceVerified"] and any("实际设备待核实" in w for w in result["warnings"])
    caps = load_capabilities(None, board=board)
    assert ("widgetScopedWrite" in caps) == board.startswith("wifi6")
    assert caps.pop("widgetAppFormV3") == "p4-app-form-v3"
    assert not smoke.run_smoke_test(BOOK, caps)["ok"]
    assert not smoke.run_smoke_test(BOOK, {})["ok"]


def test_profile_matches_firmware_build_flags():
    subprocess.run([sys.executable, PC / "scripts/petui-offline-capabilities.py", "--check"], check=True)


def test_command_line_self_tests_leave_skill_unmodified(tmp_path):
    isolated = tmp_path / "petui"
    shutil.copytree(SKILL, isolated, ignore=shutil.ignore_patterns("__pycache__", "*.pyc"))
    env = {k: v for k, v in os.environ.items() if k not in
           ("PYTHONDONTWRITEBYTECODE", "PYTHONPYCACHEPREFIX", "PYTHONPATH")}
    for script in ("validate_generated_widget.py", SMOKE.name):
        result = subprocess.run([sys.executable, isolated / "scripts" / script,
                                 isolated / "examples/local-notebook", "--json"],
                                env=env, check=True, capture_output=True, text=True)
        assert json.loads(result.stdout)["ok"]
    assert not list(isolated.rglob("*.pyc"))
