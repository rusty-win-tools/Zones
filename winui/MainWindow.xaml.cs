using System.Text.Json;
using Microsoft.UI.Windowing;
using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Input;
using Windows.ApplicationModel.DataTransfer;
using Windows.Graphics;
using Windows.Storage.Pickers;
using Windows.System;

namespace RustyPreview;

public sealed partial class MainWindow : Window
{
    private sealed record PreviewPage(NavigationViewItem Item, FrameworkElement Body, Func<Task>? OnShow, UIElement? Actions);

    private readonly List<PreviewPage> hostPages = [];
    private readonly PreviewClient bridge = new();
    private readonly WorksetsDialog worksets = new();
    private readonly WindowAppearance hostAppearance;
    private readonly Rusty.Updates.AppUpdates appUpdates;
    private bool hostClosing, hostCheckingClose, hostCanClose, hostDialog, hostNarrow;
    private bool hostReceivingInputs;
    private Func<Task<bool>>? CanClosePreviewAsync { get; set; }
    private Func<string[], Task>? ReceivePathsAsync { get; set; }
    private int hostIndex = -1;
    private nint Hwnd => WinRT.Interop.WindowNative.GetWindowHandle(this);

    public MainWindow()
    {
        InitializeComponent();
        appUpdates = new(this, HostUpdates, UpdateBanner);
        hostAppearance = new(Root, Navigation, bridge.ReadAsync<WindowPreferences>,
            message => Notify(message, InfoBarSeverity.Warning), HostTheme.Visibility == Visibility.Visible);
        ExtendsContentIntoTitleBar = true;
        SetTitleBar(TitleDrag);
        AppWindow.SetIcon(Path.Combine(AppContext.BaseDirectory, "App.ico"));
        Root.ActualThemeChanged += (_, _) => ThemeCaption();
        Navigation.RegisterPropertyChangedCallback(NavigationView.IsPaneOpenProperty, (_, _) => FitHeader());
        Navigation.RegisterPropertyChangedCallback(NavigationView.IsPaneVisibleProperty, (_, _) => FitHeader());
        Navigation.RegisterPropertyChangedCallback(UIElement.VisibilityProperty, (_, _) => FitHeader());
        AppWindow.Closing += HostClosing;
    }

    private void ThemeCaption()
    {
        var bar = AppWindow.TitleBar;
        bar.ButtonBackgroundColor = Microsoft.UI.Colors.Transparent;
        bar.ButtonInactiveBackgroundColor = Microsoft.UI.Colors.Transparent;
        bar.ButtonForegroundColor = new Windows.UI.ViewManagement.AccessibilitySettings().HighContrast
            ? null : Root.ActualTheme == ElementTheme.Dark ? Microsoft.UI.Colors.White : Microsoft.UI.Colors.Black;
    }

    private async void HostLoaded(object sender, RoutedEventArgs e)
    {
        Root.Loaded -= HostLoaded;
        ThemeCaption();
        FitHeader();
        var area = DisplayArea.GetFromWindowId(AppWindow.Id, DisplayAreaFallback.Primary).WorkArea;
        double scale = Root.XamlRoot.RasterizationScale;
        int width = Math.Min((int)(1180 * scale), area.Width - 32);
        int height = Math.Min((int)(790 * scale), area.Height - 32);
        AppWindow.MoveAndResize(new RectInt32(area.X + (area.Width - width) / 2,
            area.Y + (area.Height - height) / 2, width, height));
        if (AppWindow.Presenter is OverlappedPresenter presenter)
        {
            presenter.PreferredMinimumWidth = Math.Min(width, (int)(810 * scale));
            presenter.PreferredMinimumHeight = Math.Min(height, (int)(540 * scale));
        }
        BuildPages();
        if (ReceivePathsAsync != null)
        {
            worksets.PickInputs = PickWorksetInputsAsync;
            Root.AddHandler(UIElement.DropEvent, new DragEventHandler(RememberWorksetDrop), true);
        }
        AddAccelerator(VirtualKey.B, VirtualKeyModifiers.Control, TogglePane);
        AddAccelerator(VirtualKey.J, VirtualKeyModifiers.Control | VirtualKeyModifiers.Menu, ShowWorksets);
        GoTo(0);
        var inputs = Environment.GetCommandLineArgs().Skip(1).ToArray();
        if (inputs.Length > 0) OfferInputs(inputs[0] == "--handoff" ? inputs[1..] : inputs);
        await GuardAsync(hostAppearance.RestoreAsync);
    }

    internal static bool LocalInputPaths(string[] paths) =>
        paths.Length is > 0 and <= 64 && paths.All(path =>
            path.Length >= 3 && System.Text.Encoding.UTF8.GetByteCount(path) <= 4096 &&
            char.IsAsciiLetter(path[0]) && path[1] == ':' && path[2] == '\\' &&
            !path.AsSpan(2).Contains(':') && !path.Any(char.IsControl) &&
            !path.Split('\\', '/').Contains("..") &&
            new DriveInfo(path[..3]).DriveType is DriveType.Fixed or DriveType.Removable or DriveType.CDRom or DriveType.Ram);

    private async Task<string[]> PickWorksetInputsAsync(bool folder)
    {
        if (folder) return await OpenFolderAsync() is string path ? [path] : [];
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, Hwnd);
        picker.FileTypeFilter.Add("*");
        var files = await picker.PickMultipleFilesAsync();
        return files.Select(file => file.Path).ToArray();
    }

    private async void RememberWorksetDrop(object sender, DragEventArgs args)
    {
        if (hostClosing || hostDialog || !args.DataView.Contains(StandardDataFormats.StorageItems)) return;
        // Observe only the paths. The app's own drop handler owns the import.
        worksets.LastDrop = [];
        var deferral = args.GetDeferral();
        try
        {
            var items = await args.DataView.GetStorageItemsAsync();
            if (items.Count is 0 or > 64) return;
            string[] paths = items.Select(item => item.Path).ToArray();
            if (LocalInputPaths(paths)) worksets.LastDrop = paths;
        }
        catch (Exception error) when (error is IOException or UnauthorizedAccessException or System.Runtime.InteropServices.COMException)
        {
            Notify("The drop could not be attached to Worksets.", InfoBarSeverity.Warning);
        }
        finally { deferral.Complete(); }
    }

    private void OfferInputs(string[] inputs)
    {
        if (ReceivePathsAsync == null)
        {
            Notify("This app does not accept files or folders at startup.", InfoBarSeverity.Warning);
            return;
        }
        if (!LocalInputPaths(inputs))
        {
            Notify("Choose up to 64 full paths on local drives.", InfoBarSeverity.Warning);
            return;
        }
        HostInputs.Title = inputs.Length == 1 ? "1 item ready" : $"{inputs.Length} items ready";
        HostInputs.Message = "Review the selection before opening it here.";
        HostInputs.ActionButton = ActionButton("Review", async () =>
        {
            if (await ReviewInputsAsync(inputs)) HostInputs.IsOpen = false;
        });
        HostInputs.IsOpen = true;
    }

    private async Task<bool> ReviewInputsAsync(string[] inputs)
    {
        if (hostClosing || hostDialog || hostCheckingClose || hostReceivingInputs || ReceivePathsAsync is not { } receive)
            return false;
        if (!LocalInputPaths(inputs)) throw new InvalidOperationException("Choose up to 64 full paths on local drives.");
        hostReceivingInputs = true;
        try
        {
            var list = new StackPanel { Spacing = 10 };
            foreach (string path in inputs)
                list.Children.Add(new TextBlock { Text = path, TextWrapping = TextWrapping.Wrap, IsTextSelectionEnabled = true });
            var prompt = new ContentDialog
            {
                XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme, Title = "Review inputs",
                Content = new ScrollViewer { Content = list, MaxHeight = 280 },
                PrimaryButtonText = "Use selection", CloseButtonText = "Cancel",
                DefaultButton = ContentDialogButton.Close
            };
            hostDialog = true;
            try
            {
                if (await prompt.ShowAsync() != ContentDialogResult.Primary) return false;
            }
            finally { hostDialog = false; }
            await CallAsync(new { op = "__check_inputs", paths = inputs });
            await receive(inputs);
            return true;
        }
        finally { hostReceivingInputs = false; }
    }

    private void HostResized(object sender, SizeChangedEventArgs args)
    {
        if (Navigation == null) return;
        bool narrow = args.NewSize.Width < 978;
        if (hostNarrow != narrow)
        {
            hostNarrow = narrow;
            hostAppearance.Fit(narrow);
            PageArea.Margin = narrow ? new(12, 0, 12, 12) : new(20, 0, 20, 16);
        }
        FitHeader();
    }

    private void HostActionsResized(object sender, SizeChangedEventArgs args) => FitHeader();

    private void FitHeader()
    {
        if (Navigation == null) return;
        bool expanded = Navigation.IsPaneOpen && Navigation.IsPaneVisible;
        BrandArea.Width = expanded ? Navigation.OpenPaneLength : Navigation.CompactPaneLength;
        BrandName.Visibility = BrandChevron.Visibility = ShowIf(expanded);
        BrandToggle.IsEnabled = Navigation.IsPaneVisible && Navigation.Visibility == Visibility.Visible;
        PageHeading.Visibility = Navigation.Visibility;
        ActionViewport.Visibility = Navigation.Visibility;
        double available = Math.Max(0, Root.ActualWidth - BrandArea.Width);
        // Keep a draggable heading and leave the system caption buttons unobstructed.
        bool below = HeaderActions.ActualWidth > 0 && HeaderActions.ActualWidth + 380 > available;
        Grid.SetRow(ActionViewport, below ? 1 : 0);
        Grid.SetColumn(ActionViewport, below ? 1 : 2);
        Grid.SetColumnSpan(ActionViewport, below ? 3 : 1);
        ActionViewport.Margin = below ? new Thickness(hostNarrow ? 12 : 20, 0, 12, 10) : new Thickness(0, 0, 12, 0);
        ActionViewport.MaxWidth = Math.Max(0, available - (below ? 32 : 156));
    }

    private async void TogglePane() => await hostAppearance.TogglePaneAsync();
    private void ToggleNavigation(object sender, RoutedEventArgs args) => TogglePane();

    private void AddAccelerator(VirtualKey key, VirtualKeyModifiers modifiers, Action action)
    {
        var shortcut = new KeyboardAccelerator { Key = key, Modifiers = modifiers };
        shortcut.Invoked += (_, args) =>
        {
            if (hostClosing || hostCheckingClose || hostDialog) return;
            args.Handled = true;
            action();
        };
        Root.KeyboardAccelerators.Add(shortcut);
    }

    private void AddPage(string title, string glyph, FrameworkElement content, Func<Task>? onShow = null,
        UIElement? commands = null)
    {
        int index = hostPages.Count;
        var item = new NavigationViewItem { Content = title, Icon = new FontIcon { Glyph = glyph }, Tag = index };
        AutomationProperties.SetName(item, title);
        ToolTipService.SetToolTip(item, index < 9 ? $"{title} (Ctrl+{index + 1})" : title);
        Navigation.MenuItems.Add(item);
        content.Visibility = Visibility.Collapsed;
        PageSurface.Children.Add(content);
        hostPages.Add(new(item, content, onShow, commands));
        if (index < 9) AddAccelerator(VirtualKey.Number1 + index, VirtualKeyModifiers.Control, () => GoTo(index));
    }

    private void HostInvoked(NavigationView sender, NavigationViewItemInvokedEventArgs args)
    {
        if (args.InvokedItemContainer is not NavigationViewItem target || hostDialog || hostClosing || hostCheckingClose) return;
        if (target.Tag is int index) GoTo(index);
        else if (target == HostUpdates) appUpdates.Show();
        else if (target == HostTheme) hostAppearance.ShowMenu(target);
        else ShowWorksets();
    }

    private async void GoTo(int index)
    {
        if (hostClosing || index < 0 || index >= hostPages.Count) return;
        var next = hostPages[index];
        if (hostIndex >= 0) hostPages[hostIndex].Body.Visibility = Visibility.Collapsed;
        hostIndex = index;
        Navigation.SelectedItem = next.Item;
        PageHeading.Text = (string)next.Item.Content;
        ToolTipService.SetToolTip(PageHeading, PageHeading.Text);
        HeaderActions.Content = next.Actions;
        ActionViewport.ChangeView(0, null, null, true);
        next.Body.Visibility = Visibility.Visible;
        HostMessage.IsOpen = false;
        if (next.OnShow != null) await GuardAsync(next.OnShow);
    }

    private async void ShowWorksets()
    {
        if (hostClosing || hostCheckingClose || hostDialog || hostReceivingInputs || hostIndex < 0) return;
        hostDialog = true;
        int? destination = null;
        worksets.RequestedInputs = null;
        try
        {
            await GuardAsync(async () =>
            {
                await worksets.PrepareAsync(bridge, hostPages.Select(p => p.Item).ToArray(), hostIndex);
                if (hostClosing) return;
                worksets.XamlRoot = Root.XamlRoot;
                worksets.RequestedTheme = Root.RequestedTheme;
                await worksets.ShowAsync();
                destination = worksets.Destination;
            });
        }
        finally { hostDialog = false; }
        if (destination is int page) GoTo(page);
        else if (worksets.RequestedInputs is { } paths) await GuardAsync(() => ReviewInputsAsync(paths));
    }

    private Task<JsonElement> CallAsync(object request) => bridge.ReadAsync<JsonElement>(request);

    private async Task GuardAsync(Func<Task> work)
    {
        if (hostClosing) return;
        try { await work(); }
        catch (OperationCanceledException) when (hostClosing) { }
        catch (Exception error) { Notify(error.Message, InfoBarSeverity.Error); }
    }

    private void Notify(string message, InfoBarSeverity severity = InfoBarSeverity.Informational)
    {
        if (hostClosing) return;
        HostMessage.Severity = severity;
        HostMessage.Message = message;
        HostMessage.IsOpen = true;
    }

    private async Task<bool> ConfirmAsync(string title, string detail, string accept)
    {
        if (hostDialog || hostClosing) return false;
        hostDialog = true;
        try
        {
            var prompt = new ContentDialog
            {
                XamlRoot = Root.XamlRoot, RequestedTheme = Root.RequestedTheme, Title = title, Content = detail, PrimaryButtonText = accept,
                CloseButtonText = "Cancel", DefaultButton = ContentDialogButton.Close
            };
            return await prompt.ShowAsync() == ContentDialogResult.Primary;
        }
        finally { hostDialog = false; }
    }

    private async Task<string?> OpenFileAsync(params string[] extensions)
    {
        var picker = new FileOpenPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, Hwnd);
        if (extensions.Length == 0) picker.FileTypeFilter.Add("*");
        foreach (string extension in extensions) picker.FileTypeFilter.Add(extension);
        return (await picker.PickSingleFileAsync())?.Path;
    }

    private async Task<string?> OpenFolderAsync()
    {
        var picker = new FolderPicker();
        WinRT.Interop.InitializeWithWindow.Initialize(picker, Hwnd);
        picker.FileTypeFilter.Add("*");
        return (await picker.PickSingleFolderAsync())?.Path;
    }

    private async Task<string?> SaveFileAsync(string suggestedName, string extension)
    {
        var picker = new FileSavePicker { SuggestedFileName = suggestedName };
        WinRT.Interop.InitializeWithWindow.Initialize(picker, Hwnd);
        picker.FileTypeChoices.Add(extension.TrimStart('.').ToUpperInvariant() + " file", new List<string> { extension });
        return (await picker.PickSaveFileAsync())?.Path;
    }

    private Button ActionButton(string text, Func<Task> action, bool primary = false)
    {
        var button = new Button { Content = text };
        if (primary) button.Style = StyleFor("AccentButtonStyle");
        button.Click += async (_, _) =>
        {
            button.IsEnabled = false;
            try { await GuardAsync(action); }
            finally { button.IsEnabled = true; }
        };
        return button;
    }

    internal static Visibility ShowIf(bool show) => show ? Visibility.Visible : Visibility.Collapsed;
    internal static Style StyleFor(string key) => (Style)Application.Current.Resources[key];
    internal static Border Card(UIElement child) => new() { Style = StyleFor("Card"), Child = child };
    internal static TextBlock Caption(string text) => new() { Text = text, Style = StyleFor("Caption") };
    internal static TextBlock Heading(string text) => new() { Text = text, Style = StyleFor("SectionTitle") };
    internal static TextBlock Label(string text) => new()
    {
        Text = text, FontSize = 16, FontWeight = Microsoft.UI.Text.FontWeights.SemiBold,
        TextTrimming = TextTrimming.CharacterEllipsis, VerticalAlignment = VerticalAlignment.Center
    };

    internal static Button IconButton(string glyph, string name)
    {
        var button = new Button
        {
            Style = StyleFor("SubtleButtonStyle"), Width = 34, Height = 34, Padding = new(0),
            Content = new FontIcon { Glyph = glyph, FontSize = 15 }
        };
        AutomationProperties.SetName(button, name);
        ToolTipService.SetToolTip(button, name);
        return button;
    }

    internal static Grid Row(FrameworkElement left, FrameworkElement center, FrameworkElement right)
    {
        var row = new Grid { ColumnSpacing = 10 };
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        row.ColumnDefinitions.Add(new ColumnDefinition());
        row.ColumnDefinitions.Add(new ColumnDefinition { Width = GridLength.Auto });
        Grid.SetColumn(center, 1);
        Grid.SetColumn(right, 2);
        row.Children.Add(left);
        row.Children.Add(center);
        row.Children.Add(right);
        return row;
    }

    partial void OnPreviewClosed();

    private async void HostClosing(AppWindow sender, AppWindowClosingEventArgs args)
    {
        if (hostCanClose) return;
        args.Cancel = true;
        if (hostClosing || hostDialog || hostCheckingClose || hostReceivingInputs) return;
        if (CanClosePreviewAsync is { } check)
        {
            hostCheckingClose = true;
            bool canClose = false;
            try
            {
                // A save or confirmation needs both the engine and the dialog host.
                await Task.Yield();
                await GuardAsync(async () => { canClose = await check(); });
            }
            finally { hostCheckingClose = false; }
            if (!canClose) return;
        }
        hostClosing = true;
        Root.IsHitTestVisible = false;
        await Task.Yield();
        OnPreviewClosed();
        await bridge.DisposeAsync();
        hostCanClose = true;
        Close();
    }
}
