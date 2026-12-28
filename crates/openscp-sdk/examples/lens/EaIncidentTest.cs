using System;
using System.Diagnostics;
using System.IO;
using System.Threading;
using System.Runtime.InteropServices;
using System.Reflection;

// Compile this standalone in project tmp and pass a locally built Start-69-EA.exe.
// Only the synthetic child runs. No launcher entry point or Activate is called.
internal class EaIncidentTest {
    [DllImport("user32.dll",CharSet=CharSet.Unicode)] static extern IntPtr CreateWindowEx(int exStyle,string cls,string title,int style,int x,int y,int width,int height,IntPtr parent,IntPtr menu,IntPtr instance,IntPtr data);
    [DllImport("user32.dll")] static extern bool DestroyWindow(IntPtr w);
    [DllImport("kernel32.dll")] static extern IntPtr VirtualAlloc(IntPtr p,UIntPtr bytes,uint kind,uint protection);
    [DllImport("kernel32.dll")] static extern bool VirtualFree(IntPtr p,UIntPtr bytes,uint kind);
    static int Main(string[] args){
        if(args.Length==1 && args[0]=="mock"){
            var zero=IntPtr.Zero;
            Thread.Sleep(400);
            var block=VirtualAlloc(zero,new UIntPtr(31u<<20),0x2000,4);
            if(block==zero)return 5;
            Thread.Sleep(850);
            if(VirtualAlloc(block,new UIntPtr(7u<<20),0x1000,4)!=block)return 6;
            Thread.Sleep(850);
            if(!VirtualFree(block,new UIntPtr(7u<<20),0x4000))return 7;
            Thread.Sleep(850);
            if(!VirtualFree(block,UIntPtr.Zero,0x8000))return 10;
            var dlg=CreateWindowEx(0x08000080,"#32770","Test",unchecked((int)0x90000000),-30000,-30000,20,20,zero,zero,zero,zero);
            if(dlg==zero)return 3;
            var label=CreateWindowEx(0,"Static","12025616 bytes [1006]",0x50000000,0,0,5,5,dlg,zero,zero,zero);
            if(label==zero)return 4;
            for(int i=0;i<25;i++){System.Windows.Forms.Application.DoEvents();Thread.Sleep(50);}
            Thread.Sleep(7100);
            for(int i=0;i<15;i++){System.Windows.Forms.Application.DoEvents();Thread.Sleep(50);}
            DestroyWindow(dlg);
            return 8;
        }
        if(args.Length!=1 && args.Length!=2)return 1;
        var type=Assembly.Load(File.ReadAllBytes(args[0])).GetType("EaIncident",true);
        const BindingFlags instance=BindingFlags.NonPublic|BindingFlags.Instance;
        var parse=type.GetMethod("Code",BindingFlags.NonPublic|BindingFlags.Static);
        var follow=type.GetMethod("Follow",instance);
        Func<string,string> code=s=>(string)parse.Invoke(null,new object[]{s});
        if(code("12025616位元的記憶體配置失敗。 [1006]")!="1006 reported_bytes=12025616 requested_bytes=12025552" ||
           code("gpu [1008]")!="1008" || code("other 1006")!="" || code("[-1]")!="")return 9;
        string self=Process.GetCurrentProcess().MainModule.FileName;
        string dir=Path.Combine(Path.GetDirectoryName(self),"capture-"+Guid.NewGuid().ToString("N"));
        if(args.Length==2)self=Path.GetFullPath(args[1]);
        var psi=new ProcessStartInfo(self,"mock"){UseShellExecute=false,CreateNoWindow=true,WindowStyle=ProcessWindowStyle.Hidden};
        using(var logger=(IDisposable)Activator.CreateInstance(type,instance,null,new object[]{dir},null))
        using(var p=Process.Start(psi)){
            if((bool)follow.Invoke(logger,new object[]{p,self+".wrong"}))return 2;
            if(!(bool)follow.Invoke(logger,new object[]{p,self}))return 3;
        }
        var file=Directory.GetFiles(dir,"*.log")[0];
        string log=File.ReadAllText(file);
        if(type.Assembly.GetType("EaRegions")!=null){
            var first=System.Text.RegularExpressions.Regex.Match(log,@"(\d+)/P/32505856/0,");
            if(!first.Success)throw new InvalidDataException("Missing reserve in "+file);
            int pos=first.Index+first.Length;
            string id=first.Groups[1].Value;
            foreach(string change in new[]{id+"/P/32505856/7340032,",id+"/P/32505856/0,","-"+id+","}){
                pos=log.IndexOf(change,pos,StringComparison.Ordinal);
                if(pos<0)throw new InvalidDataException("Missing "+change+" in "+file);
                pos+=change.Length;
            }
        }
        foreach(var token in new[]{"armed ea=", "start pid=", "memory virtual=", "dialog 1006 reported_bytes=12025616",
                                    "hang_begin", "hang_end ms=", "code=0x00000008", "complete pid="}){
            if(!log.Contains(token))throw new InvalidDataException("Missing "+token+" in "+file);
        }
        Console.WriteLine("PASS packaged observer, exact path, 1006/1008, memory, hang and exit "+file);
        return 0;
    }
}
