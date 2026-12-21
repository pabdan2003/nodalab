"""Built-in CMOS preview and opt-in external characterization for developers."""
from hashlib import sha256
from pathlib import Path
import sys

REVISION = 'e73adb4045731ddec21634146d536380057f6a26'
MODELS = {
    'cornerMOSlv.lib': '03d505847c880d233b341be115a1e5460edf4d8e9b3e8a7df791a52fa4455d67',
    'sg13g2_moslv_mismatch.lib': '2d3251e2d42eadb0f8af152a4915fdc60a68bceb95a2d17a52f90cfb34b7e63e',
    'sg13g2_moslv_mod.lib': '84ec57080b9dd4666417f05db6f7b34c8dd3f12118929f9b308018613bece16e',
    'sg13g2_moslv_mod_mismatch.lib': 'fac66b4344da4e31dece9a95c32d7af5aac7b40a60b4e029201e1904fb4e8acd',
    'sg13g2_moslv_parm.lib': 'cbf10b8453a18bb70b8ad0d6e40faa0937338e699b5460947a94900db6c92a6e',
    'sg13g2_moslv_stat.lib': '8d807e0ae41be381e655bf51f0eecf72269c8eaa022a2da59a1c90b0772e229a',
}


def bundle():
    if getattr(sys, 'frozen', False):
        executable = Path(sys.executable).resolve()
        base = executable.parents[1] / 'Resources' if sys.platform == 'darwin' else executable.parent
        return base / 'mos'
    return Path(__file__).resolve().parents[1] / 'mos'


def prepare(work):
    """Stage verified includes in the private job directory, never from a netlist."""
    root = bundle()
    if root.exists() or getattr(sys, 'frozen', False):
        binary = root / ('ngspice.exe' if sys.platform == 'win32' else 'ngspice')
        models = root / 'models'
    else:
        # Source checkout with an independently installed development toolchain.
        from .engine.native_eda_jobs import _tool
        root = Path.home() / '.nodalab/eda'
        binary = Path(_tool('ngspice', {}, Path.home()))
        models = root / 'ihp-open-pdk/ihp-sg13g2/libs.tech/ngspice/models'
    modules = root / 'psp'
    for file in (binary, modules / 'psp103.osdi', modules / 'psp103_nqs.osdi'):
        if not file.is_file():
            raise ValueError(f'Missing MOS runtime file: {file.name}')
    for name, digest in MODELS.items():
        data = (models / name).read_bytes()
        if sha256(data).hexdigest() != digest:
            raise ValueError(f'SG13G2 model revision mismatch: {name}')
        (Path(work) / name).write_bytes(data)
    return str(binary), str(modules)


def example():
    return Path(__file__).resolve().parent / 'assets/cmos-demo.spice'


def self_test():
    """Reject packages that cannot simulate the generic inverter independently."""
    from .engine.mask_analysis import read_pex, simulate_pex
    import numpy as np
    model = read_pex(example())
    for corner in ('tt', 'ss', 'ff', 'sf', 'fs', 'tt_stat'):
        t, vin, vout = simulate_pex(model, 'A', 'Y', 'VSS', 'VDD', 1.2, 1e-9, corner)
        high, low = np.searchsorted(t, [1.25e-9, 1.75e-9])
        if not (vin[high] > 1.1 and abs(vout[high]) < .1 and vin[low] < .1
                and abs(vout[low]-1.2) < .1):
            raise RuntimeError(f'Packaged MOS simulation failed at {corner}')
