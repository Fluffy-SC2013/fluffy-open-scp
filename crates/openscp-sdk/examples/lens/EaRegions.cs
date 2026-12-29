// Launcher only. Query Windows allocation metadata for the matched x86 PID.
// No VM_READ, debugging, injection or game-side instrumentation.
using System;
using System.Collections.Generic;
using System.Diagnostics;
using System.IO;
using System.Runtime.InteropServices;
using System.Text;
using Microsoft.Win32.SafeHandles;

internal sealed class EaRegions : IDisposable {
    [StructLayout(LayoutKind.Explicit,Size=48)]
    struct Region {
        [FieldOffset(0)] public long address;
        [FieldOffset(8)] public long owner;
        [FieldOffset(16)] public uint protection;
        [FieldOffset(24)] public long bytes;
        [FieldOffset(32)] public uint state;
        [FieldOffset(40)] public uint type;
    }
    struct Block {
        public int id;
        public char kind;
        public long size,commit;
    }
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern SafeWaitHandle OpenProcess(uint access,bool inherit,int pid);
    [DllImport("kernel32.dll",SetLastError=true)]
    static extern UIntPtr VirtualQueryEx(SafeWaitHandle process,IntPtr address,out Region info,UIntPtr length);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)]
    static extern bool QueryFullProcessImageName(SafeWaitHandle h,int flags,StringBuilder path,ref int count);

    readonly Action<string> write;
    SafeWaitHandle process;
    readonly int pid;
    readonly bool reader;
    int attempts;
#if EA72 && !RESTORE
    EaRegionReader remote;
#endif
#if EA74
    const string WorkerName="Skyline74";
#else
    const string WorkerName="Skyline64";
#endif
    readonly string worker;
    Dictionary<long,Block> last=new Dictionary<long,Block>();
    int serial,frame,failures;
    long budget=64L<<20;
    internal EaRegions(int pid,string image,Action<string> output,bool readerOnly=false){
        write=output;
        this.pid=pid;
        reader=readerOnly;
        worker=Path.Combine(Path.GetDirectoryName(image),WorkerName+".exe");
        // EaIncident already holds the verified process handle throughout
        // this scope, preventing PID reuse. A denied query leaves totals on.
        Open();
    }
    internal bool Available {get{return !process.IsInvalid && IntPtr.Size==8;}}
    void Open(){
        if(process!=null)process.Dispose();
        process=OpenProcess(0x400,false,pid);
        int error=Marshal.GetLastWin32Error();
#if EA_READER_TEST
        if(!reader){
            process.Dispose();
            process=new SafeWaitHandle(IntPtr.Zero,false);
            error=5;
        }
#endif
        ++attempts;
        if(Available){
            write("regions_ready source="+(reader?"reader":"launcher")+" attempts="+attempts);
            return;
        }
        write("regions_unavailable error="+error+" pointer="+IntPtr.Size+" attempts="+attempts);
        if(reader || error!=5 || IntPtr.Size!=8){budget=0;return;}
#if EA72 && !RESTORE
        if(attempts==6){
            budget=0;
            remote=new EaRegionReader(pid);
        }
#else
        budget=0;
#endif
    }
    public void Dispose(){
#if EA72 && !RESTORE
        if(remote!=null){remote.Dispose();remote.Drain(write);}
#endif
        process.Dispose();
    }

    // A worker observation proves process presence only, not frame delivery.
    void Worker(){
        foreach(var p in Process.GetProcessesByName(WorkerName))using(p)
        using(var h=OpenProcess(0x1000,false,p.Id)){
            var name=new StringBuilder(1024);
            int n=name.Capacity;
            if(!h.IsInvalid && QueryFullProcessImageName(h,0,name,ref n) &&
               string.Equals(name.ToString(),worker,StringComparison.OrdinalIgnoreCase))
                write("skyline pid="+p.Id+" private="+p.PrivateMemorySize64+" working_set="+p.WorkingSet64);
        }
    }
    internal void Sample(){
        // Keep the independent graphics worker visible when a game handle
        // is denied, the VA stream is capped or the reader is awaiting UAC.
        if(!reader){
            try{Worker();}catch(System.ComponentModel.Win32Exception){}
            catch(InvalidOperationException){}
        }
#if EA72 && !RESTORE
        if(remote!=null){remote.Drain(write);return;}
#endif
        if(budget<=0)return;
        if(!Available){Open();if(!Available)return;}
        try{
            var clock=Stopwatch.StartNew();
            var now=new Dictionary<long,Block>(last.Count);
            const long limit=1L<<32;
            long free=0,hole=0;
            for(long pos=0;pos<limit;){
                Region r;
                if(VirtualQueryEx(process,new IntPtr(pos),out r,new UIntPtr(48)).ToUInt64()!=48)
                    throw new System.ComponentModel.Win32Exception(Marshal.GetLastWin32Error());
                // If regions merged behind the cursor, retry at the next
                // sample. Never interpret a partial walk as mass release.
                if(r.address!=pos || r.bytes<=0 || clock.ElapsedMilliseconds>150)
                    throw new InvalidDataException();
                long bytes=Math.Min(limit-pos,r.bytes);
                if(r.state==0x10000){
                    free+=bytes;
                    hole=Math.Max(hole,bytes);
                }else{
                    if(r.owner<=0 || r.owner>pos || (r.state!=0x1000 && r.state!=0x2000))
                        throw new InvalidDataException();
                    char kind=r.type==0x1000000?'I':r.type==0x40000?'M':
                              r.type==0x20000?((r.protection&0xf0)!=0?'X':'P'):'U';
                    Block b;
                    if(!now.TryGetValue(r.owner,out b)){
                        if(r.owner!=pos)throw new InvalidDataException();
                        b.kind=kind;
                        b.id=0;
                    }
                    if(b.kind!=kind || r.owner+b.size!=pos)throw new InvalidDataException();
                    b.size+=bytes;
                    if(r.state==0x1000)b.commit+=bytes;
                    now[r.owner]=b;
                }
                pos+=bytes;
            }
            // A different reservation may already occupy the same base on
            // the next scan. Never carry its ID across a size/type change.
            // Same-size reuse between scans remains indistinguishable.
            foreach(long key in new List<long>(now.Keys)){
                Block b=now[key],old;
                b.id=last.TryGetValue(key,out old) && old.kind==b.kind &&
                     old.size==b.size ? old.id : ++serial;
                now[key]=b;
            }
            // One complete delta per line. Local IDs replace addresses.
            var line=new StringBuilder("regions n=").Append(frame).Append(" free=").Append(free)
                .Append(" hole=").Append(hole).Append(" count=").Append(now.Count)
                .Append(" ms=").Append(clock.ElapsedMilliseconds).Append(" changes=");
            Block other;
            foreach(var pair in last)
                if(!now.TryGetValue(pair.Key,out other) || other.id!=pair.Value.id)
                    line.Append('-').Append(pair.Value.id).Append(',');
            foreach(var pair in now){
                Block b=pair.Value;
                if(last.TryGetValue(pair.Key,out other) && other.id==b.id &&
                   other.size==b.size && other.commit==b.commit)continue;
                line.Append(b.id).Append('/').Append(b.kind).Append('/').Append(b.size)
                    .Append('/').Append(b.commit).Append(',');
            }
            write(line.Append(" end").ToString());
            budget-=line.Length;
            if(budget<=0)write("regions_limit");
            last=now;
            ++frame;
            failures=0;
        }catch(Exception ex){
            if(++failures<=3)write("regions_skipped "+ex.GetType().Name+" "+ex.Message);
        }
    }
}
