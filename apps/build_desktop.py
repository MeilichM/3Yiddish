"""Build the GUI and its matching local CLI side by side. No network service is started."""
import argparse
import json
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile

apps = Path(__file__).resolve().parent
parser = argparse.ArgumentParser()
parser.add_argument("--vulkan", action="store_true", help="Enable Vulkan in the CLI companion")
parser.add_argument("--target", help="Rust target triple for both binaries")
args = parser.parse_args()


def build(root, features, staging):
    command = ["cargo", "build", "--locked", "--bin", "3yiddish",
               "--message-format=json-render-diagnostics"]
    if args.target:
        command.extend(["--target", args.target])
    if features:
        command.extend(["--features", features])
    env = os.environ.copy()
    if root == apps.parent and args.target == "x86_64-pc-windows-gnu":
        env.setdefault("CMAKE_PROJECT_ggml_INCLUDE", str(apps / "mingw-ggml.cmake"))
        # The MinGW import libraries otherwise win over the static archives,
        # leaving the companion dependent on DLLs from the build machine.
        compiler = env.get("CXX_x86_64_pc_windows_gnu", "x86_64-w64-mingw32-g++")
        for archive in ("libstdc++.a", "libwinpthread.a"):
            path = subprocess.check_output(
                [compiler, "-print-file-name=" + archive], text=True
            ).strip()
            if not Path(path).is_absolute() or not Path(path).is_file():
                raise RuntimeError(f"{compiler} could not locate {archive}")
            shutil.copyfile(path, Path(staging) / archive)
        command[1] = "rustc"
        command.extend(["--", "-L", f"native={staging}", "-C", "link-arg=-lwinpthread"])
    result = subprocess.run(command, cwd=root, check=True, stdout=subprocess.PIPE, text=True, env=env)
    for line in result.stdout.splitlines():
        artifact = json.loads(line)
        if artifact.get("executable") and artifact["target"]["name"] == "3yiddish":
            return Path(artifact["executable"])
    raise RuntimeError("Missing 3yiddish binary")


out = apps / "target" / "desktop" / (args.target or "native")
out.mkdir(parents=True, exist_ok=True)
# Both crates emit "3yiddish". With a shared Cargo target directory the
# second build can replace the first executable, so stage it immediately.
with tempfile.TemporaryDirectory(dir=out, prefix=".stage-") as staging:
    binaries = []
    for root, name, features in [
        (apps.parent, "3yiddish-cli", "vulkan" if args.vulkan else ""),
        (apps, "3yiddish", ""),
    ]:
        binary = build(root, features, staging)
        staged = Path(staging) / (name + binary.suffix)
        shutil.copy2(binary, staged)
        binaries.append(staged)
    for staged in binaries:
        staged.replace(out / staged.name)
if sys.platform == "darwin" and (not args.target or args.target.endswith("-apple-darwin")):
    from macos.bundle import build as build_bundle
    print(build_bundle(out))
else:
    print(out)
