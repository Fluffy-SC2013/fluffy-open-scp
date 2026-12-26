// Standalone, read-only audit viewer for EA49 and EA48 (--ea48). No game or process access.
using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.Linq;
using System.Text;
using System.Web.Script.Serialization;

internal static class TrafficAudit {
    static int edition = 49;
    static bool zh = CultureInfo.CurrentUICulture.TwoLetterISOLanguageName == "zh";
    static string L(string cn,string en) { return zh ? cn : en; }
    static JavaScriptSerializer parser = new JavaScriptSerializer();
    public class Snapshot {
        public string session {get;set;}
        public string play {get;set;}
        public string reason {get;set;}
        public bool? replay {get;set;}
        public long[] load42 {get;set;}
        public long[] load43 {get;set;}
        public long[] load44 {get;set;}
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
            f.Position=Math.Max(0,len-32768);
            var b=new BinaryReader(f).ReadBytes((int)(len-f.Position));
            string text=Encoding.UTF8.GetString(b);
            int end=text.LastIndexOf('\n');
            if(end<=0 || end!=text.Length-1)return null;
            int start=text.LastIndexOf('\n',end-1)+1;
            var s=parser.Deserialize<Snapshot>(text.Substring(start,end-start));
            if(s==null || s.v!=1 || s.ea!=edition || s.hz<=0 || s.play==null || s.session==null || !s.replay.HasValue || s.tasks==null)
                throw new InvalidDataException(path);
            return s;
        }
    }
    static long N(Dictionary<string,object> t,string key) { if(t[key]==null)throw new InvalidDataException(key);return Convert.ToInt64(t[key]); }
    static string Ratio48(long used,long total) {
        return total==0 ? L("无样本","n/a") : ((double)used/total).ToString("P2");
    }
    static void ReportVehicles(long[] v,double ms) {
        if(v==null || v.Length!=40 || v.Any(x=>x<0) ||
           v[7]!=v[8]+v[9]+v[11] || v[13]>v[12] || v[15]>v[14] || v[17]>v[16] ||
           v[18]+v[19]>v[17] || v[22]+v[23]+v[24]>v[21] || v[30]>v[8] ||
           v[36]!=v[18]+v[19]+v[37] || v[39]>v[38] || v[4]>v[3] || v[5]>v[4] || v[6]>v[2]) {
            Console.WriteLine(L("  车辆账本不一致，接管率未知。","  Inconsistent vehicle ledger. Coverage unknown."));
            return;
        }
        Console.WriteLine(L("  车辆子步 {0}  路段 {1}/{2}  车辆记录 {3}/{4}  变更 {5}  曲线更新 {6}  重建 {7}  输入 {8:N0} B",
            "  Substeps {0}  Links {1}/{2}  Car rows {3}/{4}  Changed {5}  Curves {6}  Resets {7}  Input {8:N0} B"),
            v[0],v[2],v[1],v[4],v[3],v[5],v[6],v[31],v[29]);
        Console.WriteLine(L("  批次投递 {0}  按时返回 {1}  并行 {2}  拒绝 {3}  未投递 {4}  超时 {5}",
            "  Posted {0}  On time {1}  Parallel {2}  Rejected {3}  Unavailable {4}  Expired {5}"),
            v[7],v[8],v[30],v[9],v[10],v[11]);
        Console.WriteLine(L("  路段运动实际采用 {0}/{1} ({2})  原生回退 {3}  距离换算采用 {4}/{5} ({6})",
            "  Road advances used {0}/{1} ({2})  Native {3}  Distance queries used {4}/{5} ({6})"),
            v[15],v[14],Ratio48(v[15],v[14]),v[14]-v[15],v[13],v[12],Ratio48(v[13],v[12]));
        Console.WriteLine(L("  三车道邻车及换道判断采用 {0}/{1} ({2})  原生侧计算 {3}  纵向冲突否决 {4}  执行换道 {5}",
            "  Three-lane decisions used {0}/{1} ({2})  Local {3}  Gap vetoes {4}  Changes executed {5}"),
            v[17],v[16],Ratio48(v[17],v[16]),v[16]-v[17],v[18],v[19]);
        Console.WriteLine(L("  每更新 ms  子步合计 {0:F3}  原生换道预处理 {1:F3}  车道平衡 {2:F3}  采集 {3:F3}  等待 {4:F3}  结果复制 {5:F3}",
            "  ms/update  Substeps {0:F3}  Native lane pass {1:F3}  Balance {2:F3}  Capture {3:F3}  Wait {4:F3}  Copy {5:F3}"),
            ms*v[28],ms*v[26],ms*v[27],ms*v[20],ms*v[21],ms*v[25]);
        Console.WriteLine(L("  等待内的成功批次 ms/更新  唤醒与排队 {0:F3}  增量同步 {1:F3}  求解与发布 {2:F3}",
            "  Within wait, successful batches (ms/update)  Wake and queue {0:F3}  Sync {1:F3}  Solve and publish {2:F3}"),
            ms*v[22],ms*v[23],ms*v[24]);
        Console.WriteLine(L("  工作线程累计 ms/更新  运动 {0:F3}  邻车 {1:F3}  纵向冲突 {2:F3}  换道 {3:F3}（并行时有重叠）",
            "  Worker ms/update  Motion {0:F3}  Neighbours {1:F3}  Conflicts {2:F3}  Lanes {3:F3} (overlap possible)"),
            ms*v[32],ms*v[33],ms*v[34],ms*v[35]);
        Console.WriteLine(L("  远端换道提议 {0}  原生复核否决 {1}  本地提议 {2}  本地执行 {3}",
            "  Remote proposals {0}  Owner vetoes {1}  Local proposals {2}  Local changes {3}"),
            v[36],v[37],v[38],v[39]);
    }
    static void ReportWalking(long[] p,long[] b,double ms) {
        if(p==null || p.Length!=16 || p.Any(x=>x<0) || p[11]>p[10] || p[10]>b[0] || p[14]+p[15]>p[13] ||
           p[2]>p[0] || p[7]>p[5] || p[4]>p[3] || p[9]>p[8] || p[3]>b[7] || p[8]>b[7]-p[3]) {
            Console.WriteLine(L("  行人分项缺失或不一致。","  Missing or inconsistent pedestrian breakdown."));
            return;
        }
        Console.WriteLine(L("  行人压力估算  超过 5 ms 且占比超过 5% 的更新 {0}/{1}  {2}（不能推算提前交付人数）",
            "  Estimated pedestrian pressure  Updates above 5 ms and 5%  {0}/{1}  {2} (early deliveries unknown)"),
            p[11],p[10],Ratio48(p[11],p[10]));
        Console.WriteLine(L("  同分路段优先保留 {0} 次  可比路段 {1}  升精度 {2}  降精度 {3}",
            "  Road tie preferences {0}  Comparable roads {1}  Upgrades {2}  Downgrades {3}"),p[12],p[13],p[14],p[15]);
        for(int k=0;k<=5;k+=5) {
            string label=k==0?L("优先级结果复用","Priority order reuse"):L("线性恢复索引","Linear index restore");
            Console.WriteLine(L("  {0}  {1}/{2} 次  {3}  共 {4} 行  每次模拟更新排序 {5:F4} ms，其中快速路径 {6:F4} ms",
                "  {0}  {1}/{2} calls  {3}  {4} rows  Sort per update {5:F4} ms including fast path {6:F4} ms"),
                label,p[k+2],p[k],Ratio48(p[k+2],p[k]),p[k+1],ms*p[k+3],ms*p[k+4]);
        }
    }
    static void ReportVelocity(long[] v,long[] vehicle,double ms) {
        if(v==null || v.Length!=12 || v.Any(x=>x<0) || v[1]>v[0] || v[2]!=v[3]+v[4]+v[5] ||
           vehicle==null || vehicle.Length!=40 || v[11]>vehicle[15]) {
            Console.WriteLine(L("  速度补算账本缺失或不一致。","  Missing or inconsistent velocity ledger."));
            return;
        }
        Console.WriteLine(L("  64 位速度写回 {0}/{1}（{2}）  原生更新 {3}  采用修正后的位置 {4} 次（已计入运动反查）",
            "  x64 speed commits {0}/{1} ({2})  Native updates {3}  Revised positions used {4} (included in inverse hits)"),
            v[1],v[0],Ratio48(v[1],v[0]),v[0]-v[1],v[11]);
        Console.WriteLine(L("  速度补算 {0} 行  投递 {1} 批  取回 {2}  拒绝 {3}  子步结束前未取回 {4}",
            "  Velocity rows {0}  Posted {1} batches  Received {2}  Rejected {3}  Not collected by step end {4}"),
            v[6],v[2],v[3],v[4],v[5]);
        Console.WriteLine(L("  补算 ms/更新  采集及投递 {0:F4}  非阻塞查询 {1:F4}  复制 {2:F4}  工作进程 {3:F4}（与主线程重叠）",
            "  Correction ms/update  Capture and post {0:F4}  Nonblocking polls {1:F4}  Copy {2:F4}  Worker {3:F4} (overlaps owner)"),
            v[7]*ms,v[8]*ms,v[10]*ms,v[9]*ms);
    }
    static void ReportSpeed(Snapshot s) {
        var task=s.tasks["route"];
        Console.WriteLine(L("模拟分段  会话 ","Simulation phases  Session ")+s.session);
        if(!(bool)task["ledger_valid"] || !task.ContainsKey("speed47")) {
            Console.WriteLine(L("本段模拟账本不完整。","Incomplete simulation ledger."));
            return;
        }
        var buckets=parser.ConvertToType<long[][]>(task["speed47"]);
        string[] fields={"sim_updates","sim_update_ticks","sim_over_budget","sim_peak_ticks","sim_steps","sim_wall_ticks"};
        if(buckets==null || buckets.Length!=4 || buckets.Any(b=>b==null || b.Length!=32 ||
           b.Any(x=>x<0) || b.Skip(6).Take(14).Sum()!=b[1] || b[2]>b[0] || b[3]>b[1]) ||
           Enumerable.Range(0,6).Any(i=>(i==3?buckets.Max(b=>b[i]):buckets.Sum(b=>b[i]))!=N(task,fields[i]))) {
            Console.WriteLine(L("倍速分项与总账不符。","Inconsistent speed totals."));
            return;
        }
        var velocity=task.ContainsKey("velocity49")?parser.ConvertToType<long[][]>(task["velocity49"]):null;
        var walking=task.ContainsKey("pedestrian49")?parser.ConvertToType<long[][]>(task["pedestrian49"]):null;
        var vehicles=task.ContainsKey("vehicle48")?parser.ConvertToType<long[][]>(task["vehicle48"]):null;
        var phases=zh?new[]{"交通前交易","行人","车辆","其他交通","交通后交易","服务器增量","待处理任务","资源汇总","规则及结算","周期通知","原生整段","下轮准备","末次交易","其他"}:
            new[]{"Pre-transport transactions","Pedestrians","Vehicles","Other transport","Post-transport transactions","Server deltas","Pending work","Resource totals","Rules and tick","Periods","Native block","Next input","Final transactions","Other"};
        for(int i=0;i<4;i++) {
            var b=buckets[i];
            if(b[0]==0)continue;
            string label=i<3?L("第"+(i+1)+"档","Gear "+(i+1)):L("其他或未知","Other or unknown");
            double ms=1000.0/s.hz/b[0];
            string rate=b[5]==0?L("未结算","n/a"):((double)b[4]*s.hz/b[5]).ToString("F3");
            Console.WriteLine(L("{0}  {1} 次更新  平均 {2:F3} ms  峰值 {3:F3} ms  超预算 {4:P1}  {5} tick / {6:F3} 秒  {7} tick/s",
                "{0}  {1} updates  mean {2:F3} ms  peak {3:F3} ms  over budget {4:P1}  {5} ticks / {6:F3} s  {7} tick/s"),
                label,b[0],ms*b[1],1000.0*b[3]/s.hz,(double)b[2]/b[0],b[4],(double)b[5]/s.hz,rate);
            foreach(int j in Enumerable.Range(0,14).OrderByDescending(k=>b[k+6]))
                if(b[j+6]>0)Console.WriteLine("  {0}  {1:F3} ms  {2:P1}",phases[j],ms*b[j+6],(double)b[j+6]/b[1]);
            Console.WriteLine(L("  行人原生池调度 {0} 次 / 行人更新 {1} 次  车辆池调度 {2} 次 / 车辆更新 {3} 次",
                "  Native pedestrian pool calls {0} / pedestrian updates {1}  Vehicle pool calls {2} / vehicle updates {3}"),b[20],b[30],b[21],b[31]);
            Console.WriteLine(L("  已含在上表的每次更新均值 (ms)  行人池 {0:F3}  车辆池 {1:F3}  寻路传播 {2:F3}  采集 {3:F3}  等待 {4:F3}  写回 {5:F3}",
                "  Included per update (ms)  Pedestrian pools {0:F3}  Vehicle pools {1:F3}  Frontier {2:F3}  Capture {3:F3}  Wait {4:F3}  Commit {5:F3}"),
                ms*b[26],ms*b[27],ms*b[22],ms*b[23],ms*b[24],ms*b[25]);
            if(s.ea==49)ReportWalking(walking!=null && walking.Length==4 ? walking[i]:null,b,ms);
            var vehicle=vehicles!=null && vehicles.Length==4 ? vehicles[i]:null;
            ReportVehicles(vehicle,ms);
            if(s.ea==49)ReportVelocity(velocity!=null && velocity.Length==4?velocity[i]:null,vehicle,ms);
        }
    }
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
        LoadDetail(row,observed,ms,names);
    }
    static void LoadDetail(Snapshot row, bool closed, Func<long,string> ms, string[] work) {
        var a=row.load42;
        var x=row.load43;
        if(x==null || x.Length!=96 || x.Any(v=>v<0)){
            Console.WriteLine(L("缺少有效的 43-EA 明细。","Missing or invalid EA43 detail."));
            return;
        }
        Console.WriteLine(L("存档读取与解压覆盖","Save and stream coverage"));
        if((decimal)x[53]+x[55]+x[56]!=x[52] || x[54]>x[53] ||
           (decimal)a[11]+x.Skip(60).Take(7).Sum(v=>(decimal)v)!=a[24] ||
           x[67]>x[73] || x[67]>a[11] || x[76]>a[11]){
            Console.WriteLine(L("存档统计不一致，覆盖未知。","Inconsistent save counts. Coverage unknown."));
        } else {
            Console.WriteLine(L("  快照 {0}/{1}  复用 {2}  超过 32 MiB 启用 {3}/{4}  最大声明解压量 {5:F2} MiB",
                "  Snapshots {0}/{1}  Reused {2}  Above 32 MiB enabled {3}/{4}  Max declared {5:F2} MiB"),
                a[11],a[24],x[76],x[67],x[73],x[74]/1048576m);
            Console.WriteLine(L("  跳过或失败  小文件 {0}  超限 {1}  内存 {2}  格式 {3}  占用 {4}  校验 {5}  映射或读取 {6}  额外无文件槽 {7}",
                "  Bypass or failure  Small {0}  Limit {1}  Memory {2}  Format {3}  Busy {4}  Validation {5}  Mapping or read {6}  No file slot {7}"),
                x[60],x[61],x[62],x[63],x[64],x[65],x[66],x[75]);
            Console.WriteLine(L("  EGB 原生补读 {0} 次  {1} B  {2}  错误 {3}",
                "  EGB native refills {0}  {1} B  {2}  Errors {3}"),x[70],x[69],ms(x[71]),x[72]);
            Console.WriteLine(L("  载入期解码流打开 {0} 次  {1}  绑定 {2}  其中地形前 {3}  未绑定 {4}  打开失败 {5}  批读错误 {6}",
                "  Load stream opens {0}  {1}  Bound {2}  Before terrain {3}  Unbound {4}  Failed {5}  Batch errors {6}"),
                x[52],ms(x[57]),x[53],x[54],x[55],x[56],x[77]);
            if(a[27]==0)Console.WriteLine(L("  未测得解码批读，实际解压耗时未知。","  No timed batches. Actual decode cost unknown."));
        }
        long total=a[18];
        if(!closed || total==0 || x[29]!=0 || x.Take(7).Sum(v=>(decimal)v)!=total ||
           Enumerable.Range(0,7).Any(i=>x[i+14]>x[i] || (x[i]!=0 && x[i+7]==0))){
            Console.WriteLine(L("状态 6 分段缺失或不完整。","State 6 breakdown unavailable."));
            return;
        }
        Console.WriteLine(L("状态 6  模型与资源就绪阶段  {0}  分段合计已核对","State 6  Model and resource readiness  {0}  Total verified"),ms(total));
        string[] names=zh?new[]{"UI 更新","任务分发循环","地块更新","UI 返回后间隔","分发返回后间隔","地块返回后间隔","首次调用前"}:
            new[]{"UI update","Completion loop","Lot update","After UI","After completion","After lot","Before first call"};
        Console.WriteLine(L("  各段互斥，间隔含未计时的游戏工作。线程 CPU 为粗粒度估计。","  Exclusive intervals. Gaps include unmeasured host work. Thread CPU is approximate."));
        for(int i=0;i<7;i++)if(x[7+i]>0) {
            string cpu=x[28]==0?(x[21+i]/10000m).ToString("F1")+" ms":"?";
            Console.WriteLine(L("  {0}  {1}  {2:F1}%  {3} 段  最长 {4}  CPU {5}",
                "  {0}  {1}  {2:F1}%  {3} spans  Max {4}  CPU {5}"),
                names[i],ms(x[i]),100m*x[i]/total,x[7+i],ms(x[14+i]),cpu);
        }
        if(x[28]==0)Console.WriteLine(L("  帧线程累计 CPU 约 {0:F1} ms","  Approximate frame thread CPU {0:F1} ms"),x.Skip(21).Take(7).Sum(v=>(decimal)v)/10000m);
        Console.WriteLine(L("  分发循环 {0} 次  累计 {1}  额外轮次预算合计 {2} ms  UI 跳过 {3} 次",
            "  Bursts {0}  Total {1}  Optional round budgets {2} ms  Skipped UI {3}"),x[31],ms(x[43]),x[42],x[30]);
        Console.WriteLine(L("  队列非空轮次  处理前 {0}  处理后 {1}  状态变化 {2}  无变化 {3}  非空指示项峰值 {4}/6",
            "  Nonempty rounds  Before {0}  After {1}  Changed {2}  Unchanged {3}  Peak active indicators {4}/6"),x[45],x[46],x[37],x[38],x[48]);
        Console.WriteLine(L("  退出  输入 {0}  管理器 {1}  预算 {2}  锁未取得 {3}  队列空 {4}  阶段变化 {5}  其他限制 {6}",
            "  Exits  Input {0}  Manager {1}  Budget {2}  Lock miss {3}  Empty {4}  Phase {5}  Other limits {6}"),
            x[32],x[33],x[34],x[35],x[36],x[44],x[47]);
        Console.WriteLine(L("  尝试取锁 {0}  让出或等待 {1} 次  {2}","  Lock attempts {0}  Yield or wait {1} times  {2}"),ms(x[41]),x[39],ms(x[40]));
        Console.WriteLine(L("  同一状态 6 内完成的工作（与上面时间重叠）","  Work contained within state 6 (overlaps intervals above)"));
        for(int i=0;i<8;i++)if(x[80+2*i]!=0)
            Console.WriteLine("    {0}  {1}  {2}",work[i],x[80+2*i],ms(x[81+2*i]));
        DispatchReport(row,ms);
        LotReport(row,ms);
    }
    static bool GapTotals(long[] z,long[] x,int start) {
        decimal n=0,wall=0,cpu=0;
        long peak=0;
        for(int j=start;j<start+16;j+=4) {
            if(z[j+3]>z[j+1] || (z[j]==0 && (z[j+1]!=0 || z[j+2]!=0)))return false;
            n+=z[j];wall+=z[j+1];cpu+=z[j+2];peak=Math.Max(peak,z[j+3]);
        }
        return n==x[12] && wall==x[5] && cpu==x[26] && peak==x[19];
    }
    static void DispatchReport(Snapshot row,Func<long,string> ms) {
        var z=row.load44;
        var x=row.load43;
        if(z==null || z.Length!=96 || z.Skip(38).Take(10).Any(v=>v<0) ||
           z[38]>x[31] || z[39]>z[38] || z[46]>z[39] || z[47]>z[46] ||
           z[40]>z[47] || z[41]>6m*z[40] || z[42]>z[41] || z[43]>x[43] ||
           z[44]>z[42] || z[44]>z[40] || z[45]>z[40] || z[41]-z[42]>z[40]) {
            Console.WriteLine(L("任务分发计数不一致。","Inconsistent dispatch counts."));
            return;
        }
        Console.WriteLine(L("  主分发有任务 {0}/{1}  符合追加条件 {2} 帧  64 位决策有效 {3} 帧  允许追加 {4} 帧",
            "  Busy primary passes {0}/{1}  Eligible frames {2}  Current x64 decisions {3}  Approved frames {4}"),
            z[39],z[38],z[46],z[47],z[40]);
        Console.WriteLine(L("  追加分发有任务 {0}/{1} 次  空返回 {2} 次  推进 {3} 帧  提前停止 {4} 帧  追加总耗时 {5}（含任务执行，已计入分发）",
            "  Productive follow-ups {0}/{1}  Empty {2}  Frames with work {3}  Interrupted {4}  Extra time {5} (includes job execution, within dispatch)"),
            z[42],z[41],z[41]-z[42],z[44],z[45],ms(z[43]));
    }
    static void LotReport(Snapshot row,Func<long,string> ms) {
        var z=row.load44;
        var x=row.load43;
        Console.WriteLine(L("地块更新返回后的间隔","Intervals following lot updates"));
        if(z==null || z.Length!=96 || z.Any(v=>v<0) || z[95]!=1 || z[33]!=0 || z[32]!=x[12] ||
           z[32]==0 || z[32]>1024 || !GapTotals(z,x,48) || !GapTotals(z,x,64) ||
           z[80]>z[32] || (decimal)z[81]+z[82]>x[5] || z[83]>z[65] || z[84]>z[85] ||
           z[85]>x[19] || Enumerable.Range(0,16).Any(i=>z[i]>z[i+16])) {
            Console.WriteLine(L("没有完整的间隔记录或分段不一致。","Gap breakdown incomplete or inconsistent."));
            if(z!=null && z.Length==96 && z[33]>0)
                Console.WriteLine(L("超出容量的间隔数 {0}","Intervals over capacity {0}"),z[33]);
            return;
        }
        Console.WriteLine(L("  64 位核对通过  {0} 段  合计 {1}  中位数（下中位） {2}  P95 {3}  最长 {4}",
            "  x64 totals verified  {0} intervals  Total {1}  Lower median {2}  P95 {3}  Max {4}"),
            z[32],ms(x[5]),ms(z[84]),ms(z[85]),ms(x[19]));
        var names=zh?new[]{"UI 更新","任务分发","下一次地块更新","状态结束","无完整批次","仅帧线程","仅其他线程","两者都有"}:
            new[]{"UI update","Completion","Next lot update","Phase end","No full batch","Frame thread only","Other threads only","Both"};
        for(int i=0;i<8;i++) {
            if(i==0)Console.WriteLine(L("  按下一次业务调用或状态结束划分","  By next operation or phase end"));
            if(i==4)Console.WriteLine(L("  同一批间隔按完整资源包补读或解码划分（并发不代表等待）",
                "  Same intervals by completed package reads or decodes (overlap does not imply waiting)"));
            int j=48+4*i;
            if(z[j]==0)continue;
            Console.WriteLine(L("    {0}  {1} 段  {2}  {3:F1}%  帧线程 CPU {4}",
                "    {0}  {1} intervals  {2}  {3:F1}%  Frame CPU {4}"),names[i],z[j],ms(z[j+1]),
                100m*z[j+1]/Math.Max(1,x[5]),x[28]==0?(z[j+2]/10000m).ToString("F1")+" ms":"?");
        }
        Console.WriteLine(L("  无完整批次的最长连续间隔累计 {0}  含 UI 跳过 {1} 段  首次跳过前 {2}  之后 {3}",
            "  Longest run without full batches (summed gaps) {0}  Gaps with UI skip {1}  Before first skip {2}  After {3}"),
            ms(z[83]),z[80],ms(z[81]),ms(z[82]));
        string[] jobs=zh?new[]{"帧线程解码","其他线程解码","帧线程包补读","其他线程包补读"}:
            new[]{"Frame decode","Other decode","Frame package read","Other package read"};
        for(int i=0;i<4;i++){
            int j=4*i;
            Console.WriteLine(L("  {0}  间隔内 {1} 次  {2:F2} MiB  {3}  单次最长 {4}  状态 6 共 {5} 次  {6}",
                "  {0}  Within gaps {1}  {2:F2} MiB  {3}  Max {4}  During state 6 {5}  {6}"),
                jobs[i],z[j],z[j+1]/1048576m,ms(z[j+2]),ms(z[j+3]),z[j+16],ms(z[j+18]));
        }
        Console.WriteLine(L("  跨分段批次 {0}  包读取错误 {1}  已发布快照 {2}  合并的中间更新 {3}",
            "  Boundary-crossing batches {0}  Read errors {1}  Published snapshots {2}  Coalesced updates {3}"),
            z[34],z[37],z[35],z[36]);
    }

    static int Run(bool replay) {
        string dir=Path.Combine(Environment.GetEnvironmentVariable("LOCALAPPDATA"),"OpenSCP","Audit"+edition);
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
        Console.WriteLine(L("按实际时间缩放分档（0.25 / 1 / 2），第三档受限时计入第二档。接管率仅涵盖方向队列，行人原生池单列。",
            "Effective scales 0.25 / 1 / 2. A capped third gear counts as second. Adoption covers directional queues only. Pedestrian pools run natively."));
        foreach(var row in rows.OrderBy(x=>x.start_qpc)){LoadReport(row);ReportSpeed(row);}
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
            if(key=="route"){
                long updates=sum("sim_updates"),wall=sum("sim_wall_ticks");
                if(updates>0 && wall>0){
                    Console.WriteLine(L("模拟更新 {0} 次  平均 {1:F3} ms  最长 {2:F3} ms  超过 16.67 ms {3:P2}  每秒推进 {4:F2} tick（不含画面呈现计时）",
                        "Simulation updates {0}  Mean {1:F3} ms  Max {2:F3} ms  Over 16.67 ms {3:P2}  Steps/s {4:F2} (not presentation timing)"),
                        updates,1000.0*sum("sim_update_ticks")/hz/updates,1000.0*tasks.Max(t=>N(t,"sim_peak_ticks"))/hz,
                        (double)sum("sim_over_budget")/updates,(double)sum("sim_steps")*hz/wall);
                }
                Console.WriteLine(L("整轮采用 {0} 次  等待超时 {1} 次  寻路入口总耗时 {2:F2} ms（含本地执行）",
                    "Whole turns applied {0}  Timeouts {1}  Total frontier time {2:F2} ms (including local work)"),
                    sum("whole_turns"),sum("timeouts"),1000.0*sum("frontier_ticks")/hz);
                Console.WriteLine(L("其中采集 {0:F2} ms  等待结果 {1:F2} ms（含计算）  校验写回 {2:F2} ms",
                    "Capture {0:F2} ms  Wait including solve {1:F2} ms  Validate and commit {2:F2} ms"),
                    1000.0*sum("capture_ticks")/hz,1000.0*sum("await_ticks")/hz,1000.0*sum("commit_ticks")/hz);
            }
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
        if(args.Contains("--ea48"))edition=48;
        if(args.Contains("--zh"))zh=true;
        if(args.Contains("--en"))zh=false;
        Console.OutputEncoding=new UTF8Encoding(false);
        try {return Run(args.Contains("--replay"));}
        catch(Exception e){Console.WriteLine(L("审计未完成，日志异常。","Audit incomplete. Invalid log.")+" "+e.Message);return 1;}
        finally{if(args.Length==0&&!Console.IsInputRedirected){Console.WriteLine(L("按回车关闭","Press Enter to close"));Console.ReadLine();}}
    }
}
