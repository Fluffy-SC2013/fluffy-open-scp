#if EA_READER_TEST
// Independently compiled x64 parent and x86 child. No elevation or game.
using System;
using System.Diagnostics;
using System.IO;
using System.Threading;

internal static class EaRegionReaderTest {
    static int Main(string[] args){
        string child=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"region-child.exe");
        if(args.Length==1 && args[0]=="mock"){Thread.Sleep(6000);return 0;}
        if(args.Length>0)return EaRegionReader.Run(Environment.GetCommandLineArgs(),child);
        if(EaRegionReader.Run(new[]{"reader","--region-reader","0","bad"},child)!=2)return 1;
        int denied=0,ready=0,samples=0;
        using(var p=Process.Start(new ProcessStartInfo(child,"mock"){UseShellExecute=false,CreateNoWindow=true}))
        using(var scan=new EaRegions(p.Id,child,delegate(string row){
            if(row.StartsWith("regions_unavailable error=5 "))++denied;
            if(row.StartsWith("regions_ready source=reader"))++ready;
            if(row.StartsWith("regions n="+samples+" ") && row.EndsWith(" end"))++samples;
            if(!row.StartsWith("regions n="))Console.WriteLine(row);
        })){
            while(!p.WaitForExit(150))scan.Sample();
        }
        Console.WriteLine("denied={0} ready={1} frames={2}",denied,ready,samples);
        return denied==6 && ready==1 && samples>=3?0:2;
    }
}
#endif
