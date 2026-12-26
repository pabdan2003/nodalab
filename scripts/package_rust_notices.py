"""Inventory host-target Rust packages and collect their published notices.

A release review must resolve any missing upstream notices listed in the report.
This script runs during packaging, never inside the standalone application.
"""
from collections import defaultdict
import json
import hashlib
from pathlib import Path
import platform
import plistlib
import re
import shutil
import subprocess
import sys


ROOT = Path(__file__).resolve().parents[1]


# SPDX declarations actually reviewed in the pinned Apple Silicon graph. Fail
# closed for a new expression (no implicit approval of a new "OR" choice).
ATOMS = {"MIT", "Apache-2.0", "BSD-2-Clause", "BSD-3-Clause", "ISC", "Zlib",
         "BSL-1.0", "CC0-1.0", "Unicode-3.0", "0BSD", "Unlicense"}
ALTERNATIVES = {
    "MIT OR Apache-2.0", "MIT/Apache-2.0", "Apache-2.0/MIT", "Apache-2.0 OR MIT",
    "Zlib OR Apache-2.0 OR MIT", "MIT OR Apache-2.0 OR Zlib", "Unlicense OR MIT",
    "MIT OR Zlib OR Apache-2.0", "BSD-2-Clause OR Apache-2.0 OR MIT",
    "0BSD OR MIT OR Apache-2.0", "Apache-2.0 WITH LLVM-exception OR Apache-2.0 OR MIT",
}
SPECIAL = {
    "BSD-2-Clause OR Apache-2.0": "BSD-2-Clause",
    "(MIT OR Apache-2.0) AND Unicode-3.0": "MIT AND Unicode-3.0",
    "Apache-2.0 AND MIT": "Apache-2.0 AND MIT",
}
FONT_BARRIER = ("iced_graphics 0.13.0 embeds Iced-Icons.ttf (Font Awesome, SIL OFL 1.1). "
                "Replace the embedded font with independent permissive glyphs and re-verify; "
                "not cleared for distribution under the project's no-reciprocity policy.")


# Asset-specific audit, not an attempt to identify all licenses by scanning strings.
KNOWN_OLD_FONT_SHA = "89ce457409339061b0333d2ed374e4e3666a3c673304505963078d67b61efb77"
# A replacement digest is admitted only after rendering and checking both glyphs.
APPROVED_NEW_FONT_SHA = "16972197b1602a729c6fdb1a85e9a13c08fac583c5829beb0b20d779bf45e6e7"

# Version-specific MIT elections and established notice provenance for the JPEG path.
ZUNE_LICENSES = {
    "zune-core-0.5.4": (
        "e9eb00020a0d91a8cb1a2c009d79303abfa5de7d",
        "c1a65ee146f41cb456b005bc898af3ab1495ded4ee61ac3637103f40ccacac18",
    ),
    "zune-jpeg-0.5.15": (
        "31d81fed7551c8ccea456d9d8e2b1fd8bebb6995",
        "27bc9d5b815bc103f142aa054f561d9187d191692ec7c2d1e2b4737f8dbd7296",
    ),
}
ZUNE_MIT_SHA = "d30047bca3b516639339a3c279bb84c3483124fb5a9dafe3c75056a85090e745"
STB_REVISION = "cf79a4819767b5c136712221be78c83e28c54a6a"
STB_IMAGE_MIT_SHA = "7169810d8b6cf25c9bc0d1067ecce30bbff74a1ccafdfe37ccbe1ee7849d5c36"



def contains_legacy_face(data):
    # TrueType directory header; the old asset itself is NOT stored or shipped.
    header = bytes.fromhex("0001000000100100000400004646544d")
    offset = data.find(header)
    while offset != -1:
        if hashlib.sha256(data[offset:offset + 5108]).hexdigest() == KNOWN_OLD_FONT_SHA:
            return True
        offset = data.find(header, offset + 1)
    return False


def check_cmos(data):
    # A regression check for the legacy bridge and model data, not a license classifier.
    demo = (ROOT / "nodalab/assets/cmos-demo.spice").read_bytes()
    if hashlib.sha256(demo).hexdigest() != "5ee96b6be3752be163d7d78df2ceb780971abe6f08905b8c003966fc68b50c57":
        return "CMOS example changed. Review origin, terms and simulation before updating the pin."
    if not demo or demo not in data:
        return "Missing built-in NODALAB CMOS example."
    if any(marker in data for marker in (b"psp103.osdi", b"psp103_nqs.osdi", b"cornerMOSlv.lib",
                                          b"pre_osdi ", b"Compact Model Coalition In-Code Statement")):
        return "Unexpected external PSP bridge or model in desktop executable."
    return None


def check_bundle_assets(app, notices):
    """Compare the unsigned bundle with the independently staged notice tree."""
    app, notices = Path(app), Path(notices)
    required = {
        "Contents/MacOS/nodalab-desktop", "Contents/Info.plist",
        "Contents/Resources/NODALAB.icns", "Contents/Resources/Licenses/inventory.json",
    }
    info_path = app / "Contents/Info.plist"
    if info_path.is_file() and info_path.stat().st_size:
        with info_path.open("rb") as info_file:
            info = plistlib.load(info_file)
        if info.get("CFBundleIconName") == "NODALABAppIcon":
            required.add("Contents/Resources/Assets.car")
            if info.get("CFBundleIconFile") == "NODALABAppIcon":
                required.remove("Contents/Resources/NODALAB.icns")
                required.add("Contents/Resources/NODALABAppIcon.icns")
    licenses = Path("Contents/Resources/Licenses")
    if app.is_symlink() or notices.is_symlink():
        raise ValueError("Unexpected link in bundle staging")
    for file in app.rglob("*"):
        path = file.relative_to(app)
        if file.is_symlink():
            raise ValueError(f"Unexpected link: {path}")
        if file.is_dir():
            continue
        if not file.is_file():
            raise ValueError(f"Unexpected file type: {path}")
        if licenses in path.parents:
            source = notices / path.relative_to(licenses)
            if (not source.is_file() or source.is_symlink()
                    or source.read_bytes() != file.read_bytes()):
                raise ValueError(f"Unexpected notice: {path}")
            if (file.suffix.lower() in {".osdi", ".va", ".drc", ".lydrc", ".lvs", ".lylvs",
                    ".rb", ".py", ".dylib", ".so", ".a", ".dll", ".exe", ".lib", ".gds", ".spice",
                    ".v", ".sv", ".vvp", ".vcd", ".tcl", ".ys", ".mk", ".lef", ".def", ".gdsii"}
                    or any(part.lower().startswith(("klayout", "kpex", "ngspice", "psp103",
                                                     "ihp-open-pdk", "libs.tech", "iverilog",
                                                     "vvp", "verilator", "yosys", "openroad", "orfs",
                                                     "gmake", "makefile")) for part in path.parts)
                    or b"\x00" in file.read_bytes()):
                raise ValueError(f"External tool, model or binary in notices: {path}")
        elif path.as_posix() not in required:
            raise ValueError(f"Unexpected bundle asset: {path}")
        required.discard(path.as_posix())
    if required:
        raise ValueError(f"Missing bundle assets: {sorted(required)}")
    for source in notices.rglob("*"):
        if source.is_file() and not (app / licenses / source.relative_to(notices)).is_file():
            raise ValueError(f"Missing notice: {source.name}")


def asset_check(host, packages, binary):
    asset = {"legacy_source_sha256": KNOWN_OLD_FONT_SHA,
             "replacement_resource": "desktop/vendor/iced_graphics-0.13.0/fonts/Nodalab-Controls.ttf",
             "glyphs": ["U+E800 downChevron", "U+F00C checkStroke"],
             "original_font_license": "OFL-1.1", "replacement_license": "MIT"}
    problems = []
    active = next((p for p in packages if p.get("name") == "iced_graphics"), None)
    vendor = ROOT / "desktop/vendor/iced_graphics-0.13.0"
    replacement = vendor / "fonts/Nodalab-Controls.ttf"
    vetted = False
    if (active and active["version"] == "0.13.0"
            and Path(active["manifest_path"]).resolve() == (vendor / "Cargo.toml").resolve()
            and replacement.is_file()):
        new = replacement.read_bytes()
        asset["replacement_sha256"] = hashlib.sha256(new).hexdigest()
        vetted = asset["replacement_sha256"] == APPROVED_NEW_FONT_SHA
    asset["uses_vetted_vendor_source"] = vetted
    if not vetted:
        problems.append(FONT_BARRIER)
    if binary is None:
        problems.append("No compiled artifact supplied: cannot confirm which font bytes it contains.")
    else:
        data = Path(binary).read_bytes()
        asset["binary_sha256"] = hashlib.sha256(data).hexdigest()
        asset["contains_original_font"] = contains_legacy_face(data)
        asset["contains_vetted_replacement"] = bool(vetted and new in data)
        if asset["contains_original_font"]:
            problems.append("The actual executable contains the original Font Awesome derived bytes.")
        if not asset["contains_vetted_replacement"]:
            problems.append("The actual executable does not contain the vetted replacement bytes.")
    if host != "aarch64-apple-darwin":
        problems.append("License and embedded-asset audit was scoped to Apple Silicon macOS only.")
    return asset, problems


def silkscreen_asset_check(target, binary):
    # A vendored drawing asset, not a Cargo package or system font.
    metadata = {
        "name": "NormStroke",
        "version": "1.0",
        "license": "CC0-1.0",
        "upstream": "https://github.com/octycs/norm-stroke",
        "upstream_revision": "e4f7be3ee482d3026f19b7afae88c1e0c193316a",
        "derived_from": "https://commons.wikimedia.org/wiki/File:ISO3098.svg",
        "resource": "desktop/src/physical/NormStroke.svg",
        "resource_sha256": "acc05c1a18fa3528ca4c70c0847d65b9a319dbafa38fa7f1a60436cd3d243fbc",
        "notice": "NormStroke-CC0.txt",
        "notice_sha256": "eeffb418bb22638a8e7ddad5b2a5a4dfc694d2df58b4285075fda8025afb0da4",
        "legal_text": "CC0-1.0.txt",
        "legal_text_sha256": "a2010f343487d3f7618affe54f789f5487602331c0a8d03f49e9a7c547cf0499",
    }
    data = (ROOT / metadata["resource"]).read_bytes()
    notice = ROOT / "desktop" / "notices" / metadata["notice"]
    if hashlib.sha256(data).hexdigest() != metadata["resource_sha256"]:
        raise RuntimeError("Pinned NormStroke 1.0 SVG differs from the vetted CC0 asset.")
    if hashlib.sha256(notice.read_bytes()).hexdigest() != metadata["notice_sha256"]:
        raise RuntimeError("Pinned NormStroke CC0 notice differs from the vetted text.")
    legal_text = notice.parent / metadata["legal_text"]
    if hashlib.sha256(legal_text.read_bytes()).hexdigest() != metadata["legal_text_sha256"]:
        raise RuntimeError("Pinned CC0 1.0 legal text differs from the vetted text.")
    shutil.copyfile(notice, target / metadata["notice"])
    shutil.copyfile(legal_text, target / metadata["legal_text"])
    metadata["embedded_bytes_verified"] = binary is not None and data in Path(binary).read_bytes()
    if binary is not None and not metadata["embedded_bytes_verified"]:
        raise RuntimeError("Vetted NormStroke SVG is missing from the compiled artifact.")
    return metadata


def chosen(package):
    expression = package.get("license")
    if expression in ATOMS:
        return expression
    if expression in ALTERNATIVES:
        return "MIT"
    if (package["name"], package["version"], expression) == (
            "self_cell", "1.3.0", "Apache-2.0 OR GPL-2.0-only"):
        return "Apache-2.0"
    return SPECIAL.get(expression)


def dependency_scopes(metadata):
    # Distinguish candidates, not a claim about what the linker retained.
    resolve = metadata["resolve"]
    nodes = {item["id"]: item for item in resolve["nodes"]}
    packages = {item["id"]: item for item in metadata["packages"]}
    found = defaultdict(set)
    root = resolve["root"]; todo = [(root, "runtime candidate")]
    while todo:
        key, scope = todo.pop()
        if scope in found[key]:
            continue
        found[key].add(scope)
        for dep in nodes[key]["deps"]:
            for edge in dep["dep_kinds"]:
                kind = edge["kind"] or "normal"
                if kind == "dev" and key != root:
                    continue
                if scope == "dev/test" or kind == "dev":
                    dest = "dev/test"
                elif scope == "build" or kind == "build" or any(
                        "proc-macro" in t["kind"] for t in packages[dep["pkg"]]["targets"]):
                    dest = "build"
                else:
                    dest = scope
                todo.append((dep["pkg"], dest))
    return found


def inventory(manifest="desktop/Cargo.toml"):
    host = next(line.split(": ")[1] for line in subprocess.check_output(
        ["rustc", "-vV"], text=True).splitlines() if line.startswith("host: "))
    cargo = subprocess.check_output([
        "cargo", "metadata", "--format-version", "1", "--locked", "--offline",
        "--manifest-path", str(ROOT / manifest), "--filter-platform", host,
    ])
    return host, json.loads(cargo)


def notices(package):
    root = Path(package["manifest_path"]).parent
    return [path for path in sorted(root.iterdir())
            if path.is_file() and path.name.upper().startswith(
                ("LICENSE", "LICENCE", "COPYING", "NOTICE", "COPYRIGHT", "UNLICENSE"))]


def project(package):
    repo = (package.get("repository") or "").rstrip("/")
    return repo.split("/tree/")[0]


def zune_mit_notices(package, extra, files):
    key = package["name"] + "-" + package["version"]
    revision, archive_sha = ZUNE_LICENSES[key]
    if package["license"] != "MIT OR Apache-2.0 OR Zlib":
        raise RuntimeError(f"Unreviewed JPEG license expression: {key}")
    manifest = Path(package["manifest_path"]).parent
    vcs = json.loads((manifest / ".cargo_vcs_info.json").read_text(encoding="utf-8"))
    if vcs.get("git", {}).get("sha1") != revision:
        raise RuntimeError(f"Unexpected source revision for {key}")
    own = [p for p in files if p.name == "LICENSE-MIT"]
    if len(own) != 1 or hashlib.sha256(own[0].read_bytes()).hexdigest() != ZUNE_MIT_SHA:
        raise RuntimeError(f"Missing or changed upstream MIT notice for {key}")
    refs = [{
        "file": "LICENSE-MIT",
        "sha256": ZUNE_MIT_SHA,
        "source": f"https://github.com/etemesi254/zune-image/tree/{revision}/{vcs['path_in_vcs']}",
        "source_revision": revision,
        "crate_archive_sha256": archive_sha,
        "license_selected": "MIT",
    }]
    # The parent crate authors identify stb_image-derived code. Include its
    # complete MIT alternative in addition to zune's own separate notice.
    if package["name"] == "zune-jpeg":
        stb = extra / "stb_image-Alternative-A-MIT.txt"
        if hashlib.sha256(stb.read_bytes()).hexdigest() != STB_IMAGE_MIT_SHA:
            raise RuntimeError("Pinned stb_image MIT notice differs")
        own.append(stb)
        refs.append({
            "file": stb.name,
            "source": f"https://github.com/nothings/stb/blob/{STB_REVISION}/stb_image.h",
            "sha256": STB_IMAGE_MIT_SHA,
            "license_selected": "MIT (Alternative A)",
            "attribution": "Sean Barrett and stb_image contributors; the zune source credits Fabian Giesen for the accelerated AC table.",
        })
        # Two helpers in this file explicitly identify a source separate from
        # stb_image and from the libjpeg-turbo refill attribution.
        bitstream = manifest / "src/bitstream.rs"
        supplemental = extra / "zune-jpeg-Bit-Twiddling-Hacks.txt"
        if hashlib.sha256(bitstream.read_bytes()).hexdigest() != "0f053b8d4443b8818fe187be90304a4f3c645ee43bc9984b8baad4c8b39ce387":
            raise RuntimeError("Unreviewed zune-jpeg bitstream source")
        if hashlib.sha256(supplemental.read_bytes()).hexdigest() != "7e7894d951d7a12326e496580641c77e4a2ab80e85870a7c84a9ea9592526b3b":
            raise RuntimeError("Pinned bit-hacks provenance differs")
        own.append(supplemental)
        refs.append({
            "file": supplemental.name,
            "sha256": "7e7894d951d7a12326e496580641c77e4a2ab80e85870a7c84a9ea9592526b3b",
            "source": "https://graphics.stanford.edu/~seander/bithacks.html#ZeroInWord",
            "scope": "Individual snippets in has_zero and has_byte; not the collection or libjpeg-turbo.",
        })
        # The refill adaptation is credited separately under the IJG license.
        # Keep both accompanying documents; neither is a new Cargo dependency.
        ijg = extra / "libjpeg-turbo-2.1.4-README.ijg.txt"
        attribution = extra / "zune-jpeg-IJG-attribution.txt"
        notices = (
            (ijg, "4b7b9f8c03bb8d60270dfd12684e70ab21e4abfd27e73905cd1a7c4cae6f5cdb", "https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/README.ijg"),
            (attribution, "3392677652dd37158c8b14d4949213f8058c7e3681e10f1dfe5e4d236d08a120", "https://github.com/libjpeg-turbo/libjpeg-turbo/blob/8162eddf041e0be26f5c671bb6528723c55fed9d/jdhuff.c#L386-L427"),
        )
        for included, expected, source in notices:
            if hashlib.sha256(included.read_bytes()).hexdigest() != expected:
                raise RuntimeError(f"Missing or changed Huffman refill notice: {included.name}")
            own.append(included)
            refs.append({
                "file": included.name,
                "source": source,
                "source_revision": "8162eddf041e0be26f5c671bb6528723c55fed9d",
                "sha256": expected,
                "license_applies": "IJG",
                "scope": "Huffman refill adaptation, not the libjpeg-turbo library or a Cargo dependency.",
                "zune_original_credit": "https://github.com/etemesi254/zune-image/blob/7ff556d58ddedf6cfba5ae07370bb0664e995b4e/crates/zune-jpeg/src/bitstream.rs#L22-L30",
            })
    return own, refs


def source_fingerprint(root):
    """Hash the complete crate tree, including generated SDK bindings and manifests."""
    contents = hashlib.sha256()
    count = 0
    for path in sorted(root.rglob("*")):
        if path.is_symlink():
            raise RuntimeError(f"Unexpected symlink in reviewed source: {path.name}")
        if not path.is_file() or path == root / ".cargo-ok":
            continue
        contents.update(path.relative_to(root).as_posix().encode() + b"\0")
        contents.update(hashlib.sha256(path.read_bytes()).digest())
        count += 1
    return {"source_files": count, "source_tree_sha256": contents.hexdigest()}


def reviewed_source(key, package, expected):
    root = Path(package["manifest_path"]).parent
    actual = source_fingerprint(root)
    if actual != {name: expected[name] for name in actual}:
        raise RuntimeError(f"Reviewed attribution source differs for {key}")
    vcs = root / ".cargo_vcs_info.json"
    if vcs.exists() and json.loads(vcs.read_bytes())["git"]["sha1"] != expected["revision"]:
        raise RuntimeError(f"Upstream revision differs for {key}")
    return {**expected, "package": key, "authors_as_declared": package["authors"],
            "license_as_declared": package["license"], "pending_review": True}


def compiled_inventory(metadata, log, binary, manifest=None):
    """Cargo metadata also resolves inactive target/dev features. Require the actual build log."""
    events = [json.loads(line) for line in Path(log).read_bytes().splitlines()]
    if not events or events[-1] != {"reason": "build-finished", "success": True}:
        raise SystemExit("Incomplete Cargo build log")
    artifacts = [event for event in events if event["reason"] == "compiler-artifact"]
    if any("external-psp" in a.get("features", []) for a in artifacts):
        raise SystemExit("External PSP feature enabled in a distribution build")
    ids = {a["package_id"] for a in artifacts}
    if (not any(a["package_id"] == metadata["resolve"]["root"] and a.get("executable")
                and Path(a["executable"]).resolve() == Path(binary).resolve() for a in artifacts)
            or not ids.issubset({p["id"] for p in metadata["packages"]})):
        raise SystemExit("Executable or Cargo packages do not match the distribution build")
    selected = [p for p in metadata["packages"] if p["id"] in ids]
    # Fail closed on a partial log, including when an artifact was already fresh.
    tree = subprocess.check_output([
        "cargo", "tree", "--locked", "--offline", "--manifest-path",
        str(manifest or ROOT / "desktop/distribution/Cargo.toml"), "--edges", "normal,build",
        "--prefix", "none", "--format", "{p}",
    ], text=True)
    expected = {tuple(line.split()[:2]) for line in tree.splitlines() if line.strip()}
    actual = {(p["name"], "v" + p["version"]) for p in selected}
    if expected != actual or len(actual) != len(selected):
        raise SystemExit(f"Cargo graph differs from compiler artifacts: {sorted(expected ^ actual)}")
    return selected


def package_notice_guides(target):
    """Keep the bilingual guides navigable in the flat Licenses directory."""
    guides = [
        ROOT / name for name in (
            "THIRD_PARTY_NOTICES.md", "THIRD_PARTY_NOTICES.es.md",
            "desktop/LICENSES.md", "desktop/LICENCIAS.md",
            "desktop/notices/PROVENANCE.md", "desktop/notices/PROVENANCE.es.md",
        )
    ]
    bundled = {path: path.name for path in guides}
    bundled[ROOT / "LICENSE"] = "NODALAB.txt"
    bundled[ROOT / "desktop/notices/NormStroke-CC0.txt"] = "NormStroke-CC0.txt"

    def link(match):
        path = (source.parent / match[1]).resolve(strict=True)
        if path in bundled:
            return f"]({bundled[path]})"
        # Source code, audit evidence and historical inventories stay online.
        kind = "tree" if path.is_dir() else "blob"
        return f"](https://github.com/pabdan2003/nodalab/{kind}/main/{path.relative_to(ROOT).as_posix()})"

    for source in guides:
        text = source.read_text(encoding="utf-8")
        text = re.sub(r"\]\(([^:#()\s]+)\)", link, text)
        (target / source.name).write_text(text, encoding="utf-8")


def collect(target, *, check_release=False, binary=None, distribution=False, build_log=None):
    # Never silently leave obsolete GPL/Qt files in an existing output.
    if target.exists() and any(target.iterdir()):
        raise SystemExit(f"Notice destination is not empty: {target}. Use a new output directory.")
    directory = ROOT / ("desktop/distribution" if distribution else "desktop")
    host, metadata = inventory(directory / "Cargo.toml") if distribution else inventory()
    packages = metadata["packages"]
    if distribution or build_log:
        if not build_log or not binary:
            raise SystemExit("Distribution requires the Cargo build log and executable")
        packages = compiled_inventory(metadata, build_log, binary, directory / "Cargo.toml")
    scopes = dependency_scopes(metadata)
    target.mkdir(parents=True, exist_ok=True)
    shutil.copyfile(ROOT / "LICENSE", target / "NODALAB.txt")
    sibling_notices = defaultdict(list)
    for package in packages:
        if project(package) and notices(package):
            sibling_notices[project(package)].append(package)

    extra = ROOT / "desktop/notices"
    sources = json.loads((extra / "sources.json").read_text(encoding="utf-8"))
    unreviewed = []
    rows = []
    review = []
    checked_sources = []
    pins = json.loads((extra / 'attribution-pins.json').read_bytes())
    missing = []
    adapters = {
        "dispatch-0.2.0+nodalab": "main-queue",
        "block-0.1.6+nodalab": "apple-block",
        "malloc_buf-0.0.6+nodalab": "malloc-slice",
        "objc_exception-0.1.2+nodalab": "objc-catch",
    }
    for package in packages:
        # A vendored third-party crate is a local path, not NODALAB-owned code.
        if package.get("source") is None and package.get("name") in {
                "nodalab-desktop", "nodalab_engine"}:
            continue
        key = package["name"] + "-" + package["version"]
        files = notices(package)
        source = key
        if not files and key not in sources:
            for sibling in sibling_notices[project(package)]:
                if sibling["license"] == package["license"]:
                    files = notices(sibling)
                    source = sibling["name"] + "-" + sibling["version"]
                    break
        refs = []
        if not files and key in sources:
            refs = sources[key]
            source = "upstream"
            files = [extra / entry["file"] for entry in refs]
            for entry, notice in zip(refs, files):
                for relative, source_sha in entry.get("source_file_sha256", {}).items():
                    original = Path(package["manifest_path"]).parent / relative
                    if hashlib.sha256(original.read_bytes()).hexdigest() != source_sha:
                        raise RuntimeError(f"Pinned source differs for {key}: {relative}")
                expected = entry.get("sha256")
                if expected and hashlib.sha256(notice.read_bytes()).hexdigest() != expected:
                    raise RuntimeError(f"Pinned notice differs for {key}: {notice.name}")
            if any(entry.get("review") for entry in refs):
                review.append(key)
        selection = chosen(package)
        if package["name"] in {"zune-core", "zune-jpeg"}:
            if key not in ZUNE_LICENSES or selection != "MIT":
                raise RuntimeError(f"Unreviewed JPEG dependency: {key}")
            files, refs = zune_mit_notices(package, extra, files)
            if any(entry.get("review") for entry in refs):
                review.append(key)
        if selection is None:
            unreviewed.append({"package": key, "declared": package.get("license")})
        if (key, selection) == ("self_cell-1.3.0", "Apache-2.0"):
            # This exact package ships Apache *or* GPL. Only Apache was chosen;
            # ensure its actual notice is available before suppressing the alternative.
            apache = [p for p in files if p.name == "LICENSE-APACHE"]
            if len(apache) != 1 or "Apache License" not in apache[0].read_text(encoding="utf-8"):
                raise RuntimeError(f"Upstream Apache notice missing for {key}")
            files = [p for p in files if p.name != "LICENSE-GPLv2"]
        if not files:
            missing.append(key)
        else:
            folder = target / source
            folder.mkdir(exist_ok=True)
            for path in files:
                shutil.copyfile(path, folder / path.name)
        record = {k: package[k] for k in (
            "name", "version", "license", "authors", "repository", "source")}
        if key in adapters:
            local = ROOT / "desktop/distribution" / adapters[key]
            if (package["source"] is not None or Path(package["manifest_path"]).parent.resolve() != local.resolve()
                    or (local / "LICENSE").read_bytes() != (ROOT / "LICENSE").read_bytes() or selection != "MIT"):
                raise SystemExit(f"Unexpected source or license for NODALAB adapter {key}")
            record["local_implementation"] = local.relative_to(ROOT).as_posix()
        if key == "objc2-encode-4.0.3":
            rev = json.loads((Path(package["manifest_path"]).parent / ".cargo_vcs_info.json").read_bytes())
            if rev["git"]["sha1"] != "4fc083f1c6d6784577e38b0ee8dbd344481e2fd2":
                raise SystemExit("Unexpected objc2-encode revision")
        if key == "iced_tiny_skia-0.13.0" and package["source"] is None:
            record["local_patch"] = "desktop/vendor/iced_tiny_skia-0.13.0/NODALAB-PATCH.md"
            record["upstream_revision"] = "9458967963411b04dd8d41aa06b6349fbeb7a1f6"
            if (not distribution or not files or
                    (Path(package["manifest_path"]).parent / "LICENSE").read_bytes() !=
                    (extra / "iced_core-0.13.2-LICENSE.txt").read_bytes()):
                raise RuntimeError("Missing or modified license for the CPU renderer")
        if key == "iced_graphics-0.13.0" and package.get("source") is None:
            record["local_patch"] = "desktop/vendor/iced_graphics-0.13.0/NODALAB-PATCH.md"
            record["upstream_revision"] = "9458967963411b04dd8d41aa06b6349fbeb7a1f6"
        if key in pins:
            snapshot = reviewed_source(key, package, pins[key])
            snapshot["notice_files"] = [str(Path(source) / path.name) for path in files]
            snapshot["dependency_scope"] = sorted(scopes.get(package["id"], {"metadata only"}))
            checked_sources.append(snapshot)
        record["license_selected"] = selection
        record["dependency_scope"] = sorted(scopes.get(package["id"], {"metadata only"}))
        record["notices"] = [str(Path(source) / path.name) for path in files]
        if refs:
            record["upstream"] = refs
        elif source != key:
            record["notice_from_related_package"] = source
            review.append(key)
        rows.append(record)
    asset, blockers = asset_check(host, packages, binary)
    cmos = {"model": "NODALAB CMOS Level 1", "license": "MIT",
            "example_sha256": hashlib.sha256((ROOT / "nodalab/assets/cmos-demo.spice").read_bytes()).hexdigest(),
            "binary_check_passed": False}
    if binary:
        if problem := check_cmos(Path(binary).read_bytes()):
            blockers.append(problem)
        else:
            cmos["binary_check_passed"] = True
    if build_log and host == "aarch64-apple-darwin":
        expected = {"dispatch-0.2.0+nodalab"} if distribution else set(adapters)
        actual = {f"{p['name']}-{p['version']}" for p in rows if "local_implementation" in p}
        if expected != actual:
            blockers.append("Unexpected macOS adapter set.")
        if not distribution and not {"metal", "wgpu", "iced_wgpu"}.issubset({p["name"] for p in rows}):
            blockers.append("Missing Metal backend in the accelerated build.")
    if distribution:
        if host != "aarch64-apple-darwin" or not binary or b"NODALAB-CPU-MACOS-V1" not in Path(binary).read_bytes():
            blockers.append("Expected an Apple Silicon software-renderer build.")
        if any(p["name"] == "dispatch" and p["source"] is not None for p in packages):
            blockers.append("Unexpected third-party dispatch package.")
    silkscreen = silkscreen_asset_check(target, binary)
    if asset["uses_vetted_vendor_source"]:
        (target / "NODALAB-control-font-MIT.txt").write_text(
            "Nodalab-Controls.ttf: original NODALAB control glyphs\n"
            "Copyright 2026 NODALAB contributors\n\n" + (ROOT / "LICENSE").read_text(encoding="utf-8"),
            encoding="utf-8")
    if missing: blockers.append("Some upstream notice sets are missing; see pending_upstream_notices.")
    if checked_sources and not review: blockers.append("Pinned attribution reviews are unresolved.")
    if review: blockers.append("Attribution needs review; see pending_attribution_review.")
    if unreviewed: blockers.append("New/unreviewed license expressions; see unreviewed_expressions.")
    manifest = dict(build_profile="macos-cpu" if distribution else "standard", host=host, os=platform.system(), packages=rows,
                    lock_sha256=hashlib.sha256((directory/"Cargo.lock").read_bytes()).hexdigest(),
                    artifact_kind="local verification; notice paths relative to generated Licenses/",
                    runtime_scope=("Cargo release compiler artifacts including build dependencies" if distribution else "host-target Cargo graph, not a linked-binary attestation"),
                    external_tools_excluded=["KLayout", "KPEX", "IHP SG13G2 PDK", "ngspice", "PSP103",
                                             "Icarus Verilog", "Verilator", "Yosys", "GNU Make",
                                             "OpenROAD", "OpenROAD-flow-scripts"],
                    project_code="MIT", embedded_cmos=cmos, embedded_control_font=asset, embedded_silkscreen_font=silkscreen,
                    no_distribution=bool(blockers), release_blockers=blockers,
                    unreviewed_expressions=unreviewed,
                    pending_upstream_notices=missing, pending_attribution_review=review)
    (target / "attribution-review.json").write_text(
        json.dumps(checked_sources, indent=2) + "\n", encoding="utf-8")
    (target / "inventory.json").write_text(json.dumps(manifest, indent=2) + "\n", encoding="utf-8")
    package_notice_guides(target)
    print(f"{len(rows)} dependency records; {len(missing)} missing notice sets; "
          f"{len(review)} attribution reviews; {len(unreviewed)} unreviewed expressions. "
          + ("Distribution checks passed." if check_release and not blockers else "Local verification only (see release_blockers)."))
    if check_release and blockers:
        raise SystemExit("DISTRIBUTION BLOCKED: " + "\n".join(blockers))


if __name__ == "__main__":
    import argparse
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("directory", type=Path)
    parser.add_argument("--build-log", type=Path)
    parser.add_argument("--distribution", action="store_true")
    parser.add_argument("--check-release", action="store_true",
                        help="fail if any code, font or attribution is not cleared")
    parser.add_argument("--binary", type=Path, help="actual release executable for the font check")
    flags = parser.parse_args()
    collect(flags.directory, check_release=flags.check_release, binary=flags.binary, distribution=flags.distribution, build_log=flags.build_log)
