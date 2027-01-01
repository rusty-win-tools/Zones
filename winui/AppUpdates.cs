using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Automation;
using Microsoft.UI.Xaml.Controls;
using Microsoft.UI.Xaml.Controls.Primitives;
using System.Net.Http;

namespace Rusty.Updates;

internal sealed class AppUpdates
{
    private readonly ReleaseFeed feed = new();
    private readonly CancellationTokenSource lifetime = new();
    private readonly DispatcherTimer timer = new();
    private readonly FrameworkElement anchor;
    private readonly InfoBar banner;
    private readonly Flyout flyout = new() { Placement = FlyoutPlacementMode.RightEdgeAlignedBottom };
    private readonly TextBlock status = Line("");
    private readonly TextBlock issue = Line("");
    private readonly Button check = new() { Content = "Check for updates" };
    private readonly HyperlinkButton review = new() { Content = "View release on GitHub", Padding = new(0) };
    private readonly ToggleSwitch automatic = new() { Header = "Check automatically" };
    private bool syncing;

    private static TextBlock Line(string text) => new() { Text = text, TextWrapping = TextWrapping.Wrap };

    internal AppUpdates(Window window, FrameworkElement anchor, InfoBar banner)
    {
        this.anchor = anchor;
        this.banner = banner;
        var title = Line($"{feed.Name}  {feed.Running}");
        title.FontWeight = Microsoft.UI.Text.FontWeights.SemiBold;
        title.FontSize = 17;
        var description = Line("Check GitHub daily while this app is open. Show a notice for each new stable version. Nothing installs automatically.");
        description.FontSize = 12;
        var body = new StackPanel
        {
            Width = 272, Spacing = 10,
            Children = { title, status, review, check, automatic, description, issue }
        };
        flyout.Content = new ScrollViewer { Content = body, MaxHeight = 400 };
        AutomationProperties.SetLiveSetting(status, Microsoft.UI.Xaml.Automation.Peers.AutomationLiveSetting.Polite);
        ToolTipService.SetToolTip(anchor, "App updates");
        banner.Closed += (_, _) => banner.Visibility = Visibility.Collapsed;
        check.Click += async (_, _) => await CheckAsync(manual: true);
        automatic.Toggled += async (_, _) =>
        {
            if (syncing) return;
            bool enabled = automatic.IsOn;
            bool saved = feed.TryRefresh(old => old with { Automatic = enabled });
            ShowSettings(saved);
            if (saved && enabled) await CheckAsync(manual: false);
            else if (saved) timer.Stop();
        };
        timer.Tick += async (_, _) => await CheckAsync(manual: false);
        window.Closed += (_, _) =>
        {
            timer.Stop();
            lifetime.Cancel();
            lifetime.Dispose();
        };
        bool loaded = feed.TryRefresh();
        ShowSettings(loaded);
        ShowResult(feed.History.Latest, feed.History.Checked);
        if (loaded && feed.History.Automatic) Schedule();
    }

    internal void Show()
    {
        if (check.IsEnabled)
        {
            bool loaded = feed.TryRefresh();
            ShowSettings(loaded);
            if (loaded) Schedule();
        }
        flyout.ShowAt(anchor);
    }

    private void ShowSettings(bool saved)
    {
        syncing = true;
        automatic.IsOn = feed.History.Automatic;
        syncing = false;
        issue.Visibility = saved ? Visibility.Collapsed : Visibility.Visible;
        issue.Text = saved ? "" : "Could not access update preferences. Manual checks still work.";
    }

    private void Schedule()
    {
        timer.Stop();
        if (!feed.History.Automatic || lifetime.IsCancellationRequested) return;
        var delay = feed.History.Delay(DateTimeOffset.UtcNow);
        timer.Interval = delay > TimeSpan.Zero ? delay : TimeSpan.FromSeconds(10);
        timer.Start();
    }

    private void ShowResult(Version? version, DateTimeOffset? when)
    {
        bool newer = version > feed.Running;
        status.Text = version == null ? "Check the latest stable release on GitHub."
            : (newer ? $"Version {version} is available." : $"Up to date. Latest stable: {version}.")
              + (when is { } time ? $"\nLast checked {time.ToLocalTime():g}" : "");
        review.Visibility = newer ? Visibility.Visible : Visibility.Collapsed;
        if (version != null && newer) review.NavigateUri = feed.Page(version);
        if (anchor is NavigationViewItem item)
            item.InfoBadge = newer ? new InfoBadge() : null;
        ToolTipService.SetToolTip(anchor, newer ? $"Update available: {version}" : "App updates");
        if (!newer) banner.IsOpen = false;
    }

    private async Task CheckAsync(bool manual)
    {
        if (!check.IsEnabled || lifetime.IsCancellationRequested) return;
        timer.Stop();
        var started = DateTimeOffset.UtcNow;
        bool due = manual;
        bool saved = feed.TryRefresh(old =>
        {
            due = manual || old.Automatic && old.Delay(started) == TimeSpan.Zero;
            return due ? old with { Attempt = started } : old;
        });
        ShowSettings(saved);
        if (!manual && (!saved || !due))
        {
            if (saved) Schedule();
            return;
        }
        automatic.IsEnabled = check.IsEnabled = false;
        status.Text = "Checking GitHub...";
        try
        {
            Version latest = await feed.LatestAsync(lifetime.Token);
            if (lifetime.IsCancellationRequested) return;
            bool announce = false;
            bool stored = feed.TryRefresh(old =>
            {
                announce = latest > feed.Running && (manual || old.Automatic && old.Announced != latest);
                return old with
                {
                    Latest = latest, Checked = started, Attempt = started,
                    Announced = announce ? latest : old.Announced
                };
            });
            ShowSettings(stored);
            ShowResult(latest, started);
            if (announce || manual && latest > feed.Running)
            {
                banner.Title = $"{feed.Name} {latest} is available";
                banner.Message = $"You're running {feed.Running}.";
                banner.ActionButton = new HyperlinkButton { Content = "View release", NavigateUri = feed.Page(latest) };
                banner.Visibility = Visibility.Visible;
                banner.IsOpen = true;
            }
        }
        catch (OperationCanceledException) when (lifetime.IsCancellationRequested) { }
        catch (Exception error) when (error is InvalidDataException or HttpRequestException or OperationCanceledException)
        {
            if (!lifetime.IsCancellationRequested)
                status.Text = error is InvalidDataException ? error.Message
                    : "Could not reach GitHub. Check your connection and try again.";
        }
        finally
        {
            if (!lifetime.IsCancellationRequested)
            {
                automatic.IsEnabled = check.IsEnabled = true;
                Schedule();
            }
        }
    }
}
