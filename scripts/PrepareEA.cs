using System;
using System.Diagnostics;
using System.Globalization;
using System.IO;
using System.Management;
using System.ServiceProcess;
using System.Text.RegularExpressions;
using System.Threading;

// Build with Framework64 v4 csc /r:System.Management.dll /r:System.ServiceProcess.dll /out:Prepare-EA.exe scripts\PrepareEA.cs
// Only control the EA service. Never launch a game, helper or client.
internal static class PrepareEA {
    const string Service = "EABackgroundService";
    static string Text(string cn,string en) {
        return CultureInfo.CurrentUICulture.TwoLetterISOLanguageName=="zh" ? cn : en;
    }
    internal sealed class History {
        internal bool Connected, Timeout;
        bool game, pending;
        readonly Regex pid;
        internal History(int id) { pid=new Regex(@"PID:\s*"+id+@"\s"); }
        internal void Read(string line) {
            if(!pid.IsMatch(line)) return;
            if(line.Contains("IPC - Connection Changed: EADesktop.exe : "))
                Connected=line.TrimEnd().EndsWith(": Connected",StringComparison.Ordinal);
            if(line.Contains("Got exePath=[")) {
                game=line.IndexOf(@"\SimCity.exe]",StringComparison.OrdinalIgnoreCase)>=0;
                pending=false;
                Timeout=false;
            } else if(game && line.Contains(@"\EAGEP.exe], args=")) {
                pending=true;
                Timeout=false;
            } else if(pending && line.Contains("EAGEP didn't respond in time")) {
                Timeout=true;
            } else if(line.Contains("EAGEP.exe : Connected")) {
                pending=false;
            }
        }
    }
    static History ReadHistory(int id) {
        var h=new History(id);
        var path=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.CommonApplicationData),
            @"EA Desktop\Logs\EABackgroundService.log");
        using(var f=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete)) {
            if(f.Length>4194304) f.Seek(-4194304,SeekOrigin.End);
            using(var reader=new StreamReader(f)) {
                string line;
                while((line=reader.ReadLine())!=null) h.Read(line);
            }
        }
        return h;
    }
    static int Find(string name) {
        using(var search=new ManagementObjectSearcher("SELECT ProcessId FROM Win32_Process WHERE Name='"+name+".exe'"))
        using(var rows=search.Get()) {
            foreach(ManagementObject row in rows) using(row) return Convert.ToInt32(row["ProcessId"]);
        }
        return 0;
    }
    static void Idle() {
        if(Find("SimCity")+Find("EAGEP")+Find("EALaunchHelper")!=0)
            throw new Exception(Text("游戏或助手正在运行，请等待退出。","Game or helper busy. Wait for exit."));
        if(Find("EADesktop")==0)
            throw new Exception(Text("请先打开 EA app 并登录。","Open EA app and sign in first."));
    }
    static void WarmFiles() {
        string dir=Path.Combine(Environment.GetFolderPath(Environment.SpecialFolder.ProgramFiles),
            @"Electronic Arts\EA Desktop\EA Desktop");
        foreach(var name in new[]{"EAGEP.exe","EAGEP.rcc.enc","common.rcc.enc","strings.rcc","cacertificates.rcc.enc"}) {
            var file=Path.Combine(dir,name);
            if(File.Exists(file)) using(var stream=File.OpenRead(file)) stream.CopyTo(Stream.Null);
        }
    }
    static void Run() {
        Idle();
        var limit=TimeSpan.FromSeconds(30);
        using(var service=new ServiceController(Service)) {
            int id=Find(Service);
            if(service.Status==ServiceControllerStatus.Running && id!=0 && ReadHistory(id).Timeout) {
                Console.WriteLine(Text("上次启动超时。确认没有其他 EA 游戏或下载后，输入 Y 重启 EA 服务，其他键取消。",
                    "Launch timed out. If no other EA games or downloads are active, enter Y to restart EA service."));
                if(!String.Equals(Console.ReadLine(),"Y",StringComparison.OrdinalIgnoreCase)) return;
                Idle();
                if(id==Find(Service) && ReadHistory(id).Timeout) {
                    service.Stop();
                    service.WaitForStatus(ServiceControllerStatus.Stopped,limit);
                }
            }
            service.Refresh();
            if(service.Status==ServiceControllerStatus.Stopped) service.Start();
            service.WaitForStatus(ServiceControllerStatus.Running,limit);
        }
        var timer=Stopwatch.StartNew();
        while(timer.Elapsed<limit) {
            int id=Find(Service);
            if(id!=0 && ReadHistory(id).Connected) {
                WarmFiles();
                Idle();
                if(id==Find(Service) && ReadHistory(id).Connected) {
                    Console.WriteLine(Text("EA 客户端已连接服务。请回到启动器尝试一次。游戏启动仍需确认。",
                        "EA client connected. Try once from your launcher. Game launch remains unverified."));
                    return;
                }
            }
            Thread.Sleep(500);
        }
        throw new Exception(Text("未确认服务重连，请退出并重开 EA app。","Reconnect unconfirmed. Reopen EA app."));
    }
    static int Main() {
        int result=0;
        try { Run(); } catch(Exception e) { Console.Error.WriteLine(e.Message); result=1; }
        if(!Console.IsInputRedirected) {
            Console.WriteLine(Text("按回车关闭。","Press Enter to close."));
            Console.ReadLine();
        }
        return result;
    }
}
