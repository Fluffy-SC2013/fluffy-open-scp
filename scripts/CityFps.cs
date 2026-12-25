// Standalone Windows HUD. Reads Intel PresentMon 2.6.1 v1 CSV only.
// Build with Framework64/v4.0.30319/csc /target:winexe /codepage:65001.
// Place the verified Intel CLI beside this executable in the task directory.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.Drawing;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Security.Cryptography;
using System.Text;
using System.Windows.Forms;

sealed class CityFps : Form {
    static readonly bool Zh=CultureInfo.CurrentUICulture.TwoLetterISOLanguageName=="zh";
    static string T(string zh,string en){return Zh?zh:en;}
    const string Hash="809C339627136CB618B1C702A330045614D90BED42A9A4C74F0D817D8142845A";
    static readonly string Root=AppDomain.CurrentDomain.BaseDirectory;
    static readonly string Intel=Path.Combine(Root,"PresentMon-2.6.1-x64.exe");
    static readonly CultureInfo Inv=CultureInfo.InvariantCulture;

    // Keep independent swap chains. Time comes from ETW, not file flushes.
    sealed class Series {
        public readonly Queue<Tuple<double,double>> Rows=new Queue<Tuple<double,double>>();
        public double Last=-1;
        public DateTime Updated;
        public void Add(double time,double ms){
            if(!(time>Last && time<double.PositiveInfinity && ms>0 && ms<double.PositiveInfinity))return;
            Last=time;
            Updated=DateTime.UtcNow;
            Rows.Enqueue(Tuple.Create(time,ms));
            while(Rows.Peek().Item1<=time-30)Rows.Dequeue();
        }
        public double[] Recent(){return Rows.Where(x=>x.Item1>Last-1).Select(x=>x.Item2).ToArray();}
        public double Low(){
            if(Rows.Count<100)return double.NaN;
            return 1000/Rows.Select(x=>x.Item2).OrderByDescending(x=>x).Take((Rows.Count+99)/100).Average();
        }
    }
    readonly Dictionary<string,Series> chains=new Dictionary<string,Series>();
    int pid;
    string csv,session;
    long offset;
    Process capture;
    bool retry;
    readonly Timer timer=new Timer{Interval=500};
    readonly Label readout=new Label{Dock=DockStyle.Fill,TextAlign=ContentAlignment.MiddleCenter};
    readonly ToolTip tip=new ToolTip();
    Point anchor;
    void Parse(string line){
        var f=line.Split(',');
        double at,ms;
        if(f.Length<10 || f[1]!=pid.ToString(Inv) || !f[2].StartsWith("0x") ||
            !double.TryParse(f[7],NumberStyles.Float,Inv,out at) ||
            !double.TryParse(f[9],NumberStyles.Float,Inv,out ms))return;
        Series s;
        if(!chains.TryGetValue(f[2],out s))chains[f[2]]=s=new Series();
        s.Add(at,ms);
    }
    void ReadNew(){
        if(!File.Exists(csv))return;
        using(var file=new FileStream(csv,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete)){
            file.Position=offset;
            var buf=new byte[Math.Min(1048576,file.Length-offset)];
            int n=file.Read(buf,0,buf.Length);
            int start=0;
            for(int i=0;i<n;i++)if(buf[i]==10){
                Parse(Encoding.UTF8.GetString(buf,start,i-start).TrimEnd('\r'));
                start=i+1;
            }
            offset+=start;
        }
    }
    static Process RunIntel(string args){
        using(var sha=SHA256.Create())
            if(BitConverter.ToString(sha.ComputeHash(File.ReadAllBytes(Intel))).Replace("-","")!=Hash)
                throw new InvalidDataException(T("Intel 文件校验失败","Intel file hash mismatch"));
        return Process.Start(new ProcessStartInfo(Intel,args){
            WorkingDirectory=Root,UseShellExecute=true,Verb="runas",WindowStyle=ProcessWindowStyle.Hidden
        });
    }
    void BeginCapture(int id){
        pid=id;
        chains.Clear();
        offset=0;
        session="CityFPS-"+Guid.NewGuid().ToString("N");
        csv=Path.Combine(Root,DateTime.Now.ToString("yyyyMMdd-HHmmss")+"-"+session+".csv");
        capture=RunIntel("--process_id "+pid+" --session_name "+session+
            " --no_console_stats --no_track_input --no_track_gpu --v1_metrics"+
            " --terminate_on_proc_exit --timed 14400 --terminate_after_timed --output_file \""+csv+"\"");
    }
    void Status(string s){if(readout.Text!=s)readout.Text=s;}
    string WaitText(){return T("等待 SimCity 启动","Waiting for SimCity");}
    void RefreshHud(){
        if(retry)return;
        if(capture==null){
            var games=Process.GetProcessesByName("SimCity");
            try{
                if(games.Length==0){Status(WaitText());return;}
                var game=games.FirstOrDefault(p=>p.MainWindowHandle!=IntPtr.Zero);
                if(game==null)return;
                Place(Screen.FromHandle(game.MainWindowHandle));
                Status(T("请允许 Intel PresentMon 读取帧事件","Allow Intel PresentMon to read frame events"));
                BeginCapture(game.Id);
            } finally {foreach(var game in games)game.Dispose();}
            return;
        }
        if(capture.HasExited){
            int code=capture.ExitCode;
            capture.Dispose();capture=null;
            if(code!=0)throw new IOException("PresentMon "+code);
            Status(WaitText());return;
        }
        ReadNew();
        var active=chains.Values.Where(s=>(DateTime.UtcNow-s.Updated).TotalSeconds<2 && s.Rows.Count>0)
            .OrderByDescending(s=>s.Recent().Length).FirstOrDefault();
        if(active==null){Status(T("等待帧数据","Waiting for frames"));return;}
        double ms=active.Recent().Average(),low=active.Low();
        Status(string.Format(Inv,"{0:F1} FPS    {1:F2} ms    1% Low  {2}",1000/ms,ms,
            double.IsNaN(low)?"—":low.ToString("F1",Inv)));
    }
    void Place(Screen screen){
        var r=screen.WorkingArea;
        Location=new Point(r.Right-Width-16,r.Top+16);
    }
    CityFps(){
        Text="SimCity FPS";
        FormBorderStyle=FormBorderStyle.None;
        StartPosition=FormStartPosition.Manual;
        TopMost=true;
        BackColor=Color.FromArgb(14,23,33);
        ForeColor=Color.FromArgb(123,245,212);
        Font=new Font("Segoe UI",11,FontStyle.Bold);
        ClientSize=new Size(380,40);
        Controls.Add(readout);
        Place(Screen.PrimaryScreen);
        Status(WaitText());
        tip.SetToolTip(readout,T("拖动移位 · 双击重置或重试 · 右键关闭\n提交帧率 1 秒平均，1% Low 取最近 30 秒最慢 1% 帧的平均耗时换算。",
            "Drag to move · Double-click to reset or retry · Right-click to close\n1 s present rate. 1% Low uses the slowest 1% of frame times over 30 s."));
        readout.MouseDown+=(s,e)=>{if(e.Button==MouseButtons.Right)Close();else anchor=e.Location;};
        readout.MouseMove+=(s,e)=>{if(e.Button==MouseButtons.Left)Location=new Point(Left+e.X-anchor.X,Top+e.Y-anchor.Y);};
        readout.DoubleClick+=(s,e)=>{chains.Clear();retry=false;};
        timer.Tick+=(s,e)=>{
            timer.Stop();
            try{RefreshHud();}
            catch(Exception ex){
                retry=true;
                Status(T("读取失败，双击重试","Capture failed. Double-click to retry"));
                tip.SetToolTip(readout,ex.Message);
            } finally {if(!IsDisposed)timer.Start();}
        };
        FormClosing+=(s,e)=>{
            timer.Stop();
            if(capture!=null && !capture.HasExited){
                try{RunIntel("--session_name "+session+" --terminate_existing_session");}
                catch(Exception){e.Cancel=true;timer.Start();}
            }
        };
    }
    static void Check(){
        using(var app=new CityFps()){
            app.pid=17;
            app.csv=Path.Combine(Root,"fixture.csv");
            string prefix="SimCity.exe,17,0xAB,D3D9,1,0,0,";
            File.WriteAllText(app.csv,"Application,ProcessID\n"+prefix+"0.01,0,10\n"+prefix+"0.02,0,");
            app.ReadNew();
            if(app.chains["0xAB"].Rows.Count!=1)throw new Exception("tail");
            File.AppendAllText(app.csv,"10\n");app.ReadNew();
            for(int i=3;i<=100;i++)app.Parse(prefix+(i*.01).ToString(Inv)+",0,"+(i==100?"50":"10"));
            var stream=app.chains["0xAB"];
            if(stream.Rows.Count!=100 || stream.Low()!=20 || stream.Recent().Average()!=10.4)throw new Exception("low");
            app.Parse(prefix+"32,0,20");
            app.Parse(prefix+"32,0,10");
            app.Parse(prefix.Replace("0xAB","0xCD")+"32,0,1");
            if(stream.Rows.Count!=1 || stream.Recent().Average()!=20 || app.chains.Count!=2)throw new Exception("window");
        }
    }
    [STAThread] static void Main(string[] args){
        Application.EnableVisualStyles();
        if(args.Length==1 && args[0]=="--test"){Check();return;}
        bool first;
        using(var gate=new System.Threading.Mutex(true,@"Local\OpenSCPCityFPS",out first)){
            if(!first)return;
            using(var hud=new CityFps()){hud.timer.Start();Application.Run(hud);}
        }
    }
}
