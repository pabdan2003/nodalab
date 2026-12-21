"""Refresh the Rust picker labels from the actual built-in PyQt6 picker.

Run this with the existing Qt development environment. Qt runs offscreen and
the scratch HOME keeps this export away from your Nodalab preferences.
"""
from argparse import ArgumentParser
import json
import os
from pathlib import Path
import sys
from tempfile import TemporaryDirectory


ROOT = Path(__file__).resolve().parents[1]
OUTPUT = ROOT / "desktop/src/picker.json"
CATEGORIES = ("passive", "sources", "semi", "sensors", "misc", "ref", "instruments", "digital")


def export():
    os.environ["QT_QPA_PLATFORM"] = "offscreen"
    with TemporaryDirectory(prefix="nodalab-picker-") as home:
        os.environ.update(HOME=home, XDG_CONFIG_HOME=home, XDG_DATA_HOME=home)
        sys.path.insert(0, str(ROOT))
        from PyQt6.QtCore import QSettings, Qt, QTranslator
        from PyQt6.QtWidgets import QApplication
        from main import COLORS, ComponentItem, ComponentPickerDialog, MainWindow

        QApplication.setOrganizationName("NodalabCatalogExport")
        QSettings.setDefaultFormat(QSettings.Format.IniFormat)
        QSettings.setPath(QSettings.Format.IniFormat, QSettings.Scope.UserScope, home)
        app = QApplication([])
        app.setQuitOnLastWindowClosed(False)
        translator = QTranslator(app)
        translations = ROOT / "nodalab/translations/nodalab_es.qm"
        if not translator.load(str(translations)):
            raise RuntimeError(f"Could not load {translations.name}")

        snapshots = []
        for spanish in (False, True):
            if spanish:
                app.installTranslator(translator)
            window = MainWindow(launch=True)
            groups = {}
            for key, (title, entries) in zip(CATEGORIES, window._component_categories[:len(CATEGORIES)], strict=True):
                picker = ComponentPickerDialog(title, entries, ComponentItem, COLORS, window)
                groups[key] = [
                    (item.data(Qt.ItemDataRole.UserRole), item.text())
                    for i in range(picker.list_widget.count())
                    if (item := picker.list_widget.item(i)) is not None
                ]
                picker.deleteLater()
            window.deleteLater()
            snapshots.append(groups)

        english, spanish = snapshots
        result = {}
        for key in CATEGORIES:
            rows = []
            for (kind, en), (spanish_kind, es) in zip(english[key], spanish[key], strict=True):
                if kind != spanish_kind:
                    raise RuntimeError(f"Picker order differs by language in {key}")
                rows.append([kind, en, es])
            result[key] = rows
        return result


if __name__ == "__main__":
    parser = ArgumentParser(description=__doc__)
    parser.add_argument("--check", action="store_true", help="compare without overwriting")
    args = parser.parse_args()
    body = json.dumps(export(), indent=2, ensure_ascii=False) + "\n"
    if args.check:
        if OUTPUT.read_text(encoding="utf-8") != body:
            raise SystemExit("The Rust picker snapshot does not match the built-in Qt picker")
    else:
        OUTPUT.write_text(body, encoding="utf-8")
