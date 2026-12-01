using System;
using System.Threading;
using System.Windows;

namespace RtssHoverMonitor
{
    public static class Program
    {
        [STAThread]
        public static void Main()
        {
            bool createdNew;
            using (var mutex = new Mutex(true, "RtssHoverMonitorSingleInstance", out createdNew))
            {
                if (!createdNew)
                {
                    return;
                }

                var app = new Application();
                app.Run(new MainWindow());
            }
        }
    }
}
