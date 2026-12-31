using Microsoft.UI.Xaml;
using Microsoft.UI.Xaml.Controls;

namespace RustyPreview;

internal sealed record WindowPreferences(string Theme, bool Compact);

internal sealed class WindowAppearance(FrameworkElement root, NavigationView nav,
    Func<object, Task<WindowPreferences>> send, Action<string> warn, bool controlsTheme = true)
{
    private WindowPreferences preferences = new("System", false);
    private bool changed;

    internal async Task RestoreAsync()
    {
        try
        {
            var stored = await send(new { op = "__appearance" });
            if (changed) return;
            preferences = stored;
            ApplyTheme();
            if (stored.Compact) nav.IsPaneOpen = false;
        }
        catch (PreviewException error) { warn($"Could not load window preferences. {error.Message}"); }
    }

    internal void Fit(bool narrow) => nav.IsPaneOpen = !narrow && !preferences.Compact;

    internal Task TogglePaneAsync()
    {
        nav.IsPaneOpen = !nav.IsPaneOpen;
        preferences = preferences with { Compact = !nav.IsPaneOpen };
        return SaveAsync();
    }

    internal void ShowMenu(FrameworkElement anchor)
    {
        var menu = new MenuFlyout();
        foreach (string theme in new[] { "System", "Light", "Dark" })
        {
            var item = new RadioMenuFlyoutItem
            {
                Text = theme == "System" ? "Use Windows setting" : theme,
                IsChecked = theme == preferences.Theme
            };
            item.Click += async (_, _) =>
            {
                preferences = preferences with { Theme = theme };
                ApplyTheme();
                await SaveAsync();
            };
            menu.Items.Add(item);
        }
        menu.ShowAt(anchor);
    }

    private void ApplyTheme()
    {
        if (controlsTheme)
            root.RequestedTheme = preferences.Theme switch
            {
                "Light" => ElementTheme.Light,
                "Dark" => ElementTheme.Dark,
                _ => ElementTheme.Default
            };
    }

    private async Task SaveAsync()
    {
        changed = true;
        try
        {
            await send(new { op = "__appearance", save = new { theme = preferences.Theme, compact = preferences.Compact } });
        }
        catch (OperationCanceledException error) when (error.CancellationToken.IsCancellationRequested) { }
        catch (PreviewException error) { warn($"Could not save window preferences. {error.Message}"); }
    }
}
