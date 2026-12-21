"""Run the standalone Rust tests, then reopen edited files with the Qt application."""
import json
import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))


def check_scope(directory):
    """Compare actual Rust PTY input and test waves with the original Qt reader and screen."""
    from math import isclose
    from nodalab.engine.hw_stream import HardwareStreamThread
    from nodalab.ui.dialogs.oscilloscope_dialog import _Screen

    def close(x, y):
        assert isclose(x, y, abs_tol=1e-10, rel_tol=1e-10), (x, y)

    from nodalab.ui.dialogs.oscilloscope_dialog import _TIME_DIV_PRESETS, _V_DIV_PRESETS
    scales = json.loads((directory / "scope-scales.json").read_text())
    for qt, rust in zip((_TIME_DIV_PRESETS, _V_DIV_PRESETS), scales, strict=True):
        for (value, _), actual in zip(qt, rust, strict=True):
            close(value, actual)
    print("Qt/Rust: time and voltage presets match.")

    def compare_rows(expected, actual):
        assert len(expected) == len(actual), (len(expected), len(actual))
        for row, reference in zip(expected, actual, strict=True):
            for x, y in zip(row, reference, strict=True):
                close(x, y)

    names = ["sine", "square", "triangle"]
    if os.name == "posix":
        names.append("serial")
    for name in names:
        case = json.loads((directory / f"scope-{name}.json").read_text())
        reader = HardwareStreamThread(case["cfg"])
        samples = []

        def collect(ts, a, b):
            samples.extend(zip(ts, a, b, strict=True))
            reader._stop = len(samples) >= len(case["samples"])

        reader.samples_received.connect(collect)
        if name == "serial":
            # Use another virtual port with the original PySerial loop. Leave
            # the physical ports on the developer's machine untouched.
            import pty
            from threading import Timer
            master, slave = pty.openpty()
            reader.cfg.update(port=os.ttyname(slave), baud=115200)
            errors = []
            reader.error_occurred.connect(errors.append)
            writer = Timer(0, os.write, (master, bytes(case["bytes"])))
            reader.connection_state.connect(lambda ready: writer.start() if ready else None)
            timeout = Timer(3, setattr, (reader, "_stop", True))
            try:
                timeout.start()
                reader._run_serial()
                assert not errors, errors
            finally:
                timeout.cancel()
                os.close(slave)
                os.close(master)
                if writer.ident is not None:
                    writer.join(1)
        else:
            reader._run_mock()
        compare_rows(case["samples"], samples)
        screen = _Screen()
        screen.trig_source = "B"
        screen.trig_edge = "falling"
        screen.trig_level = 0.1
        screen.invert_b = True
        screen.coupling_a = "AC"
        screen.push(*zip(*samples))
        assert screen.triggered
        close(screen.t_window_end, case["end"])
        span = 10 * screen.time_div
        start = screen.t_window_end - span
        for channel, result in zip("AB", case["channels"], strict=True):
            visible = [((t - start) / span, v) for t, v in screen.visible_samples(channel)]
            compare_rows(result["points"], visible)
            measurements = screen.measurements(channel)
            for key in ("average", "rms", "vpp", "frequency"):
                close(result[key], measurements[key])
        print(f"Qt/Rust {name}: {len(samples)} calibrated pairs, trigger, visible A/B and measurements match.")
        screen.close()


def check_sweeps(directory):
    """Use the same solvers as the original Bode and DC sweep windows."""
    import cmath
    import numpy as np
    from nodalab.engine import MNASolver, VoltageSourceAC, Resistor, Capacitor, VoltageSource, Impedance
    from nodalab.engine.native_dc import source_sweep

    solver = MNASolver()
    parts = [VoltageSourceAC("V1", "in", "0", 1, 1000, mode="rms"),
             Resistor("R1", "in", "out", 1000), Capacitor("C1", "out", "0", 1e-6)]
    response = solver.solve_ac(parts, 1, 1e5, points=401, scale="log")
    hz, out = response["frequencies"], response["voltages"]["out"]
    noise = solver.thermal_noise(parts, hz, "out", "0", "V1", 300, source_resistor="R1")
    rows = np.loadtxt(directory / "bode.csv", delimiter=",", skiprows=1)
    expected = np.column_stack((hz, 20*np.log10(np.abs(out)), np.rad2deg(np.unwrap(np.angle(out))),
                                noise["output"], noise["input"], noise["noise_figure_db"]))
    np.testing.assert_allclose(rows[:, :3], expected[:, :3], rtol=1e-9, atol=1e-9)
    np.testing.assert_allclose(rows[:, 3:5], expected[:, 3:5], rtol=1e-9, atol=0)
    np.testing.assert_allclose(rows[:, 5], expected[:, 5], atol=1e-9)
    np.testing.assert_allclose(json.loads((directory / "band.json").read_text()),
                               [noise["output_rms"], noise["input_rms"]], rtol=1e-9, atol=0)
    parts = [VoltageSource("V1", "in", "0", 5), parts[1], Resistor("R2", "out", "0", 2000)]
    expected, stopped = source_sweep(solver, parts, "V1", 5, -5, 101, "out")
    assert not stopped
    np.testing.assert_allclose(np.loadtxt(directory / "dc.csv", delimiter=",", skiprows=1),
                               expected, rtol=1e-9, atol=1e-9)
    ac = solver.solve_ac_single(
        [VoltageSourceAC("VAC1", "in", "0", 200, 60, mode="rms"),
         Impedance("Z1", "in", "0", cmath.rect(4, -cmath.pi/3))], 60)
    total = ac["total"]
    expected = []
    for domain, pf in [("auto", 1), ("inductive", 0.95), ("capacitive", 0.4)]:
        result = solver.correct_power_factor(total, 60, pf, target_type=domain)
        expected.append([total["P"], total["Q"], result["Q_new"], result["value"]])
    np.testing.assert_allclose(json.loads((directory / "power.json").read_text()),
                               expected, rtol=1e-9, atol=1e-12)
    print("Qt/Rust: complex AC power and 3 power factor corrections match.")
    print("Qt/Rust: 401 Bode and noise points, band RMS and 101 DC divider points match.")


def check_filters(window, directory):
    import numpy as np
    from nodalab.ui.dialogs.bode_dialog import BodeDialog
    from nodalab.ui.style import COLORS

    window._open_circuit(str(ROOT / "examples/active-filters.csin"))
    dialog = BodeDialog(window.scene, COLORS)
    nets = window.scene.extract_netlist()
    for source, component in [("FGEN1", "U1A"), ("FGEN2", "U2B")]:
        output = nets[f"{component}__p1"]
        dialog.cb_input.setCurrentIndex(next(i for i in range(dialog.cb_input.count())
                                             if dialog.cb_input.itemData(i).name == source))
        dialog.cb_out.setCurrentText(output)
        assert dialog.cb_out.currentText() == output
        dialog._run_sweep()
        expected = np.column_stack((dialog._freqs, 20*np.log10(np.maximum(np.abs(dialog._H), 1e-30)),
                                    np.rad2deg(np.unwrap(np.angle(dialog._H)))))
        actual = np.loadtxt(directory / f"{component}.csv", delimiter=",", skiprows=1)
        np.testing.assert_allclose(actual, expected, rtol=1e-8, atol=1e-7)
        print(f"Qt BodeDialog/Rust: {source} to {component} ({output}), {len(actual)} points match.")
    dialog.close()


def check_spi(directory):
    import csv
    from nodalab.ui.dialogs.spi_capture_dialog import SpiCaptureDialog

    dialog = SpiCaptureDialog()
    signals = {"clock": [3.3 if i in (3, 5, 7, 9) else 0 for i in range(13)],
               "out": [3.3]*13, "in": [0]*13, "select": [0 if 1 < i < 11 else 3.3 for i in range(13)]}
    dialog.set_available(signals)
    for combo, name in zip(dialog.channels, signals, strict=True):
        combo.setCurrentText(name)
    dialog.width.setValue(4)
    dialog.acquire.click()
    for lo, hi in [(0, 8), (6, 13)]:
        dialog.push(list(range(lo, hi)), {k: v[lo:hi] for k, v in signals.items()})
    dialog.decode.click()
    assert len(dialog.samples) == 13 and len(dialog.events) == 3
    with (directory / "spi.csv").open() as file:
        for row, event in zip(csv.DictReader(file), dialog.events, strict=True):
            assert row["Event"] == event["kind"] and int(row["Frame"]) == event["frame"]
            assert int(row["Bits"]) == event["bits"]
            if event["kind"] == "word":
                assert int(row["MOSI"], 16) == event["mosi"]
                assert int(row["MISO"], 16) == event["miso"]
    dialog.close()
    print("Qt/Rust: overlapping SPI captures match on both data lines.")


def check_logic(window, directory):
    """Resolve the saved wires in Qt, independently of the Rust editor."""
    from nodalab.ui.digital_circuit import DigitalTick
    from nodalab.ui.scene import expand_subcircuits
    from nodalab.circuit_analyzer import DEFAULT_STANDARD as std

    window._open_circuit(str(ROOT / "examples/subcircuit.csin"))
    scene = window._sheets[0]["scene"]
    saved = json.loads((ROOT / "examples/subcircuit.csin").read_text())["sheets"][0]
    assert {c.name: c.value for c in scene.components if c.comp_type == "LOGIC_STATE"} == {
        c["name"]: c["value"] for c in saved["components"] if c["type"] == "LOGIC_STATE"}
    flat, nets = expand_subcircuits(scene.components, scene.extract_netlist())
    assert any(item.name.startswith("X1/") for item in flat)
    expected = json.loads((directory / "hierarchy.json").read_text())
    assert len(expected) == 8
    for mask, levels in enumerate(expected):
        for item in flat:
            if item.comp_type == "LOGIC_STATE":
                item.value = int(bool(mask & (8 >> int(item.name[-1]))))
        volts = {}
        DigitalTick().apply(flat, nets, volts)
        assert [volts[nets[f"LED{i}__p1"]] for i in (1, 2, 3)] == [
            std.Voh if b else std.Vol for b in levels], mask
    for index in range(4):
        window._open_circuit(str(directory / f"generated-logic-{index}.csin"))
        scene = window.scene
        nets = scene.extract_netlist()
        output = next(c for c in scene.components if c.comp_type == "NET_LABEL_OUT")
        for mask in range(8):
            volts = {key: std.Voh if mask & bit else std.Vol for key, bit in zip("ABC", (4, 2, 1))}
            DigitalTick().apply(scene.components, nets, volts)
            expect = std.Voh if bin(mask).count("1") % 2 else std.Vol
            assert volts[nets[output.name + "__p1"]] == expect, (index, mask, volts)
    print("Qt/Rust: 24 subcircuit output levels and 32 generated gate combinations match.")
    from nodalab.ui.dialogs.circuit_analyzer_dialog import _format_pos_cover, _format_sop_cover, _pos_cover, _sop_cover

    rows = json.loads((directory / "truth-cover-3.json").read_text())
    assert len(rows) == 256
    for function, pair in enumerate(rows):
        on = [i for i in range(8) if function & (1 << i)]
        expected = [_format_sop_cover(_sop_cover(on, [], 3), "ABC", "math_prime"),
                    _format_pos_cover(_pos_cover(on, [], 3), "ABC", "math_prime")]
        assert pair == expected, (function, pair, expected)
    print("Qt/Rust: SOP and POS equations match for all 256 three-input truth tables.")

    from nodalab.ui.dialogs.circuit_analyzer_dialog import CircuitAnalyzerDialog
    maps = json.loads((directory / "maps.json").read_text())
    assert len(maps) == 8
    for case in maps:
        dialog = CircuitAnalyzerDialog(window)
        try:
            dialog.var_inputs = case["names"]
            dialog.truth_data.clear()
            dialog.truth_data.update({("Y", row): "01X"[value]
                                      for row, value in enumerate(case["values"])})
            _, _, rows, cols, _ = dialog._kmap_axis_labels()
            assert [int(i + j, 2) for i in rows for j in cols] == case["cells"]
            groups = dialog._build_kmap_groups("Y", "pos" if case["pos"] else "sop")
            assert sorted(g["cells"] for g in groups) == sorted(case["groups"]), case
        finally:
            dialog.close()
    print("Qt/Rust: Karnaugh cell order and SOP/POS groups match for 1-4 inputs.")
    for case in json.loads((directory / "truth-cover-expanded.json").read_text()):
        dialog = CircuitAnalyzerDialog(window)
        try:
            names = case["inputs"]
            dialog.in_edit.setText(", ".join(names[2:]))
            dialog._add_input()
            assert dialog.var_inputs == names
            dialog.truth_data.update({("Y", row): str(value)
                                      for row, value in enumerate(case["values"])})
            dialog.tabs.setCurrentIndex(1)
            assert dialog.truth_table.rowCount() == len(case["values"])
            dialog._simplify_and_show("sop")
            plan = dialog._last_simplification["Y"]
            assert _format_sop_cover(plan["sop_cover"], names, "math_prime") == case["sop"]
            assert _format_pos_cover(plan["pos_cover"], names, "math_prime") == case["pos"]
            print(f"Qt CircuitAnalyzerDialog/Rust: {len(names)} inputs, "
                  f"{len(case['values'])} rows and both simplified equations match.")
        finally:
            dialog.close()


def check_spice_sweeps(window, directory):
    """Compare the model embedded in the same .csin through the Qt Bode dialog."""
    from unittest.mock import patch
    import numpy as np
    from PyQt6.QtWidgets import QMessageBox
    from nodalab.ui.dialogs.bode_dialog import BodeDialog

    for model, node in (("diode", "base"), ("bjt", "out"), ("mos3", "out"),
                        ("pmos", "out"), ("pnp", "out"), ("inverted", "0")):
        inverted = model == "inverted"
        with patch.object(QMessageBox, "critical", side_effect=AssertionError), \
             patch.object(QMessageBox, "warning", side_effect=AssertionError):
            window._open_circuit(str(directory / f"spice-{model}.csin"))
            dialog = BodeDialog(window.scene, {}, window)
        try:
            dialog.cb_out.setCurrentText(node)
            assert dialog.cb_out.currentText() == node
            dialog.sb_fstart.setValue(1)
            dialog.sb_fstop.setValue(10000 if inverted else 1e8)
            dialog.sp_points.setValue(101)
            dialog.chk_noise.setChecked(True)
            dialog.sb_temperature.setValue(26.85)
            dialog.cb_nf_source.setCurrentText("R1")
            if inverted:
                dialog.cb_ref.setCurrentText("out")
                dialog.cb_nf_load.setCurrentText("RLOAD")
                dialog.cb_scale.setCurrentIndex(dialog.cb_scale.findData("linear"))
                assert dialog.cb_ref.currentText() == "out"
                assert dialog.cb_nf_load.currentText() == "RLOAD"
            with patch.object(QMessageBox, "warning", side_effect=AssertionError):
                dialog._run_sweep()
            assert dialog._noise is not None
            expected = np.column_stack((
                dialog._freqs,
                20 * np.log10(np.maximum(np.abs(dialog._H), 1e-30)),
                np.degrees(np.unwrap(np.angle(dialog._H))),
                dialog._noise["output"], dialog._noise["input"],
                dialog._noise["noise_figure_db"],
            ))
            actual = np.loadtxt(directory / f"spice-{model}.csv", delimiter=",", skiprows=1)
            np.testing.assert_allclose(actual[:, :3], expected[:, :3], rtol=1e-5, atol=1e-5)
            np.testing.assert_allclose(actual[:, 3:5], expected[:, 3:5], rtol=1e-5, atol=0)
            np.testing.assert_allclose(actual[:, 5], expected[:, 5], rtol=1e-5, atol=1e-5)
            print(f"Qt/Rust saved SPICE {model}: 101 gain, phase and noise samples match.")
        finally:
            dialog.close()


def check_meter(window, directory):
    from nodalab.ui.dialogs.multimeter_dialog import MultimeterDialog
    window._open_circuit(str(ROOT / "examples/multimeter-dc.csin"))
    item = next(c for c in window.scene.components if c.name == "XMM1")
    meter = MultimeterDialog(item, window)
    try:
        cases = json.loads((directory / "meter-text.json").read_text())
        for value, unit, expected in cases:
            meter._set_quantity("OHM" if unit == "Ω" else unit)
            assert meter.btn_ac.isEnabled() == meter.btn_dc.isEnabled() == (unit != "Ω")
            item.meter_reading = value
            meter._refresh_display()
            assert meter.display.text() == expected, (meter.display.text(), expected)
        print(f"Qt/Rust: {len(cases)} multimeter readings match across V, A and resistance.")
    finally:
        meter.close()


def check_fabrication(directory):
    """Rasterize the subset emitted by our Gerber writer, independently of either editor."""
    from io import BytesIO
    from math import isclose
    from re import fullmatch
    from zipfile import ZipFile
    from PyQt6.QtCore import Qt, QPointF
    from PyQt6.QtGui import QImage, QPainter, QPen, QPainterPath
    from PyQt6.QtPdf import QPdfDocument
    from nodalab.pcb import PcbBoard, FOOTPRINT_OPTIONS, FOOTPRINT_LIBRARY, PCB_CONNECTOR
    from nodalab.pcb_fabrication import mechanical_dxf, electrical_test_netlist, manufacturing_archive
    from dataclasses import asdict

    expected = {k: asdict(FOOTPRINT_LIBRARY[k]) for k in FOOTPRINT_OPTIONS[PCB_CONNECTOR]}
    assert json.loads(json.dumps(expected)) == json.loads(
        (ROOT / "desktop/src/physical/connectors.json").read_text())
    def render(payload):
        image = QImage(1600, 1000, QImage.Format.Format_Grayscale8)
        image.fill(0)
        painter = QPainter(image)
        painter.scale(20, 20)
        painter.translate(0, 50)
        painter.scale(1, -1)
        region = False
        tools = {}
        try:
            for line in payload.decode("ascii").splitlines():
                if m := fullmatch(r"%ADD(\d+)C,([\d.]+)\*%", line):
                    tools[m[1]] = float(m[2])
                elif m := fullmatch(r"D(\d+)\*", line):
                    painter.setPen(QPen(Qt.GlobalColor.white, tools[m[1]],
                                        Qt.PenStyle.SolidLine, Qt.PenCapStyle.RoundCap))
                elif line == "G36*":
                    region = True
                elif line == "G37*":
                    painter.fillPath(path, Qt.GlobalColor.white)
                    region = False
                elif line.startswith("X"):
                    m = fullmatch(r"X(-?\d+)Y(-?\d+)D0([12])\*", line)
                    assert m, line
                    point = QPointF(int(m[1])/1e6, int(m[2])/1e6)
                    if m[3] == "2":
                        path = QPainterPath(point)
                    elif region:
                        path.lineTo(point)
                    else:
                        painter.drawLine(last, point)
                    last = point
        finally:
            painter.end()
        return int.from_bytes(image.constBits().asstring(image.sizeInBytes()), "little")

    import tarfile
    from PyQt6.QtSvg import QSvgRenderer
    from nodalab.pcb_fabrication import cnc_archive, fabrication_geometry, odb_archive

    def svg_pixels(data):
        renderer = QSvgRenderer(data)
        assert renderer.isValid()
        output = QImage(1600, 1000, QImage.Format.Format_Grayscale8)
        output.fill(255)
        painter = QPainter(output)
        renderer.render(painter)
        painter.end()
        return int.from_bytes(output.constBits().asstring(output.sizeInBytes()), "little")

    pcb = PcbBoard.from_dict(json.loads((directory / "fab34.kpcb").read_bytes())["board"])
    with tarfile.open(directory / "fab34.tgz") as rust, tarfile.open(fileobj=BytesIO(odb_archive(pcb))) as qt:
        assert sorted(rust.getnames()) == sorted(qt.getnames())
        for member in qt.getmembers():
            if member.isfile() and not member.name.endswith(("/f.mask/features", "/b.mask/features", "/top/features")):
                assert rust.extractfile(member.name).read() == qt.extractfile(member).read(), member.name
    with ZipFile(directory / "fab34-cnc.zip") as rust, ZipFile(BytesIO(cnc_archive(fabrication_geometry(pcb)))) as qt:
        assert rust.testzip() is None and sorted(rust.namelist()) == sorted(qt.namelist())
        for filename in ("outline.svg", "drills.drl"):
            assert rust.read(filename) == qt.read(filename)
        for filename in ("front-copper.svg", "back-copper.svg"):
            left = svg_pixels(rust.read(filename))
            right = svg_pixels(qt.read(filename))
            ratio = (left ^ right).bit_count() / (1600 * 1000 * 8 - (left & right).bit_count())
            print(f"CNC {filename} Qt/Rust pixel difference: {ratio:.3%}")
            assert ratio < .025

    pdf = QPdfDocument(None)
    assert pdf.load(str(directory / "fab34.pdf")) == QPdfDocument.Error.None_
    assert isclose(pdf.pagePointSize(0).width()*25.4/72, 100., abs_tol=1e-4)
    for name in ("fab34", "inner34"):
        board = PcbBoard.from_dict(json.loads((directory / (name + ".kpcb")).read_bytes())["board"])
        if name == "fab34":
            assert mechanical_dxf(board) == (directory / "fab34.dxf").read_bytes()
            assert electrical_test_netlist(board) == (directory / "fab34.ipc").read_bytes()
            assert board.footprints[0].reference == "J1" and len(board.zone_islands()) == 1
            from nodalab.pcb_high_speed import track_lengths
            assert isclose(track_lengths(board.tracks)[0], 51, abs_tol=1e-6)
        else:
            assert board.tracks[1].layer == "In1.Cu" and len(board.vias[1].layers) == 4
        with ZipFile(directory / (name + ".zip")) as rust, ZipFile(BytesIO(manufacturing_archive(board))) as qt:
            assert rust.testzip() is None and sorted(rust.namelist()) == sorted(qt.namelist())
            for filename in rust.namelist():
                a, b = rust.read(filename), qt.read(filename)
                if a == b:
                    continue
                assert filename.endswith(".gbr") and a.splitlines()[:6] == b.splitlines()[:6]
                left, right = render(a), render(b)
                difference = (left ^ right).bit_count() / max(1, (left | right).bit_count())
                print(f"{name} {filename} Qt/Rust area difference at 20 px/mm: {difference:.3%}")
                assert difference < .015
    print("Qt/Rust PCB: 6 connectors, tuned trace, zone, 2/4 layers, Gerber, Excellon, IPC, DXF and PDF checked.")


def check_pcb_tools(directory):
    """Compare actual KPCB output against the original import and analysis dialogs."""
    from math import isclose
    from PyQt6.QtGui import QImage
    from nodalab.pcb import PcbBoard
    from nodalab.ui.pcb_silk_dialog import SilkDialog
    from nodalab.ui.pcb_impedance import PcbImpedanceDialog
    from nodalab.pcb_high_speed import impedance

    def board(filename):
        return PcbBoard.from_dict(json.loads((directory / filename).read_bytes())["board"])

    check_fabrication(directory)
    pcb = board("silk33.kpcb")
    source = QImage(str(directory / "silk33.png"))
    assert not source.isNull()
    assert [s.layer for s in pcb.silk_images] == ["F.SilkS", "B.SilkS"]
    for image in pcb.silk_images:
        dialog = SilkDialog(source, pcb.outline or (0, 0, pcb.width_mm, pcb.height_mm), image.layer)
        dialog.width_field.setValue(12)
        dialog.pitch.setValue(.3)
        expected = dialog.artwork()
        assert image.rectangles == expected.rectangles
        assert image.placed_path() == expected.placed_path()
        dialog.deleteLater()
    print("Qt SilkDialog/Rust: ink cells and both placed paths match.")
    routed = board("rules33.kpcb")
    assert any(routed.rules.for_net(net)[0] == .32 for net in routed.rules.net_rules)
    assert routed.stackup[1].relative_permittivity == 4.3
    print("Qt/Rust: net clearance and dielectric settings retained after reopen.")
    pcb = board("stack33.kpcb")
    assert pcb.copper_layers == ("F.Cu", "In1.Cu", "In2.Cu", "B.Cu")
    cases = json.loads((directory / "impedance33.json").read_text())
    assert len(cases) == 8
    for case in cases:
        layer, planes = case["trace"], case["planes"]
        gap = float(case["gap"])
        dialog = PcbImpedanceDialog(pcb, layer, .18)
        dialog.spacing.setValue(gap)
        dialog.calculate()
        selected = [combo.currentText() for combo in (dialog.plane_a, dialog.plane_b)
                    if combo.isEnabled()]
        assert selected == planes
        expected = impedance(pcb, layer, planes, .18, gap or None)
        for key, value in expected.items():
            actual = case["result"][key]
            if isinstance(value, float):
                assert isclose(actual, value, rel_tol=1e-10), (key, value, actual)
            else:
                assert actual == value
        assert f"{expected['single_ohms']:.2f}" in dialog.result.text()
        dialog.deleteLater()
    print("Qt PcbImpedanceDialog/Rust: 8 cases, planes, impedances and range warnings match.")


def check(directory):
    os.environ.update(QT_QPA_PLATFORM="offscreen", HOME=str(directory))
    from main import QApplication, MainWindow
    from nodalab.engine.native_exchange import inspect_exchange
    from nodalab.pcb import PcbBoard

    app = QApplication.instance() or QApplication([])
    window = MainWindow()
    window._open_circuit(str(directory / "light.csin"))
    app.processEvents()
    sensors = [c for c in window.scene.components if c.comp_type == "LDR"]
    assert len(sensors) == 1 and sensors[0].value == 50.0
    assert set(sensors[0].probes) == {"V1", "I2"}
    window._open_circuit(str(directory / "hardware.csin"))
    app.processEvents()
    scopes = [c for c in window.scene.components if c.comp_type == "OSC" and c.name == "XSC1"]
    assert len(scopes) == 1
    cfg = scopes[0].osc_hw_config
    assert cfg["is_mock"] and cfg["gain_a"] == 2.5 and cfg["baud"] == 921600
    check_scope(directory)
    check_sweeps(directory)
    check_spice_sweeps(window, directory)
    check_spi(directory)
    check_logic(window, directory)
    check_meter(window, directory)
    check_pcb_tools(directory)
    from nodalab.ui.items.component_item import ComponentItem
    boards = json.loads((directory / "boards.json").read_text())
    assert len(boards) == 5
    for case in boards:
        c = case["component"]
        item = ComponentItem(c["type"], c["name"])
        item.external_definition = c["external_definition"]
        positions = [[p.x(), p.y()] for p in item.all_pin_positions_scene()]
        assert positions == case["positions"], (c["name"], positions, case["positions"])
    print("Pin anchors aligned on all five boards")
    check_filters(window, directory)
    from nodalab.ui.scene import CircuitScene, QPointF
    defaults = json.loads((directory / "defaults.json").read_text())
    mismatches = []
    for kind, values in defaults.items():
        scene = CircuitScene()
        item = scene.place_component(kind, QPointF(0, 0))
        for key in ("name", "value", "unit", "frequency", "ac_mode", "fgen_offset",
                    "dig_bits", "clk_running", "dig_inputs", "sheet_label", "port_name", "port_dir",
                    "fgen_duty", "fgen_waveform", "xfmr_ratio", "meter_quantity", "meter_coupling"):
            if key in values and values[key] != getattr(item, key):
                mismatches.append((kind, key, values[key], getattr(item, key)))
    assert not mismatches, mismatches
    print(f"Qt/Rust: {len(defaults)} default component insertions match.")
    board = PcbBoard.from_dict(json.loads((directory / "board.kpcb").read_bytes())["board"])
    assert len(board.tracks) == 4 and board.tracks[-1].net == "0"
    assert len(board.silk_images) == 1 and board.silk_images[0].layer == "B.SilkS"
    assert not board.silk_images[0].placed_path().isEmpty()
    generated = PcbBoard.from_dict(json.loads((directory / "generated.kpcb").read_bytes())["board"])
    assert [f.reference for f in generated.footprints] == ["R1", "R2"]
    assert generated.footprints[0].pads[1].net == generated.footprints[1].pads[0].net
    layout = inspect_exchange((directory / "mask.gds").read_bytes(), "layout")
    assert layout["top"] == ["INV"] and not layout["missing"] and not layout["cyclic"]
    assert any(shape.get("layer") == [201, 100] for cell in layout["cells"]
               for shape in cell["shapes"])
    print("Reopened .csin with probes, .kpcb with routing and silk, and .gds with Ge and MOS.")


if __name__ == "__main__":
    with TemporaryDirectory() as folder:
        subprocess.run(["cargo", "test", "--manifest-path", str(ROOT / "desktop/Cargo.toml"),
                        "--locked"], check=True, env=dict(os.environ, NODALAB_TEST_OUTPUT=folder))
        check(Path(folder))
