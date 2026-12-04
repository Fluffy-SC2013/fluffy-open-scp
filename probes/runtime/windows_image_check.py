"""Ask Windows to map a PE as a non-executing image, without starting a process."""
import ctypes
from ctypes import wintypes
import msvcrt

def verify_image(path):
    kernel = ctypes.WinDLL('kernel32', use_last_error=True)
    create = kernel.CreateFileMappingW
    create.argtypes = [wintypes.HANDLE, ctypes.c_void_p, wintypes.DWORD, wintypes.DWORD, wintypes.DWORD, wintypes.LPCWSTR]
    create.restype = wintypes.HANDLE
    close = kernel.CloseHandle
    close.argtypes = [wintypes.HANDLE]
    with open(path, 'rb') as stream:
        handle = create(msvcrt.get_osfhandle(stream.fileno()), None, 0x11000002, 0, 0, None)
        if not handle:
            raise ctypes.WinError(ctypes.get_last_error())
        close(handle)

if __name__ == '__main__':
    import sys
    for filename in sys.argv[1:]:
        verify_image(filename)
        print('Windows image accepted:', filename)
