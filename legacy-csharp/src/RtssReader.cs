using System;
using System.Collections.Generic;
using System.Globalization;
using System.IO;
using System.IO.MemoryMappedFiles;
using System.Text;
using System.Text.RegularExpressions;

namespace RtssHoverMonitor
{
    /// <summary>
    /// Snapshot of hardware telemetry read from RTSSSharedMemoryV2.
    /// </summary>
    public sealed class TelemetrySnapshot
    {
        public bool IsConnected { get; set; }
        public string StatusMessage { get; set; }

        public string GpuName { get; set; }
        public string CpuName { get; set; }
        public string FpsText { get; set; }

        public double? GpuClockMhz { get; set; }
        public double? CpuClockMhz { get; set; }
        public double? GpuTempC { get; set; }
        public double? CpuTempC { get; set; }
        public double? GpuPowerW { get; set; }
        public double? CpuPowerW { get; set; }
        public double? TotalPowerW { get; set; }

        public double? GpuUsagePct { get; set; }
        public double? CpuUsagePct { get; set; }
        public double? CpuMaxThreadPct { get; set; }
        public double? GpuMemoryCtrlPct { get; set; }

        public double? VramUsedGb { get; set; }
        public double? VramTotalGb { get; set; }
        public double? RamUsedGb { get; set; }
        public double? RamTotalGb { get; set; }

        public string FallbackText { get; set; }
    }

    /// <summary>
    /// Reads live OSD slot telemetry from RivaTuner Statistics Server shared memory (RTSSSharedMemoryV2).
    /// </summary>
    public static class RtssReader
    {
        private const uint RtssSignature = 0x52545353; // 'RTSS'
        private static readonly Regex LayerRegex = new Regex(@"<L(\d+)>(.*?)(?=<P=|<L\d+>|$)", RegexOptions.Singleline | RegexOptions.Compiled);
        private static readonly Regex TagRegex = new Regex(@"<[^>]*>", RegexOptions.Compiled);
        private static readonly Regex NumberRegex = new Regex(@"-?\d+(?:\.\d+)?", RegexOptions.Compiled);

        /// <summary>
        /// Reads the latest telemetry snapshot from RTSS shared memory.
        /// </summary>
        public static TelemetrySnapshot Read()
        {
            try
            {
                using (var mmf = MemoryMappedFile.OpenExisting("RTSSSharedMemoryV2", MemoryMappedFileRights.Read))
                using (var va = mmf.CreateViewAccessor(0, 0, MemoryMappedFileAccess.Read))
                {
                    uint sig = va.ReadUInt32(0);
                    if (sig != RtssSignature)
                    {
                        return Disconnected("RTSS shared memory inactive");
                    }

                    uint osdEntrySize = va.ReadUInt32(20);
                    uint osdArrOffset = va.ReadUInt32(24);
                    uint osdArrSize = va.ReadUInt32(28);

                    string overlayEditorText = null;
                    string hwinfoText = null;

                    for (uint i = 0; i < osdArrSize; i++)
                    {
                        long slotBase = osdArrOffset + (long)i * osdEntrySize;
                        string owner = ReadAscii(va, slotBase + 256, 256);
                        if (string.IsNullOrEmpty(owner))
                        {
                            continue;
                        }

                        string text = ReadSlotText(va, slotBase, osdEntrySize);
                        if (string.Equals(owner, "RTSSOverlayEditor", StringComparison.OrdinalIgnoreCase))
                        {
                            overlayEditorText = text;
                        }
                        else if (string.Equals(owner, "HWiNFO64", StringComparison.OrdinalIgnoreCase))
                        {
                            hwinfoText = text;
                        }
                    }

                    if (!string.IsNullOrWhiteSpace(overlayEditorText))
                    {
                        return ParseOverlayEditor(overlayEditorText);
                    }

                    if (!string.IsNullOrWhiteSpace(hwinfoText))
                    {
                        return new TelemetrySnapshot
                        {
                            IsConnected = true,
                            StatusMessage = "HWiNFO64 (Slot 1)",
                            FallbackText = TagRegex.Replace(hwinfoText, string.Empty).Trim()
                        };
                    }

                    return Disconnected("RTSS running, no OSD data");
                }
            }
            catch (FileNotFoundException)
            {
                return Disconnected("Waiting for RTSS.exe...");
            }
            catch (Exception ex)
            {
                return Disconnected("RTSS read error: " + ex.Message);
            }
        }

        private static TelemetrySnapshot Disconnected(string message)
        {
            return new TelemetrySnapshot
            {
                IsConnected = false,
                StatusMessage = message
            };
        }

        private static string ReadSlotText(MemoryMappedViewAccessor va, long slotBase, uint osdEntrySize)
        {
            // RTSS v2.20+ places 32KB szOSDEx2 after szOSD(256) + szOSDOwner(256) + szOSDEx(4096) + buffer(262144).
            const long ex2Offset = 256 + 256 + 4096 + 262144;
            if (osdEntrySize >= ex2Offset + 32768)
            {
                string ex2 = ReadAscii(va, slotBase + ex2Offset, 32768);
                if (!string.IsNullOrEmpty(ex2))
                {
                    return ex2;
                }
            }

            string ex = ReadAscii(va, slotBase + 512, 4096);
            if (!string.IsNullOrEmpty(ex))
            {
                return ex;
            }

            return ReadAscii(va, slotBase, 256);
        }

        private static string ReadAscii(MemoryMappedViewAccessor va, long offset, int maxLen)
        {
            byte[] buf = new byte[maxLen];
            va.ReadArray(offset, buf, 0, maxLen);
            int zero = Array.IndexOf(buf, (byte)0);
            int len = zero >= 0 ? zero : maxLen;
            return Encoding.GetEncoding(1252).GetString(buf, 0, len);
        }

        private static TelemetrySnapshot ParseOverlayEditor(string raw)
        {
            var layers = new Dictionary<int, string>();
            foreach (Match m in LayerRegex.Matches(raw))
            {
                int id;
                if (!int.TryParse(m.Groups[1].Value, out id))
                {
                    continue;
                }
                string clean = TagRegex.Replace(m.Groups[2].Value, string.Empty).Trim();
                layers[id] = clean;
            }

            // Compact LLM_Monitor.ovl (37 layers): GPU name in L2, CPU name in L3, no L37.
            if (!layers.ContainsKey(37) &&
                layers.ContainsKey(2) && !string.IsNullOrEmpty(layers[2]) &&
                layers.ContainsKey(3) && !string.IsNullOrEmpty(layers[3]) &&
                !layers[2].StartsWith("Direct3D", StringComparison.OrdinalIgnoreCase) &&
                !layers[2].StartsWith("OpenGL", StringComparison.OrdinalIgnoreCase) &&
                !layers[2].StartsWith("Vulkan", StringComparison.OrdinalIgnoreCase))
            {
                return MapLayers(
                    layers,
                    fpsLayer: 1,
                    gpuNameLayer: 2,
                    cpuNameLayer: 3,
                    gpuClockLayer: 5,
                    cpuClockLayer: 7,
                    gpuTempLayer: 10,
                    cpuTempLayer: 12,
                    gpuPowerLayer: 15,
                    cpuPowerLayer: 17,
                    gpuUsageLayer: 20,
                    cpuUsageLayer: 22,
                    cpuMaxLayer: 24,
                    vramUsedLayer: 27,
                    vramTotalLayer: 28,
                    ramUsedLayer: 29,
                    ramTotalLayer: 30,
                    mcLayer: 32,
                    totalPowerLayer: 34);
            }

            // Legacy 40-layer LLM_Monitor.ovl or RTSS mini.ovl: GPU name in L25, CPU name in L26.
            if (layers.ContainsKey(25) && !string.IsNullOrEmpty(layers[25]) &&
                layers.ContainsKey(26) && !string.IsNullOrEmpty(layers[26]))
            {
                return MapLayers(
                    layers,
                    fpsLayer: 3,
                    gpuNameLayer: 25,
                    cpuNameLayer: 26,
                    gpuClockLayer: 6,
                    cpuClockLayer: 8,
                    gpuTempLayer: 13,
                    cpuTempLayer: 19,
                    gpuPowerLayer: 14,
                    cpuPowerLayer: 20,
                    gpuUsageLayer: 15,
                    cpuUsageLayer: 21,
                    cpuMaxLayer: 32,
                    vramUsedLayer: 28,
                    vramTotalLayer: 29,
                    ramUsedLayer: 30,
                    ramTotalLayer: 31,
                    mcLayer: 35,
                    totalPowerLayer: 37);
            }

            return new TelemetrySnapshot
            {
                IsConnected = true,
                StatusMessage = "RTSS OverlayEditor",
                FallbackText = TagRegex.Replace(raw, " ").Trim()
            };
        }

        private static TelemetrySnapshot MapLayers(
            Dictionary<int, string> layers,
            int fpsLayer,
            int gpuNameLayer,
            int cpuNameLayer,
            int gpuClockLayer,
            int cpuClockLayer,
            int gpuTempLayer,
            int cpuTempLayer,
            int gpuPowerLayer,
            int cpuPowerLayer,
            int gpuUsageLayer,
            int cpuUsageLayer,
            int cpuMaxLayer,
            int vramUsedLayer,
            int vramTotalLayer,
            int ramUsedLayer,
            int ramTotalLayer,
            int mcLayer,
            int totalPowerLayer)
        {
            double? gpuPower = ParseDouble(GetLayer(layers, gpuPowerLayer));
            double? cpuPower = ParseDouble(GetLayer(layers, cpuPowerLayer));
            double? totalPower = ParseDouble(GetLayer(layers, totalPowerLayer));
            if (!totalPower.HasValue && gpuPower.HasValue && cpuPower.HasValue)
            {
                totalPower = gpuPower.Value + cpuPower.Value;
            }

            return new TelemetrySnapshot
            {
                IsConnected = true,
                StatusMessage = "RTSS OverlayEditor",
                FpsText = GetLayer(layers, fpsLayer),
                GpuName = GetLayer(layers, gpuNameLayer),
                CpuName = GetLayer(layers, cpuNameLayer),
                GpuClockMhz = ParseDouble(GetLayer(layers, gpuClockLayer)),
                CpuClockMhz = ParseDouble(GetLayer(layers, cpuClockLayer)),
                GpuTempC = ParseDouble(GetLayer(layers, gpuTempLayer)),
                CpuTempC = ParseDouble(GetLayer(layers, cpuTempLayer)),
                GpuPowerW = gpuPower,
                CpuPowerW = cpuPower,
                TotalPowerW = totalPower,
                GpuUsagePct = ParseDouble(GetLayer(layers, gpuUsageLayer)),
                CpuUsagePct = ParseDouble(GetLayer(layers, cpuUsageLayer)),
                CpuMaxThreadPct = ParseDouble(GetLayer(layers, cpuMaxLayer)),
                VramUsedGb = ParseDouble(GetLayer(layers, vramUsedLayer)),
                VramTotalGb = ParseDouble(GetLayer(layers, vramTotalLayer)),
                RamUsedGb = ParseDouble(GetLayer(layers, ramUsedLayer)),
                RamTotalGb = ParseDouble(GetLayer(layers, ramTotalLayer)),
                GpuMemoryCtrlPct = ParseDouble(GetLayer(layers, mcLayer))
            };
        }

        private static string GetLayer(Dictionary<int, string> layers, int id)
        {
            string val;
            return layers.TryGetValue(id, out val) ? val : null;
        }

        private static double? ParseDouble(string text)
        {
            if (string.IsNullOrWhiteSpace(text))
            {
                return null;
            }
            Match m = NumberRegex.Match(text);
            if (!m.Success)
            {
                return null;
            }
            double v;
            return double.TryParse(m.Value, NumberStyles.Float, CultureInfo.InvariantCulture, out v) ? v : (double?)null;
        }
    }
}
