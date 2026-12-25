"""Publish EA switches outside low-integrity staging without changing game ACLs."""
import argparse
import ctypes as c
import hashlib
import shutil
from pathlib import Path

advapi = c.WinDLL("advapi32")
kernel = c.WinDLL("kernel32")
ptr = c.c_void_p
kernel.LocalFree.argtypes = [ptr]
kernel.LocalFree.restype = ptr
advapi.GetNamedSecurityInfoW.argtypes = [c.c_wchar_p, c.c_uint, c.c_uint] + [ptr] * 5
advapi.GetAce.argtypes = [ptr, c.c_uint, ptr]
advapi.GetSidSubAuthority.argtypes = [ptr, c.c_uint]
advapi.GetSidSubAuthority.restype = c.POINTER(c.c_uint)
LABEL_SECURITY_INFORMATION = 0x10


def integrity(path):
    acl, descriptor = ptr(), ptr()
    err = advapi.GetNamedSecurityInfoW(
        str(path), 1, LABEL_SECURITY_INFORMATION, None, None, None,
        c.byref(acl), c.byref(descriptor))
    if err:
        raise c.WinError(err)
    try:
        if acl.value:
            count = c.c_ushort.from_address(acl.value + 4).value
            for index in range(count):
                ace = ptr()
                if not advapi.GetAce(acl, index, c.byref(ace)):
                    raise OSError("Cannot read mandatory label")
                # SYSTEM_MANDATORY_LABEL_ACE: header, mask, S-1-16-RID.
                if c.c_ubyte.from_address(ace.value).value == 0x11:
                    return advapi.GetSidSubAuthority(ace.value + 8, 0)[0]
        return 8192  # Unlabelled files default to Medium.
    finally:
        kernel.LocalFree(descriptor)


def require_medium(path):
    if path.is_symlink() or path.is_junction() or integrity(path) != 8192:
        raise SystemExit(f"Unsafe EA delivery path or integrity level: {path}")


def digest(path):
    with path.open("rb") as stream:
        return hashlib.file_digest(stream, "sha256").hexdigest()


def publish(source, version, previous, destination):
    destination.mkdir(exist_ok=True)
    require_medium(destination)
    for name in (f"Start-{version}-EA.exe", f"Restore-{previous}-EA.exe", f"Audit-{version}-EA.exe"):
        src, dest = source / name, destination / name
        expected = digest(src)
        if not dest.exists():
            # Create in the final directory to inherit its label. Never move
            # the original file or propagate its low integrity ACL.
            with src.open("rb") as reader, dest.open("xb") as writer:
                shutil.copyfileobj(reader, writer)
        require_medium(dest)
        if digest(dest) != expected:
            raise SystemExit(f"Unexpected file, refusing to replace {dest}")
        print(f"Medium {expected} {dest}")


if __name__ == "__main__":
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("source", type=Path)
    parser.add_argument("version", type=int)
    parser.add_argument("previous", type=int)
    parser.add_argument("--destination", type=Path)
    args = parser.parse_args()
    publish(args.source, args.version, args.previous,
            args.destination or Path("D:/real-ea") / f"{args.version}-EA")
