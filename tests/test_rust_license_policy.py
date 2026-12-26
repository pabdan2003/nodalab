"""Offline unit tests for the Rust preview's distribution gate; no new deps."""
import importlib.util
from pathlib import Path
import json
import re
import pytest

ROOT=Path(__file__).resolve().parents[1]
spec=importlib.util.spec_from_file_location("rust_notices", ROOT/"scripts/package_rust_notices.py")
rules=importlib.util.module_from_spec(spec)
spec.loader.exec_module(rules)

def pkg(expr,name="sample",version="1"):
    return {"name":name,"version":version,"license":expr}

def test_license_options_do_not_hide_required_terms():
    assert rules.chosen(pkg("MIT OR Apache-2.0"))=="MIT"
    assert rules.chosen(pkg("(MIT OR Apache-2.0) AND Unicode-3.0"))=="MIT AND Unicode-3.0"
    assert rules.chosen(pkg("Apache-2.0 AND MIT"))=="Apache-2.0 AND MIT"
    assert rules.chosen(pkg("Apache-2.0 OR GPL-2.0-only","self_cell","1.3.0"))=="Apache-2.0"
    for expr in (None,"GPL-3.0-only","AGPL-3.0-only","MIT AND GPL-2.0-only","LicenseRef-Unknown"):
        assert rules.chosen(pkg(expr)) is None

def test_release_and_local_preview_differ(tmp_path,monkeypatch):
    root="own"
    monkeypatch.setattr(rules,"inventory",lambda:("aarch64-apple-darwin",{
        "resolve":{"root":root,"nodes":[{"id":root,"deps":[]}]},
        "packages":[{"id":root,"name":"nodalab-desktop","source":None,"repository":None,"targets":[]}]
    }))
    rules.collect(tmp_path/"dev")
    report=json.loads((tmp_path/"dev"/"inventory.json").read_text())
    assert report["no_distribution"] and any("Font Awesome" in x for x in report["release_blockers"])
    with pytest.raises(SystemExit, match="DISTRIBUTION BLOCKED"):
        rules.collect(tmp_path/"release",check_release=True)
    with pytest.raises(SystemExit, match="not empty"):
        rules.collect(tmp_path/"dev")

def test_bilingual_notice_guides(tmp_path):
    rules.package_notice_guides(tmp_path)
    pairs = [
        ("THIRD_PARTY_NOTICES.md", "THIRD_PARTY_NOTICES.es.md"),
        ("LICENSES.md", "LICENCIAS.md"),
        ("PROVENANCE.md", "PROVENANCE.es.md"),
    ]
    for english, spanish in pairs:
        en = (tmp_path / english).read_text(encoding="utf-8")
        es = (tmp_path / spanish).read_text(encoding="utf-8")
        assert f"[Español]({spanish})" in en
        assert f"[English]({english})" in es
        for text in (en, es):
            for url in re.findall(r"\]\(([^)]+)\)", text):
                if not url.startswith("https://"):
                    assert url in {"NODALAB.txt", "NormStroke-CC0.txt"} or (tmp_path / url).is_file()
        # Translations must preserve the cited evidence and exact digests.
        for pattern in (r"https://[^)]+", r"\b[0-9a-f]{64}\b"):
            assert sorted(re.findall(pattern, en)) == sorted(re.findall(pattern, es))


def test_font_gate_checks_vendor_and_real_artifact_bytes(tmp_path):
    vendor=ROOT/"desktop/vendor/iced_graphics-0.13.0"
    package={"name":"iced_graphics","version":"0.13.0","manifest_path":str(vendor/"Cargo.toml")}
    source=(vendor/"fonts/Nodalab-Controls.ttf").read_bytes()
    artifact=tmp_path/"mock-artifact"
    artifact.write_bytes(b"probe"+source)
    asset,problems=rules.asset_check("aarch64-apple-darwin",[package],artifact)
    assert not problems and asset["contains_vetted_replacement"] and not asset["contains_original_font"]
    artifact.write_bytes(b"probe")
    assert rules.asset_check("aarch64-apple-darwin",[package],artifact)[1]
    package["manifest_path"]=str(tmp_path/"unreviewed"/"Cargo.toml")
    artifact.write_bytes(source)
    assert rules.asset_check("aarch64-apple-darwin",[package],artifact)[1]


def test_reviewed_attribution_includes_generated_sources(tmp_path):
    package = {**pkg("MIT"), "manifest_path": str(tmp_path / "Cargo.toml"), "authors": ["Author"]}
    (tmp_path / "Cargo.toml").write_text('license = "MIT"')
    (tmp_path / "bindings.rs").write_text("pub struct Generated;")
    pin = rules.source_fingerprint(tmp_path)
    assert rules.reviewed_source("sample", package, pin)["pending_review"]
    (tmp_path / "bindings.rs").write_text("pub struct Changed;")
    with pytest.raises(RuntimeError, match="attribution source differs"):
        rules.reviewed_source("sample", package, pin)


def test_distribution_requires_complete_build_and_matching_graph(tmp_path, monkeypatch):
    binary = tmp_path / "nodalab-desktop"
    log = tmp_path / "build.json"
    metadata = {"resolve": {"root": "app"}, "packages": [
        {"id": name, "name": name, "version": "1"} for name in ("app", "active", "unused")]}
    events = [{"reason": "compiler-artifact", "package_id": "app", "executable": str(binary)},
              {"reason": "compiler-artifact", "package_id": "active"},
              {"reason": "build-finished", "success": True}]
    monkeypatch.setattr(rules.subprocess, "check_output", lambda *a, **kw: "app v1\nactive v1\n")
    log.write_text("\n".join(map(json.dumps, events)))
    assert [p["id"] for p in rules.compiled_inventory(metadata, log, binary)] == ["app", "active"]
    with pytest.raises(SystemExit, match="Executable"):
        rules.compiled_inventory(metadata, log, tmp_path / "different")
    log.write_text("\n".join(map(json.dumps, events[::2])))
    with pytest.raises(SystemExit, match="graph differs"):
        rules.compiled_inventory(metadata, log, binary)
    events[1]["features"] = ["external-psp"]
    log.write_text("\n".join(map(json.dumps, events)))
    with pytest.raises(SystemExit, match="External PSP"):
        rules.compiled_inventory(metadata, log, binary)
    log.write_text(json.dumps(events[0]))
    with pytest.raises(SystemExit, match="Incomplete"):
        rules.compiled_inventory(metadata, log, binary)

def test_cmos_distribution_is_independent_of_external_models():
    example = (ROOT / "nodalab/assets/cmos-demo.spice").read_bytes()
    assert rules.check_cmos(example) is None
    assert rules.check_cmos(b"no example")
    for marker in (b"psp103.osdi", b"cornerMOSlv.lib", b"pre_osdi "):
        assert rules.check_cmos(example + marker)


def test_bundle_rejects_unstaged_eda_files_and_missing_notices(tmp_path):
    app = tmp_path / "App"
    staged = tmp_path / "notices"
    target = app / "Contents/Resources/Licenses"
    staged.mkdir()
    target.mkdir(parents=True)
    for name in ("MacOS/nodalab-desktop", "Info.plist", "Resources/NODALAB.icns"):
        path = app / "Contents" / name
        path.parent.mkdir(exist_ok=True)
        path.touch()
    for folder in (staged, target):
        (folder / "inventory.json").write_text("{}")
        (folder / "LICENSE").write_text("MIT")
    rules.check_bundle_assets(app, staged)
    for name in ("mos.osdi", "core.lydrc", "KLayout", "kpex", "psp103.va", "ngspice", "blob",
                 "iverilog", "vvp", "verilator_bin", "openroad", "yosys", "gmake", "netlist.v",
                 "run.tcl", "cell.lib", "trace.vcd", "config.mk", "mask.gdsii"):
        for folder in (staged, target):
            (folder / name).write_bytes(b"\xcf\xfa\xed\xfe\x00" if name == "blob" else b"text")
        with pytest.raises(ValueError, match="External tool"):
            rules.check_bundle_assets(app, staged)
        for folder in (staged, target):
            (folder / name).unlink()
    extra = app / "Contents/MacOS/other"
    extra.touch()
    with pytest.raises(ValueError, match="Unexpected bundle"):
        rules.check_bundle_assets(app, staged)
    extra.unlink()
    link = target / "lib"
    link.symlink_to(staged)
    with pytest.raises(ValueError, match="Unexpected link"):
        rules.check_bundle_assets(app, staged)
    link.unlink()
    (target / "LICENSE").unlink()
    with pytest.raises(ValueError, match="Missing notice"):
        rules.check_bundle_assets(app, staged)
