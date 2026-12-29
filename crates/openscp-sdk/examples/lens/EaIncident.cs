// The launcher owns the log. No code runs in the game process.
// Use the exact image path: Dawn can start a short-lived helper first.
using System;
using System.IO;
using System.Text;
using System.Linq;
using System.Diagnostics;
using System.Diagnostics.Eventing.Reader;
using System.Globalization;
using System.Runtime.InteropServices;
using System.Text.RegularExpressions;
using System.Threading;
using Microsoft.Win32.SafeHandles;

internal sealed class EaIncident : IDisposable {
    delegate bool Visit(IntPtr w,IntPtr arg);
    [DllImport("user32.dll")] static extern bool EnumWindows(Visit fn,IntPtr arg);
    [DllImport("user32.dll")] static extern bool EnumChildWindows(IntPtr w,Visit fn,IntPtr arg);
    [DllImport("user32.dll")] static extern uint GetWindowThreadProcessId(IntPtr w,out int pid);
    [DllImport("user32.dll")] static extern bool IsWindowVisible(IntPtr w);
    [DllImport("user32.dll")] static extern bool IsHungAppWindow(IntPtr w);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetClassName(IntPtr w,StringBuilder s,int n);
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern int GetWindowText(IntPtr w,StringBuilder s,int n);
    [DllImport("kernel32.dll")] static extern SafeWaitHandle OpenProcess(uint access,bool inherit,int pid);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)] static extern bool QueryFullProcessImageName(SafeWaitHandle h,int flags,StringBuilder path,ref int count);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(SafeWaitHandle h,uint ms);
    [DllImport("kernel32.dll")] static extern bool GetExitCodeProcess(SafeWaitHandle h,out uint status);

    readonly StreamWriter log;
    static readonly string local=Environment.GetFolderPath(Environment.SpecialFolder.LocalApplicationData);
    internal EaIncident(string directory) {
        Directory.CreateDirectory(directory);
        string name=DateTime.Now.ToString("yyyyMMdd-HHmmss-fff",CultureInfo.InvariantCulture)
                    +"-"+Process.GetCurrentProcess().Id+".log";
        log=new StreamWriter(new FileStream(Path.Combine(directory,name),FileMode.CreateNew,
             FileAccess.Write,FileShare.Read),new UTF8Encoding(false)){AutoFlush=true};
        Write("armed ea="+Bundle.Version+" runtime="+Bundle.Target);
    }
    public void Dispose(){log.Dispose();}
    internal void Write(string text){
        log.WriteLine(DateTimeOffset.Now.ToString("o",CultureInfo.InvariantCulture)+" "+text);
    }
    static string ClassOf(IntPtr w){
        var b=new StringBuilder(80);
        GetClassName(w,b,b.Capacity);
        return b.ToString();
    }
    internal static string Code(string text){
        var match=Regex.Match(text,@"\[\s*(1006|1008)\s*\]");
        if(!match.Success)return "";
        string code=match.Groups[1].Value;
        if(code!="1006")return code;
        var number=Regex.Match(text.Substring(0,match.Index),@"(?<![0-9])(-?[0-9]{1,10})(?![0-9])");
        long value;
        if(!number.Success || !long.TryParse(number.Value,out value))return code;
        return code+" reported_bytes="+value+(value>=64?" requested_bytes="+(value-64):"");
    }
    // Read just the system-managed caption of Static controls in this PID's
    // dialogs. No input, WM_GETTEXT, screenshot, arbitrary window text or IPC.
    static string Windows(int pid,out bool hung){
        bool blocked=false;
        string dialog="";
        EnumWindows(delegate(IntPtr w,IntPtr unused){
            int owner; GetWindowThreadProcessId(w,out owner);
            if(owner!=pid || !IsWindowVisible(w))return true;
            blocked|=IsHungAppWindow(w);
            if(ClassOf(w)!="#32770")return true;
            if(dialog.Length==0)dialog="unclassified";
            EnumChildWindows(w,delegate(IntPtr control,IntPtr arg){
                if(ClassOf(control)!="Static")return true;
                var s=new StringBuilder(512);
                GetWindowText(control,s,s.Capacity);
                string id=Code(s.ToString());
                if(id.Length==0)return true;
                dialog=id;return false;
            },IntPtr.Zero);
            return true;
        },IntPtr.Zero);
        hung=blocked;
        return dialog;
    }
    // Save the final matching receipt per file before Audit49 rotates it.
    void Receipts(int pid,DateTime since){
        string folder=Path.Combine(local,"OpenSCP","Audit49");
        if(!Directory.Exists(folder))return;
        foreach(var f in new DirectoryInfo(folder).EnumerateFiles("*.ndjson")
                .Where(f=>f.LastWriteTimeUtc>=since.AddSeconds(-2)).OrderBy(f=>f.Name)){
            using(var stream=new FileStream(f.FullName,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete)){
                stream.Position=Math.Max(0,stream.Length-65536);
                using(var reader=new StreamReader(stream)){
                    string row,last=null;
                    while((row=reader.ReadLine())!=null)
                        if(row.StartsWith("{") && row.EndsWith("}") && row.Contains("\"play\":\""+pid+"-"))last=row;
                    if(last!=null)Write("receipt "+f.Name+" "+last);
                }
            }
        }
    }
    void Reports(int pid,DateTime since,string image){
        string exe=Path.GetFileName(image);
        string dir=Path.Combine(local,"CrashDumps");
        if(Directory.Exists(dir))foreach(var dump in new DirectoryInfo(dir).EnumerateFiles(exe+"*."+pid+".dmp"))
            if(dump.LastWriteTimeUtc>=since.AddSeconds(-2))Write("dump "+dump.FullName);
        string query="*[System[(EventID=1000 or EventID=1001 or EventID=1002) and TimeCreated[@SystemTime>='"
            +since.AddSeconds(-2).ToString("yyyy-MM-ddTHH:mm:ss.fffZ",CultureInfo.InvariantCulture)+"']]]";
        var filter=new EventLogQuery("Application",PathType.LogName,query){ReverseDirection=true};
        using(var events=new EventLogReader(filter)){
            for(int i=0;i<512;++i)using(var e=events.ReadEvent()){
                if(e==null)break;
                var data=e.Properties.Select(v=>Convert.ToString(v.Value,CultureInfo.InvariantCulture)).ToArray();
                if(!data.Any(v=>string.Equals(v,exe,StringComparison.OrdinalIgnoreCase)))continue;
                // WER summaries can omit the PID. Preserve that distinction.
                bool same=data.Any(v=>v==pid.ToString() || string.Equals(v,"0x"+pid.ToString("x"),StringComparison.OrdinalIgnoreCase));
                if(!same && e.Id!=1001)continue;
                Write("windows id="+e.Id+" record="+e.RecordId+" match="+(same?"pid":"image-time")
                    +" "+string.Join(" | ",data.Take(16)).Replace('\n',' ').Replace('\r',' '));
            }
        }
    }
    void Try(string phase,Action action){
        try{action();}catch(Exception e){Write(phase+"_unavailable "+e.GetType().Name);}
    }
    internal bool Follow(Process p,string image){
        // SYNCHRONIZE and PROCESS_QUERY_LIMITED_INFORMATION only.
        using(var h=OpenProcess(0x101000,false,p.Id)){
            int len=1024;
            var actual=new StringBuilder(len);
            if(h.IsInvalid || !QueryFullProcessImageName(h,0,actual,ref len) ||
                !string.Equals(actual.ToString(),Path.GetFullPath(image),StringComparison.OrdinalIgnoreCase))return false;
            int pid=p.Id;
            DateTime since=DateTime.UtcNow;
            Write("start pid="+pid);
            string prev="";
            bool stalled=false;
            long start=0;
            var timer=Stopwatch.StartNew();
            long next=0;
#if EA71 && !EA77
            using(var regions=new EaRegions(pid,image,Write)){
#endif
            while(WaitForSingleObject(h,0)==258){
                bool hung;
                string dialog=Windows(pid,out hung);
                bool changed=dialog!=prev || hung!=stalled;
                if(dialog!=prev)Write(dialog==""?"dialog_closed":"dialog "+dialog);
                if(hung!=stalled){
                    if(hung){start=timer.ElapsedMilliseconds;Write("hang_begin");}
                    else Write("hang_end ms="+(timer.ElapsedMilliseconds-start));
                }
                if(changed || timer.ElapsedMilliseconds>=next){
                    Try("memory",delegate{
                        p.Refresh();
                        Write("memory virtual="+p.VirtualMemorySize64+" private="+p.PrivateMemorySize64+" working_set="+p.WorkingSet64);
                    });
#if EA71 && !EA77
                    regions.Sample();
                    next=timer.ElapsedMilliseconds+300;
#else
                    next=timer.ElapsedMilliseconds+1000;
#endif
                }
                if(changed && (hung || dialog!=""))Try("audit",delegate{Receipts(pid,since);});
                prev=dialog;stalled=hung;
                if(WaitForSingleObject(h,350)!=258)break;
            }
#if EA71 && !EA77
            }
#endif
            uint status;
            Write("exit pid="+pid+" code="+(GetExitCodeProcess(h,out status)?"0x"+status.ToString("X8"):"unknown")
                +(stalled?" hung_until_exit_ms="+(timer.ElapsedMilliseconds-start):""));
            Thread.Sleep(1500);
            Try("audit",delegate{Receipts(pid,since);});
            Try("reports",delegate{Reports(pid,since,image);});
            Write("complete pid="+pid);
            return true;
        }
    }
    internal void Watch(Process dawn,string root){
        string image=Path.Combine(root,"SimCity","SimCity.exe");
        int grace=60;
        // Dawn can remain open between plays. Never bind to another install.
        for(;;){
            foreach(var p in Process.GetProcessesByName("SimCity"))using(p){
                if(Follow(p,image))grace=10;
            }
            if(dawn.HasExited && --grace<=0)break;
            Thread.Sleep(500);
        }
    }
}
