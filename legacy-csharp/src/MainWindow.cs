using System;
using System.Drawing;
using System.Runtime.InteropServices;
using System.Windows;
using System.Windows.Controls;
using System.Windows.Input;
using System.Windows.Interop;
using System.Windows.Media;
using System.Windows.Media.Effects;
using System.Windows.Shapes;
using System.Windows.Threading;
using Forms = System.Windows.Forms;
using MediaColor = System.Windows.Media.Color;
using MediaBrush = System.Windows.Media.Brush;
using MediaFontFamily = System.Windows.Media.FontFamily;

namespace RtssHoverMonitor
{
    /// <summary>
    /// Floating hover-to-expand desktop telemetry pill backed by RTSS shared memory.
    /// </summary>
    public sealed class MainWindow : Window
    {
        private const int GwlExStyle = -20;
        private const int WsExToolWindow = 0x00000080;

        [DllImport("user32.dll")]
        private static extern int GetWindowLong(IntPtr hWnd, int nIndex);

        [DllImport("user32.dll")]
        private static extern int SetWindowLong(IntPtr hWnd, int nIndex, int dwNewLong);

        private enum CollapseStyle
        {
            Pill,
            EdgeTab
        }

        private readonly DispatcherTimer _pollTimer;
        private readonly DispatcherTimer _collapseDelayTimer;
        private readonly Forms.NotifyIcon _trayIcon;

        private bool _isExpanded;
        private bool _isPinned;
        private bool _userMoved;
        private CollapseStyle _collapseStyle = CollapseStyle.Pill;

        private Border _rootBorder;
        private StackPanel _collapsedPillPanel;
        private StackPanel _collapsedTabPanel;
        private StackPanel _expandedPanel;

        private Ellipse _pillStatusDot;
        private TextBlock _pillText;

        private TextBlock _gpuHeader;
        private TextBlock _cpuHeader;
        private TextBlock _pinButtonText;
        private TextBlock _statusFooter;

        private TextBlock _gpuClockVal;
        private TextBlock _cpuClockVal;
        private TextBlock _gpuTempVal;
        private TextBlock _cpuTempVal;
        private TextBlock _gpuPowerVal;
        private TextBlock _cpuPowerVal;
        private TextBlock _gpuUsageVal;
        private TextBlock _cpuUsageVal;
        private TextBlock _vramVal;
        private TextBlock _ramVal;
        private TextBlock _mcVal;
        private TextBlock _totalPowerVal;

        private static readonly MediaBrush BrushBg = FreezeBrush(235, 24, 24, 27);
        private static readonly MediaBrush BrushBorder = FreezeBrush(70, 255, 255, 255);
        private static readonly MediaBrush BrushGreen = FreezeBrush(255, 134, 239, 172);
        private static readonly MediaBrush BrushBlue = FreezeBrush(255, 103, 232, 249);
        private static readonly MediaBrush BrushAmber = FreezeBrush(255, 251, 191, 36);
        private static readonly MediaBrush BrushRed = FreezeBrush(255, 248, 113, 113);
        private static readonly MediaBrush BrushText = FreezeBrush(255, 244, 244, 245);
        private static readonly MediaBrush BrushMuted = FreezeBrush(255, 161, 161, 170);
        private static readonly MediaBrush BrushDivider = FreezeBrush(40, 255, 255, 255);

        public MainWindow()
        {
            WindowStyle = WindowStyle.None;
            AllowsTransparency = true;
            Background = System.Windows.Media.Brushes.Transparent;
            Topmost = true;
            ShowInTaskbar = false;
            ResizeMode = ResizeMode.NoResize;
            SizeToContent = SizeToContent.WidthAndHeight;
            Title = "RTSS Hover Monitor";

            BuildUi();
            BuildContextMenu();
            _trayIcon = BuildTrayIcon();

            MouseEnter += OnWindowMouseEnter;
            MouseLeave += OnWindowMouseLeave;
            MouseLeftButtonDown += OnDragMove;
            Loaded += OnLoaded;
            Closed += OnClosed;

            _collapseDelayTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(260) };
            _collapseDelayTimer.Tick += (s, e) =>
            {
                _collapseDelayTimer.Stop();
                if (!_isPinned && !IsMouseOver)
                {
                    SetExpanded(false);
                }
            };

            _pollTimer = new DispatcherTimer { Interval = TimeSpan.FromMilliseconds(1000) };
            _pollTimer.Tick += (s, e) => RefreshTelemetry();
            _pollTimer.Start();

            SetExpanded(false);
            RefreshTelemetry();
        }

        private void OnLoaded(object sender, RoutedEventArgs e)
        {
            var hwnd = new WindowInteropHelper(this).Handle;
            int exStyle = GetWindowLong(hwnd, GwlExStyle);
            SetWindowLong(hwnd, GwlExStyle, exStyle | WsExToolWindow);
            SnapToTopRight();
        }

        private void OnClosed(object sender, EventArgs e)
        {
            _pollTimer.Stop();
            _collapseDelayTimer.Stop();
            NativeMonitor.Shutdown();
            if (_trayIcon != null)
            {
                _trayIcon.Visible = false;
                _trayIcon.Dispose();
            }
        }

        private void BuildUi()
        {
            _rootBorder = new Border
            {
                Background = BrushBg,
                BorderBrush = BrushBorder,
                BorderThickness = new Thickness(1),
                CornerRadius = new CornerRadius(12),
                Padding = new Thickness(10, 6, 10, 6),
                Margin = new Thickness(8),
                Effect = new DropShadowEffect
                {
                    Color = Colors.Black,
                    BlurRadius = 12,
                    ShadowDepth = 2,
                    Opacity = 0.45
                }
            };

            var rootStack = new StackPanel();

            // 1. Collapsed Pill
            _collapsedPillPanel = new StackPanel
            {
                Orientation = System.Windows.Controls.Orientation.Horizontal,
                VerticalAlignment = VerticalAlignment.Center
            };
            _pillStatusDot = new Ellipse
            {
                Width = 7,
                Height = 7,
                Fill = BrushGreen,
                Margin = new Thickness(0, 0, 7, 0),
                VerticalAlignment = VerticalAlignment.Center
            };
            _pillText = new TextBlock
            {
                Text = "Waiting for RTSS...",
                Foreground = BrushText,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 11.5,
                FontWeight = FontWeights.SemiBold,
                VerticalAlignment = VerticalAlignment.Center
            };
            _collapsedPillPanel.Children.Add(_pillStatusDot);
            _collapsedPillPanel.Children.Add(_pillText);

            // 2. Collapsed Minimal Edge Tab
            _collapsedTabPanel = new StackPanel
            {
                Orientation = System.Windows.Controls.Orientation.Horizontal,
                Visibility = Visibility.Collapsed
            };
            _collapsedTabPanel.Children.Add(new Border
            {
                Width = 4,
                Height = 26,
                CornerRadius = new CornerRadius(2),
                Background = BrushGreen
            });

            // 3. Expanded Card
            _expandedPanel = new StackPanel { Visibility = Visibility.Collapsed };
            _expandedPanel.Children.Add(BuildHeaderRow());
            _expandedPanel.Children.Add(new Border { Height = 1, Background = BrushDivider, Margin = new Thickness(0, 4, 0, 5) });
            _expandedPanel.Children.Add(BuildMetricsGrid());

            _statusFooter = new TextBlock
            {
                Foreground = BrushMuted,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 10,
                Margin = new Thickness(0, 5, 0, 0),
                HorizontalAlignment = System.Windows.HorizontalAlignment.Right
            };
            _expandedPanel.Children.Add(_statusFooter);

            rootStack.Children.Add(_collapsedPillPanel);
            rootStack.Children.Add(_collapsedTabPanel);
            rootStack.Children.Add(_expandedPanel);
            _rootBorder.Child = rootStack;
            Content = _rootBorder;
        }

        private Grid BuildHeaderRow()
        {
            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(60) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(92) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(98) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(20) });

            var title = new TextBlock
            {
                Text = "MONITOR",
                Foreground = BrushMuted,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 10,
                FontWeight = FontWeights.Bold,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetColumn(title, 0);

            _gpuHeader = new TextBlock
            {
                Text = "GPU",
                Foreground = BrushGreen,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 11.5,
                FontWeight = FontWeights.Bold,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Right,
                Margin = new Thickness(0, 0, 6, 0)
            };
            Grid.SetColumn(_gpuHeader, 1);

            _cpuHeader = new TextBlock
            {
                Text = "CPU",
                Foreground = BrushBlue,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 11.5,
                FontWeight = FontWeights.Bold,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Right,
                Margin = new Thickness(0, 0, 6, 0)
            };
            Grid.SetColumn(_cpuHeader, 2);

            _pinButtonText = new TextBlock
            {
                Text = "○",
                Foreground = BrushMuted,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 11,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Center,
                VerticalAlignment = VerticalAlignment.Center,
                Cursor = System.Windows.Input.Cursors.Hand,
                ToolTip = "Pin / Unpin expanded view"
            };
            _pinButtonText.MouseLeftButtonDown += (s, e) =>
            {
                e.Handled = true;
                TogglePin();
            };
            Grid.SetColumn(_pinButtonText, 3);

            grid.Children.Add(title);
            grid.Children.Add(_gpuHeader);
            grid.Children.Add(_cpuHeader);
            grid.Children.Add(_pinButtonText);
            return grid;
        }

        private Grid BuildMetricsGrid()
        {
            var grid = new Grid();
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(60) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(92) });
            grid.ColumnDefinitions.Add(new ColumnDefinition { Width = new GridLength(118) });

            _gpuClockVal = AddMetricRow(grid, 0, "Clock", BrushGreen, BrushBlue, out _cpuClockVal);
            _gpuTempVal = AddMetricRow(grid, 1, "Temp", BrushGreen, BrushBlue, out _cpuTempVal);
            _gpuPowerVal = AddMetricRow(grid, 2, "Power", BrushGreen, BrushBlue, out _cpuPowerVal);
            _gpuUsageVal = AddMetricRow(grid, 3, "Usage", BrushGreen, BrushBlue, out _cpuUsageVal);
            _vramVal = AddMetricRow(grid, 4, "Memory", BrushGreen, BrushBlue, out _ramVal);
            _mcVal = AddMetricRow(grid, 5, "MC / Sum", BrushGreen, BrushAmber, out _totalPowerVal);

            return grid;
        }

        private static TextBlock AddMetricRow(Grid grid, int row, string label, MediaBrush leftBrush, MediaBrush rightBrush, out TextBlock rightValueBlock)
        {
            grid.RowDefinitions.Add(new RowDefinition { Height = new GridLength(20) });

            var lbl = new TextBlock
            {
                Text = label,
                Foreground = BrushMuted,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 11.5,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetRow(lbl, row);
            Grid.SetColumn(lbl, 0);

            var left = new TextBlock
            {
                Text = "--",
                Foreground = leftBrush,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 11.5,
                FontWeight = FontWeights.SemiBold,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Center,
                Margin = new Thickness(0, 0, 6, 0)
            };
            Grid.SetRow(left, row);
            Grid.SetColumn(left, 1);

            rightValueBlock = new TextBlock
            {
                Text = "--",
                Foreground = rightBrush,
                FontFamily = new MediaFontFamily("Segoe UI"),
                FontSize = 11.5,
                FontWeight = FontWeights.SemiBold,
                HorizontalAlignment = System.Windows.HorizontalAlignment.Right,
                VerticalAlignment = VerticalAlignment.Center
            };
            Grid.SetRow(rightValueBlock, row);
            Grid.SetColumn(rightValueBlock, 2);

            grid.Children.Add(lbl);
            grid.Children.Add(left);
            grid.Children.Add(rightValueBlock);
            return left;
        }

        private void BuildContextMenu()
        {
            var menu = new ContextMenu();

            var pinItem = new MenuItem { Header = "Pin Expanded (鎖定展開)" };
            pinItem.Click += (s, e) => TogglePin();

            var stylePill = new MenuItem { Header = "Collapsed: Numeric Pill (數值膠囊)" };
            stylePill.Click += (s, e) => SetCollapseStyle(CollapseStyle.Pill);

            var styleTab = new MenuItem { Header = "Collapsed: Edge Tab (極簡細條)" };
            styleTab.Click += (s, e) => SetCollapseStyle(CollapseStyle.EdgeTab);

            var snapItem = new MenuItem { Header = "Snap to Top-Right (貼齊右上角)" };
            snapItem.Click += (s, e) =>
            {
                _userMoved = false;
                SnapToTopRight();
            };

            var exitItem = new MenuItem { Header = "Exit (結束)" };
            exitItem.Click += (s, e) => Close();

            menu.Items.Add(pinItem);
            menu.Items.Add(new Separator());
            menu.Items.Add(stylePill);
            menu.Items.Add(styleTab);
            menu.Items.Add(snapItem);
            menu.Items.Add(new Separator());
            menu.Items.Add(exitItem);

            ContextMenu = menu;
        }

        private Forms.NotifyIcon BuildTrayIcon()
        {
            var icon = new Forms.NotifyIcon
            {
                Icon = SystemIcons.Application,
                Visible = true,
                Text = "RTSS Hover Monitor"
            };

            var trayMenu = new Forms.ContextMenuStrip();
            trayMenu.Items.Add("Pin / Unpin Expanded", null, (s, e) => Dispatcher.Invoke((Action)TogglePin));
            trayMenu.Items.Add("Mode: Numeric Pill", null, (s, e) => Dispatcher.Invoke(() => SetCollapseStyle(CollapseStyle.Pill)));
            trayMenu.Items.Add("Mode: Edge Tab", null, (s, e) => Dispatcher.Invoke(() => SetCollapseStyle(CollapseStyle.EdgeTab)));
            trayMenu.Items.Add("Snap to Top-Right", null, (s, e) => Dispatcher.Invoke(() =>
            {
                _userMoved = false;
                SnapToTopRight();
            }));
            trayMenu.Items.Add("-");
            trayMenu.Items.Add("Exit", null, (s, e) => Dispatcher.Invoke((Action)Close));

            icon.ContextMenuStrip = trayMenu;
            icon.MouseClick += (s, e) =>
            {
                if (e.Button == Forms.MouseButtons.Left)
                {
                    Dispatcher.Invoke((Action)TogglePin);
                }
            };
            return icon;
        }

        private void OnWindowMouseEnter(object sender, System.Windows.Input.MouseEventArgs e)
        {
            _collapseDelayTimer.Stop();
            SetExpanded(true);
        }

        private void OnWindowMouseLeave(object sender, System.Windows.Input.MouseEventArgs e)
        {
            if (!_isPinned)
            {
                _collapseDelayTimer.Stop();
                _collapseDelayTimer.Start();
            }
        }

        private void OnDragMove(object sender, MouseButtonEventArgs e)
        {
            if (e.ButtonState == MouseButtonState.Pressed)
            {
                _userMoved = true;
                DragMove();
            }
        }

        private void TogglePin()
        {
            _isPinned = !_isPinned;
            _pinButtonText.Text = _isPinned ? "●" : "○";
            _pinButtonText.Foreground = _isPinned ? BrushAmber : BrushMuted;
            SetExpanded(_isPinned || IsMouseOver);
        }

        private void SetCollapseStyle(CollapseStyle style)
        {
            _collapseStyle = style;
            if (!_isExpanded)
            {
                SetExpanded(false);
            }
        }

        private void SetExpanded(bool expanded)
        {
            double rightEdge = Left + ActualWidth;
            _isExpanded = expanded;

            _expandedPanel.Visibility = expanded ? Visibility.Visible : Visibility.Collapsed;
            _collapsedPillPanel.Visibility = (!expanded && _collapseStyle == CollapseStyle.Pill)
                ? Visibility.Visible
                : Visibility.Collapsed;
            _collapsedTabPanel.Visibility = (!expanded && _collapseStyle == CollapseStyle.EdgeTab)
                ? Visibility.Visible
                : Visibility.Collapsed;

            _rootBorder.Padding = (!expanded && _collapseStyle == CollapseStyle.EdgeTab)
                ? new Thickness(3, 4, 3, 4)
                : new Thickness(10, 6, 10, 6);

            UpdateLayout();
            if (!_userMoved)
            {
                SnapToTopRight();
            }
            else if (rightEdge > 0 && ActualWidth > 0)
            {
                Left = rightEdge - ActualWidth;
            }
        }

        private void SnapToTopRight()
        {
            Rect workArea = SystemParameters.WorkArea;
            Left = workArea.Right - ActualWidth - 4;
            Top = workArea.Top + 4;
        }

        private void RefreshTelemetry()
        {
            TelemetrySnapshot native = NativeMonitor.Read();
            TelemetrySnapshot s = RtssReader.Read();
            if (!s.IsConnected || !string.IsNullOrEmpty(s.FallbackText))
            {
                s = native;
            }
            else
            {
                // Fill any gaps from native NVML/Win32 sensors if RTSS omits them.
                if (!s.GpuClockMhz.HasValue) s.GpuClockMhz = native.GpuClockMhz;
                if (!s.GpuTempC.HasValue) s.GpuTempC = native.GpuTempC;
                if (!s.GpuPowerW.HasValue) s.GpuPowerW = native.GpuPowerW;
                if (!s.GpuUsagePct.HasValue) s.GpuUsagePct = native.GpuUsagePct;
                if (!s.GpuMemoryCtrlPct.HasValue) s.GpuMemoryCtrlPct = native.GpuMemoryCtrlPct;
                if (!s.VramUsedGb.HasValue) s.VramUsedGb = native.VramUsedGb;
                if (!s.VramTotalGb.HasValue) s.VramTotalGb = native.VramTotalGb;
                if (!s.CpuUsagePct.HasValue) s.CpuUsagePct = native.CpuUsagePct;
                if (!s.CpuMaxThreadPct.HasValue) s.CpuMaxThreadPct = native.CpuMaxThreadPct;
                if (!s.CpuClockMhz.HasValue) s.CpuClockMhz = native.CpuClockMhz;
                if (!s.RamUsedGb.HasValue) s.RamUsedGb = native.RamUsedGb;
                if (!s.RamTotalGb.HasValue) s.RamTotalGb = native.RamTotalGb;
            }

            double maxTemp = Math.Max(s.GpuTempC ?? 0, s.CpuTempC ?? 0);
            double vramPct = (s.VramUsedGb.HasValue && s.VramTotalGb.HasValue && s.VramTotalGb.Value > 0)
                ? (s.VramUsedGb.Value / s.VramTotalGb.Value) * 100.0
                : 0;

            _pillStatusDot.Fill = (maxTemp >= 75 || vramPct >= 85) ? BrushRed :
                                  (maxTemp >= 65 || vramPct >= 75) ? BrushAmber : BrushGreen;

            string pillPower = s.TotalPowerW.HasValue
                ? s.TotalPowerW.Value.ToString("0") + "W"
                : (s.GpuPowerW.HasValue ? "GPU " + s.GpuPowerW.Value.ToString("0") + "W" : "--W");

            _pillText.Text = string.Format(
                "{0} · {1}°C · {2}G",
                pillPower,
                s.GpuTempC.HasValue ? s.GpuTempC.Value.ToString("0") : "--",
                s.VramUsedGb.HasValue ? s.VramUsedGb.Value.ToString("0.0") : "--");

            _gpuHeader.Text = string.IsNullOrEmpty(s.GpuName) ? "GPU" : s.GpuName;
            _cpuHeader.Text = string.IsNullOrEmpty(s.CpuName) ? "CPU" : s.CpuName;

            _gpuClockVal.Text = FormatVal(s.GpuClockMhz, "0", " MHz");
            _cpuClockVal.Text = FormatVal(s.CpuClockMhz, "0", " MHz");

            _gpuTempVal.Text = FormatVal(s.GpuTempC, "0", " °C");
            _gpuTempVal.Foreground = TempBrush(s.GpuTempC, BrushGreen);
            _cpuTempVal.Text = FormatVal(s.CpuTempC, "0", " °C");
            _cpuTempVal.Foreground = TempBrush(s.CpuTempC, BrushBlue);

            _gpuPowerVal.Text = FormatVal(s.GpuPowerW, "0.0", " W");
            _cpuPowerVal.Text = FormatVal(s.CpuPowerW, "0.0", " W");

            _gpuUsageVal.Text = FormatVal(s.GpuUsagePct, "0", " %");
            _gpuUsageVal.Foreground = UsageBrush(s.GpuUsagePct, BrushGreen);

            string cpuMain = FormatVal(s.CpuUsagePct, "0", "%");
            string cpuMax = s.CpuMaxThreadPct.HasValue ? string.Format(" (max {0:0}%)", s.CpuMaxThreadPct.Value) : string.Empty;
            _cpuUsageVal.Text = cpuMain + cpuMax;
            _cpuUsageVal.Foreground = UsageBrush(s.CpuUsagePct, BrushBlue);

            _vramVal.Text = FormatMem(s.VramUsedGb, s.VramTotalGb);
            _vramVal.Foreground = UsageBrush(vramPct, BrushGreen);

            double ramPct = (s.RamUsedGb.HasValue && s.RamTotalGb.HasValue && s.RamTotalGb.Value > 0)
                ? (s.RamUsedGb.Value / s.RamTotalGb.Value) * 100.0
                : 0;
            _ramVal.Text = FormatMem(s.RamUsedGb, s.RamTotalGb);
            _ramVal.Foreground = UsageBrush(ramPct, BrushBlue);

            _mcVal.Text = FormatVal(s.GpuMemoryCtrlPct, "0", " % MC");
            _mcVal.Foreground = UsageBrush(s.GpuMemoryCtrlPct, BrushGreen);

            _totalPowerVal.Text = FormatVal(s.TotalPowerW, "0", " W All");

            _statusFooter.Text = s.StatusMessage == "Standalone (NVML)"
                ? "Standalone (NVML + Win32)"
                : (string.IsNullOrWhiteSpace(s.FpsText) ? "RTSS SharedMemory" : "RTSS · " + s.FpsText);

            _trayIcon.Text = "Hover Monitor: " + _pillText.Text;
        }

        private static string FormatVal(double? value, string fmt, string unit)
        {
            return value.HasValue ? value.Value.ToString(fmt) + unit : "--";
        }

        private static string FormatMem(double? used, double? total)
        {
            if (!used.HasValue)
            {
                return "--";
            }
            return total.HasValue
                ? string.Format("{0:0.0} / {1:0}G", used.Value, total.Value)
                : string.Format("{0:0.0}G", used.Value);
        }

        private static MediaBrush TempBrush(double? temp, MediaBrush normal)
        {
            if (!temp.HasValue) return normal;
            if (temp.Value >= 75) return BrushRed;
            if (temp.Value >= 65) return BrushAmber;
            return normal;
        }

        private static MediaBrush UsageBrush(double? pct, MediaBrush normal)
        {
            if (!pct.HasValue) return normal;
            if (pct.Value >= 85) return BrushRed;
            if (pct.Value >= 75) return BrushAmber;
            return normal;
        }

        private static MediaBrush FreezeBrush(byte a, byte r, byte g, byte b)
        {
            var brush = new SolidColorBrush(MediaColor.FromArgb(a, r, g, b));
            brush.Freeze();
            return brush;
        }
    }
}
