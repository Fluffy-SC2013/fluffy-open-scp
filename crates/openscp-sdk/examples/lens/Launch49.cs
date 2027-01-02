// Pack with Launch48 (SOFT), the matching RetailSwitch, Bundle and LensBuild.
// CENTER reuses an installed fixed 49 pair and swaps only the photo camera.
// Activate is also exercised against an isolated install without starting Dawn.
using System;
using System.IO;
using System.Diagnostics;
using System.Threading;
using System.Windows.Forms;

static class Launch49 {
#if RESTORE
    static readonly bool Restore=true;
#else
    static readonly bool Restore=false;
#endif
    internal static string Activate(string root,string files) {
        var ini=Path.Combine(root,"SimCity","OpenSCP-map-runtime.ini");
        var dll=Path.Combine(root,"SimCity","d3d9.dll");
        Launch48.Verify(Path.Combine(root,"SimCity","SimCity.exe"),Bundle.Host.ToUpperInvariant());
#if EA84 && !EA83
#error EA84 requires the EA83 launcher checks.
#endif
#if EA83 && !EA82
#error EA83 requires the EA82 launcher and rollback profile.
#endif
#if EA82 && !EA81
#error EA82 requires the EA81 launcher and rollback profile.
#endif
#if EA81 && !EA80
#error EA81 requires the EA80 launcher and EA79 rollback profile.
#endif
#if EA80 && !EA79
#error EA80 requires the EA79 rollback profile.
#endif
#if EA79 && !EA78
#error EA79 requires the EA78 graphics worker and rollback profile.
#endif
#if EA78 && !EA77
#error EA78 requires the paired EA77 recovery profile.
#endif
#if EA77 && !EA76
#error EA77 requires the paired EA76 recovery profile.
#endif
#if EA76 && !EA75
#error EA76 requires the paired EA75 recovery profile.
#endif
#if EA75 && !EA74
#error EA75 requires the paired EA74 recovery profile.
#endif
#if EA74 && !EA73
#error EA74 needs the EA73 rollback.
#endif
#if EA73 && !EA72
#error EA73 requires the paired EA72 recovery profile.
#endif
#if EA72 && !EA71
#error EA72 requires the paired EA71 recovery profile.
#endif
#if EA71 && !EA70
#error EA71 requires the paired EA70 recovery profile.
#endif
#if EA70 && !EA69
#error EA70 requires the EA69 incident logger.
#endif
#if EA69 && (!EA68 || !NO_PREVIEW)
#error EA69 requires the unified EA68 profile.
#endif
#if EA68 && !EA67
#error EA68 requires the paired 67-EA profile.
#endif
#if EA67 && (!EA66 || !PAIR39)
#error EA67 requires the paired EA66 traffic profile.
#endif
#if EA66 && !EA65
#error EA66 requires the EA65 traffic profile.
#endif
#if EA65 && !EA64
#error EA65 requires the EA64 graphics profile.
#endif
#if EA64 && !EA63
#error EA64 requires the EA63 profile.
#endif
#if EA63 && !EA62
#error EA63 requires the EA62 memory profile.
#endif
#if EA62 && !EA61
#error EA62 requires the EA61 photo profile.
#endif
#if EA61 && !EA60
#error EA61 requires EA60 city rendering.
#endif
#if EA60 && !EA59
#error EA60 requires EA59 optics and the shared camera.
#endif
#if EA59 && !EA58
#error EA59 requires the EA58 contact shadows and shared camera definitions.
#endif
#if EA58 && !EA57
#error EA58 requires the EA57 traffic and shared camera definitions.
#endif
#if EA57 && !EA56
#error EA57 requires the EA56 rendering and traffic definitions.
#endif
#if EA56 && !EA55
#error EA56 requires the EA55 traffic and shared camera definitions.
#endif
#if EA55 && !EA54
#error EA55 requires the EA54 rollback and shared camera.
#endif
#if EA54 && !EA53
#error EA54 requires the 53-EA rollback and shared camera.
#endif
#if EA53 && !EA52
#error EA53 requires the 52-EA city camera pair.
#endif
#if EA52 && !EA51
#error The focus release requires the no-preview 51-EA launch path.
#endif
#if EA51 && !EA50
#error The 51-EA pair must use the verified Skyline camera and worker checks.
#endif
#if (EA50_LIGHTS || EA51) && !NO_PREVIEW
#error The lighting test must never start the external preview.
#endif
#if EA50
        // Both sides of the pair share one view profile. Restore must remain
        // available even if the user removed the profile in Dawn.
        if(!Restore) {
#if EA97
            Launch48.VerifyMapConfig(ini);
#else
            Launch48.Verify(ini,"65747EB62FA7F6FC34388988399DEAA90595E3986F394D8A3074C3AA36AF8CD6");
#endif
            const string skyline="748925309bcdfaeecc8f61632c2e6dc37438ec6e12c1b42f988eff82815cce29";
#if EA52
            const string camera="628bbc8750991110ca13237ba1442d2c905346196581ae901e463e76340d6767";
            if(File.Exists(Path.Combine(root,"SimCityData","OpenSCP_"+skyline+".package")))
                throw new InvalidDataException(Launch48.T("请先停用旧镜头包「城市摄影」0.1.4，避免与 EA 默认镜头冲突。",
                    "Disable City Photography 0.1.4 before using the EA camera defaults."));
#else
            const string camera=skyline;
#endif
            Launch48.Verify(Path.Combine(root,"SimCityData","OpenSCP_"+camera+".package"),camera.ToUpperInvariant());
#if !NO_PREVIEW
            Launch48.Verify(Path.Combine(files,"city_lens.exe"),LensBuild.Sha256);
#endif
        }
        using(var stream=typeof(Launch49).Assembly.GetManifestResourceStream("runtime"))
        using(var reader=new BinaryReader(stream))
            return RetailSwitch.Activate(root,reader.ReadBytes((int)stream.Length));
#elif CENTER
        var dawn=Path.Combine(root,"Dawn-49-EA-Fix.exe");
        if(!Restore) {
            Launch48.Verify(dll,Bundle.Next.ToUpperInvariant());
            Launch48.Verify(dawn,Bundle.Launcher.ToUpperInvariant());
            Launch48.Verify(Path.Combine(root,"Traffic64-49.exe"),Bundle.Worker.ToUpperInvariant());
            Launch48.Verify(ini,"65747EB62FA7F6FC34388988399DEAA90595E3986F394D8A3074C3AA36AF8CD6");
            Launch48.Verify(Path.Combine(files,"city_lens.exe"),LensBuild.Sha256);
        }
        Launch48.Focus(root,files,Restore);
        return dawn;
#else
        // Match RetailSwitch before touching the camera. A same-version fix
        // has three known inputs: 48, the original 49 and the fixed 49.
        Launch48.Verify(dll,Bundle.Previous.ToUpperInvariant(),Bundle.Rollback.ToUpperInvariant(),
                        Bundle.Next.ToUpperInvariant());
        if(Restore)
            Launch48.Verify(Path.Combine(root,"Traffic64-48.exe"),Bundle.Worker.ToUpperInvariant());
        else
            Launch48.Verify(Path.Combine(files,"city_lens.exe"),LensBuild.Sha256);
        byte[] runtime;
        using(var stream=typeof(Launch49).Assembly.GetManifestResourceStream("runtime"))
        using(var reader=new BinaryReader(stream)) runtime=reader.ReadBytes((int)stream.Length);
        var oldCamera=Path.Combine(root,"SimCityData","OpenSCP_6229e0f085be25952e7b3c41b5182201030545fa711bc02b753380a02703c351.package");
        bool changeFocus=File.Exists(oldCamera)!=Restore;
        bool selected=!Restore && Launch48.Switch(ini,false);
        bool switched=false;
        try {
            Launch48.Focus(root,files,Restore);
            switched=changeFocus;
            return RetailSwitch.Activate(root,runtime);
        } catch {
            try { if(switched) Launch48.Focus(root,files,!Restore); }
            finally { if(selected) Launch48.Switch(ini,true); }
            throw;
        }
#endif
    }
#if EA64
    internal static void SelectGraphics(ProcessStartInfo game,string[] commandLine) {
        const string key="OPENSCP_EA64_VULKAN_2K";
        game.EnvironmentVariables.Remove(key);
#if !EA68
        if(commandLine.Length==2 && commandLine[1]=="--vulkan-2k")
            game.EnvironmentVariables[key]="1";
#endif
    }
#endif
#if EA84 && !RESTORE
    // Opt in only for this Dawn child. Preserve explicit overrides and the
    // runtime's trafficBypass veto without editing the shared installation.
    internal static void SelectTraffic(ProcessStartInfo dawn) {
        const string key="OPENSCP_TRAFFIC_OPTIMIZATIONS";
        if(!dawn.EnvironmentVariables.ContainsKey(key))
            dawn.EnvironmentVariables[key]="1";
    }
#endif
#if EA104 && !RESTORE
    internal static string FacadeTier(string[] args) {
        if(args.Length==1) return "3";
        if(args.Length==2 && args[1].Length==11 && args[1].StartsWith("--quality=",StringComparison.Ordinal)
           && args[1][10]>='0' && args[1][10]<='3') return args[1].Substring(10);
        throw new ArgumentException(Launch48.T("画质参数应为 --quality=0、1、2 或 3。",
            "Use --quality=0, 1, 2 or 3."));
    }
#endif
    [STAThread] static int Main() {
#if EA72 && !RESTORE && !EA77
        var args=Environment.GetCommandLineArgs();
        if(args.Length>1 && args[1]=="--region-reader")
            return EaRegionReader.Run(args,Path.Combine(Bundle.Root,"SimCity","SimCity.exe"));
#endif
#if EA69 && !RESTORE
        EaIncident capture=null;
        Process launcher=null;
#endif
        try {
#if EA104 && !RESTORE
            var tier=FacadeTier(Environment.GetCommandLineArgs());
#endif
#if EA69 && !RESTORE
            try { capture=new EaIncident(Bundle.Incidents); }
            catch(Exception ex) {
                MessageBox.Show(Launch48.T("无法写入故障日志，游戏可以继续启动。","Incident logging is unavailable. Launch will continue.")+"\n"+ex.Message,"OpenSCP "+Bundle.Version+"-EA");
            }
#endif
#if !NO_PREVIEW
            Process viewer;
#endif
            using(var gate=new Mutex(false,@"Local\OpenSCP-Dawn-EA-Switch")) {
                if(!gate.WaitOne(0)) throw new IOException(Launch48.T("正在切换版本。","Another switch is in progress."));
                Launch48.Closed();
                foreach(var p in Process.GetProcessesByName("Traffic64-49")) using(p)
                    throw new IOException(Launch48.T("请等待车辆程序退出。","Wait for the traffic worker to exit."));
#if EA50
#if EA109
                foreach(var p in Process.GetProcessesByName("Skyline109")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA107
                foreach(var p in Process.GetProcessesByName("Skyline107")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA84
                foreach(var p in Process.GetProcessesByName("Skyline84")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA83
                foreach(var p in Process.GetProcessesByName("Skyline83")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA82
                foreach(var p in Process.GetProcessesByName("Skyline82")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA81
                foreach(var p in Process.GetProcessesByName("Skyline81")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA80
                foreach(var p in Process.GetProcessesByName("Skyline80")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA78
                foreach(var p in Process.GetProcessesByName("Skyline78")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA77
                foreach(var p in Process.GetProcessesByName("Skyline77")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA74
                foreach(var p in Process.GetProcessesByName("Skyline74")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA73
                foreach(var p in Process.GetProcessesByName("Scene73")) using(p)
                    throw new IOException(Launch48.T("请等待场景程序退出。","Wait for the scene renderer to exit."));
#endif
#if EA67
                foreach(var p in Process.GetProcessesByName("Skyline64")) using(p)
                    throw new IOException(Launch48.T("请等待图形程序退出。","Wait for the graphics worker to exit."));
#endif
#if EA75
                foreach(var p in Process.GetProcessesByName("Traffic64-75")) using(p)
                    throw new IOException(Launch48.T("请等待车辆程序退出。","Wait for the traffic worker to exit."));
#endif
#if EA66
                foreach(var p in Process.GetProcessesByName("Traffic64-66")) using(p)
                    throw new IOException(Launch48.T("请等待车辆程序退出。","Wait for the traffic worker to exit."));
#endif
                foreach(var p in Process.GetProcessesByName("Traffic64-50")) using(p)
                    throw new IOException(Launch48.T("请等待车辆程序退出。","Wait for the traffic worker to exit."));
#endif
                var files=Path.Combine(AppDomain.CurrentDomain.BaseDirectory,"Files");
                var dawn=Activate(Bundle.Root,files);
                if(Restore) {
#if EA97
                    MessageBox.Show(Launch48.T("已恢复 96-EA。请从游戏目录运行 Dawn-96-EA.exe。地图配置保持不变。",
                        "96-EA restored. Run Dawn-96-EA.exe in the game directory. Map settings are unchanged."),"OpenSCP");
#elif EA84
                    var restored=Bundle.Version+"-EA";
                    MessageBox.Show(Launch48.T("已恢复 "+restored+"。请运行 Start-"+restored+".exe。",
                        "Restored "+restored+". Run Start-"+restored+".exe."),"OpenSCP");
#elif EA83
                    MessageBox.Show(Launch48.T("已恢复 82-EA。请运行 Start-82-EA.exe。","Restored 82-EA. Run Start-82-EA.exe."),"OpenSCP");
#elif EA82
                    MessageBox.Show(Launch48.T("已恢复 81-EA。请运行 Start-81-EA.exe。","Restored 81-EA. Run Start-81-EA.exe."),"OpenSCP");
#elif EA80
                    MessageBox.Show(Launch48.T("已恢复 79-EA。请运行 Start-79-EA.exe。","Restored 79-EA. Run Start-79-EA.exe."),"OpenSCP");
#elif EA79
                    MessageBox.Show(Launch48.T("已恢复 78-EA。请运行 Start-78-EA.exe。","Restored 78-EA. Run Start-78-EA.exe."),"OpenSCP");
#elif EA78
                    MessageBox.Show(Launch48.T("已恢复 77-EA。请运行 Start-77-EA.exe。","Restored 77-EA. Run Start-77-EA.exe."),"OpenSCP");
#elif EA77
                    MessageBox.Show(Launch48.T("已恢复 76-EA。请运行 Start-76-EA.exe。","Restored 76-EA. Run Start-76-EA.exe."),"OpenSCP");
#elif EA76
                    MessageBox.Show(Launch48.T("已恢复 75-EA。请运行 Start-75-EA.exe。","Restored 75-EA. Run Start-75-EA.exe."),"OpenSCP");
#elif EA75
                    MessageBox.Show(Launch48.T("已恢复 74-EA。请运行 Start-74-EA.exe。","Restored 74-EA. Run Start-74-EA.exe."),"OpenSCP");
#elif EA74
                    MessageBox.Show(Launch48.T("已恢复 73-EA。请运行 Start-73-EA.exe。","Restored 73-EA. Run Start-73-EA.exe."),"OpenSCP");
#elif EA73
                    MessageBox.Show(Launch48.T("已恢复 72-EA。请运行 Start-72-EA.exe。","Restored 72-EA. Run Start-72-EA.exe."),"OpenSCP");
#elif EA72
                    MessageBox.Show(Launch48.T("已恢复 71-EA。请运行 Start-71-EA.exe。","Restored 71-EA. Run Start-71-EA.exe."),"OpenSCP");
#elif EA71
                    MessageBox.Show(Launch48.T("已恢复 70-EA。请运行 Start-70-EA.exe。","Restored 70-EA. Run Start-70-EA.exe."),"OpenSCP");
#elif EA70
                    MessageBox.Show(Launch48.T("已恢复 69-EA。请运行 Start-69-EA.exe。","Restored 69-EA. Run Start-69-EA.exe."),"OpenSCP");
#elif EA69
                    MessageBox.Show(Launch48.T("已恢复 68-EA。请运行 Start-68-EA.exe。","Restored 68-EA. Run Start-68-EA.exe."),"OpenSCP");
#elif EA67
                    MessageBox.Show(Launch48.T("已恢复 66-EA。请运行 Start-66-EA.exe。","Restored 66-EA. Run Start-66-EA.exe."),"OpenSCP");
#elif EA65
                    MessageBox.Show(Launch48.T("已恢复 64-EA。请运行 Start-64-EA.exe。","Restored 64-EA. Run Start-64-EA.exe."),"OpenSCP");
#elif EA64
                    MessageBox.Show(Launch48.T("已恢复 63-EA。请运行 Start-63-EA.exe。","Restored 63-EA. Run Start-63-EA.exe."),"OpenSCP");
#elif EA63
                    MessageBox.Show(Launch48.T("已恢复 62-EA。请运行 Start-62-EA.exe。","Restored 62-EA. Run Start-62-EA.exe."),"OpenSCP");
#elif EA62
                    MessageBox.Show(Launch48.T("已恢复 61-EA。请运行 Start-61-EA.exe。","Restored 61-EA. Run Start-61-EA.exe."),"OpenSCP");
#elif EA61
                    MessageBox.Show(Launch48.T("已恢复 60-EA 载入修订版。请运行 Start-60-EA.exe。","Restored 60-EA load fix. Run Start-60-EA.exe."),"OpenSCP");
#elif EA59
                    MessageBox.Show(Launch48.T("已恢复 58-EA。请运行 Start-58-EA.exe。","Restored 58-EA. Run Start-58-EA.exe."),"OpenSCP");
#elif EA58
                    MessageBox.Show(Launch48.T("已恢复 57-EA。请运行 Start-57-EA.exe。","Restored 57-EA. Run Start-57-EA.exe."),"OpenSCP");
#elif EA57
                    MessageBox.Show(Launch48.T("已恢复 56-EA。请运行 Start-56-EA.exe。","Restored 56-EA. Run Start-56-EA.exe."),"OpenSCP");
#elif EA56 && !RESTORE54
                    MessageBox.Show(Launch48.T("已恢复 55-EA。请运行 Start-55-EA.exe。","Restored 55-EA. Run Start-55-EA.exe."),"OpenSCP");
#elif EA55
                    MessageBox.Show(Launch48.T("已恢复 54-EA。请运行 Start-54-EA.exe。","Restored 54-EA. Run Start-54-EA.exe."),"OpenSCP");
#elif EA54
                    MessageBox.Show(Launch48.T("已恢复 53-EA。请运行 Start-53-EA.exe。","Restored 53-EA. Run Start-53-EA.exe."),"OpenSCP");
#elif EA53
                    MessageBox.Show(Launch48.T("已恢复 52-EA。请运行 Start-52-EA.exe。","Restored 52-EA. Run Start-52-EA.exe."),"OpenSCP");
#elif EA52
                    MessageBox.Show(Launch48.T("已恢复 51-EA。请运行 Start-51-EA.exe。","Restored 51-EA. Run Start-51-EA.exe."),"OpenSCP");
#elif EA51
                    MessageBox.Show(Launch48.T("已恢复 50-EA Lights。请从灯光版入口启动。","Restored 50-EA Lights. Use Start-50-EA-Lights.exe."),"OpenSCP");
#elif EA50_LIGHTS
                    MessageBox.Show(Launch48.T("已恢复原 50-EA。请使用无预览入口。","Restored the original 50-EA. Use the no-preview launcher."),"OpenSCP");
#elif EA50
                    MessageBox.Show(Launch48.T("已恢复 49-EA。请从 Skyline 入口启动。","Restored 49-EA. Use the Skyline launcher."),"OpenSCP");
#elif SKYLINE
                    MessageBox.Show(Launch48.T("已恢复 0.1.3 摄影相机、原反射和邻城设置。","Restored camera 0.1.3, reflections and neighboring city settings."),"OpenSCP");
#elif CENTER
                    MessageBox.Show(Launch48.T("已恢复 0.1.2 摄影相机。车辆版本保持不变。","Restored photo camera 0.1.2. Traffic version unchanged."),"OpenSCP");
#else
                    MessageBox.Show(Launch48.T("已恢复 48-EA 及摄影相机 0.1.1。","Restored 48-EA and photo camera 0.1.1."),"OpenSCP");
#endif
                    return 0;
                }
                var game=new ProcessStartInfo(dawn){UseShellExecute=false,WorkingDirectory=Bundle.Root};
#if EA84 && !RESTORE
                SelectTraffic(game);
#if EA104
                game.EnvironmentVariables["OPENSCP_EA_FACADE_TIER"]=tier;
#endif
#endif
#if EA64
                SelectGraphics(game,Environment.GetCommandLineArgs());
#endif
#if EA50
                game.EnvironmentVariables["OPENSCP_VEHICLE_SPEED"]="0";
#if STOCK_GLASS
                game.EnvironmentVariables.Remove("OPENSCP_CUBE_LOD_BIAS");
#else
                game.EnvironmentVariables["OPENSCP_CUBE_LOD_BIAS"]="-2.0";
#endif
#endif
#if EA69 && !RESTORE
                launcher=Process.Start(game);
#elif NO_PREVIEW
                Process.Start(game);
#else
                var preview=new ProcessStartInfo(Path.Combine(files,"city_lens.exe"),"--preview"){
                    UseShellExecute=false,WorkingDirectory=files
                };
#if EA50
                preview.EnvironmentVariables["OPENSCP_LENS_STATS"]="1";
#endif
                viewer=Process.Start(preview);
                try {
                    if(viewer.WaitForExit(1000)) throw new IOException(Launch48.T("预览启动失败。","Preview startup failed."));
                    Process.Start(game);
                } catch {
                    if(!viewer.HasExited) viewer.Kill();
                    throw;
                }
#endif
            }
#if EA69 && !RESTORE
            if(capture!=null && launcher!=null) {
                try { capture.Watch(launcher,Bundle.Root); }
                catch(Exception ex) {
                    try { capture.Write("capture_error "+ex.GetType().Name); } catch(IOException) {}
                }
            }
#endif
#if !NO_PREVIEW
            using(viewer) {
                viewer.WaitForExit();
                if(viewer.ExitCode!=0) throw new IOException(Launch48.T("外置预览已停止。游戏可以继续运行，只有预览需要采集游戏窗口。","The external preview stopped. You can keep playing. Only the preview needs window capture."));
            }
#endif
            return 0;
        } catch(Exception e) {
#if EA69
#if !RESTORE
            if(capture!=null)try { capture.Write("launch_error "+e.GetType().Name+" "+e.Message); } catch(IOException) {}
#endif
            MessageBox.Show(e.Message,"OpenSCP "+Bundle.Version+"-EA");
#elif EA68
            MessageBox.Show(e.Message,"OpenSCP 68-EA");
#elif EA67
            MessageBox.Show(e.Message,"OpenSCP 67-EA");
#elif EA66
            MessageBox.Show(e.Message,"OpenSCP 66-EA");
#elif EA65
            MessageBox.Show(e.Message,"OpenSCP 65-EA");
#elif EA64
            MessageBox.Show(e.Message,"OpenSCP 64-EA");
#elif EA63
            MessageBox.Show(e.Message,"OpenSCP 63-EA");
#elif EA62
            MessageBox.Show(e.Message,"OpenSCP 62-EA");
#elif EA61
            MessageBox.Show(e.Message,"OpenSCP 61-EA");
#elif EA60
            MessageBox.Show(e.Message,"OpenSCP 60-EA");
#elif EA59
            MessageBox.Show(e.Message,"OpenSCP 59-EA");
#elif EA58
            MessageBox.Show(e.Message,"OpenSCP 58-EA");
#elif EA57
            MessageBox.Show(e.Message,"OpenSCP 57-EA");
#elif EA56
            MessageBox.Show(e.Message,"OpenSCP 56-EA");
#elif EA55
            MessageBox.Show(e.Message,"OpenSCP 55-EA");
#elif EA54
            MessageBox.Show(e.Message,"OpenSCP 54-EA");
#elif EA53
            MessageBox.Show(e.Message,"OpenSCP 53-EA");
#elif EA52
            MessageBox.Show(e.Message,"OpenSCP 52-EA");
#elif EA51
            MessageBox.Show(e.Message,"OpenSCP 51-EA");
#elif EA50
            MessageBox.Show(e.Message,"OpenSCP 50-EA Vulkan");
#else
            MessageBox.Show(e.Message,"OpenSCP 49-EA Vulkan");
#endif
            return 1;
        }
#if EA69 && !RESTORE
        finally {
            if(launcher!=null)launcher.Dispose();
            if(capture!=null)try { capture.Dispose(); } catch(IOException) {}
        }
#endif
    }
}
