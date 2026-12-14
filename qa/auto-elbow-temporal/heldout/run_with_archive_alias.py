"""Transport-only alias for Lee v19632046 subject S03's official root MAT names."""
from __future__ import annotations

import io
import sys
import zipfile

sys.dont_write_bytecode = True
import temporal_qa as qa

ADAPTER = 'c82e5eecf487a860a8f1969c9235b6ec5d2326797461b22522b9a889bcdaf5c9'
ALIASES = {
    'S03/S03_Weight_Shift_1.mat': 'S03_Weight_Shift_1.mat',
    'S03/S03_Squat_Jump_1.mat': 'S03_Squat_Jump_1.mat',
}


def wire_root_aliases(archive):
    names = archive.namelist()
    for wanted, actual in ALIASES.items():
        if names.count(actual) != 1 or names.count(wanted) != 0:
            raise ValueError(f'not the verified exact official S03 root alias: {wanted}')
    original_getinfo = archive.getinfo

    def getinfo(name):
        return original_getinfo(ALIASES.get(name, name))

    archive.getinfo = getinfo
    return archive


def self_test():
    stream = io.BytesIO()
    with zipfile.ZipFile(stream, 'w') as archive:
        for i, actual in enumerate(ALIASES.values()):
            archive.writestr(actual, f'synthetic-no-trajectory-{i}')
    with zipfile.ZipFile(stream) as archive:
        wire_root_aliases(archive)
        assert all(archive.getinfo(wanted).filename == actual for wanted, actual in ALIASES.items())
        assert archive.read('S03/S03_Weight_Shift_1.mat') == b'synthetic-no-trajectory-0'
    with zipfile.ZipFile(stream, 'a') as archive:
        archive.writestr('S03/S03_Weight_Shift_1.mat', b'synthetic-conflict')
        try:
            wire_root_aliases(archive)
        except ValueError:
            pass
        else:
            raise RuntimeError('conflicting official filename fixture did not fail closed')
    print('Transport alias smoke: exact 2 mappings and collision rejection passed.')


def main():
    qa.checked_sha(qa.P / 'temporal_qa.py', ADAPTER)
    if sys.argv[1:] == ['--self-test']:
        self_test()
        return
    original = qa.fetch_study.open_archive

    def open_archive(subject, web=False):
        reader, archive = original(subject, web)
        if subject == 3:
            try:
                wire_root_aliases(archive)
            except Exception:
                archive.close()
                reader.close()
                raise
            print('S03_OFFICIAL_ROOT_ALIAS ' + repr(ALIASES), flush=True)
        return reader, archive

    qa.fetch_study.open_archive = open_archive
    try:
        qa.main()
    finally:
        qa.fetch_study.open_archive = original


if __name__ == '__main__':
    main()
