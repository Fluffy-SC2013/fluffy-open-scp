// Standalone, read-only audit viewer for EA42. No game or process access.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;

internal static class TrafficAudit {
    static bool zh = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "zh";
    static string L(string cn,string en) { return zh ? cn : en; }
    static JavaScriptSerializer parser = new JavaScriptSerializer();
    public class Snapshot {
        public string session {get;set;}
        public string play {get;set;}
        public string reason {get;set;}
        public bool? replay {get;set;}
        public long[] load42 {get;set;}
        public long seq {get;set;}
        public long start_qpc {get;set;}
        public long end_qpc {get;set;}
        public long hz {get;set;}
        public int ea {get;set;}
        public int v {get;set;}
        public long skipped {get;set;}
        public long io_errors {get;set;}
        public Dictionary<string, Dictionary<string, object>> tasks {get;set;}
    }
    // A segment contains cumulative snapshots. Only the last newline-terminated
    // record is eligible, even when a writer is halfway through an append.
    static Snapshot Tail(string path) {
        using(var f=new FileStream(path,FileMode.Open,FileAccess.Read,FileShare.ReadWrite|FileShare.Delete)) {
            long len=f.Length;
            f.Position=Math.Max(0,len-16384);
            var b=new BinaryReader(f).ReadBytes((int)(len-f.Position));
            string text=Encoding.UTF8.GetString(b);
            int end=text.LastIndexOf('\n');
            if(end<=0 || end!=text.Length-1)return null;
            int start=text.LastIndexOf('\n',end-1)+1;
            var s=parser.Deserialize<Snapshot>(text.Substring(start,end-start));
            if(s==null || s.v!=1 || s.ea!=42 || s.hz<=0 || s.play==null || s.session==null || !s.replay.HasValue || s.tasks==null)
                throw new InvalidDataException(path);
            return s;
        }
    }
    static long N(Dictionary<string,object> t,string key) { if(t[key]==null)throw new InvalidDataException(key);return Convert.ToInt64(t[key]); }
    static void ReportCoverage(Snapshot[] rows, int unreadable) {
        var tasks=rows.Select(s=>s.tasks["route"]).ToArray();
        long accepted=tasks.Sum(t=>N(t,"accepted_pops"));
        long local=tasks.Sum(t=>N(t,"local_pops"));
        long opaque=tasks.Sum(t=>N(t,"stock_fallbacks"));
        long count=checked(accepted+local);
        bool ordered=tasks.Select(t=>N(t,"ordinal")).OrderBy(i=>i)
            .SequenceEqual(Enumerable.Range(1,rows.Length).Select(i=>(long)i));
        bool consistent=tasks.All(t=>(bool)t["ledger_valid"] && N(t,"active_calls")==0 &&
            N(t,"local_pops")>=0 && N(t,"accepted_pops")>=0 &&
            N(t,"accepted_pops")<=N(t,"computed_pops") && !(bool)t["overflow"]);
        bool closed=rows.All(s=>s.reason=="stop"||s.reason=="parent_exit");
        bool complete=unreadable==0 && ordered && consistent && closed && opaque==0;
        Console.WriteLine(L("寻路出队  本地 {0}  采用 x64 {1}  原版回退 {2} 次",
            "Frontier pops  Local {0}  Accepted x64 {1}  Stock fallbacks {2}"),local,accepted,opaque);
        if(count>0 && consistent) {
            Console.WriteLine((complete?L("本次寻路接管率","Session adoption"):L("已计数部分占比","Observed share"))+
                " = "+(100m*accepted/count).ToString("F4")+"%");
        }
        if(!complete || count==0) {
            Console.WriteLine(L("完整接管率未知","Full adoption unknown"));
            if(!closed)Console.WriteLine(L("运行中或缺少结束记录","Running or missing final record"));
            if(opaque!=0)Console.WriteLine(L("原版回退的实际出队量不可见","Stock fallback work is uncounted"));
            if(!ordered || !consistent || unreadable!=0)Console.WriteLine(L("记录有缺口或调度尚未结算","Missing records or unsettled work"));
            if(count==0)Console.WriteLine(L("没有已结算的出队操作","No settled pops"));
        }
    }
    static void LoadReport(Snapshot row) {
        var a=row.load42;
        Console.WriteLine();
        Console.WriteLine(L("载入阶段  进程段 ","Load timeline  Worker ")+row.session);
        if(a==null || a.Length!=96 || a[0]<=0 || a.Any(x=>x<0)) {
            Console.WriteLine(L("没有完整的载入快照，耗时未知。","No load snapshot. Duration unknown."));
            return;
        }
        Func<long,string> ms=t=>(1000m*t/row.hz).ToString("F3")+" ms";
        var labels=zh?new[]{"开始记账","加载屏出现","首个 EGB 快照检查","地形初始化入口","首次非零待办","加载屏关闭且待办清零","界面更新返回"}:
            new[]{"Accounting start","Loading screen","First EGB snapshot check","Terrain entry","Pending mask observed","Screen closed and mask clear","UI update returned"};
        var marks=Enumerable.Range(0,7).Where(i=>a[i]!=0).OrderBy(i=>a[i]);
        foreach(int i in marks)Console.WriteLine("  +{0,14}  {1}",ms(a[i]-a[0]),labels[i]);
        bool closed=a[6]>=a[5] && a[5]>=a[3] && a[3]>=a[0] && a[10]==0 && a[22]==0 &&
                    a[7]==a[6] && a[8]==0 && a[9]>0 && a[9]<=24;
        // Replay bounded edges against the independent cumulative totals.
        // EGB checks can precede the screen. Exclude that prefix from percentages.
        var elapsed=new long[9];
        var screen=new long[9];
        long cursor=a[0];
        int mask=8;
        for(int i=0;closed && i<=a[9];i++){
            bool last=i==a[9];
            long next=last?a[6]:a[48+i*2], value=last?0:a[49+i*2];
            if(next<cursor || next>a[6] || value>7){closed=false;break;}
            elapsed[mask]+=next-cursor;
            screen[mask]+=Math.Max(0,next-Math.Max(cursor,a[1]));
            if(last && mask!=0)closed=false;
            cursor=next;
            mask=(int)value;
        }
        closed=closed && elapsed.SequenceEqual(a.Skip(12).Take(9));
        bool observed=closed && a[1]>=a[0] && a[1]<=a[5] && a[1]<a[6];
        if(observed) {
            Console.WriteLine(L("加载屏首次可见至界面更新返回  ","Observed loading screen to UI return  ")+ms(a[6]-a[1]));
        } else {
            Console.WriteLine(L("加载屏区间不完整，耗时未知。","Loading screen interval incomplete. Duration unknown."));
        }
        if(closed && a[2]>=a[0] && a[2]<=a[6])
            Console.WriteLine(L("首个 EGB 检查至界面更新返回  ","EGB check to UI return  ")+ms(a[6]-a[2]));
        Console.WriteLine(L("未记录物理点击或首次输入响应。","Physical click and first input response unavailable."));
        Console.WriteLine(L("待办掩码变化（相对开始记账）","Pending mask changes (relative to accounting start)"));
        for(int i=0;i<Math.Min(a[9],24);i++)
            Console.WriteLine("  +{0,14}  {1}",ms(a[48+i*2]-a[0]),a[49+i*2]);
        if(a[10]!=0 || a[22]!=0)Console.WriteLine(L("载入中断、转换过多或状态异常。","Interrupted load, excess transitions or invalid state."));
        if(observed) {
            Console.WriteLine(L("加载屏首次可见至界面更新返回的各状态用时","Elapsed by mask from screen to UI return"));
            for(int i=0;i<=8;i++)if(screen[i]!=0) {
                string name=i==8?L("尚无界面状态","No UI state yet"):i==0?L("无待办","Clear"):i.ToString();
                Console.WriteLine("  {0}  {1}  {2:F1}%",name,ms(screen[i]),100m*screen[i]/(a[6]-a[1]));
            }
        }
        var names=zh?new[]{"EGB 快照检查","原生解码流批读","RefPack 解码","地块更新","道路与路口网格","主线程任务分发","额外纹理排空","地形初始化（含子调用）"}:
            new[]{"EGB snapshot check","Native stream batches","RefPack","Lot updates","Road meshes","Job dispatch","Extra texture drains","Terrain incl. children"};
        Console.WriteLine(L("已完成工作累计（可能嵌套或并行，不能相加）","Completed work (overlap possible, do not add)"));
        for(int i=0;i<8;i++){
            int j=24+3*i;
            Console.WriteLine("  {0}  {1}  {2}  {3}",names[i],a[j],ms(a[j+1]),i<3?a[j+2]+" B":"");
        }
        Console.WriteLine(L("快照启用 {0} 次  网格复用 {1} 次","Snapshots enabled {0}  Mesh reuse {1}"),a[11],a[21]);
    }
    static int Run(bool replay) {
        string dir=Path.Combine(Environment.GetEnvironmentVariable("LOCALAPPDATA"),"OpenSCP","Audit42");
        Console.WriteLine(dir);
        var entries=new Dictionary<string,Snapshot>();
        string play=null;
        int unreadable=0;
        if(Directory.Exists(dir))foreach(string file in Directory.GetFiles(dir,"*.ndjson").OrderByDescending(x=>x,StringComparer.Ordinal)) {
            Snapshot s;
            try {s=Tail(file);}catch(Exception){unreadable++;continue;}
            if(s==null){unreadable++;continue;}
            if(s.replay!=replay)continue;
            if(play==null) {
                play=s.play;
                Console.WriteLine(L("最新日志写入时间","Latest log write")+"  "+File.GetLastWriteTime(file).ToString("yyyy-MM-dd HH:mm:ss"));
            }
            if(s.play!=play)continue;
            if(!entries.ContainsKey(s.session)||entries[s.session].seq<s.seq)entries[s.session]=s;
        }
        if(unreadable>0)Console.WriteLine(L("无法读取的日志段","Unreadable segments")+" = "+unreadable);
        if(entries.Count==0){Console.WriteLine(L("没有可用的任务记录，接管情况未知。","No task log available. Coverage unknown."));return 2;}
        var rows=entries.Values.ToArray();
        var hz=rows[0].hz;
        if(rows.Any(s=>s.hz!=hz || s.end_qpc<s.start_qpc))throw new InvalidDataException(play);
        Console.WriteLine((replay?L("独立回放","Replay"):L("游戏任务","Game tasks"))+"  "+play);
        Console.WriteLine(L("工作进程段数 {0}  首尾跨度 {1:F3} 秒  时钟 {2} Hz","Workers {0}  Span {1:F3} s  Clock {2} Hz"),
            rows.Length,(rows.Max(s=>s.end_qpc)-rows.Min(s=>s.start_qpc))/(double)hz,hz);
        Console.WriteLine(L("中间快照跳过 {0}  写入错误 {1}  未结束或缺尾账 {2}","Skipped snapshots {0}  I/O errors {1}  Open or missing tails {2}"),
            rows.Sum(s=>s.skipped),rows.Sum(s=>s.io_errors),rows.Count(s=>s.reason!="stop"&&s.reason!="parent_exit"));
        foreach(var row in rows)LoadReport(row);
        foreach(string key in new[]{"route","junction","lane","upload","page"}) {
            var tasks=rows.Select(s=>s.tasks[key]).ToArray();
            Func<string,long> sum=k=>tasks.Sum(t=>N(t,k));
            foreach(var t in tasks) {
                if((bool)t["overflow"] || N(t,"posted")!=N(t,"taken")+N(t,"pending") ||
                    N(t,"taken")!=N(t,"completed")+N(t,"rejected") ||
                    (t.ContainsKey("accepted") && N(t,"completed")!=N(t,"accepted")+N(t,"replaced")+N(t,"awaiting_ack")))
                    throw new InvalidDataException(key);
            }
            var names=new Dictionary<string,string>{{"route","寻路批次"},{"junction","路口候选"},{"lane","车道"},{"upload","路网上传"},{"page","路网分页"}};
            Console.WriteLine();
            Console.WriteLine(L(names[key],key)+"  "+String.Format(L("32位投递 {0}  64位领取 {1}  成功 {2}  拒绝 {3}  未领取 {4}","x86 posted {0}  x64 taken {1}  completed {2}  rejected {3}  pending {4}"),
                sum("posted"),sum("taken"),sum("completed"),sum("rejected"),sum("pending")));
            if(sum("rejected")>0)Console.WriteLine(L("尺寸无效 {0}  输入无效 {1}","Invalid size {0}  Invalid input {1}"),sum("invalid_size"),sum("invalid_input"));
            if(key=="route"||key=="junction") Console.WriteLine(L("已采用 {0}  未采用即回收 {1}  未确认 {2}","Accepted {0}  Discarded {1}  Unacknowledged {2}"),sum("accepted"),sum("replaced"),sum("awaiting_ack"));
            if(key=="route") Console.WriteLine(L("64位出队 {0}  32位确认采用的出队数 {1}","x64 pops {0}  x86 accepted pops {1}"),sum("computed_pops"),sum("accepted_pops"));
            foreach(var row in rows) {
                var task=row.tasks[key];
                if(N(task,"pending")>0 || N(task,"rejected")>0)
                    Console.WriteLine(L("进程段 {0}  未领取槽位位图 {1}  最后拒绝槽位 {2}","Worker {0}  Pending slot mask {1}  Last rejected slot {2}"),
                        row.session,task["pending_mask"],task["last_reject_slot"]??"-");
            }
            long n=sum("timed");
            if(n>0)Console.WriteLine(L("计时 {0} 笔  平均排队 {1:F3} μs  平均计算 {2:F3} μs  累计计算 {3:F3} ms","Timed {0}  Mean queue {1:F3} us  Mean compute {2:F3} us  Total compute {3:F3} ms"),
                n,sum("queue_ticks")*1e6/hz/n,sum("compute_ticks")*1e6/hz/n,sum("compute_ticks")*1e3/hz);
            if(n>0)Console.WriteLine(L("最大排队 {0:F3} μs  最大计算 {1:F3} μs","Max queue {0:F3} us  Max compute {1:F3} us"),
                tasks.Max(t=>N(t,"max_queue_ticks"))*1e6/hz,tasks.Max(t=>N(t,"max_compute_ticks"))*1e6/hz);
        }
        ReportCoverage(rows,unreadable);
        return 0;
    }
    static int Main(string[] args) {
        if(args.Contains("--zh"))zh=true;
        if(args.Contains("--en"))zh=false;
        Console.OutputEncoding=new UTF8Encoding(false);
        try {return Run(args.Contains("--replay"));}
        catch(Exception e){Console.WriteLine(L("审计未完成，日志异常。","Audit incomplete. Invalid log.")+" "+e.Message);return 1;}
        finally{if(args.Length==0&&!Console.IsInputRedirected){Console.WriteLine(L("按回车关闭","Press Enter to close"));Console.ReadLine();}}
    }
}
