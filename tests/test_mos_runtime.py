from hashlib import sha256
from pathlib import Path

import pytest

from nodalab import mos_runtime as mos
from nodalab.engine.mask_analysis import read_pex


def test_extracted_example():
    model = read_pex(Path(mos.__file__).parent / 'assets/inverter.spice')
    assert model['ports'] == ['Y', 'A', 'VDD', 'VSS']
    cards = [card[0][0] for card in model['devices']]
    assert (cards.count('R'), cards.count('C'), cards.count('X')) == (26, 67, 2)


def test_no_external_fallback_for_installed_app(tmp_path, monkeypatch):
    monkeypatch.setattr(mos.sys, 'frozen', True, raising=False)
    monkeypatch.setattr(mos.sys, 'executable', str(tmp_path/'MacOS/NODALAB'))
    root = mos.bundle()
    with pytest.raises(ValueError, match='Missing MOS runtime'):
        mos.prepare(tmp_path)
    (root/'psp').mkdir(parents=True)
    (root/'models').mkdir()
    binary = root/('ngspice.exe' if mos.sys.platform == 'win32' else 'ngspice')
    for f in (binary, root/'psp/psp103.osdi', root/'psp/psp103_nqs.osdi'):
        f.touch()
    lib = root/'models/cornerMOSlv.lib'
    monkeypatch.setattr(mos, 'MODELS', {lib.name: sha256(b'expected').hexdigest()})
    lib.write_bytes(b'unexpected')
    with pytest.raises(ValueError, match='revision mismatch'):
        mos.prepare(tmp_path)
    lib.write_bytes(b'expected')
    assert mos.prepare(tmp_path) == (str(binary), str(root/'psp'))
    assert (tmp_path/lib.name).read_bytes() == b'expected'


def test_native_cmos_never_stages_external_code(monkeypatch):
    from nodalab.engine.mask_analysis import simulate_pex
    monkeypatch.setattr(mos, 'prepare', lambda _: pytest.fail('external MOS runtime invoked'))
    mos.self_test()
    net = read_pex(Path(mos.__file__).parent / 'assets/inverter.spice')
    t, vi, vo = simulate_pex(net, 'A', 'Y', 'VSS', 'VDD', 1.2, 1e-9)
    assert len(t) == 1001 and vi[625] == 1.2 and abs(vo[625]) < .01 and vo[875] > 1.19
