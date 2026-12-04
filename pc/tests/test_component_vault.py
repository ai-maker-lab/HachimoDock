import json
import os
from pathlib import Path
import subprocess
import sys

import pytest

ROOT = Path(__file__).resolve().parents[2]
SDK = ROOT / "pc/skills/petui"
sys.path.insert(0, str(SDK / "scripts"))
import bounded_app
import pack_hachiapp as pack


def fixture(path):
    return json.loads((SDK / path).read_text())


VECTORS = fixture("contracts/component-vault-v1.json")


@pytest.mark.parametrize("case", VECTORS["cases"], ids=lambda case: case["name"])
def test_declarative_admission(case):
    from copy import deepcopy
    runtime = deepcopy(VECTORS["runtime"])
    for path, value in case["patch"].items():
        *parents, key = path[1:].split("/")
        target = runtime
        for parent in parents:
            target = target[int(parent)] if isinstance(target, list) else target[parent]
        target[key] = value
    if case["valid"]:
        pack.validate_vault(runtime)
    else:
        with pytest.raises(ValueError):
            pack.validate_vault(runtime)


def test_vault_preview_draft_and_redaction():
    runtime = fixture("examples/local-notebook/runtime/widget.json")
    runtime["hachiCredentials"] = pack.VAULT_PROFILE
    runtime["persist"]["vars"] = ["note2"]
    runtime["vars"]["status"] = {"type": "int", "init": 0}
    for op, var in (("write", "note1Draft"), ("read", "note1"), ("erase", None)):
        operation = {"op": op, "slot": 0, "result": "status"}
        if var:
            operation["var"] = var
        runtime["transitions"].append({"on": op, "from": "*", "set": {"status": 20}, "credential": operation})
    s = bounded_app.action(runtime, bounded_app.initial(runtime), "form.accept")
    s["vars"].update(note1Draft="密钥🔑", note2="公开")
    s = bounded_app.action(runtime, s, "write")
    assert (s["vars"]["status"], s["vars"]["note1Draft"]) == (0, "")
    assert "密钥" not in json.dumps(s, ensure_ascii=False)
    s = bounded_app.action(runtime, s, "read")
    assert (s["vars"]["status"], s["vars"]["note1"]) == (10, "密钥🔑")
    assert bounded_app.dashboard(runtime, s)["badge"] == "公开"
    assert bounded_app.dashboard(runtime, s)["metricValue"] == ""
    assert "密钥" not in str(bounded_app.visible(runtime, s))
    empty = bounded_app.action(runtime, bounded_app.initial(runtime), "read")
    assert empty["vars"]["status"] == -1
    s = bounded_app.action(runtime, s, "erase")
    s = bounded_app.action(runtime, s, "read")
    assert (s["vars"]["status"], s["vars"]["note1"]) == (-1, "")


def test_guest_vault_browser_abi(tmp_path):
    clang, linker = (os.environ.get(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD"))
    if not clang or not linker:
        pytest.skip("configure PetUI clang and wasm-ld")
    module = tmp_path / "vault.wasm"
    subprocess.run([sys.executable, SDK / "scripts/compile_wasm.py",
                    ROOT / "firmware/tests/component_vault_wasm.c", SDK / "sdk",
                    clang, linker, module], check=True)
    *_, network, vault = pack.wasm_profile(module.read_bytes(), include_network=True, include_vault=True)
    assert vault and not network
    pack.validate_vault({"hachiCredentials": pack.VAULT_PROFILE}, vault)
    with pytest.raises(ValueError):
        pack.validate_vault({}, vault)
    with pytest.raises(ValueError):
        pack.validate_vault({"hachiCredentials": pack.VAULT_PROFILE}, False)
    subprocess.run([os.environ.get("HACHI_NODE", "node"), "--input-type=module", "-e", """
import assert from 'node:assert/strict';
import fs from 'node:fs';
import {createRuntime} from './pc/src/component-center/wasm-preview/runtime.mjs';
const bytes = fs.readFileSync(process.argv[1]);
await assert.rejects(createRuntime(bytes, {}, {credentials: undefined}), /凭据存储声明/);
for(let i = 0; i < 2; i++) {
  const run = await createRuntime(bytes, {}, {credentials: 'component-vault-v1'});
  for(const [name,args] of [['init',[]],['frame',[33]],['event',[1,0,0]]]) {
    const result = run(name,args);
    assert.equal(result.credentialProfile,'component-vault-v1');
    assert.equal(result.networkProfile,undefined);
    assert.deepEqual(result.saves,[]);
  }
}
""", module], cwd=ROOT, check=True, timeout=20)


@pytest.mark.parametrize("name,arity", [("credential_write", 3), ("credential_read", 3), ("credential_erase", 1)])
def test_network_and_vault_imports_use_independent_profiles(name, arity):
    def section(tag, content):
        return bytes((tag, len(content))) + content

    def signature(arguments, result):
        return bytes((0x60, len(arguments), *arguments, 1, result))

    def module(arguments, result):
        types = section(1, bytes([3, 0x60, 0, 0]) + signature(arguments, result)
                        + signature([0x7f, 0x7f], 0x7f))
        imports = b""
        for index, field in enumerate(("canvas640", name, "service_submit")):
            field = field.encode("ascii")
            imports += b"\x05hachi" + bytes([len(field)]) + field + bytes([0, index])
        return b"\x00asm\x01\x00\x00\x00" + types + section(2, b"\x03" + imports) + section(5, bytes([1, 1, 2, 2]))

    def profiles(arguments, result=0x7f):
        return pack.wasm_profile(module(arguments, result), include_network=True, include_vault=True)[-2:]

    assert profiles([0x7f] * arity) == (True, True)
    with pytest.raises(ValueError, match="签名"):
        profiles([0x7f] * (arity - 1))
    with pytest.raises(ValueError, match="签名"):
        profiles([0x7f] * arity, 0x7e)
