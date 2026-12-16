# Read-only, bounded sampling of one window thread or an explicitly selected TID.
param(
    [Parameter(Mandatory)][int]$ProcessId,
    [Parameter(Mandatory)][string]$OutputFile,
    [int]$ThreadId=0,
    [ValidateRange(1,120)][int]$Seconds=60,
    [ValidateRange(5,1000)][int]$IntervalMs=10
)
$ErrorActionPreference='Stop'
Add-Type -TypeDefinition @"
using System;
using System.Diagnostics;
using System.Runtime.InteropServices;
using System.IO;
using System.Threading;
public static class ThreadSnapshots {
    [DllImport("user32.dll")]
    static extern uint GetWindowThreadProcessId(IntPtr hwnd, out uint pid);
    public static void Capture(int pid, int tid, string path, int seconds, int interval) {
        using (var process=Process.GetProcessById(pid)) {
            long start=process.StartTime.Ticks;
            bool window=tid==0;
            if (window) {
                uint owner;
                tid=(int)GetWindowThreadProcessId(process.MainWindowHandle, out owner);
                if (owner!=pid || tid==0) throw new InvalidOperationException("No game window");
            }
            long born=0;
            using (var output=new StreamWriter(File.Open(path,FileMode.CreateNew,FileAccess.Write,FileShare.Read))) {
                output.WriteLine("pid,start,tid,thread_start,role,hz,begin,end,state,reason");
                var timer=Stopwatch.StartNew();
                while (timer.Elapsed.TotalSeconds<seconds) {
                    long begin=Stopwatch.GetTimestamp();
                    process.Refresh();
                    if (process.HasExited) throw new InvalidOperationException("Process exited");
                    bool found=false;
                    var threads=process.Threads;
                    try {
                        foreach (ProcessThread thread in threads) {
                            if (thread.Id!=tid) continue;
                            var state=thread.ThreadState;
                            string reason=state==System.Diagnostics.ThreadState.Wait ? thread.WaitReason.ToString() : "";
                            long created=thread.StartTime.Ticks;
                            long end=Stopwatch.GetTimestamp();
                            if (born!=0 && created!=born) throw new InvalidOperationException("Thread changed");
                            born=created;
                            output.WriteLine("{0},{1},{2},{3},{4},{5},{6},{7},{8},{9}",pid,start,tid,born,
                                window?"window":"selected",Stopwatch.Frequency,begin,end,state,reason);
                            found=true;
                            break;
                        }
                    } finally {
                        foreach (ProcessThread thread in threads) thread.Dispose();
                    }
                    if (!found) throw new InvalidOperationException("Thread not present");
                    Thread.Sleep(interval);
                }
            }
        }
    }
}
"@
[ThreadSnapshots]::Capture($ProcessId,$ThreadId,$OutputFile,$Seconds,$IntervalMs)
