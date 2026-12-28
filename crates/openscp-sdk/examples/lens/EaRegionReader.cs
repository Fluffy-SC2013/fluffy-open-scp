// Optional query-only companion. Windows asks for consent for this process
// alone. The regular launcher owns the log, game switch and Dawn process.
#if EA72 && !RESTORE
using System;
using System.Collections.Concurrent;
using System.Diagnostics;
using System.IO;
using System.IO.Pipes;
using System.Runtime.InteropServices;
using System.Security.Principal;
using System.Text;
using System.Threading;
using Microsoft.Win32.SafeHandles;

internal sealed class EaRegionReader : IDisposable {
    const string Prefix="OpenSCP-EA72-";
    [DllImport("kernel32.dll")] static extern bool GetNamedPipeClientProcessId(SafePipeHandle h,out int pid);
    [DllImport("kernel32.dll")] static extern SafeWaitHandle OpenProcess(uint access,bool inherit,int pid);
    [DllImport("kernel32.dll",CharSet=CharSet.Unicode)]
    static extern bool QueryFullProcessImageName(SafeWaitHandle h,int flags,StringBuilder path,ref int count);
    [DllImport("kernel32.dll")] static extern uint WaitForSingleObject(SafeWaitHandle h,uint ms);
    readonly ConcurrentQueue<string> pending=new ConcurrentQueue<string>();
    volatile bool done;

    internal EaRegionReader(int pid){
        // Never block window, memory or incident collection on consent.
        ThreadPool.QueueUserWorkItem(delegate{
            try{Receive(pid);}
            catch(System.ComponentModel.Win32Exception e){pending.Enqueue("reader_unavailable error="+e.NativeErrorCode);}
            catch(Exception e){pending.Enqueue("reader_unavailable "+e.GetType().Name);}
        });
    }
    public void Dispose(){done=true;}
    internal void Drain(Action<string> output){
        string line;
        while(pending.TryDequeue(out line))output(line);
    }
    void Receive(int pid){
        string token=Guid.NewGuid().ToString("N");
        using(var pipe=new NamedPipeServerStream(Prefix+token,PipeDirection.In,1,
                PipeTransmissionMode.Byte,PipeOptions.Asynchronous)){
            var ready=pipe.BeginWaitForConnection(null,null);
            var info=new ProcessStartInfo(typeof(EaRegionReader).Assembly.Location,
                "--region-reader "+pid+" "+token){UseShellExecute=true,Verb="runas"};
#if EA_READER_TEST
            info.UseShellExecute=false;
            info.Verb="";
            info.CreateNoWindow=true;
#endif
            if(done)return;
            pending.Enqueue("reader_consent_requested");
            using(var child=Process.Start(info)){
                if(child==null)return;
                var timer=Stopwatch.StartNew();
                while(!ready.AsyncWaitHandle.WaitOne(100)){
                    if(done || child.HasExited || timer.ElapsedMilliseconds>15000){
                        pending.Enqueue("reader_unavailable connection");
                        return;
                    }
                }
                pipe.EndWaitForConnection(ready);
                int peer;
                if(!GetNamedPipeClientProcessId(pipe.SafePipeHandle,out peer) || peer!=child.Id){
                    pending.Enqueue("reader_unavailable peer");
                    return;
                }
                using(var input=new StreamReader(pipe,Encoding.UTF8)){
                    string line;
                    while(!done && (line=input.ReadLine())!=null){
                        if(!line.StartsWith("regions",StringComparison.Ordinal))break;
                        pending.Enqueue(line);
                    }
                }
            }
        }
    }

    internal static int Run(string[] args,string image){
        int pid;
        Guid token;
        if(args.Length!=4 || !int.TryParse(args[2],out pid) || pid<=0 ||
           !Guid.TryParseExact(args[3],"N",out token))return 2;
        try{
            // No file path, executable or command from the requester. Do
            // not enable debug privilege, change a DACL or read VM bytes.
            using(var pipe=new NamedPipeClientStream(".",Prefix+token.ToString("N"),
                    PipeDirection.Out,PipeOptions.None,TokenImpersonationLevel.Anonymous)){
                pipe.Connect(3000);
                using(var output=new StreamWriter(pipe,new UTF8Encoding(false)){AutoFlush=true})
                using(var h=OpenProcess(0x101000,false,pid)){
                    int length=1024;
                    var path=new StringBuilder(length);
                    if(h.IsInvalid || !QueryFullProcessImageName(h,0,path,ref length) ||
                        !string.Equals(path.ToString(),image,StringComparison.OrdinalIgnoreCase)){
                        output.WriteLine("regions_unavailable image");
                        return 3;
                    }
                    using(var regions=new EaRegions(pid,image,output.WriteLine,true)){
                        if(!regions.Available)return 4;
                        while(WaitForSingleObject(h,0)==258){
                            regions.Sample();
                            if(WaitForSingleObject(h,350)!=258)break;
                        }
                    }
                }
            }
            return 0;
        }catch(Exception){return 5;}
    }
}
#endif
