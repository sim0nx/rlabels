#!/usr/bin/env python3
"""Writes the .deb's copyright file (DEP-5) and Debian changelog.

    assets.py licenses.json OUT_DIR

licenses.json is `cargo about generate --format json` output. The copyright file is the rlabels
header (copyright.in) followed by one paragraph per distinct licence text of the linked crates.
The changelog has one entry for the version being packaged, dated from the last commit.
"""

import json
import os
import subprocess
import sys

HERE = os.path.dirname(os.path.abspath(__file__))
ROOT = os.path.dirname(os.path.dirname(HERE))


# Licences shipped in /usr/share/common-licenses (base-files): referenced, not copied (Debian
# policy 12.5; lintian errors on full copies of Apache-2.0 and the GPL).
COMMON = {
    "Apache-2.0": "Apache-2.0",
    "GPL-3.0-or-later": "GPL-3",
    "MPL-2.0": "MPL-2.0",
    "CC0-1.0": "CC0-1.0",
}
LLVM_EXCEPTION = "---- LLVM Exceptions to the Apache 2.0 License ----"


def licence_text(lid, text):
    """The text for a licence paragraph: a pointer for common licences, else the full text."""
    base = lid.split(" WITH ")[0]
    if base not in COMMON:
        return text
    out = f"On Debian systems, the complete text of the {base} licence can be found in\n/usr/share/common-licenses/{COMMON[base]}."
    if LLVM_EXCEPTION in text:
        out += "\n\n" + text[text.index(LLVM_EXCEPTION) :]
    return out


def indent(text):
    """A licence text as a DEP-5 continuation block: lines indented, blank lines as ' .'."""
    lines = [line.rstrip() for line in text.strip("\n").splitlines()]
    return "\n".join(" " + line if line.strip() else " ." for line in lines)


def copyright_file(licenses):
    with open(os.path.join(HERE, "copyright.in"), encoding="utf-8") as f:
        out = [f.read().rstrip("\n")]
    for lic in licenses:
        crates = sorted(
            {(u["crate"]["name"], u["crate"]["version"]) for u in lic["used_by"] if not u["crate"]["name"].startswith("rlabels")}
        )
        if not crates:
            continue
        files = "\n       ".join(f"rust-crates/{name}-{version}/*" for name, version in crates)
        out.append(
            f"Files: {files}\n"
            f"Copyright: The authors of the crates listed above\n"
            f"Comment: Rust crates linked into /usr/bin/rlabels.\n"
            f"License: {lic['id']}\n{indent(licence_text(lic['id'], lic['text']))}"
        )
    return "\n\n".join(out) + "\n"


def metadata():
    meta = json.loads(subprocess.check_output(["cargo", "metadata", "--no-deps", "--format-version", "1", "--locked"], cwd=ROOT))
    pkg = next(p for p in meta["packages"] if p["name"] == "rlabels")
    deb = pkg["metadata"]["deb"]
    return pkg["version"], deb.get("revision", "1"), deb["maintainer"]


def changelog():
    version, revision, maintainer = metadata()
    date = subprocess.check_output(["git", "log", "-1", "--format=%aD"], cwd=ROOT, text=True).strip()
    return (
        f"rlabels ({version}-{revision}) unstable; urgency=medium\n\n"
        f"  * Release {version}. See https://github.com/sim0nx/rlabels/releases/tag/v{version}\n\n"
        f" -- {maintainer}  {date}\n"
    )


def main():
    with open(sys.argv[1], encoding="utf-8") as f:
        licenses = json.load(f)["licenses"]
    out = sys.argv[2]
    with open(os.path.join(out, "copyright"), "w", encoding="utf-8") as f:
        f.write(copyright_file(licenses))
    with open(os.path.join(out, "changelog"), "w", encoding="utf-8") as f:
        f.write(changelog())


if __name__ == "__main__":
    main()
