"""Copy the Qt dependency licenses from the environment used to build NODALAB."""

import argparse
from importlib.metadata import distribution
from pathlib import Path
import shutil
import subprocess


ROOT = Path(__file__).resolve().parents[1]
REPOSITORY = "https://github.com/pabdan2003/nodalab"
COMPONENTS = {
    "PyQt6": ("GPL-3.0-only", "https://pypi.org/project/PyQt6/{version}/#files"),
    "PyQt6-sip": ("BSD-2-Clause", "https://pypi.org/project/PyQt6-sip/{version}/#files"),
    "PyQt6-Qt6": ("LGPL-3.0", "https://download.qt.io/archive/qt/{series}/{version}/single/"),
}


def package_notices(output):
    output.mkdir(parents=True, exist_ok=True)
    entries = []
    for name, (license_name, source_url) in COMPONENTS.items():
        package = distribution(name)
        licenses = [
            path for path in package.files or ()
            if any(part.endswith(".dist-info") for part in path.parts)
            and (path.name.startswith(("LICENSE", "COPYING", "NOTICE"))
                 or "licenses" in path.parts)
        ]
        if not licenses:
            raise RuntimeError(f"No license files found in {name} {package.version}")
        for path in licenses:
            relative = next(i for i, part in enumerate(path.parts) if part.endswith(".dist-info"))
            destination = output.joinpath(name, *path.parts[relative + 1:])
            destination.parent.mkdir(parents=True, exist_ok=True)
            shutil.copyfile(package.locate_file(path), destination)
        version = package.version
        url = source_url.format(version=version, series=version.rsplit(".", 1)[0])
        entries.append(f"- {name} {version} ({license_name})\n  {url}")

    revision = subprocess.check_output(["git", "rev-parse", "HEAD"], cwd=ROOT, text=True).strip()
    shutil.copyfile(ROOT / "LICENSE", output / "NODALAB-MIT.txt")
    (output / "README.txt").write_text(
        "NODALAB — PyQt6 and Qt notices\n\n"
        "NODALAB's original source is available under MIT. This application as\n"
        "distributed with GPL PyQt6 is available under GNU GPL version 3. The\n"
        "component license texts and copyright notices are in this directory.\n\n"
        "Source and build scripts for NODALAB (base revision of this build)\n"
        f"{REPOSITORY}/tree/{revision}\n"
        f"{REPOSITORY}/archive/{revision}.tar.gz\n\n"
        "The generic CMOS preview is part of the NODALAB engine (MIT).\n\n"
        "Sources for the versions of the bundled dependencies\n"
        + "\n".join(entries)
        + "\n\nSelect the source distribution on PyPI or the Qt source archive at the\n"
        "links above. See the release's source instructions for any changes\n"
        "or build files specific to the distributed binaries.\n\n"
        "The terms of this distribution permit modifying LGPL-covered Qt and\n"
        "reverse engineering to debug those modifications. You can rebuild the\n"
        "application with a compatible modified Qt using scripts/build_macos.sh\n"
        "or scripts/build_windows.ps1 from the NODALAB source tree.\n",
        encoding="utf-8",
    )


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("output", type=Path)
    package_notices(parser.parse_args().output)
