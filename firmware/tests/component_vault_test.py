from pathlib import Path
import subprocess


def test_offline_credential_store_survives_restart(tmp_path):
    root = Path(__file__).resolve().parents[1]
    stub = tmp_path / "mbedtls"
    stub.mkdir()
    (stub / "platform_util.h").write_text("#include <stddef.h>\nvoid mbedtls_platform_zeroize(void *, size_t);\n")
    exe = tmp_path / "vault-test"
    subprocess.run(["cc", "-std=c11", "-Wall", "-Wextra", "-Werror", "-pthread",
                    "-fsanitize=address,undefined", "-I", tmp_path,
                    "-I", root / "tests/component_network_stubs", "-I", root / "main",
                    root / "tests/component_vault_test.c", root / "main/pet_component_vault.c",
                    "-o", exe], check=True)
    for phase in ("write", "reboot"):
        subprocess.run([exe, phase], cwd=tmp_path, check=True, timeout=10)
