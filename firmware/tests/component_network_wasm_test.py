"""Optional integration test with the actual SDK compiler, WAMR and browser VM.

Set HACHI_CLANG, HACHI_WASM_LD, HACHI_WASM_CHECK and HACHI_NODE to local tools.
The native checker must be built from this checkout, not an installed old release.
"""
from pathlib import Path
import importlib.util
import os
import subprocess
import pytest

ROOT = Path(__file__).resolve().parents[2]

def test_network_wasm_abi(tmp_path):
    names = ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK", "HACHI_NODE")
    if not all(os.environ.get(name) for name in names):
        pytest.skip("local WASM compiler/checker and Node paths are not configured")
    wasm = tmp_path / "network.wasm"
    scripts = ROOT / "pc/skills/petui/scripts"
    subprocess.run([os.sys.executable, str(scripts / "compile_wasm.py"),
        str(ROOT / "firmware/tests/component_network_wasm.c"),
        str(ROOT / "pc/skills/petui/sdk"), os.environ[names[0]], os.environ[names[1]], str(wasm)], check=True)
    subprocess.run([os.environ[names[2]], str(wasm)], check=True, timeout=30)
    subprocess.run([os.environ[names[3]], "--input-type=module", "-e", '''
import fs from 'node:fs';
import { createRuntime } from './pc/src/component-center/wasm-preview/runtime.mjs';
const run=await createRuntime(fs.readFileSync(process.argv[1]));
for(const [kind,args] of [['init',[]],['event',[1,0,0]],['frame',[33]]]) {
 if(run(kind,args).networkProfile!=='component-network-v1') throw Error('network profile missing');
}
''', str(wasm)], cwd=ROOT, check=True, timeout=30)
    # Exercise the same import allowlist used by the package builder.
    import sys
    sys.path.insert(0, str(scripts))
    try:
        spec = importlib.util.spec_from_file_location("pack_hachiapp_network_test", scripts / "pack_hachiapp.py")
        pack = importlib.util.module_from_spec(spec)
        spec.loader.exec_module(pack)
        assert pack.wasm_profile(wasm.read_bytes(), include_network=True)[3]
    finally:
        sys.path.remove(str(scripts))


def test_background_mailbox_events(tmp_path):
    tools = [os.environ.get(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_NODE")]
    if not all(tools):
        pytest.skip("configure the PetUI WASM compiler, linker and Node")
    wasm = tmp_path / "mailbox.wasm"
    sdk = ROOT / "pc/skills/petui"
    subprocess.run([os.sys.executable, sdk / "scripts/compile_wasm.py",
                    ROOT / "pc/petui-projects/heart-mailbox/mailbox.c", sdk / "sdk",
                    *tools[:2], wasm], check=True)
    subprocess.run([tools[2], ROOT / "firmware/tests/mailbox_background_guest.mjs", wasm],
                   check=True, timeout=20)


def test_independent_credential_wasm(tmp_path):
    tools = [os.environ.get(k) for k in ("HACHI_CLANG", "HACHI_WASM_LD", "HACHI_WASM_CHECK")]
    if not all(tools):
        pytest.skip("configure the PetUI compiler, linker and native checker")
    sdk = ROOT / "pc/skills/petui"
    wasm = tmp_path / "vault.wasm"
    subprocess.run([os.sys.executable, sdk / "scripts/compile_wasm.py",
                    ROOT / "firmware/tests/component_vault_wasm.c", sdk / "sdk",
                    *tools[:2], wasm], check=True)
    trace = tmp_path / "vault.trace"
    trace.write_text("frame 33\nevent 4 1 0\nframe 33\n")
    subprocess.run([tools[2], wasm, trace], check=True, timeout=20)


@pytest.mark.parametrize("network_enabled", [0, 1])
def test_credential_import_profiles(tmp_path, network_enabled):
    import sys
    wamr = os.environ.get("WAMR_ROOT")
    if not wamr or sys.platform not in ("linux", "darwin"):
        pytest.skip("configure WAMR_ROOT on a native ELF or Mach-O test host")
    # Link just the production profile parser for each device configuration.
    driver = tmp_path / "profile.c"
    driver.write_text(r'''
#include "hachi_runtime.h"
#include <assert.h>
#include <stdio.h>
#include <stdlib.h>
int main(int argc, char **argv) {
    assert(argc == 5);
    uint8_t module[128];
    FILE *file = fopen(argv[1], "rb");
    assert(file);
    size_t size = fread(module, 1, sizeof module, file);
    fclose(file);
    bool vault, network;
    bool valid = atoi(argv[2]);
    assert(hachi_module_credentials_profile(module, size, &vault) == valid);
    assert(hachi_module_network_profile(module, size, &network) == valid);
    if (valid) assert(vault == atoi(argv[3]) && network == atoi(argv[4]));
}
''')
    host = ROOT / "firmware/components/hachi_wamr"
    exe = tmp_path / "profile"
    subprocess.run(["cc", "-Os", "-ffunction-sections", "-fdata-sections", "-DESP_PLATFORM=1",
                    f"-DPET_P4_COMPONENT_NETWORK={network_enabled}", "-I", host, "-I",
                    Path(wamr) / "core/iwasm/include", driver, host / "hachi_runtime.c",
                    "-Wl,-dead_strip" if sys.platform == "darwin" else "-Wl,--gc-sections",
                    "-o", exe], check=True)
    for name in (b"", b"credential_write", b"credential_read", b"credential_erase", b"service_poll"):
        imports = [b"canvas640"] + ([name] if name else [])
        entries = bytes([len(imports)]) + b"".join(
            b"\x05hachi" + bytes([len(n)]) + n + b"\0\0" for n in imports)
        module = tmp_path / "profile.wasm"
        module.write_bytes(b"\0asm\x01\0\0\0\x02" + bytes([len(entries)]) + entries
                           + b"\x05\x04\x01\x01\x02\x02")
        network = name == b"service_poll"
        subprocess.run([exe, module, str(int(not network or network_enabled)),
                        str(int(name.startswith(b"credential_"))), str(int(network))], check=True)
