# Mandatory integrity labels are stored separately from hashes and the DACL.
# Query LABEL_SECURITY_INFORMATION only. No SACL audit privilege is needed.
if (!('OpenScp.EaDelivery' -as [type])) {
    Add-Type -TypeDefinition @'
using System;
using System.ComponentModel;
using System.Runtime.InteropServices;
using System.Security.Principal;
using Microsoft.Win32.SafeHandles;
namespace OpenScp {
    public static class EaDelivery {
        [DllImport("advapi32.dll", CharSet=CharSet.Unicode)]
        static extern uint GetNamedSecurityInfoW(string path, uint kind, uint info,
            IntPtr owner, IntPtr group, IntPtr dacl, out IntPtr sacl, out IntPtr sd);
        [DllImport("advapi32.dll", SetLastError=true)]
        static extern bool GetAce(IntPtr acl, int index, out IntPtr ace);
        [DllImport("kernel32.dll")]
        static extern IntPtr LocalFree(IntPtr block);
        [DllImport("kernel32.dll", CharSet=CharSet.Unicode, SetLastError=true)]
        static extern SafeFileHandle CreateFileW(string path, uint access, uint share,
            IntPtr security, uint disposition, uint flags, IntPtr template);

        public static void CheckLabel(string path) {
            IntPtr acl, sd;
            uint rc = GetNamedSecurityInfoW(path, 1, 0x10, IntPtr.Zero, IntPtr.Zero,
                IntPtr.Zero, out acl, out sd);
            if (rc != 0) throw new Win32Exception((int)rc, path);
            try {
                if (acl == IntPtr.Zero) return; // Windows default is Medium.
                int count = (ushort)Marshal.ReadInt16(acl, 4);
                for (int i=0; i<count; ++i) {
                    IntPtr ace;
                    if (!GetAce(acl, i, out ace)) throw new Win32Exception(Marshal.GetLastWin32Error(),path);
                    if (Marshal.ReadByte(ace) != 0x11) continue; // SYSTEM_MANDATORY_LABEL_ACE
                    var sid = new SecurityIdentifier(IntPtr.Add(ace,8)).Value;
                    if (UInt32.Parse(sid.Substring(sid.LastIndexOf('-')+1)) < 8192)
                        throw new InvalidOperationException("低完整性 / Low integrity " + sid + " " + path);
                }
            } finally { LocalFree(sd); }
        }

        // OPEN_EXISTING + BACKUP_SEMANTICS, no file creation, writes or replacements.
        public static void CheckDirectory(string path, bool createDirectory) {
            uint access = createDirectory ? 4u : 2u; // FILE_ADD_SUBDIRECTORY / FILE_ADD_FILE
            using (var handle = CreateFileW(path,access,7,IntPtr.Zero,3,0x02000000,IntPtr.Zero))
                if (handle.IsInvalid) throw new Win32Exception(Marshal.GetLastWin32Error(),
                    "目录不可写 / Cannot stage files in " + path);
        }
    }
}
'@
}
