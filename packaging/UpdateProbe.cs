// Compiled twice by verify.ps1. This test double never opens desktop windows,
// talks to Explorer or uses any registry location. Only its sandbox is writable.
using System;
using System.IO;
using System.Threading;

internal static class UpdateProbe
{
    private static int Main(string[] args)
    {
        try
        {
            string dir = AppDomain.CurrentDomain.BaseDirectory;
            string mode = File.ReadAllText(Path.Combine(dir, "probe.mode"));
            string log = Path.Combine(dir, "probe.log");
            string settings = Path.Combine(dir, "settings.json");
#if CANDIDATE
            int pid;
            if (args.Length != 2 || args[0] != "--update-ready"
                || !Int32.TryParse(args[1], out pid) || pid <= 0)
                return 61;
            File.AppendAllText(log, "candidate\n");
            if (mode != "ready")
            {
                // A failed migration writes incomplete settings before exiting.
                File.WriteAllText(settings, "{");
                File.AppendAllText(log, mode + "\n");
            }
            if (mode == "ready" || mode == "unstable")
            {
                string name = @"Local\NeonTokyoUpdateReady-" + pid;
                using (EventWaitHandle signal = EventWaitHandle.OpenExisting(name))
                {
                    if (!signal.Set()) return 62;
                }
                if (mode == "unstable")
                {
                    Thread.Sleep(100);
                    return 71;
                }
                // Stay alive through the installer's post-signal liveness check.
                Thread.Sleep(1800);
                File.AppendAllText(log, "ready\n");
                return 0;
            }
            if (mode != "crash" && mode != "hang") return 63;

            if (mode == "hang")
            {
                // A correct test setup stops this exact process after three seconds.
                Thread.Sleep(15000);
                File.AppendAllText(log, "timeout missed\n");
            }
            return 71;
#else
            if (args.Length != 1 || args[0] != "--installed") return 64;
            // Prove the old binary saw the original data at launch, not merely
            // that the installer eventually restored it after this process exited.
            File.Copy(settings, Path.Combine(dir, mode + ".restored"));
            File.AppendAllText(log, "previous\n");
            return 0;
#endif
        }
        catch (Exception)
        {
            // Never show a crash dialog in unattended tests.
            return 65;
        }
    }
}
