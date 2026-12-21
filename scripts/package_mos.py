"""Stage a separate developer reference runtime. Excluded from NODALAB distributions."""
import argparse
from hashlib import sha256
import os
from pathlib import Path
import platform
import shutil
import subprocess
import sys
import tarfile
from tempfile import TemporaryDirectory
import zipfile

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from nodalab.mos_runtime import MODELS, REVISION

CACHE = ROOT / 'build/mos'
NG = 'https://downloads.sourceforge.net/project/ngspice/ng-spice-rework/47/ngspice-47.tar.gz'
NG_HASH = '894e649651f1838a14095e5a5439e7d3aa63e87ede14d283173fda4fcdef675f'
VAF = 'https://github.com/OpenVAF/OpenVAF-Reloaded/releases/download/v24.0.2mob/'
VAF_HASHES = {
    'macos-aarch64.tar.gz': '022d5659257239af98f5e8ee59e2fe4403e1b2e694a06461152d5251c0ad0196',
    'macos-x86_64.tar.gz': '25df00f3fbf7478b77eebe11ae2e4bc5c929001a3428e221ef87a6b705e94c0a',
    'linux-x86_64.tar.gz': 'b12b7b1726d103e18c2588c3a1f91f8475cf03df8a3bde14d919797d221e3110',
    'windows-x86_64-ucrt.zip': '8c7fffc3d16c2db9329de4491730da3f6afd05ac7a3adaa7a61f2a0ef187f351',
}
EXE = '.exe' if sys.platform == 'win32' else ''
PDK = 'https://github.com/IHP-GmbH/IHP-Open-PDK.git'


def run(*args, **kwargs):
    subprocess.run(args, check=True, **kwargs)


def download(url, digest):
    file = CACHE / url.split('/')[-1]
    if not file.exists():
        temp = file.with_suffix('.part')
        run('curl', '-fsSL', '--retry', '3', '-o', temp, url)
        if sha256(temp.read_bytes()).hexdigest() != digest:
            raise ValueError(f'Checksum mismatch for {url}')
        temp.replace(file)
    if sha256(file.read_bytes()).hexdigest() != digest:
        raise ValueError(f'Checksum mismatch for {file}')
    return file


def compiler(work):
    if path := os.environ.get('OPENVAF_R'):
        return Path(path).resolve()
    arch = {'arm64': 'aarch64', 'amd64': 'x86_64'}.get(platform.machine().lower(), platform.machine())
    system = {'darwin': 'macos', 'win32': 'windows', 'linux': 'linux'}[sys.platform]
    suffix = f'{system}-{arch}' + ('-ucrt.zip' if EXE else '.tar.gz')
    if suffix not in VAF_HASHES:
        raise RuntimeError('Set OPENVAF_R to a native openvaf-r compiler for this build host.')
    archive = download(VAF + 'openvaf-r-v24.0.2mob-' + suffix, VAF_HASHES[suffix])
    if EXE:
        with zipfile.ZipFile(archive) as source:
            source.extractall(work)
    else:
        with tarfile.open(archive) as source:
            source.extractall(work, **({'filter': 'data'} if hasattr(tarfile, 'data_filter') else {}))
    binary = next(work.rglob('openvaf-r' + EXE))
    if sys.platform == 'darwin':
        # Relocated LLVM libraries in the verified release need fresh ad-hoc signatures.
        for library in work.rglob('*.dylib'):
            run('codesign', '--force', '--sign', '-', library)
    return binary


def stage_models(output, work, cross_arm=False):
    repo = Path(os.environ.get('IHP_PDK_REPO', Path.home()/'.nodalab/eda/ihp-open-pdk'))
    if not repo.is_dir():
        repo = CACHE / 'ihp'
        if not (repo/'.git').exists():
            run('git', 'init', repo)
            run('git', '-C', repo, 'remote', 'add', 'origin', PDK)
        run('git', '-C', repo, 'config', 'remote.origin.promisor', 'true')
        run('git', '-C', repo, 'config', 'remote.origin.partialclonefilter', 'blob:none')
        run('git', '-C', repo, 'fetch', '--depth=1', '--filter=blob:none', 'origin', REVISION)

    def git(*args):
        return subprocess.check_output(['git', '-C', repo, *args])

    # Read the pinned Git objects. No working-tree modifications enter the bundle.
    base = 'ihp-sg13g2/libs.tech/'
    psp = base + 'verilog-a/psp103'
    paths = ['LICENSE', *(base+'ngspice/models/'+name for name in MODELS), psp]
    source = output / 'sources'
    for name in git('ls-tree', '-r', '--name-only', REVISION, '--', *paths).decode().splitlines():
        dest = source/'psp103'/Path(name).name if name.startswith(psp+'/') else (
            source/'IHP-LICENSE.txt' if name == 'LICENSE' else output/'models'/Path(name).name)
        dest.parent.mkdir(exist_ok=True, parents=True)
        dest.write_bytes(git('show', REVISION+':'+name))
    for name, digest in MODELS.items():
        if sha256((output/'models'/name).read_bytes()).hexdigest() != digest:
            raise ValueError(f'Model checksum mismatch: {name}')
    (output/'psp').mkdir(exist_ok=True)
    prebuilt = os.environ.get('NODALAB_ARM_MODULES')
    tool = None if prebuilt else compiler(work)
    target = ['--target', 'aarch64-unknown-linux'] if cross_arm else []
    env = os.environ.copy()
    if cross_arm:
        # OpenVAF looks up ld by name on Linux. Scope the cross linker to this child.
        (work/'ld').symlink_to(shutil.which('aarch64-linux-gnu-ld'))
        env['PATH'] = str(work) + os.pathsep + env['PATH']
    for name in ('psp103', 'psp103_nqs'):
        module = output/'psp'/(name+'.osdi')
        if prebuilt:
            shutil.copyfile(Path(prebuilt)/module.name, module)
            continue
        run(tool, *target, '--target_cpu', 'generic', '-D__NGSPICE__', '-o', module,
            source/'psp103'/(name+'.va'), env=env)
        if sys.platform == 'darwin':
            run('install_name_tool', '-id', '@rpath/'+module.name, module)
            run('codesign', '--force', '--sign', '-', module)


def stage_ngspice(output):
    archive = download(NG, NG_HASH)
    tree = CACHE/'full/ngspice-47'
    script = ROOT/'scripts/build_ngspice.sh'
    binary = tree/'src'/('ngspice'+EXE)
    stamp = tree/'.nodalab-build'
    key = sha256(script.read_bytes()+NG_HASH.encode()+platform.machine().encode()).hexdigest()
    if not (binary.is_file() and stamp.is_file() and stamp.read_text() == key):
        with TemporaryDirectory(dir=CACHE) as tmp:
            with tarfile.open(archive) as source:
                source.extractall(tmp, **({'filter': 'data'} if hasattr(tarfile, 'data_filter') else {}))
            unpacked = Path(tmp)/'ngspice-47'
            shutil.copyfile(script, unpacked/'build_nodalab.sh')
            shell = os.environ.get('MSYS_BASH', 'sh')
            if EXE:
                run(shell, '-c', 'export PATH=/ucrt64/bin:/usr/bin:$PATH; sh build_nodalab.sh',
                    cwd=unpacked)
            else:
                run(shell, 'build_nodalab.sh', cwd=unpacked)
            (unpacked/'.nodalab-build').write_text(key)
            tree.parent.mkdir(exist_ok=True)
            if tree.exists():
                tree.rename(Path(tmp)/'previous')
            unpacked.rename(tree)
    shutil.copy2(binary, output/binary.name)
    if sys.platform == 'darwin':
        run('codesign', '--force', '--sign', '-', output/binary.name)
    for file in (archive, script, tree/'COPYING', tree/'AUTHORS', Path(__file__)):
        shutil.copyfile(file, output/'sources'/file.name)


def package(output, cross_arm=False):
    if output.resolve().is_relative_to(ROOT / "dist") or any(
            part.lower().endswith(".app") for part in output.resolve().parts):
        raise ValueError("Keep developer-only external models outside NODALAB distribution folders.")
    CACHE.mkdir(parents=True, exist_ok=True)
    output.mkdir(parents=True, exist_ok=True)
    with TemporaryDirectory(dir=CACHE) as tmp:
        stage_models(output, Path(tmp), cross_arm)
    shutil.copyfile(ROOT/'docs/mos-runtime.md', output/'README.md')
    if cross_arm:
        return
    stage_ngspice(output)
    shutil.copyfile(ROOT/'nodalab/assets/inverter.spice', output/'inverter.spice')
    shutil.copyfile(ROOT/'nodalab/mos_runtime.py', output/'sources/mos_runtime.py')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('output', type=Path)
    parser.add_argument('--cross-arm-modules', action='store_true')
    args = parser.parse_args()
    package(args.output.resolve(), args.cross_arm_modules)
