// Build two local launcher variants with the matching LensBuild.Sha256.
// Only an explicit user launch may select the system backend or open Dawn.
using System;
using System.IO;
using System.Text;
using System.Threading;
using System.Diagnostics;
using System.Globalization;
using System.Security.Cryptography;
using System.Windows.Forms;

static class Launch48 {
    const string Original = "FBC7FE28FE6DB6B759FE25CEB6D983416BD2DDD82292E7801F63B4F2F00B8A4D";
    const string Header = "[runtime]\r\n";
    const string SystemHeader = Header + "backend=system\r\n";
    static readonly Encoding Utf = new UTF8Encoding(false,true);
    static string T(string cn,string en) {
        return CultureInfo.CurrentUICulture.TwoLetterISOLanguageName=="zh" ? cn : en;
    }
    static string Digest(byte[] data) {
        using(var sha=SHA256.Create()) return BitConverter.ToString(sha.ComputeHash(data)).Replace("-","");
    }
    static void Require(bool ok,string file) {
        if(!ok) throw new IOException(T("配置或版本不匹配，已停止。","Unexpected version or configuration.")+"\n"+file);
    }
    static void Verify(string path,string digest) {
        using(var sha=SHA256.Create()) using(var f=File.OpenRead(path))
            Require(BitConverter.ToString(sha.ComputeHash(f)).Replace("-","")==digest,path);
    }
    internal static bool Switch(string path,bool restore) {
        var input=File.ReadAllBytes(path);
        string text=Utf.GetString(input);
        bool selected=text.StartsWith(SystemHeader,StringComparison.Ordinal);
        Require(text.StartsWith(Header,StringComparison.Ordinal),path);
        string body=text.Substring(selected?SystemHeader.Length:Header.Length);
        Require(Digest(Utf.GetBytes(Header+body))==Original,path);
        if(selected!=restore) return false;
        var next=Utf.GetBytes((restore?Header:SystemHeader)+body);
        string stage=path+"."+Guid.NewGuid().ToString("N")+".new";
        try {
            File.WriteAllBytes(stage,next);
            Verify(stage,Digest(next));
            Verify(path,Digest(input));
            File.Replace(stage,path,null);
            Verify(path,Digest(next));
        } finally {
            if(File.Exists(stage)) File.Delete(stage);
        }
        return true;
    }
    static void Closed() {
        foreach(var p in Process.GetProcesses()) using(p) {
            var n=p.ProcessName.ToLowerInvariant();
            if(n=="simcity" || n=="dawn" || n.StartsWith("dawn-") || n=="city_lens")
                throw new IOException(T("请先退出 SimCity、Dawn 和旧预览。","Close SimCity, Dawn and the old preview first."));
        }
    }
    [STAThread] static int Main() {
        try {
#if !RESTORE
            Process viewer=null;
#endif
            using(var gate=new Mutex(false,@"Local\OpenSCP-Dawn-EA-Switch")) {
                if(!gate.WaitOne(0)) throw new IOException(T("正在切换版本。","Another switch is in progress."));
                Closed();
                var root=Path.GetFullPath(Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"..","SimCity"));
                var ini=Path.Combine(root,"SimCity","OpenSCP-map-runtime.ini");
#if RESTORE
                Switch(ini,true);
                MessageBox.Show(T("已恢复原图形后端设置。","Original graphics backend restored."),"OpenSCP");
#else
                var dawn=Path.Combine(root,"Dawn-48-EA.exe");
                var lens=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"Files","city_lens.exe");
                Verify(lens,LensBuild.Sha256);
                Verify(dawn,"7AE0B077EF8ACD21FDD583C2F09BF20747D3BD00926D11C45F8773B7A96D344E");
                Verify(Path.Combine(root,"Traffic64-48.exe"),"5EA1788AFC3B0009FC767AC095AC7D0F50D4D13A36959726561C76E51E01872B");
                Verify(Path.Combine(root,"SimCity","d3d9.dll"),"1B5BBC60ABEDA8385B1F54C052D0D813E866997CDF395714A69A1B974866FB21");
                Verify(Path.Combine(root,"SimCity","SimCity.exe"),"4E5F136A7BF58A52C4B97ED9C9A615A118D4A696E13AA8CAA6A0A51FD4516D35");
                bool changed=Switch(ini,false);
                try {
                    viewer=Process.Start(new ProcessStartInfo(lens,"--preview"){
                        UseShellExecute=false,WorkingDirectory=Path.GetDirectoryName(lens)
                    });
                    if(viewer.WaitForExit(1000)) throw new IOException(T("预览启动失败。","Preview startup failed."));
                    Process.Start(new ProcessStartInfo(dawn){UseShellExecute=false,WorkingDirectory=root});
                } catch {
                    if(changed) Switch(ini,true);
                    if(viewer!=null && !viewer.HasExited) viewer.Kill();
                    throw;
                }
#endif
            }
#if !RESTORE
            using(viewer) {
                viewer.WaitForExit();
                if(viewer.ExitCode!=0) throw new IOException(T("预览已停止。请使用窗口模式，并在 Windows 弹窗中选择 SimCity。游戏可以继续运行。","Preview stopped. Use windowed mode and select SimCity in the Windows picker. The game can keep running."));
            }
#endif
            return 0;
        } catch(Exception e) {
            MessageBox.Show(e.Message,"OpenSCP 48-EA Lens");
            return 1;
        }
    }
}
