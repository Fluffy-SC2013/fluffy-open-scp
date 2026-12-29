// Standalone optional Windows repair. The SDK and Dawn never edit hosts.
// EAGEP waits for experiment configuration before announcing its IPC endpoint.
// Only an explicit user choice may suppress that one request system-wide.
using System;
using System.ComponentModel;
using System.Diagnostics;
using System.IO;
using System.Linq;
using System.Net;
using System.Security.Principal;
using System.Text;
using System.Threading;
using System.Windows.Forms;

static class EaLaunchRepair {
    const string Domain = "statsigapi.net";
    const string Marker = "OpenSCP EA launch / Statsig";
    internal const string Block = "\r\n# BEGIN " + Marker + "\r\n0.0.0.0 " + Domain +
        "\r\n:: " + Domain + "\r\n# END " + Marker + "\r\n";
    static readonly Encoding Bytes = Encoding.GetEncoding(28591);
    const string Title = "OpenSCP EA";
    static string T(string zh, string en) {
        return System.Globalization.CultureInfo.CurrentUICulture.TwoLetterISOLanguageName=="zh" ? zh : en;
    }
    static string Hosts {
        get { return Path.Combine(Environment.SystemDirectory, @"drivers\etc\hosts"); }
    }
    static InvalidDataException Conflict() {
        return new InvalidDataException(T("hosts 中有同名规则或内容已变动。未修改文件。",
            "The hosts file contains a conflicting or edited entry. No changes were made."));
    }
    // Latin-1 gives an exact round trip for every input byte, including BOMs
    // and comments in a local code page. Never normalize the user's newlines.
    internal static byte[] Edit(byte[] data, bool enable) {
        string text=Bytes.GetString(data);
        if(text.IndexOf('\0')>=0)throw Conflict();
        int pos=text.IndexOf(Block,StringComparison.Ordinal);
        string rest=pos<0 ? text : text.Remove(pos,Block.Length);
        if(rest.IndexOf(Marker,StringComparison.OrdinalIgnoreCase)>=0)throw Conflict();
        if(!enable) {
            // Preserve a line break if another tool appended entries after us.
            if(pos>0 && pos<rest.Length && rest[pos-1]!='\n' && rest[pos]!='\r' && rest[pos]!='\n')
                rest=rest.Insert(pos,"\r\n");
            return Bytes.GetBytes(rest);
        }
        foreach(string row in rest.Split('\n')) {
            string[] fields=row.Split('#')[0].Split((char[])null,StringSplitOptions.RemoveEmptyEntries);
            if(fields.Skip(1).Any(name=>name.TrimEnd('.').Equals(Domain,StringComparison.OrdinalIgnoreCase)))
                throw Conflict();
        }
        return pos<0 ? Bytes.GetBytes(text+Block) : data;
    }
    static bool Playing() {
        bool found=false;
        foreach(var p in Process.GetProcessesByName("SimCity"))using(p)found=true;
        return found;
    }
    static byte[] Read(FileStream file) {
        if(file.Length>16*1024*1024)throw Conflict();
        file.Position=0;
        var data=new byte[(int)file.Length];
        for(int n=0;n<data.Length;) {
            int count=file.Read(data,n,data.Length-n);
            if(count==0)throw new EndOfStreamException();
            n+=count;
        }
        return data;
    }
    static void ReplaceTail(FileStream file,byte[] data,int start) {
        file.Position=start;
        file.Write(data,start,data.Length-start);
        file.SetLength(data.Length);
        file.Flush(true);
        if(!Read(file).SequenceEqual(data))throw new IOException(T("写入核验失败。","Write verification failed."));
    }
    internal static void Change(string path,bool enable) {
        if((File.GetAttributes(path)&FileAttributes.ReparsePoint)!=0)throw Conflict();
        using(var file=new FileStream(path,FileMode.Open,FileAccess.ReadWrite,FileShare.Read)) {
            byte[] old=Read(file), next=Edit(old,enable);
            if(old.SequenceEqual(next))return;
            int offset=enable ? old.Length : Bytes.GetString(old).IndexOf(Block,StringComparison.Ordinal);
            try { ReplaceTail(file,next,offset); }
            catch { ReplaceTail(file,old,offset); throw; }
        }
    }
    static bool ResolvedLocally() {
        for(int i=0;i<10;++i) {
            Thread.Sleep(300);
            try {
                var ips=Dns.GetHostAddresses(Domain);
                if(ips.Length>0 && ips.All(ip=>ip.Equals(IPAddress.Any) || ip.Equals(IPAddress.IPv6Any)))return true;
            } catch(System.Net.Sockets.SocketException) {}
        }
        return false;
    }
    static bool Confirm(bool enable) {
        string message=enable
          ? T("为缩短 EA 启动助手的等待时间，将在 Windows hosts 中阻止所有应用访问 statsigapi.net。此规则会持续生效，再次打开本工具可撤销。是否应用？",
              "To shorten the EA launch helper's wait, block statsigapi.net for all apps in Windows hosts? Open this tool again to undo the change.")
          : T("撤销本工具添加的 statsigapi.net 规则，恢复系统默认解析？",
              "Remove this tool's statsigapi.net rule and restore normal name resolution?");
        return MessageBox.Show(message,Title,MessageBoxButtons.YesNo,MessageBoxIcon.Question,
            MessageBoxDefaultButton.Button2)==DialogResult.Yes;
    }
    [STAThread]
    static int Main(string[] args) {
        try {
            bool wait=args.Length==1 && args[0]=="--after-game";
            bool apply=args.Length==1 && args[0]=="--apply";
            bool undo=args.Length==1 && args[0]=="--undo";
            if(args.Length>0 && !wait && !apply && !undo)return 2;
            if(wait) {
                // Watch names only, never attach to a game. No persistence.
                while(Playing())Thread.Sleep(3000);
                Thread.Sleep(3000);
            }
            if(Playing()) {
                if(!wait)MessageBox.Show(T("请退出游戏后再运行本工具。","Close the game before using this tool."),Title);
                return 3;
            }
            bool installed=Bytes.GetString(File.ReadAllBytes(Hosts)).Contains(Block);
            bool enable=apply || wait || (!undo && !installed);
            if(enable==installed)return 0;
            if(args.Length==0 && !Confirm(enable))return 0;
            if(!new WindowsPrincipal(WindowsIdentity.GetCurrent()).IsInRole(WindowsBuiltInRole.Administrator)) {
                var info=new ProcessStartInfo(Application.ExecutablePath,enable?"--apply":"--undo") {
                    UseShellExecute=true, Verb="runas", WorkingDirectory=Environment.SystemDirectory
                };
                using(var p=Process.Start(info)){p.WaitForExit();return p.ExitCode;}
            }
            if(Playing())return 3;
            Change(Hosts,enable);
            string result=!enable
              ? T("已撤销启动修复规则。","The launch repair rule was removed.")
              : ResolvedLocally()
                ? T("启动修复规则已生效。按原方式启动游戏即可。再次打开本工具可撤销。",
                    "The rule is active. Launch as usual. Open this tool again to undo.")
                : T("规则已写入，但未能确认 Windows 解析结果。请稍后检查。再次打开本工具可撤销。",
                    "The rule was saved, but Windows name resolution could not be verified. Open this tool again to undo.");
            MessageBox.Show(result,Title);
            return 0;
        } catch(Win32Exception ex) {
            if(ex.NativeErrorCode==1223)return 4;
            MessageBox.Show(ex.Message,Title);
            return 1;
        } catch(Exception ex) {
            MessageBox.Show(T("启动修复未完成。","Launch repair did not complete.")+"\n"+ex.Message,Title);
            return 1;
        }
    }
}
