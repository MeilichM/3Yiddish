"""Build a local copy of Slint's NativeActivity input bridge with the IME race fix.

The Activity classloader is the parent of Slint's embedded dex loader. Packaging
the helper here lets Android resolve this copy first without changing Cargo's
registry or vendoring Slint. Recheck the workaround on Slint upgrades.
"""
from hashlib import sha256
import json
from pathlib import Path
import subprocess
import sys


def main():
    metadata = subprocess.check_output([
        "cargo", "metadata", "--locked", "--offline", "--format-version=1",
        "--filter-platform", sys.argv[1],
    ])
    package, = (p for p in json.loads(metadata)["packages"]
                if p["name"] == "i-slint-backend-android-activity")
    source = Path(package["manifest_path"]).parent / "java/SlintAndroidJavaHelper.java"
    data = source.read_bytes()
    if sha256(data).hexdigest() != "5c3067d5e88243fb8d3ce1963a3778814164ec353d16c1f669aeb8b74f9aa058":
        sys.exit("Slint Android helper changed. Re-test fast composition before updating slint_ime.py.")
    # Only the IME produces composing text. Rust can echo an earlier composing
    # snapshot after the next keystroke. Replacing the editable then destroys
    # its composing span and Gboard appends the entire next word fragment.
    anchor = "        boolean typeChanged = mInputType != inputType;"
    guard = "        if (preeditStart < preeditEnd && !mText.equals(text)) return;"
    helper = data.decode().replace(anchor, guard + "\n" + anchor)
    # With IME_ACTION_UNSPECIFIED Gboard commits a newline as text rather
    # than invoking the single-line field's accepted handler.
    options = "        outAttrs.imeOptions = EditorInfo.IME_FLAG_NO_EXTRACT_UI;"
    helper = helper.replace(options, options + """
        if ((mInputType & EditorInfo.TYPE_MASK_CLASS) == EditorInfo.TYPE_CLASS_TEXT
                && (mInputType & EditorInfo.TYPE_TEXT_FLAG_MULTI_LINE) == 0) {
            outAttrs.imeOptions |= EditorInfo.IME_ACTION_DONE;
        }""")
    Path(sys.argv[2]).write_text(helper)


if __name__ == "__main__":
    main()
