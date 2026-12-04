"""Build the device mailbox with the PetUI compiler and native preview."""
import argparse
import importlib.util
from pathlib import Path
import sys
import tempfile

root = Path(__file__).resolve().parent
sdk = root.parents[1] / "skills/petui"
sys.path.insert(0, str(sdk / "scripts"))
from compile_wasm import compile_wasm
from pack_hachiapp import package_directory, write_package

# Reuse the native RGB565 preview capture used by the other PetUI examples.
preview = importlib.util.spec_from_file_location("stack_preview", root.parent / "sprite-stack-demo/build.py")
builder = importlib.util.module_from_spec(preview)
preview.loader.exec_module(builder)


def build(tools, output):
    with tempfile.TemporaryDirectory() as work:
        stage = Path(work)
        module, cover = stage / "app.wasm", stage / "cover.png"
        code = root / "mailbox.c"
        compile_wasm(code, sdk / "sdk", tools / "clang", tools / "wasm-ld", module)
        builder.cover(tools / "petui-wasm-check", module, cover)
        files, binary = package_directory(root / "package", module.read_bytes())
        files["pc/cover.png"] = cover.read_bytes()
        write_package(output, files, binary)


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("tools", type=Path)
    parser.add_argument("output", type=Path)
    args = parser.parse_args()
    build(args.tools, args.output)
