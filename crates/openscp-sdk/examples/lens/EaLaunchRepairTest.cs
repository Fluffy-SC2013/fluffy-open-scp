// Build with /main:EaLaunchRepairTest. Takes a new fixture directory only.
using System;
using System.IO;
using System.Linq;
using System.Text;

static class EaLaunchRepairTest {
    static void Require(bool value) { if(!value)throw new InvalidOperationException(); }
    static void Reject(byte[] bytes) {
        try { EaLaunchRepair.Edit(bytes,true); }
        catch(InvalidDataException) { return; }
        throw new InvalidOperationException("conflicting hosts entry accepted");
    }
    static int Main(string[] args) {
        Require(args.Length==1 && !Directory.Exists(args[0]));
        string file=Path.Combine(Directory.CreateDirectory(args[0]).FullName,"hosts.test");
        foreach(string input in new[]{"","# statsigapi.net\n","\ufeff# 注释\r\n","127.0.0.1 myhost",
                 "10.10.1.1 other.statsigapi.net\r\n# comment"}) {
            byte[] old=Encoding.UTF8.GetBytes(input);
            File.WriteAllBytes(file,old);
            EaLaunchRepair.Change(file,true);
            EaLaunchRepair.Change(file,true);
            Require(File.ReadAllBytes(file).SequenceEqual(old.Concat(Encoding.ASCII.GetBytes(EaLaunchRepair.Block))));
            EaLaunchRepair.Change(file,false);
            EaLaunchRepair.Change(file,false);
            Require(File.ReadAllBytes(file).SequenceEqual(old));
        }
        byte[] local={0x23,0x20,0xd6,0xd0,0xce,0xc4};
        Require(EaLaunchRepair.Edit(EaLaunchRepair.Edit(local,true),false).SequenceEqual(local));
        string plus="127.0.0.1 old"+EaLaunchRepair.Block+"127.0.0.1 new\n";
        Require(Encoding.ASCII.GetString(EaLaunchRepair.Edit(Encoding.ASCII.GetBytes(plus),false))
                =="127.0.0.1 old\r\n127.0.0.1 new\n");
        Reject(Encoding.ASCII.GetBytes("192.168.0.1 other\tSTATSIGAPI.net. # comment"));
        Reject(Encoding.Unicode.GetBytes("127.0.0.1 old"));
        Reject(Encoding.ASCII.GetBytes(EaLaunchRepair.Block+EaLaunchRepair.Block));
        Reject(Encoding.ASCII.GetBytes(EaLaunchRepair.Block.Replace("0.0.0.0","10.1.2.3")));
        Console.WriteLine("PASS reversible hosts rule, comments, encoding, appended records and conflicts");
        return 0;
    }
}
