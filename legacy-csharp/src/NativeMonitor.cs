using System;
using System.Runtime.InteropServices;
using System.Text;

namespace RtssHoverMonitor
{
    /// <summary>
    /// Standalone hardware telemetry reader using NVIDIA NVML (nvml.dll) and native Windows APIs.
    /// Requires neither RTSS nor Administrator privileges.
    /// </summary>
    public static class NativeMonitor
    {
        [StructLayout(LayoutKind.Sequential)]
        private struct NvmlUtilization
        {
            public uint gpu;
            public uint memory;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct NvmlMemory
        {
            public ulong total;
            public ulong free;
            public ulong used;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct MemoryStatusEx
        {
            public uint dwLength;
            public uint dwMemoryLoad;
            public ulong ullTotalPhys;
            public ulong ullAvailPhys;
            public ulong ullTotalPageFile;
            public ulong ullAvailPageFile;
            public ulong ullTotalVirtual;
            public ulong ullAvailVirtual;
            public ulong ullAvailExtendedVirtual;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct SystemProcessorPerformanceInformation
        {
            public long IdleTime;
            public long KernelTime;
            public long UserTime;
            public long DpcTime;
            public long InterruptTime;
            public uint InterruptCount;
        }

        [StructLayout(LayoutKind.Sequential)]
        private struct ProcessorPowerInformation
        {
            public uint Number;
            public uint MaxMhz;
            public uint CurrentMhz;
            public uint MhzLimit;
            public uint MaxIdleState;
            public uint CurrentIdleState;
        }

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlInit_v2();

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlShutdown();

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlDeviceGetHandleByIndex_v2(uint index, out IntPtr device);

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlDeviceGetName(IntPtr device, StringBuilder name, uint length);

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlDeviceGetTemperature(IntPtr device, uint sensorType, out uint temp);

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlDeviceGetPowerUsage(IntPtr device, out uint powerMw);

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlDeviceGetClockInfo(IntPtr device, uint clockType, out uint clockMhz);

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlDeviceGetUtilizationRates(IntPtr device, out NvmlUtilization utilization);

        [DllImport("nvml.dll", CallingConvention = CallingConvention.Cdecl)]
        private static extern int nvmlDeviceGetMemoryInfo(IntPtr device, out NvmlMemory memory);

        [DllImport("kernel32.dll", SetLastError = true)]
        private static extern bool GlobalMemoryStatusEx(ref MemoryStatusEx lpBuffer);

        [DllImport("ntdll.dll")]
        private static extern int NtQuerySystemInformation(int cls, IntPtr buf, int len, out int retLen);

        [DllImport("powrprof.dll")]
        private static extern uint CallNtPowerInformation(int level, IntPtr inBuf, uint inLen, IntPtr outBuf, uint outLen);

        private static bool _nvmlInitialized;
        private static bool _nvmlUnavailable;
        private static IntPtr _nvmlDevice;
        private static string _cachedGpuName;
        private static SystemProcessorPerformanceInformation[] _prevCpuSample;

        /// <summary>
        /// Reads standalone GPU, CPU usage, CPU clock, and RAM telemetry.
        /// </summary>
        public static TelemetrySnapshot Read()
        {
            var snap = new TelemetrySnapshot
            {
                IsConnected = true,
                StatusMessage = "Standalone (NVML)",
                CpuName = "CPU"
            };

            ReadMemory(snap);
            ReadCpuUsage(snap);
            ReadCpuClock(snap);
            ReadNvml(snap);
            return snap;
        }

        /// <summary>
        /// Releases NVML handle on application exit.
        /// </summary>
        public static void Shutdown()
        {
            if (_nvmlInitialized)
            {
                try { nvmlShutdown(); } catch { }
                _nvmlInitialized = false;
                _nvmlDevice = IntPtr.Zero;
            }
        }

        private static void EnsureNvml()
        {
            if (_nvmlInitialized || _nvmlUnavailable)
            {
                return;
            }

            try
            {
                if (nvmlInit_v2() == 0 && nvmlDeviceGetHandleByIndex_v2(0, out _nvmlDevice) == 0)
                {
                    _nvmlInitialized = true;
                    var sb = new StringBuilder(64);
                    if (nvmlDeviceGetName(_nvmlDevice, sb, 64) == 0)
                    {
                        _cachedGpuName = sb.ToString()
                            .Replace("NVIDIA GeForce ", string.Empty)
                            .Replace("NVIDIA ", string.Empty)
                            .Trim();
                    }
                }
                else
                {
                    _nvmlUnavailable = true;
                }
            }
            catch
            {
                _nvmlUnavailable = true;
            }
        }

        private static void ReadNvml(TelemetrySnapshot snap)
        {
            EnsureNvml();
            if (!_nvmlInitialized || _nvmlDevice == IntPtr.Zero)
            {
                snap.GpuName = "GPU";
                return;
            }

            snap.GpuName = string.IsNullOrEmpty(_cachedGpuName) ? "NVIDIA GPU" : _cachedGpuName;

            uint val;
            if (nvmlDeviceGetTemperature(_nvmlDevice, 0, out val) == 0)
            {
                snap.GpuTempC = val;
            }
            if (nvmlDeviceGetPowerUsage(_nvmlDevice, out val) == 0)
            {
                snap.GpuPowerW = val / 1000.0;
            }
            if (nvmlDeviceGetClockInfo(_nvmlDevice, 0, out val) == 0)
            {
                snap.GpuClockMhz = val;
            }

            NvmlUtilization util;
            if (nvmlDeviceGetUtilizationRates(_nvmlDevice, out util) == 0)
            {
                snap.GpuUsagePct = util.gpu;
                snap.GpuMemoryCtrlPct = util.memory;
            }

            NvmlMemory mem;
            if (nvmlDeviceGetMemoryInfo(_nvmlDevice, out mem) == 0)
            {
                snap.VramUsedGb = mem.used / 1073741824.0;
                snap.VramTotalGb = mem.total / 1073741824.0;
            }
        }

        private static void ReadMemory(TelemetrySnapshot snap)
        {
            var mem = new MemoryStatusEx { dwLength = (uint)Marshal.SizeOf(typeof(MemoryStatusEx)) };
            if (GlobalMemoryStatusEx(ref mem))
            {
                snap.RamTotalGb = mem.ullTotalPhys / 1073741824.0;
                snap.RamUsedGb = (mem.ullTotalPhys - mem.ullAvailPhys) / 1073741824.0;
            }
        }

        private static void ReadCpuClock(TelemetrySnapshot snap)
        {
            int n = Environment.ProcessorCount;
            int sz = Marshal.SizeOf(typeof(ProcessorPowerInformation));
            IntPtr buf = Marshal.AllocHGlobal(sz * n);
            try
            {
                if (CallNtPowerInformation(11, IntPtr.Zero, 0, buf, (uint)(sz * n)) == 0)
                {
                    var p0 = (ProcessorPowerInformation)Marshal.PtrToStructure(buf, typeof(ProcessorPowerInformation));
                    snap.CpuClockMhz = p0.CurrentMhz > 0 ? p0.CurrentMhz : p0.MaxMhz;
                }
            }
            finally
            {
                Marshal.FreeHGlobal(buf);
            }
        }

        private static void ReadCpuUsage(TelemetrySnapshot snap)
        {
            var current = SampleCpuPerformance();
            if (current == null)
            {
                return;
            }

            if (_prevCpuSample == null || _prevCpuSample.Length != current.Length)
            {
                _prevCpuSample = current;
                return;
            }

            double sum = 0;
            double max = 0;
            for (int i = 0; i < current.Length; i++)
            {
                double idle = current[i].IdleTime - _prevCpuSample[i].IdleTime;
                double total = (current[i].KernelTime - _prevCpuSample[i].KernelTime) +
                               (current[i].UserTime - _prevCpuSample[i].UserTime);
                double busy = total > 0 ? Math.Max(0, Math.Min(100, (1.0 - idle / total) * 100.0)) : 0;
                sum += busy;
                if (busy > max)
                {
                    max = busy;
                }
            }

            _prevCpuSample = current;
            snap.CpuUsagePct = sum / current.Length;
            snap.CpuMaxThreadPct = max;
        }

        private static SystemProcessorPerformanceInformation[] SampleCpuPerformance()
        {
            int n = Environment.ProcessorCount;
            int sz = Marshal.SizeOf(typeof(SystemProcessorPerformanceInformation));
            IntPtr buf = Marshal.AllocHGlobal(sz * n);
            try
            {
                int retLen;
                if (NtQuerySystemInformation(8, buf, sz * n, out retLen) != 0)
                {
                    return null;
                }
                var arr = new SystemProcessorPerformanceInformation[n];
                for (int i = 0; i < n; i++)
                {
                    arr[i] = (SystemProcessorPerformanceInformation)Marshal.PtrToStructure(
                        IntPtr.Add(buf, i * sz),
                        typeof(SystemProcessorPerformanceInformation));
                }
                return arr;
            }
            finally
            {
                Marshal.FreeHGlobal(buf);
            }
        }
    }
}
