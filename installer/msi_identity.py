"""Read and validate Fio’s real Windows Installer identity, without installing it."""
import argparse
import ctypes
import json
import re
from ctypes import wintypes as w
from pathlib import Path

STABLE_UPGRADE = "{78702A5F-D676-4456-82F0-F3A265E049AE}"
NIGHTLY_UPGRADE = "{3265DA00-447C-47B0-887F-472D8A4C0D94}"

def msiproperties(path):
    # Use Windows Installer's native read-only database parser. The indexed
    # StringData COM property is not portable across pywin32 dispatch modes.
    msi=ctypes.WinDLL("msi")
    handle=w.UINT
    msi.MsiOpenDatabaseW.argtypes=[w.LPCWSTR,w.LPCWSTR,ctypes.POINTER(handle)]
    msi.MsiDatabaseOpenViewW.argtypes=[handle,w.LPCWSTR,ctypes.POINTER(handle)]
    msi.MsiViewExecute.argtypes=[handle,handle]
    msi.MsiViewFetch.argtypes=[handle,ctypes.POINTER(handle)]
    msi.MsiRecordGetStringW.argtypes=[handle,w.UINT,w.LPWSTR,ctypes.POINTER(w.DWORD)]
    msi.MsiCloseHandle.argtypes=[handle]
    def ok(code,where):
        if code != 0:
            raise RuntimeError(f'{where}: Windows Installer error {code}: {path}')
    db=handle()
    ok(msi.MsiOpenDatabaseW(str(path.resolve()),None,ctypes.byref(db)),"open read-only MSI")
    def query(sql):
        view=handle()
        ok(msi.MsiDatabaseOpenViewW(db,sql,ctypes.byref(view)),"open MSI table view")
        try:
            ok(msi.MsiViewExecute(view,0),"query MSI table")
            record=handle()
            ok(msi.MsiViewFetch(view,ctypes.byref(record)),"fetch MSI property")
            try:
                value=ctypes.create_unicode_buffer(256)
                size=w.DWORD(len(value))
                ok(msi.MsiRecordGetStringW(record,1,value,ctypes.byref(size)),"read MSI string")
                return value.value
            finally:
                msi.MsiCloseHandle(record)
        finally:
            msi.MsiCloseHandle(view)
    def prop(name):
        return query(f"SELECT `Value` FROM `Property` WHERE `Property` = '{name}'")
    try:
        return dict(name=prop("ProductName"),upgrade=prop("UpgradeCode"),version=prop("ProductVersion"),
            product=prop("ProductCode"),
            install_dir=query("SELECT `DefaultDir` FROM `Directory` WHERE `Directory` = 'INSTALLFOLDER'"))
    finally:
        msi.MsiCloseHandle(db)


def expected(version):
    match = re.fullmatch(r"(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})\.(0|[1-9][0-9]{0,4})(?:-nightly\.([1-9][0-9]{0,2}))?", version)
    if not match:
        raise ValueError("Fio version must be canonical.")
    a, b, c, d = match.groups()
    major, minor, patch = int(a), int(b), int(c)
    if major > 255 or minor > 255 or patch > 65535:
        raise ValueError("The Fio version exceeds MSI capacity.")
    if d:
        serial = int(d)
        if patch > 255 or serial > 255:
            raise ValueError("Nightly version exceeds its MSI field capacity.")
        return f"{a}.{b}.{patch * 256 + serial}", "Fio Player Nightly", NIGHTLY_UPGRADE
    return version, "Fio Player", STABLE_UPGRADE


def require_identity(path, version):
    row = msiproperties(path)
    version, name, upgrade = expected(version)
    directory = row["install_dir"].rsplit("|", 1)[-1]
    if (row["version"], row["name"], row["upgrade"].upper(), directory) != (version, name, upgrade, name):
        raise ValueError("The MSI product, release track, version, or install directory does not match the asset name.")
    return row


if __name__ == "__main__":
    cli = argparse.ArgumentParser(description=__doc__)
    cli.add_argument("msi", type=Path)
    cli.add_argument("--expected-version", required=True)
    args = cli.parse_args()
    try:
        print(json.dumps(require_identity(args.msi, args.expected_version)))
    except (ValueError, RuntimeError) as exc:
        cli.exit(1, f"{exc}\n")
